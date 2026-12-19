use std::{cell::RefCell, rc::Rc};

use ratatui::{
    Frame,
    layout::{Position, Rect},
    widgets::Widget,
};

use crate::{
    components::{ComponentRequest, NavigationRequest, new_issue::NewIssueComponent},
    platform::input::{InputEvent, KeyCode},
    stores::{Dispatcher, IssueFetchState, Store},
    usecases::UsecaseRequest,
    vos::{IssueId, ProjectId},
};

use super::{IssueWidget, detail::IssueDetailComponent};

/// Issueの画面。取得するIssueか、作成前の下書きを表示する。
pub struct IssueComponent {
    content: IssueContent,
}

#[expect(clippy::large_enum_variant, reason = "AppComponentが1つだけ持つ")]
enum IssueContent {
    Existing(ExistingIssue),
    Draft(NewIssueComponent),
}

/// 取得するIssue。取得が済むまで詳細は作らない。
struct ExistingIssue {
    id: IssueId,
    detail: Option<IssueDetailComponent>,
}

fn detail_first<T>(detail_result: Option<T>, fallback: impl FnOnce() -> Option<T>) -> Option<T> {
    detail_result.or_else(fallback)
}

impl IssueComponent {
    pub fn new(store: &Store, issue_id: impl Into<IssueId>) -> Self {
        let id = issue_id.into();
        let detail = store
            .try_get_issue_state(id)
            .map(|_| IssueDetailComponent::new(id));
        Self {
            content: IssueContent::Existing(ExistingIssue { id, detail }),
        }
    }

    pub fn new_draft(project_id: ProjectId, parent_issue_id: Option<IssueId>) -> Self {
        Self {
            content: IssueContent::Draft(NewIssueComponent::new(project_id, parent_issue_id)),
        }
    }

    /// 下書きにはまだIDがないため`None`を返す。
    pub fn issue_id(&self) -> Option<IssueId> {
        match &self.content {
            IssueContent::Existing(existing) => Some(existing.id),
            IssueContent::Draft(_) => None,
        }
    }

    pub fn draft(&self) -> Option<&NewIssueComponent> {
        match &self.content {
            IssueContent::Existing(_) => None,
            IssueContent::Draft(new_issue) => Some(new_issue),
        }
    }

    pub fn draft_mut(&mut self) -> Option<&mut NewIssueComponent> {
        match &mut self.content {
            IssueContent::Existing(_) => None,
            IssueContent::Draft(new_issue) => Some(new_issue),
        }
    }

    pub fn process_event(
        &mut self,
        event: InputEvent,
        dispatcher: Rc<RefCell<Dispatcher>>,
    ) -> Option<ComponentRequest> {
        // Detail gets the first opportunity so future overlapping shortcuts keep
        // the behavior of the currently focused, more specific component.
        let content_result = match &mut self.content {
            IssueContent::Existing(existing) => existing
                .detail
                .as_mut()
                .and_then(|detail| detail.process_event(event, dispatcher.clone())),
            IssueContent::Draft(new_issue) => {
                new_issue.process_event(&event, dispatcher.borrow().store())
            }
        };

        detail_first(content_result, || {
            self.process_own_event(&event, &dispatcher)
        })
    }

    fn process_own_event(
        &self,
        event: &InputEvent,
        dispatcher: &Rc<RefCell<Dispatcher>>,
    ) -> Option<ComponentRequest> {
        let InputEvent::Key(key) = event;
        match (key.code, &self.content) {
            (KeyCode::Char('y'), _) => Some(ComponentRequest::Navigation(
                NavigationRequest::OpenIssueSelect {
                    focused_issue_id: self.issue_id(),
                },
            )),
            (KeyCode::Char('r'), IssueContent::Existing(existing)) => {
                existing.retry(dispatcher.borrow().store())
            }
            _ => None,
        }
    }

    pub fn update(&mut self, dispatcher: Rc<RefCell<Dispatcher>>, store: &Store, area: Rect) {
        match &mut self.content {
            IssueContent::Existing(existing) => existing.update(dispatcher, store, area),
            IssueContent::Draft(new_issue) => new_issue.update(store, area),
        }
    }

    pub fn render(&self, store: &Store, frame: &mut Frame, area: Rect) {
        match &self.content {
            IssueContent::Existing(existing) => existing
                .create_widget(store)
                .render(area, frame.buffer_mut()),
            IssueContent::Draft(new_issue) => new_issue.render(store, frame, area),
        }
    }

    pub fn calc_cursor_position(&self, store: &Store, area: Rect) -> Option<Position> {
        match &self.content {
            IssueContent::Existing(existing) => existing
                .detail
                .as_ref()
                .map(|detail| detail.calc_cursor_position(store, area)),
            IssueContent::Draft(new_issue) => Some(new_issue.calc_cursor_position(store, area)),
        }
    }
}

impl ExistingIssue {
    /// 失敗した取得か、確認できなかった保存の確認を再試行する。
    fn retry(&self, store: &Store) -> Option<ComponentRequest> {
        if matches!(
            store.try_get_issue_fetch_state(self.id),
            Some(IssueFetchState::FetchFailed { .. })
        ) {
            return Some(ComponentRequest::Usecase(UsecaseRequest::FetchIssue {
                id: self.id,
                with_parent: true,
            }));
        }
        // 同じIssueの保存はIssue属性、Journal、添付ファイルの追加を合わせて1件に限るため、
        // Journalの保存中や添付ファイルの追加中は再試行しない。
        if store.has_uploading_journal(self.id)
            || store.try_get_attachment_upload(self.id).is_some()
        {
            return None;
        }
        store.try_get_issue_confirmation_failure(self.id).map(|_| {
            ComponentRequest::Usecase(UsecaseRequest::RetryIssueUploadConfirmation { id: self.id })
        })
    }

    fn update(&mut self, dispatcher: Rc<RefCell<Dispatcher>>, store: &Store, area: Rect) {
        if store.try_get_issue_state(self.id).is_none() {
            self.detail = None;
            return;
        }
        self.detail
            .get_or_insert_with(|| IssueDetailComponent::new(self.id))
            .update(dispatcher, store, (area.width, area.height));
    }

    fn create_widget<'a>(&'a self, store: &'a Store) -> IssueWidget<'a> {
        if store.try_get_issue_state(self.id).is_some() {
            let detail = self
                .detail
                .as_ref()
                .expect("loaded issue must have a detail component after update");
            return IssueWidget::detail(detail.create_widget(store));
        }
        match store.try_get_issue_fetch_state(self.id) {
            None | Some(IssueFetchState::Fetching) => IssueWidget::fetching(),
            Some(IssueFetchState::FetchFailed { message }) => IssueWidget::fetch_failed(message),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{IssueComponent, IssueContent, IssueWidget};
    use crate::components::{ComponentRequest, NavigationRequest};
    use crate::platform::input::{InputEvent, KeyCode, KeyEvent, KeyModifiers};
    use crate::stores::Store;
    use crate::usecases::UsecaseRequest;
    use crate::vos::{IssueId, ProjectId};
    use crate::{
        stores::{Action, AttachmentAction, Dispatcher, IssueAction, JournalAction},
        test_support::render_snapshot,
    };
    use std::{
        cell::{Cell, RefCell},
        rc::Rc,
    };

    fn dispatcher() -> Rc<RefCell<Dispatcher>> {
        Rc::new(RefCell::new(Dispatcher::new()))
    }

    fn consume(d: &Rc<RefCell<Dispatcher>>, action: impl Into<Action>) {
        d.borrow_mut().dispatch(action);
        d.borrow_mut().consume_action();
    }

    fn component(d: &Rc<RefCell<Dispatcher>>, id: u32) -> IssueComponent {
        let borrow = d.borrow();
        IssueComponent::new(borrow.store(), id)
    }

    fn widget<'a>(component: &'a IssueComponent, store: &'a Store) -> IssueWidget<'a> {
        match &component.content {
            IssueContent::Existing(existing) => existing.create_widget(store),
            IssueContent::Draft(_) => panic!("a draft has no IssueWidget"),
        }
    }

    fn key(code: KeyCode) -> InputEvent {
        InputEvent::Key(KeyEvent::new(code, KeyModifiers::none()))
    }

    fn modified_key(code: KeyCode, modifiers: KeyModifiers) -> InputEvent {
        InputEvent::Key(KeyEvent::new(code, modifiers))
    }

    fn usecase_request(request: Option<ComponentRequest>) -> UsecaseRequest {
        match request {
            Some(ComponentRequest::Usecase(request)) => request,
            request => panic!("expected a usecase request, got {request:?}"),
        }
    }

    fn assert_opens_issue_select_focused_on(request: Option<ComponentRequest>, id: u32) {
        assert!(
            matches!(
                request,
                Some(ComponentRequest::Navigation(NavigationRequest::OpenIssueSelect {
                    focused_issue_id: Some(focused),
                })) if focused == IssueId::new(id)
            ),
            "{request:?}"
        );
    }

    #[test]
    fn detail_first_does_not_run_fallback_when_detail_handles_event() {
        let fallback_called = Cell::new(false);

        let result = super::detail_first(Some(1), || {
            fallback_called.set(true);
            Some(2)
        });

        assert_eq!(result, Some(1));
        assert!(!fallback_called.get());
    }

    #[test]
    fn detail_first_runs_fallback_when_detail_does_not_handle_event() {
        let fallback_called = Cell::new(false);

        let result = super::detail_first(None, || {
            fallback_called.set(true);
            Some(2)
        });

        assert_eq!(result, Some(2));
        assert!(fallback_called.get());
    }

    #[test]
    fn unknown_issue_has_no_detail() {
        let d = dispatcher();
        let component = component(&d, 42);
        assert_eq!(component.issue_id(), Some(IssueId::new(42)));
        assert_eq!(
            component
                .calc_cursor_position(d.borrow().store(), ratatui::layout::Rect::new(0, 0, 80, 24)),
            None
        );
        let borrow = d.borrow();
        assert!(matches!(
            widget(&component, borrow.store()),
            IssueWidget::Fetching
        ));
    }

    #[test]
    fn loaded_issue_builds_detail() {
        let d = dispatcher();
        crate::test_support::dispatch_loaded_issue(
            &mut d.borrow_mut(),
            crate::test_support::sample_parent_issue(),
        );
        let component = component(&d, 3);
        assert!(matches!(
            widget(&component, d.borrow().store()),
            IssueWidget::Detail(_)
        ));
    }

    #[test]
    fn r_retries_only_a_failed_fetch() {
        let d = dispatcher();
        consume(&d, IssueAction::StartFetching { id: 42.into() });
        consume(
            &d,
            IssueAction::FetchFailed {
                id: 42.into(),
                message: "offline".into(),
            },
        );
        let mut component = component(&d, 42);
        assert_eq!(
            usecase_request(component.process_event(key(KeyCode::Char('r')), d.clone())),
            UsecaseRequest::FetchIssue {
                id: 42.into(),
                with_parent: true,
            }
        );
        consume(&d, IssueAction::StartFetching { id: 42.into() });
        assert!(
            component
                .process_event(key(KeyCode::Char('r')), d.clone())
                .is_none()
        );
    }

    #[test]
    fn r_requests_only_the_confirmation_retry_of_an_unconfirmed_issue() {
        let d = dispatcher();
        crate::test_support::dispatch_loaded_issue(
            &mut d.borrow_mut(),
            crate::test_support::sample_parent_issue(),
        );
        let mut component = component(&d, 3);
        assert!(
            component
                .process_event(key(KeyCode::Char('r')), d.clone())
                .is_none()
        );

        consume(
            &d,
            IssueAction::UpdateDescription {
                id: 3.into(),
                body: "local".to_string(),
            },
        );
        crate::test_support::dispatch_issue_upload_until_confirming(
            &mut d.borrow_mut(),
            crate::test_support::sample_parent_issue(),
        );
        consume(
            &d,
            IssueAction::UploadConfirmFailed {
                id: 3.into(),
                message: "offline".to_string(),
            },
        );

        assert_eq!(
            usecase_request(component.process_event(key(KeyCode::Char('r')), d.clone())),
            UsecaseRequest::RetryIssueUploadConfirmation { id: 3.into() }
        );
    }

    #[test]
    fn r_does_not_retry_the_confirmation_while_a_journal_is_uploading() {
        let d = dispatcher();
        crate::test_support::dispatch_loaded_issue(
            &mut d.borrow_mut(),
            crate::test_support::sample_parent_issue(),
        );
        let mut component = component(&d, 3);
        consume(
            &d,
            IssueAction::UpdateDescription {
                id: 3.into(),
                body: "local".to_string(),
            },
        );
        crate::test_support::dispatch_issue_upload_until_confirming(
            &mut d.borrow_mut(),
            crate::test_support::sample_parent_issue(),
        );
        for action in [
            Action::from(IssueAction::UploadConfirmFailed {
                id: 3.into(),
                message: "offline".to_string(),
            }),
            JournalAction::CreateLocal { issue_id: 3.into() }.into(),
            JournalAction::EditLocalNotes {
                issue_id: 3.into(),
                notes: "draft".to_string(),
            }
            .into(),
            JournalAction::StartLocalUpload { issue_id: 3.into() }.into(),
        ] {
            consume(&d, action);
        }

        assert!(
            component
                .process_event(key(KeyCode::Char('r')), d.clone())
                .is_none()
        );
    }

    #[test]
    fn r_does_not_retry_the_confirmation_while_an_attachment_is_uploading() {
        let d = dispatcher();
        crate::test_support::dispatch_loaded_issue(
            &mut d.borrow_mut(),
            crate::test_support::sample_parent_issue(),
        );
        let mut component = component(&d, 3);
        consume(
            &d,
            IssueAction::UpdateDescription {
                id: 3.into(),
                body: "local".to_string(),
            },
        );
        crate::test_support::dispatch_issue_upload_until_confirming(
            &mut d.borrow_mut(),
            crate::test_support::sample_parent_issue(),
        );
        for action in [
            Action::from(IssueAction::UploadConfirmFailed {
                id: 3.into(),
                message: "offline".to_string(),
            }),
            AttachmentAction::StartUpload {
                issue_id: 3.into(),
                filename: "a.png".to_string(),
            }
            .into(),
        ] {
            consume(&d, action);
        }

        assert!(
            component
                .process_event(key(KeyCode::Char('r')), d.clone())
                .is_none()
        );
    }

    #[test]
    fn update_builds_detail_after_fetch_success() {
        let d = dispatcher();
        consume(&d, IssueAction::StartFetching { id: 3.into() });
        let mut component = component(&d, 3);
        consume(
            &d,
            Action::IssueFetchSucceeded {
                id: 3.into(),
                issue: crate::test_support::sample_parent_issue(),
                children: vec![],
            },
        );
        {
            let borrow = d.borrow();
            component.update(
                d.clone(),
                borrow.store(),
                ratatui::layout::Rect::new(0, 0, 80, 24),
            );
        }
        assert!(matches!(
            widget(&component, d.borrow().store()),
            IssueWidget::Detail(_)
        ));
    }

    #[test]
    fn failed_store_message_is_forwarded_to_widget() {
        let d = dispatcher();
        consume(&d, IssueAction::StartFetching { id: 42.into() });
        consume(
            &d,
            IssueAction::FetchFailed {
                id: 42.into(),
                message: "timeout".into(),
            },
        );
        let component = component(&d, 42);
        let borrow = d.borrow();

        assert!(matches!(
            widget(&component, borrow.store()),
            IssueWidget::FetchFailed { message } if message == "timeout"
        ));
    }

    #[test]
    fn another_issue_completion_does_not_change_target() {
        let d = dispatcher();
        consume(&d, IssueAction::StartFetching { id: 42.into() });
        let mut component = component(&d, 42);
        consume(&d, IssueAction::StartFetching { id: 3.into() });
        consume(
            &d,
            Action::IssueFetchSucceeded {
                id: 3.into(),
                issue: crate::test_support::sample_parent_issue(),
                children: vec![],
            },
        );
        {
            let borrow = d.borrow();
            component.update(
                d.clone(),
                borrow.store(),
                ratatui::layout::Rect::new(0, 0, 80, 24),
            );
        }
        assert_eq!(component.issue_id(), Some(IssueId::new(42)));
        assert_eq!(
            component
                .calc_cursor_position(d.borrow().store(), ratatui::layout::Rect::new(0, 0, 80, 24)),
            None
        );
    }

    #[test]
    fn y_opens_selector_even_without_loaded_issue() {
        let d = dispatcher();
        let mut component = component(&d, 42);
        assert_opens_issue_select_focused_on(
            component.process_event(key(KeyCode::Char('y')), d),
            42,
        );
    }

    #[test]
    fn y_on_a_draft_opens_selector_without_focus_even_while_creating() {
        let d = dispatcher();
        let mut component = IssueComponent::new_draft(ProjectId::new(1), None);
        component.draft().unwrap().draft().borrow_mut().subject = "新しいIssue".to_string();
        let ctrl_s = modified_key(KeyCode::Char('s'), KeyModifiers::control());
        assert!(matches!(
            component.process_event(ctrl_s, d.clone()),
            Some(ComponentRequest::Usecase(
                UsecaseRequest::CreateIssue { .. }
            ))
        ));

        let request = component.process_event(key(KeyCode::Char('y')), d);

        assert!(
            matches!(
                request,
                Some(ComponentRequest::Navigation(
                    NavigationRequest::OpenIssueSelect {
                        focused_issue_id: None,
                    }
                ))
            ),
            "{request:?}"
        );
    }

    #[test]
    fn r_on_a_draft_requests_nothing() {
        let d = dispatcher();
        let mut component = IssueComponent::new_draft(ProjectId::new(1), None);

        assert!(
            component
                .process_event(key(KeyCode::Char('r')), d)
                .is_none()
        );
    }

    #[test]
    fn y_opens_selector_while_fetching_failed_and_loaded() {
        let d = dispatcher();
        consume(&d, IssueAction::StartFetching { id: 42.into() });
        let mut fetching = component(&d, 42);
        assert_opens_issue_select_focused_on(
            fetching.process_event(key(KeyCode::Char('y')), d.clone()),
            42,
        );

        consume(
            &d,
            IssueAction::FetchFailed {
                id: 42.into(),
                message: "offline".into(),
            },
        );
        let mut failed = component(&d, 42);
        assert_opens_issue_select_focused_on(
            failed.process_event(key(KeyCode::Char('y')), d.clone()),
            42,
        );

        crate::test_support::dispatch_loaded_issue(
            &mut d.borrow_mut(),
            crate::test_support::sample_parent_issue(),
        );
        let mut loaded = component(&d, 3);
        assert_opens_issue_select_focused_on(loaded.process_event(key(KeyCode::Char('y')), d), 3);
    }

    #[test]
    fn loaded_issue_delegates_detail_events() {
        let d = dispatcher();
        crate::test_support::dispatch_loaded_issue(
            &mut d.borrow_mut(),
            crate::test_support::sample_parent_issue(),
        );
        let mut component = component(&d, 3);

        assert_eq!(
            usecase_request(
                component
                    .process_event(modified_key(KeyCode::Char('s'), KeyModifiers::control()), d)
            ),
            UsecaseRequest::StartIssueUpload { id: 3.into() }
        );
    }

    #[test]
    fn loaded_issue_creates_detail_widget() {
        let d = dispatcher();
        crate::test_support::dispatch_sample_masters(&mut d.borrow_mut());
        while d.borrow().pending_action_count() > 0 {
            d.borrow_mut().consume_action();
        }
        crate::test_support::dispatch_loaded_issue(
            &mut d.borrow_mut(),
            crate::test_support::sample_parent_issue(),
        );
        let component = component(&d, 3);
        let borrow = d.borrow();

        assert!(matches!(
            widget(&component, borrow.store()),
            IssueWidget::Detail(_)
        ));
    }

    #[test]
    fn status_snapshots() {
        render_snapshot("issue_fetching", 32, 3, IssueWidget::fetching());
        render_snapshot(
            "issue_fetch_failed",
            40,
            3,
            IssueWidget::fetch_failed("connection refused".to_string()),
        );
    }
}
