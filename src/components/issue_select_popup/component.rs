use std::collections::HashMap;
use std::num::NonZeroUsize;

use ratatui::layout::Rect;

use crate::components::{ComponentRequest, NavigationRequest, PopupResponse, RequestSink};
use crate::platform::input::InputEvent;
use crate::stores::{ProjectIssuesPageState, Store};
use crate::usecases::UsecaseRequest;
use crate::vos::{IssueId, ProjectId};

use super::focus_state::{self, FocusState};
use super::widget::{
    IssueSelectPopupFocusColumn, IssueSelectPopupIssue, IssueSelectPopupProject,
    IssueSelectPopupWidget, IssueSelectPopupWidgetState,
};

pub struct IssueSelectPopupComponent {
    projects: Vec<IssueSelectPopupProject>,
    display_pages: HashMap<ProjectId, NonZeroUsize>,
    /// 初回fetchで現在pageが読み込み直されるため、入力でフォーカスが動くまで保持して再適用する。
    initial_issue_id: Option<IssueId>,
    focus_state: FocusState,
    widget_state: IssueSelectPopupWidgetState,
}

impl IssueSelectPopupComponent {
    /// focused_issue_idがある場合は、ポップアップを開いた時点で表示していたissueに
    /// Issue列のフォーカスを合わせて初期化する。
    /// project一覧は生成時のsnapshotとし、現在pageのIssue表示はStoreから都度構成する。
    pub fn new(store: &Store, focused_issue_id: Option<IssueId>, sink: &mut RequestSink) -> Self {
        let mut projects = store
            .get_projects()
            .iter()
            .map(|(id, project)| IssueSelectPopupProject::new(*id, project.name.clone()))
            .collect::<Vec<_>>();
        projects.sort_by_key(|project| project.id);
        let focused_issues_project =
            |project_id: &ProjectId| projects.iter().any(|project| project.id == *project_id);
        let focused_issues_project_id = focused_issue_id
            .filter(|issue_id| store.try_get_issue_state(*issue_id).is_some())
            .map(|issue_id| store.get_issue(issue_id).0.project_id())
            .filter(focused_issues_project);
        let focused_project_id =
            focused_issues_project_id.or_else(|| projects.first().map(|project| project.id));
        let mut component = Self {
            projects,
            display_pages: HashMap::new(),
            initial_issue_id: focused_issues_project_id.and(focused_issue_id),
            focus_state: FocusState::new(),
            widget_state: IssueSelectPopupWidgetState::new(),
        };
        component.refresh_focus_counts(store);
        if let Some(project_id) = focused_project_id {
            component.focus_project(project_id);
            component
                .display_pages
                .insert(project_id, NonZeroUsize::MIN);
            component.activate_focused_project(store);
            component.focus_initial_issue(store);
            sink.request_usecase(UsecaseRequest::FetchProjectIssuesPage {
                project_id,
                page: NonZeroUsize::MIN,
            });
        }
        component
    }

    /// Storeの更新を取得しComponentの状態を更新する。renderが後続する。
    pub fn update(&mut self, store: &Store, area: Rect) {
        let focused_issue_id = self.focused_issue_id(store);
        self.refresh_focus_counts(store);
        if let Some((project_id, page)) = self.focused_project_and_page()
            && page == NonZeroUsize::MIN
            && matches!(
                store.get_project_issues_page_state(project_id, page),
                Some(ProjectIssuesPageState::Loaded { issues, .. }) if issues.is_empty()
            )
        {
            self.focus_state.focus_project_column();
        }
        if let Some(issue_id) = focused_issue_id {
            self.focus_issue_in_current_page(store, issue_id);
        }
        self.focus_initial_issue(store);

        let issues = self.current_page_issues(store);
        if let Some(issue) = issues.get(self.focus_state.focused_issue_index()) {
            self.widget_state.update(
                IssueSelectPopupWidget::preview_width(area),
                issue,
                &issue.description,
            );
        }
        self.widget_state.update_scroll(
            area,
            self.focus_state.focused_project_index(),
            self.focus_state.focused_issue_index(),
        );
    }

    /// Issueの選択と新規作成では画面の切り替えを要求してpopupを閉じる。
    /// 表示するpageが変わる入力では、popupを残したままそのpageの取得を要求する。
    pub fn process_event(&mut self, event: InputEvent, store: &Store) -> Option<PopupResponse> {
        let focus_before = self.focus_position();
        let result = self.focus_state.process_event(event)?;
        if self.focus_position() != focus_before {
            self.initial_issue_id = None;
        }
        let page_request = match result {
            focus_state::EventProcessResult::Selected => {
                return Some(self.focused_issue_id(store).map_or(
                    PopupResponse::keep(ComponentRequest::Handled),
                    |id| {
                        PopupResponse::close(ComponentRequest::Navigation(
                            NavigationRequest::OpenIssue { id },
                        ))
                    },
                ));
            }
            focus_state::EventProcessResult::CreateRequested => {
                return Some(self.focused_project_id().map_or(
                    PopupResponse::keep(ComponentRequest::Handled),
                    |project_id| {
                        PopupResponse::close(ComponentRequest::Navigation(
                            NavigationRequest::NewIssue {
                                project_id,
                                parent_issue_id: None,
                            },
                        ))
                    },
                ));
            }
            focus_state::EventProcessResult::Quited => {
                return Some(PopupResponse::close(ComponentRequest::Handled));
            }
            focus_state::EventProcessResult::Handled => None,
            focus_state::EventProcessResult::ProjectChanged => {
                self.focused_project_id().map(|project_id| {
                    let page = *self
                        .display_pages
                        .entry(project_id)
                        .or_insert(NonZeroUsize::MIN);
                    self.activate_focused_project(store);
                    self.request_page(project_id, page)
                })
            }
            focus_state::EventProcessResult::PreviousPageRequested => {
                if let Some((project_id, page)) = self.focused_project_and_page()
                    && matches!(
                        store.get_project_issues_page_state(project_id, page),
                        Some(ProjectIssuesPageState::Loaded { .. })
                    )
                    && let Some(previous) = page.get().checked_sub(1).and_then(NonZeroUsize::new)
                {
                    Some(self.navigate_to_page(store, project_id, previous))
                } else {
                    None
                }
            }
            focus_state::EventProcessResult::NextPageRequested => {
                if let Some((project_id, page)) = self.focused_project_and_page()
                    && let Some(ProjectIssuesPageState::Loaded {
                        issues,
                        total_count,
                        offset,
                        ..
                    }) = store.get_project_issues_page_state(project_id, page)
                    && !issues.is_empty()
                    && offset.saturating_add(issues.len()) < *total_count
                    && let Some(next) = page.get().checked_add(1).and_then(NonZeroUsize::new)
                {
                    Some(self.navigate_to_page(store, project_id, next))
                } else {
                    None
                }
            }
            focus_state::EventProcessResult::RetryRequested => {
                if let Some((project_id, page)) = self.focused_project_and_page()
                    && matches!(
                        store.get_project_issues_page_state(project_id, page),
                        Some(ProjectIssuesPageState::Failed { .. })
                    )
                {
                    Some(self.request_page(project_id, page))
                } else {
                    None
                }
            }
        };
        Some(PopupResponse::keep(page_request.map_or(
            ComponentRequest::Handled,
            ComponentRequest::Usecase,
        )))
    }

    pub fn create_widget<'a>(&'a self, store: &'a Store) -> IssueSelectPopupWidget<'a> {
        let issues = self.current_page_issues(store);
        let column_state = self
            .focused_project_and_page()
            .and_then(|(project_id, page)| store.get_project_issues_page_state(project_id, page));
        IssueSelectPopupWidget::new(
            &self.projects,
            &issues,
            self.focus_state.focused_project_index(),
            self.focus_state.focused_issue_index(),
            self.focus_state.focused_column(),
            &self.widget_state,
            match column_state {
                Some(ProjectIssuesPageState::Loading { .. }) => {
                    super::widget::IssueSelectPopupIssueColumnState::Loading
                }
                Some(ProjectIssuesPageState::Failed { message }) => {
                    super::widget::IssueSelectPopupIssueColumnState::Failed { message }
                }
                Some(ProjectIssuesPageState::Loaded { issues, .. }) if issues.is_empty() => {
                    super::widget::IssueSelectPopupIssueColumnState::LoadedEmpty
                }
                Some(ProjectIssuesPageState::Loaded { .. }) => {
                    super::widget::IssueSelectPopupIssueColumnState::Loaded
                }
                _ => super::widget::IssueSelectPopupIssueColumnState::Unloaded,
            },
        )
    }

    fn current_page_issues(&self, store: &Store) -> Vec<IssueSelectPopupIssue> {
        self.focused_project_and_page()
            .and_then(|(project_id, page)| store.get_project_issues(project_id, page))
            .unwrap_or_default()
            .iter()
            .map(|issue| {
                if store.try_get_issue_state(issue.id).is_some() {
                    let (loaded, _) = store.get_issue(issue.id);
                    IssueSelectPopupIssue::new(
                        issue.project_id,
                        issue.id,
                        loaded.subject().to_string(),
                        loaded.description().to_string(),
                    )
                } else {
                    IssueSelectPopupIssue::new(
                        issue.project_id,
                        issue.id,
                        issue.subject.clone(),
                        issue.description.clone(),
                    )
                }
            })
            .collect()
    }

    fn project_issue_counts(&self, store: &Store) -> Vec<usize> {
        self.projects
            .iter()
            .map(|project| {
                self.display_pages
                    .get(&project.id)
                    .and_then(|page| store.get_project_issues(project.id, *page))
                    .map_or(0, |issues| issues.len())
            })
            .collect()
    }

    fn focus_initial_issue(&mut self, store: &Store) {
        if let Some(issue_id) = self.initial_issue_id
            && self.focus_issue_in_current_page(store, issue_id)
        {
            self.focus_state.focus_issue_column();
        }
    }

    fn focus_issue_in_current_page(&mut self, store: &Store, issue_id: impl Into<IssueId>) -> bool {
        let issue_id = issue_id.into();
        let Some(issue_index) = self
            .focused_project_and_page()
            .and_then(|(project_id, page)| store.get_project_issues(project_id, page))
            .and_then(|issues| issues.iter().position(|issue| issue.id == issue_id))
        else {
            return false;
        };
        self.focus_state
            .focus_issue(self.focus_state.focused_project_index(), issue_index);
        true
    }

    fn focused_issue_id(&self, store: &Store) -> Option<IssueId> {
        self.focused_project_and_page()
            .and_then(|(project_id, page)| store.get_project_issues(project_id, page))
            .and_then(|issues| issues.get(self.focus_state.focused_issue_index()))
            .map(|issue| issue.id)
    }

    fn focus_project(&mut self, project_id: ProjectId) {
        if let Some(project_index) = self
            .projects
            .iter()
            .position(|project| project.id == project_id)
        {
            self.focus_state.focus_issue(project_index, 0);
        }
    }

    fn focus_position(&self) -> (usize, usize, IssueSelectPopupFocusColumn) {
        (
            self.focus_state.focused_project_index(),
            self.focus_state.focused_issue_index(),
            self.focus_state.focused_column(),
        )
    }

    fn focused_project_id(&self) -> Option<ProjectId> {
        self.projects
            .get(self.focus_state.focused_project_index())
            .map(|project| project.id)
    }

    fn focused_project_and_page(&self) -> Option<(ProjectId, NonZeroUsize)> {
        let project_id = self.focused_project_id()?;
        self.display_pages
            .get(&project_id)
            .copied()
            .map(|page| (project_id, page))
    }

    fn refresh_focus_counts(&mut self, store: &Store) {
        self.focus_state
            .replace_project_issue_counts(self.project_issue_counts(store));
        let empty_issue_column_enterable =
            self.focused_project_and_page()
                .is_some_and(|(project_id, page)| {
                    page != NonZeroUsize::MIN
                        && matches!(
                            store.get_project_issues_page_state(project_id, page),
                            Some(ProjectIssuesPageState::Loaded { issues, .. }) if issues.is_empty()
                        )
                });
        self.focus_state
            .set_empty_issue_column_enterable(empty_issue_column_enterable);
    }

    fn activate_focused_project(&mut self, store: &Store) {
        self.focus_state.reset_issue_focus();
        self.refresh_focus_counts(store);
    }

    fn navigate_to_page(
        &mut self,
        store: &Store,
        project_id: ProjectId,
        page: NonZeroUsize,
    ) -> UsecaseRequest {
        self.initial_issue_id = None;
        self.display_pages.insert(project_id, page);
        self.activate_focused_project(store);
        self.request_page(project_id, page)
    }

    /// `page`を表示するpageにし、その取得要求を返す。
    fn request_page(&mut self, project_id: ProjectId, page: NonZeroUsize) -> UsecaseRequest {
        self.display_pages.insert(project_id, page);
        self.focus_state.reset_issue_focus();
        UsecaseRequest::FetchProjectIssuesPage { project_id, page }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::RequestSink;
    use crate::usecases::UsecaseRequest;

    use crate::entities::{Issue, ProjectIssuesPage};
    use crate::platform::input::{InputEvent, KeyCode, KeyEvent, KeyModifiers};
    use crate::stores::IssueAction;
    use crate::stores::ProjectIssuesAction;
    use crate::test_support::{
        render_snapshot, sample_closed_child_issue, sample_issue_aggregate,
        sample_open_child_issue, sample_parent_issue, sync_sample_masters,
    };

    const AREA: Rect = Rect {
        x: 0,
        y: 0,
        width: 80,
        height: 24,
    };

    fn key_event(code: KeyCode) -> InputEvent {
        InputEvent::Key(KeyEvent::new(code, KeyModifiers::none()))
    }

    /// `AppComponent`と同じく、応答のUsecase要求を`sink`へ書く。ページの取得ではpopupを残す。
    fn press(
        component: &mut IssueSelectPopupComponent,
        code: KeyCode,
        store: &Store,
        sink: &mut RequestSink,
    ) {
        match component.process_event(key_event(code), store) {
            Some(PopupResponse {
                request: ComponentRequest::Usecase(request),
                keep: true,
            }) => sink.request_usecase(request),
            Some(PopupResponse {
                request: ComponentRequest::Handled,
                keep: true,
            }) => {}
            other => panic!("unexpected page navigation response: {other:?}"),
        }
    }

    fn unloaded_store() -> Store {
        let mut store = Store::new();
        sync_sample_masters(&mut store);
        for issue in [
            sample_open_child_issue(),
            sample_closed_child_issue(),
            sample_parent_issue(),
        ] {
            crate::test_support::load_issue(&mut store, issue);
        }
        store
    }

    fn store() -> Store {
        let mut store = unloaded_store();
        load_project_page(
            &mut store,
            1,
            1,
            vec![
                project_issue(1, 1, "issue1", "body"),
                project_issue(2, 1, "issue2", "body"),
                project_issue(3, 1, "issue3", "body"),
            ],
            3,
            0,
        );
        store
    }

    fn fetch_page(project_id: u32, number: usize) -> UsecaseRequest {
        UsecaseRequest::FetchProjectIssuesPage {
            project_id: ProjectId::new(project_id),
            page: page(number),
        }
    }

    fn page(number: usize) -> std::num::NonZeroUsize {
        std::num::NonZeroUsize::new(number).unwrap()
    }

    fn load_project_page(
        store: &mut Store,
        project_id: u32,
        page_number: usize,
        issues: Vec<Issue>,
        total_count: usize,
        offset: usize,
    ) {
        let request_id = crate::stores::ProjectIssuesRequestId::new();
        store.consume_action(
            ProjectIssuesAction::StartLoading {
                request_id,
                project_id: project_id.into(),
                page: page(page_number),
            }
            .into(),
        );
        store.consume_action(
            ProjectIssuesAction::LoadSucceeded {
                request_id,
                project_id: project_id.into(),
                page: page(page_number),
                result: ProjectIssuesPage {
                    issues,
                    total_count,
                    offset,
                    limit: 50,
                },
            }
            .into(),
        );
    }

    fn project_issue(id: u32, project_id: u32, subject: &str, description: &str) -> Issue {
        Issue {
            id: id.into(),
            project_id: project_id.into(),
            subject: subject.to_string(),
            description: description.to_string(),
            status_id: 1.into(),
        }
    }

    #[test]
    fn new_requests_first_page_of_only_the_initially_selected_project_once() {
        let mut sink = RequestSink::default();
        let store = unloaded_store();
        let _component = IssueSelectPopupComponent::new(&store, Some(3.into()), &mut sink);

        assert_eq!(sink.take_usecases(), [fetch_page(1, 1)]);
    }

    #[test]
    fn new_requests_page_one_even_when_the_exact_page_is_already_loaded() {
        let mut sink = RequestSink::default();
        let store = store();
        let _component = IssueSelectPopupComponent::new(&store, Some(1.into()), &mut sink);

        assert_eq!(sink.take_usecases(), [fetch_page(1, 1)]);
    }

    #[test]
    fn new_with_no_projects_requests_nothing() {
        let mut sink = RequestSink::default();
        let _component = IssueSelectPopupComponent::new(&Store::new(), None, &mut sink);

        assert_eq!(sink.take_usecases(), []);
    }

    #[test]
    fn loaded_projects_issues_are_displayed_and_edited_loaded_issue_values_take_precedence() {
        let mut sink = RequestSink::default();
        let mut store = Store::new();
        sync_sample_masters(&mut store);
        let mut loaded_issue =
            sample_issue_aggregate(1, "loaded subject", 1.into(), None, None, None, 0);
        loaded_issue.issue.description = "loaded body".to_string();
        crate::test_support::load_issue(&mut store, loaded_issue);
        store.consume_action(
            IssueAction::UpdateDescription {
                id: 1.into(),
                body: "edited body".to_string(),
            }
            .into(),
        );
        load_project_page(
            &mut store,
            1,
            1,
            vec![
                project_issue(1, 1, "server list subject", "server list body"),
                project_issue(42, 1, "unloaded subject", "unloaded body"),
            ],
            2,
            0,
        );
        let mut component = IssueSelectPopupComponent::new(&store, Some(1.into()), &mut sink);
        sink.take_usecases();
        component.update(&store, AREA);

        let widget = component.create_widget(&store);
        assert_eq!(widget.issues.len(), 2);
        assert_eq!(widget.issues[0].subject, "loaded subject");
        assert_eq!(widget.issues[0].description, "edited body");
        assert_eq!(widget.issues[1].subject, "unloaded subject");
        assert_eq!(widget.issues[1].description, "unloaded body");
    }

    #[test]
    fn projects_issue_does_not_determine_the_initial_project_when_issue_store_lacks_the_issue() {
        let mut sink = RequestSink::default();
        let mut store = unloaded_store();
        load_project_page(
            &mut store,
            1,
            1,
            vec![project_issue(10, 1, "project one", "body")],
            1,
            0,
        );
        load_project_page(
            &mut store,
            2,
            3,
            vec![project_issue(42, 2, "project two", "body")],
            1,
            100,
        );
        assert!(store.try_get_issue_state(42).is_none());

        let component = IssueSelectPopupComponent::new(&store, Some(42.into()), &mut sink);
        let widget = component.create_widget(&store);

        assert_eq!(widget.focused_project_index, 0);
        assert_eq!(widget.issues[0].issue_id, IssueId::new(10));
        assert_eq!(sink.take_usecases(), [fetch_page(1, 1)]);
    }

    #[test]
    fn boundary_navigation_and_failed_retry_request_the_store_selected_page() {
        let mut sink = RequestSink::default();
        let mut store = unloaded_store();
        load_project_page(
            &mut store,
            1,
            1,
            vec![project_issue(42, 1, "subject", "body")],
            51,
            0,
        );
        let mut component = IssueSelectPopupComponent::new(&store, Some(1.into()), &mut sink);
        sink.take_usecases();
        press(&mut component, KeyCode::Char('l'), &store, &mut sink);

        press(&mut component, KeyCode::Char('j'), &store, &mut sink);
        assert!(matches!(
            sink.take_usecases()[..],
            [UsecaseRequest::FetchProjectIssuesPage { page: requested_page, .. }] if requested_page == page(2)
        ));

        let request_id = crate::stores::ProjectIssuesRequestId::new();
        store.consume_action(
            ProjectIssuesAction::StartLoading {
                request_id,
                project_id: 1.into(),
                page: page(2),
            }
            .into(),
        );
        store.consume_action(
            ProjectIssuesAction::LoadFailed {
                request_id,
                project_id: 1.into(),
                page: page(2),
                message: "offline".to_string(),
            }
            .into(),
        );
        component.update(&store, AREA);
        press(&mut component, KeyCode::Char('r'), &store, &mut sink);
        assert!(matches!(
            sink.take_usecases()[..],
            [UsecaseRequest::FetchProjectIssuesPage { page: requested_page, .. }] if requested_page == page(2)
        ));
    }

    #[test]
    fn failed_page_can_be_retried_from_the_project_column() {
        let mut sink = RequestSink::default();
        let mut store = unloaded_store();
        let request_id = crate::stores::ProjectIssuesRequestId::new();
        store.consume_action(
            ProjectIssuesAction::StartLoading {
                request_id,
                project_id: 1.into(),
                page: page(1),
            }
            .into(),
        );
        store.consume_action(
            ProjectIssuesAction::LoadFailed {
                request_id,
                project_id: 1.into(),
                page: page(1),
                message: "offline".to_string(),
            }
            .into(),
        );
        let mut component = IssueSelectPopupComponent::new(&store, Some(1.into()), &mut sink);
        sink.take_usecases();

        press(&mut component, KeyCode::Char('r'), &store, &mut sink);

        assert_eq!(sink.take_usecases(), [fetch_page(1, 1)]);
    }

    #[test]
    fn page_navigation_requests_an_already_loaded_destination_again() {
        let mut sink = RequestSink::default();
        let mut store = unloaded_store();
        load_project_page(
            &mut store,
            1,
            1,
            vec![project_issue(1, 1, "first page", "body")],
            51,
            0,
        );
        load_project_page(
            &mut store,
            1,
            2,
            vec![project_issue(42, 1, "cached second page", "body")],
            51,
            50,
        );
        let mut component = IssueSelectPopupComponent::new(&store, Some(1.into()), &mut sink);
        sink.take_usecases();
        press(&mut component, KeyCode::Char('l'), &store, &mut sink);

        press(&mut component, KeyCode::Char('j'), &store, &mut sink);

        assert!(matches!(
            sink.take_usecases()[..],
            [UsecaseRequest::FetchProjectIssuesPage { page: requested_page, .. }]
                if requested_page == page(2)
        ));
    }

    #[test]
    fn next_boundary_refetches_a_loading_destination() {
        let mut sink = RequestSink::default();
        let mut store = unloaded_store();
        load_project_page(
            &mut store,
            1,
            1,
            vec![project_issue(1, 1, "first page", "body")],
            51,
            0,
        );
        store.consume_action(
            ProjectIssuesAction::StartLoading {
                request_id: crate::stores::ProjectIssuesRequestId::new(),
                project_id: 1.into(),
                page: page(2),
            }
            .into(),
        );
        let mut component = IssueSelectPopupComponent::new(&store, Some(1.into()), &mut sink);
        sink.take_usecases();
        press(&mut component, KeyCode::Char('l'), &store, &mut sink);

        press(&mut component, KeyCode::Char('j'), &store, &mut sink);

        assert_eq!(sink.take_usecases(), [fetch_page(1, 2)]);
        assert!(matches!(
            component.create_widget(&store).issue_column_state,
            super::super::widget::IssueSelectPopupIssueColumnState::Loading
        ));
    }

    #[test]
    fn next_boundary_uses_only_the_current_exact_pages_metadata() {
        let mut sink = RequestSink::default();
        let mut store = unloaded_store();
        load_project_page(
            &mut store,
            1,
            1,
            vec![project_issue(1, 1, "terminal first page", "body")],
            1,
            0,
        );
        load_project_page(
            &mut store,
            1,
            2,
            vec![project_issue(42, 1, "nonterminal cached page", "body")],
            101,
            50,
        );
        let mut component = IssueSelectPopupComponent::new(&store, Some(1.into()), &mut sink);
        sink.take_usecases();
        press(&mut component, KeyCode::Char('l'), &store, &mut sink);

        press(&mut component, KeyCode::Char('j'), &store, &mut sink);

        assert_eq!(sink.take_usecases(), []);
        assert_eq!(component.create_widget(&store).issues[0].issue_id, 1);
    }

    #[test]
    fn first_move_to_an_unloaded_project_requests_only_its_first_page() {
        let mut sink = RequestSink::default();
        let mut store = unloaded_store();
        load_project_page(
            &mut store,
            1,
            1,
            vec![project_issue(1, 1, "subject", "body")],
            1,
            0,
        );
        let mut component = IssueSelectPopupComponent::new(&store, Some(1.into()), &mut sink);
        assert_eq!(sink.take_usecases(), [fetch_page(1, 1)]);

        press(&mut component, KeyCode::Char('h'), &store, &mut sink);
        press(&mut component, KeyCode::Char('j'), &store, &mut sink);

        assert_eq!(sink.take_usecases(), [fetch_page(2, 1)]);
    }

    #[test]
    fn switching_projects_restores_each_projects_last_page_and_refetches_a_b_a() {
        let mut sink = RequestSink::default();
        let mut store = unloaded_store();
        load_project_page(
            &mut store,
            1,
            1,
            vec![project_issue(1, 1, "project one", "body")],
            51,
            0,
        );
        load_project_page(
            &mut store,
            1,
            2,
            vec![project_issue(11, 1, "project one page two", "body")],
            51,
            50,
        );
        load_project_page(
            &mut store,
            2,
            1,
            vec![project_issue(42, 2, "project two", "body")],
            1,
            0,
        );
        let mut component = IssueSelectPopupComponent::new(&store, Some(1.into()), &mut sink);
        sink.take_usecases();
        press(&mut component, KeyCode::Char('l'), &store, &mut sink);
        press(&mut component, KeyCode::Char('j'), &store, &mut sink);
        sink.take_usecases();

        press(&mut component, KeyCode::Char('h'), &store, &mut sink);
        press(&mut component, KeyCode::Char('j'), &store, &mut sink);
        assert_eq!(component.create_widget(&store).issues[0].issue_id, 42);
        assert_eq!(sink.take_usecases(), [fetch_page(2, 1)]);

        press(&mut component, KeyCode::Char('k'), &store, &mut sink);
        assert_eq!(component.create_widget(&store).issues[0].issue_id, 11);
        assert_eq!(sink.take_usecases(), [fetch_page(1, 2)]);
    }

    #[test]
    fn switching_back_refetches_even_when_the_exact_page_is_loading() {
        let mut sink = RequestSink::default();
        let mut store = unloaded_store();
        store.consume_action(
            ProjectIssuesAction::StartLoading {
                request_id: crate::stores::ProjectIssuesRequestId::new(),
                project_id: 1.into(),
                page: page(1),
            }
            .into(),
        );
        load_project_page(
            &mut store,
            2,
            1,
            vec![project_issue(42, 2, "project two", "body")],
            1,
            0,
        );
        let mut component = IssueSelectPopupComponent::new(&store, Some(1.into()), &mut sink);
        sink.take_usecases();

        press(&mut component, KeyCode::Char('j'), &store, &mut sink);
        sink.take_usecases();
        press(&mut component, KeyCode::Char('k'), &store, &mut sink);

        assert_eq!(sink.take_usecases(), [fetch_page(1, 1)]);
    }

    #[test]
    fn switching_back_refetches_the_remembered_page() {
        let mut sink = RequestSink::default();
        let mut store = unloaded_store();
        load_project_page(
            &mut store,
            1,
            1,
            vec![project_issue(1, 1, "project one", "body")],
            51,
            0,
        );
        load_project_page(
            &mut store,
            1,
            2,
            vec![project_issue(11, 1, "project one page two", "body")],
            51,
            50,
        );
        load_project_page(
            &mut store,
            2,
            1,
            vec![project_issue(42, 2, "project two", "body")],
            1,
            0,
        );
        let mut component = IssueSelectPopupComponent::new(&store, Some(1.into()), &mut sink);
        sink.take_usecases();
        press(&mut component, KeyCode::Char('l'), &store, &mut sink);
        press(&mut component, KeyCode::Char('j'), &store, &mut sink);
        sink.take_usecases();
        press(&mut component, KeyCode::Char('h'), &store, &mut sink);
        press(&mut component, KeyCode::Char('j'), &store, &mut sink);
        sink.take_usecases();

        press(&mut component, KeyCode::Char('k'), &store, &mut sink);

        assert_eq!(sink.take_usecases(), [fetch_page(1, 2)]);
    }

    #[test]
    fn loading_project_blocks_issue_focus_selection_and_retry() {
        let mut sink = RequestSink::default();
        let mut store = unloaded_store();
        store.consume_action(
            ProjectIssuesAction::StartLoading {
                request_id: crate::stores::ProjectIssuesRequestId::new(),
                project_id: 1.into(),
                page: page(1),
            }
            .into(),
        );
        let mut component = IssueSelectPopupComponent::new(&store, Some(1.into()), &mut sink);

        assert_eq!(sink.take_usecases(), [fetch_page(1, 1)]);
        press(&mut component, KeyCode::Char('l'), &store, &mut sink);
        assert_eq!(
            component.create_widget(&store).focused_column,
            IssueSelectPopupFocusColumn::Project
        );
        assert!(matches!(
            component.process_event(key_event(KeyCode::Enter), &store),
            Some(PopupResponse {
                request: ComponentRequest::Handled,
                keep: true
            })
        ));
        press(&mut component, KeyCode::Char('r'), &store, &mut sink);
        assert_eq!(sink.take_usecases(), []);
    }

    #[test]
    fn empty_second_page_can_reenter_issue_column_and_k_requests_previous_page() {
        let mut sink = RequestSink::default();
        let mut store = unloaded_store();
        load_project_page(
            &mut store,
            1,
            1,
            vec![project_issue(1, 1, "subject", "body")],
            51,
            0,
        );
        let mut component = IssueSelectPopupComponent::new(&store, Some(1.into()), &mut sink);
        sink.take_usecases();
        press(&mut component, KeyCode::Char('l'), &store, &mut sink);
        press(&mut component, KeyCode::Char('j'), &store, &mut sink);
        sink.take_usecases();
        let request_id = crate::stores::ProjectIssuesRequestId::new();
        store.consume_action(
            ProjectIssuesAction::StartLoading {
                request_id,
                project_id: 1.into(),
                page: page(2),
            }
            .into(),
        );
        store.consume_action(
            ProjectIssuesAction::LoadSucceeded {
                request_id,
                project_id: 1.into(),
                page: page(2),
                result: ProjectIssuesPage {
                    issues: Vec::new(),
                    total_count: 50,
                    offset: 50,
                    limit: 50,
                },
            }
            .into(),
        );
        component.update(&store, AREA);

        press(&mut component, KeyCode::Char('h'), &store, &mut sink);
        press(&mut component, KeyCode::Char('l'), &store, &mut sink);
        assert_eq!(
            component.create_widget(&store).focused_column,
            IssueSelectPopupFocusColumn::Issue
        );
        press(&mut component, KeyCode::Char('k'), &store, &mut sink);

        assert!(matches!(
            sink.take_usecases()[..],
            [UsecaseRequest::FetchProjectIssuesPage { page: requested_page, .. }] if requested_page == page(1)
        ));
    }

    #[test]
    fn loaded_empty_first_page_returns_focus_to_the_project_column() {
        let mut sink = RequestSink::default();
        let mut store = unloaded_store();
        load_project_page(
            &mut store,
            1,
            1,
            vec![project_issue(1, 1, "first page", "body")],
            51,
            0,
        );
        load_project_page(
            &mut store,
            1,
            2,
            vec![project_issue(42, 1, "second page", "body")],
            51,
            50,
        );
        let mut component = IssueSelectPopupComponent::new(&store, Some(1.into()), &mut sink);
        sink.take_usecases();
        press(&mut component, KeyCode::Char('l'), &store, &mut sink);
        press(&mut component, KeyCode::Char('j'), &store, &mut sink);
        sink.take_usecases();

        load_project_page(&mut store, 1, 1, Vec::new(), 0, 0);

        press(&mut component, KeyCode::Char('k'), &store, &mut sink);
        sink.take_usecases();
        component.update(&store, AREA);

        assert_eq!(
            component.create_widget(&store).focused_column,
            IssueSelectPopupFocusColumn::Project
        );
    }

    #[test]
    fn new_focuses_the_issue_column_on_the_displayed_issue() {
        let mut sink = RequestSink::default();
        let store = store();
        let component = IssueSelectPopupComponent::new(&store, Some(2.into()), &mut sink);

        let widget = component.create_widget(&store);

        assert_eq!(widget.focused_column, IssueSelectPopupFocusColumn::Issue);
        assert_eq!(widget.focused_issue_index, 1);
    }

    #[test]
    fn new_without_displayed_issue_focuses_the_project_column() {
        let mut sink = RequestSink::default();
        let store = store();
        let component = IssueSelectPopupComponent::new(&store, None, &mut sink);

        let widget = component.create_widget(&store);

        assert_eq!(widget.focused_column, IssueSelectPopupFocusColumn::Project);
        assert_eq!(widget.focused_issue_index, 0);
    }

    #[test]
    fn initial_fetch_completion_focuses_the_displayed_issue() {
        let mut sink = RequestSink::default();
        let mut store = store();
        let mut component = IssueSelectPopupComponent::new(&store, Some(3.into()), &mut sink);
        sink.take_usecases();
        store.consume_action(
            ProjectIssuesAction::StartLoading {
                request_id: crate::stores::ProjectIssuesRequestId::new(),
                project_id: 1.into(),
                page: page(1),
            }
            .into(),
        );
        component.update(&store, AREA);

        load_project_page(
            &mut store,
            1,
            1,
            vec![
                project_issue(1, 1, "issue1", "body"),
                project_issue(2, 1, "issue2", "body"),
                project_issue(3, 1, "issue3", "body"),
            ],
            3,
            0,
        );
        component.update(&store, AREA);

        let widget = component.create_widget(&store);
        assert_eq!(widget.focused_column, IssueSelectPopupFocusColumn::Issue);
        assert_eq!(widget.focused_issue_index, 2);
    }

    #[test]
    fn input_that_does_not_move_focus_keeps_the_displayed_issue_as_target() {
        let mut sink = RequestSink::default();
        let mut store = unloaded_store();
        let mut component = IssueSelectPopupComponent::new(&store, Some(3.into()), &mut sink);
        sink.take_usecases();

        press(&mut component, KeyCode::Char('l'), &store, &mut sink);
        load_project_page(
            &mut store,
            1,
            1,
            vec![
                project_issue(1, 1, "issue1", "body"),
                project_issue(3, 1, "issue3", "body"),
            ],
            2,
            0,
        );
        component.update(&store, AREA);

        let widget = component.create_widget(&store);
        assert_eq!(widget.focused_column, IssueSelectPopupFocusColumn::Issue);
        assert_eq!(widget.focused_issue_index, 1);
    }

    #[test]
    fn focus_move_before_initial_fetch_completion_cancels_displayed_issue_focus() {
        let mut sink = RequestSink::default();
        let mut store = store();
        let mut component = IssueSelectPopupComponent::new(&store, Some(3.into()), &mut sink);
        sink.take_usecases();

        press(&mut component, KeyCode::Char('k'), &store, &mut sink);
        load_project_page(
            &mut store,
            1,
            1,
            vec![
                project_issue(1, 1, "issue1", "body"),
                project_issue(2, 1, "issue2", "body"),
                project_issue(3, 1, "issue3", "body"),
            ],
            3,
            0,
        );
        component.update(&store, AREA);

        let widget = component.create_widget(&store);
        assert_eq!(widget.focused_column, IssueSelectPopupFocusColumn::Issue);
        assert_eq!(widget.focused_issue_index, 1);
    }

    #[test]
    fn page_navigation_cancels_displayed_issue_focus() {
        let mut sink = RequestSink::default();
        let mut store = unloaded_store();
        load_project_page(
            &mut store,
            1,
            1,
            vec![project_issue(3, 1, "issue3", "body")],
            51,
            0,
        );
        let mut component = IssueSelectPopupComponent::new(&store, Some(3.into()), &mut sink);
        sink.take_usecases();
        press(&mut component, KeyCode::Char('j'), &store, &mut sink);
        sink.take_usecases();
        load_project_page(
            &mut store,
            1,
            2,
            vec![project_issue(42, 1, "second page", "body")],
            51,
            50,
        );
        component.update(&store, AREA);

        press(&mut component, KeyCode::Char('k'), &store, &mut sink);
        load_project_page(
            &mut store,
            1,
            1,
            vec![
                project_issue(1, 1, "issue1", "body"),
                project_issue(3, 1, "issue3", "body"),
            ],
            51,
            0,
        );
        component.update(&store, AREA);

        assert_eq!(component.create_widget(&store).focused_issue_index, 0);
    }

    #[test]
    fn snapshot_update_renders_initial_focus_and_preview() {
        let mut sink = RequestSink::default();
        let store = store();
        let mut component = IssueSelectPopupComponent::new(&store, Some(2.into()), &mut sink);

        component.update(&store, AREA);

        render_snapshot(
            "issue_select_popup_component_initial_focus",
            AREA.width,
            AREA.height,
            component.create_widget(&store),
        );
    }

    #[test]
    fn create_widget_includes_projects_with_no_issues() {
        let mut sink = RequestSink::default();
        let store = store();
        let component = IssueSelectPopupComponent::new(&store, Some(1.into()), &mut sink);
        let widget = component.create_widget(&store);

        assert_eq!(widget.projects.len(), 2);
        assert_eq!(widget.projects[0].name, "Sample Project");
        assert_eq!(widget.projects[1].name, "Sample Project 2");
    }

    #[test]
    fn process_event_l_ignores_empty_project_focus() {
        let mut sink = RequestSink::default();
        let store = store();
        let mut component = IssueSelectPopupComponent::new(&store, Some(1.into()), &mut sink);
        sink.take_usecases();

        press(&mut component, KeyCode::Char('h'), &store, &mut sink);
        press(&mut component, KeyCode::Char('j'), &store, &mut sink);
        press(&mut component, KeyCode::Char('l'), &store, &mut sink);
        let widget = component.create_widget(&store);

        assert_eq!(widget.focused_project_index, 1);
        assert_eq!(widget.focused_column, IssueSelectPopupFocusColumn::Project);
    }

    #[test]
    fn process_event_q_returns_quited() {
        let mut sink = RequestSink::default();
        let store = store();
        let mut component = IssueSelectPopupComponent::new(&store, Some(1.into()), &mut sink);

        let result = component.process_event(key_event(KeyCode::Char('q')), &store);

        assert!(matches!(
            result,
            Some(PopupResponse {
                request: ComponentRequest::Handled,
                keep: false
            })
        ));
    }

    #[test]
    fn process_event_enter_returns_selected_issue_id() {
        let mut sink = RequestSink::default();
        let store = store();
        let mut component = IssueSelectPopupComponent::new(&store, Some(1.into()), &mut sink);

        press(&mut component, KeyCode::Char('l'), &store, &mut sink);
        press(&mut component, KeyCode::Char('j'), &store, &mut sink);
        let result = component.process_event(key_event(KeyCode::Enter), &store);

        let Some(PopupResponse {
            request: ComponentRequest::Navigation(request),
            keep: false,
        }) = result
        else {
            panic!("expected a navigation that closes the popup");
        };
        assert_eq!(
            request,
            NavigationRequest::OpenIssue {
                id: IssueId::new(2)
            }
        );
    }

    #[test]
    fn process_event_n_opens_a_draft_in_the_focused_project_and_closes() {
        let mut sink = RequestSink::default();
        let store = store();
        let mut component = IssueSelectPopupComponent::new(&store, None, &mut sink);

        let result = component.process_event(key_event(KeyCode::Char('n')), &store);

        let Some(PopupResponse {
            request: ComponentRequest::Navigation(request),
            keep: false,
        }) = result
        else {
            panic!("expected a navigation that closes the popup");
        };
        assert_eq!(
            request,
            NavigationRequest::NewIssue {
                project_id: ProjectId::new(1),
                parent_issue_id: None,
            }
        );
    }
}
