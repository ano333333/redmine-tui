use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use ratatui::Frame;
use ratatui::layout::{Position, Rect};
use ratatui::style::Modifier;

use crate::components::issue::IssueComponent;
use crate::components::issue::NewIssueComponent;
use crate::components::issue_property_conflict_popup::IssuePropertyConflictComponent;
use crate::components::issue_select_popup::component::IssueSelectPopupComponent;
use crate::components::journal_delete_popup::JournalDeletePopupComponent;
use crate::components::remote_journal_conflict_popup::RemoteJournalConflictComponent;
use crate::components::{
    ComponentRequest, EditorIntent, EditorTarget, NavigationRequest, RequestSink, ToastRequest,
};
use crate::platform::host::CursorRendering;
use crate::platform::input::{InputEvent, KeyCode};
use crate::stores::{Dispatcher, Store};
use crate::usecases::{IssueCreationId, UsecaseEvent, UsecaseFailure, UsecaseRequest};
use crate::vos::IssueId;

use super::attachment_input_popup::AttachmentInputPopupComponent;
use super::date_picker_popup::component::DatePickerPopupComponent;
use super::number_input_popup::NumberInputPopupComponent;
use super::select_box_popup::SelectBoxPopupComponent;
use super::spent_time_input_popup::SpentTimeInputPopupComponent;
use super::toast_list::ToastListComponent;

mod editor;
mod popup;
mod selection;

#[expect(clippy::large_enum_variant, reason = "開いているpopupの数しか作らない")]
enum PopupComponent<'a> {
    AttachmentInput(AttachmentInputPopupComponent<'a>),
    SelectBox(SelectBoxPopupComponent, super::SelectionTarget),
    SpentTimeInput(SpentTimeInputPopupComponent<'a>),
    DatePicker(DatePickerPopupComponent<'a>),
    NumberInput(NumberInputPopupComponent<'a>),
    IssueSelect(IssueSelectPopupComponent),
    IssuePropertyConflict(IssuePropertyConflictComponent),
    RemoteJournalConflict(RemoteJournalConflictComponent),
    JournalDelete(JournalDeletePopupComponent),
}

pub struct AppComponent<'a> {
    /// popupの下に表示する画面。
    main_component: Option<IssueComponent>,
    // popup追加の際は末尾に追加する、先頭要素が最奥に表示される
    popup_components: VecDeque<PopupComponent<'a>>,
    dispatcher: Rc<RefCell<Dispatcher>>,
    /// editorを開いている間だけ`Some`になる。
    pending_editor_context: Option<EditorTarget>,
    cursor_rendering: CursorRendering,
    toast_list: ToastListComponent,
}

impl<'a> AppComponent<'a> {
    pub fn new(
        dispatcher: Rc<RefCell<Dispatcher>>,
        issue_id: Option<IssueId>,
        cursor_rendering: CursorRendering,
        sink: &mut RequestSink,
    ) -> Self {
        let mut app = AppComponent {
            main_component: None,
            popup_components: VecDeque::new(),
            dispatcher,
            pending_editor_context: None,
            cursor_rendering,
            toast_list: ToastListComponent::default(),
        };
        match issue_id {
            Some(issue_id) => app.open_issue(issue_id, sink),
            None => app.open_issue_select_popup(None, sink),
        }
        app
    }

    /// 共通の入力イベントを同期的に処理する。updateとrenderがこの順で後続する。
    /// イベントを使った場合にtrueを返す。
    pub fn process_event(
        &mut self,
        event: InputEvent,
        dispatcher: Rc<RefCell<Dispatcher>>,
        sink: &mut RequestSink,
    ) -> bool {
        // editor session中の入力はeditorが占有するため、Componentの状態を変更しない。
        if self.pending_editor_context.is_some() {
            return false;
        }
        if let Some(popup) = self.popup_components.back_mut() {
            let Some(result) = popup.process_event(event, &dispatcher) else {
                return false;
            };
            self.handle_popup_result(result, sink);
            return true;
        }
        let Some(request) = self.main_component.as_mut().and_then(|issue_component| {
            issue_component.process_event(event, self.dispatcher.clone())
        }) else {
            return false;
        };
        self.handle_component_request(request, sink);
        true
    }

    fn handle_component_request(&mut self, request: ComponentRequest, sink: &mut RequestSink) {
        match request {
            ComponentRequest::Handled => {}
            ComponentRequest::Usecase(request) => sink.request_usecase(request),
            ComponentRequest::Editor(EditorIntent::Edit {
                target,
                initial_text,
            }) => self.start_editing(target, initial_text, sink),
            ComponentRequest::Editor(EditorIntent::CreateLocalJournal { issue_id }) => {
                self.create_local_journal_and_start_editing(issue_id, sink);
            }
            ComponentRequest::Popup(popup) => self.push_popup(popup),
            ComponentRequest::Navigation(NavigationRequest::OpenIssue { id }) => {
                self.open_issue(id, sink);
            }
            ComponentRequest::Navigation(NavigationRequest::OpenIssueSelect {
                focused_issue_id,
            }) => self.open_issue_select_popup(focused_issue_id, sink),
            ComponentRequest::Navigation(NavigationRequest::NewIssue {
                project_id,
                parent_issue_id,
            }) => {
                self.main_component = Some(IssueComponent::new_draft(project_id, parent_issue_id));
            }
            ComponentRequest::Toast(toast) => self.push_toast(toast),
        }
    }

    fn push_toast(&mut self, toast: ToastRequest) {
        match toast {
            ToastRequest::ComputedPropertyNotEditable { issue_id, property } => self
                .toast_list
                .push_computed_property_not_editable(issue_id, &property),
            ToastRequest::NewIssueSubjectRequired => {
                self.toast_list.push_new_issue_subject_required();
            }
            ToastRequest::CustomFieldRequired { field } => {
                self.toast_list.push_custom_field_required(&field);
            }
            ToastRequest::CustomFieldNotEditable { field } => {
                self.toast_list.push_custom_field_not_editable(&field);
            }
        }
    }

    /// 表示中のIssueのID。下書きの表示中は`None`を返す。
    fn shown_issue_id(&self) -> Option<IssueId> {
        self.main_component
            .as_ref()
            .and_then(IssueComponent::issue_id)
    }

    /// 表示中の下書きが`creation_id`のものなら返す。
    fn new_issue_component_mut(
        &mut self,
        creation_id: IssueCreationId,
    ) -> Option<&mut NewIssueComponent> {
        self.main_component
            .as_mut()
            .and_then(IssueComponent::draft_mut)
            .filter(|new_issue_component| new_issue_component.creation_id() == creation_id)
    }

    /// Issueを開き、Issue自身と、分かっていれば親の取得を要求する。起動するかは`fetch_issue`が判定する。
    ///
    /// 取得済みのIssueは取得の完了が起きず、完了の後続要求で親を取得できないため、
    /// Storeにある親IDで要求する。
    // FIXME: 親の取得(`with_parent: false`)が終わる前にその親を開くと、取得中なので
    // `FetchIssue { with_parent: true }`は起動されず、Storeに親IDもないため、さらに上の親を取得しない。
    // 起動済みの取得に「親も取得する」希望を後から伝える手段がない。
    fn open_issue(&mut self, issue_id: IssueId, sink: &mut RequestSink) {
        let parent_id = {
            let dispatcher = self.dispatcher.borrow();
            let store = dispatcher.store();
            self.main_component = Some(IssueComponent::new(store, issue_id));
            store
                .try_get_issue_state(issue_id)
                .and_then(|_| store.get_issue(issue_id).0.parent_id())
        };
        sink.request_usecase(UsecaseRequest::FetchIssue {
            id: issue_id,
            with_parent: true,
        });
        if let Some(parent_id) = parent_id {
            sink.request_usecase(UsecaseRequest::FetchIssue {
                id: parent_id,
                with_parent: false,
            });
        }
    }

    /// どのComponentも使わなかったqだけをアプリ終了としてfalseを返す。
    pub fn handle_key_event(
        &mut self,
        event: InputEvent,
        dispatcher: Rc<RefCell<Dispatcher>>,
        sink: &mut RequestSink,
    ) -> bool {
        let is_q = matches!(
            event,
            InputEvent::Key(key) if key.code == KeyCode::Char('q')
        );
        let handled = self.process_event(event, dispatcher, sink);
        !is_q || handled
    }

    /// Storeの更新を取得しComponentの状態を更新する。renderが後続する。
    pub fn update(&mut self, dispatcher: Rc<RefCell<Dispatcher>>, store: &Store, area: Rect) {
        self.open_issue_property_conflict_popup_if_needed(store);
        self.open_remote_journal_conflict_popups_if_needed(store);

        if let Some(issue_component) = &mut self.main_component {
            issue_component.update(dispatcher, store, area);
        }

        for popup_component in &mut self.popup_components {
            match popup_component {
                PopupComponent::IssueSelect(popup_component) => popup_component.update(store, area),
                PopupComponent::IssuePropertyConflict(component) => component.update(store, area),
                PopupComponent::RemoteJournalConflict(component) => component.update(area),
                _ => {}
            }
        }
    }

    /// Componentをframeのarea範囲内に描画する。
    pub fn render(&self, store: &Store, frame: &mut Frame, area: Rect) {
        if let Some(issue_component) = &self.main_component {
            issue_component.render(store, frame, area);
        }
        self.render_popup_component(frame, area, store);
        // popupより後に描画して最前面へ重ねる。toastはfocusを持たずcursor位置も変えない。
        frame.render_widget(self.toast_list.create_widget(), area);
        if let Some(cursor_position) = self.cursor_position(store, area) {
            match self.cursor_rendering {
                CursorRendering::Terminal => frame.set_cursor_position(cursor_position),
                CursorRendering::Emulated => {
                    // 元のstyleが既にreverseでもカーソル位置が判別できるよう、反転を打ち消す。
                    if let Some(cell) = frame.buffer_mut().cell_mut(cursor_position) {
                        cell.modifier.toggle(Modifier::REVERSED);
                    }
                }
            }
        }
    }

    /// 表示経過時間を進める。
    pub fn tick(&mut self, elapsed: chrono::Duration) {
        self.toast_list.tick(elapsed);
    }

    pub fn handle_usecase_events(&mut self, events: Vec<UsecaseEvent>, store: &Store) {
        for event in events {
            match event {
                // 作成中に別のIssueへ移っていれば、作成した下書きはもう表示していない。
                UsecaseEvent::IssueCreated { creation_id, id } => {
                    if self.new_issue_component_mut(creation_id).is_some() {
                        self.main_component = Some(IssueComponent::new(store, id));
                    }
                }
                UsecaseEvent::Failure(failure) => {
                    if let UsecaseFailure::IssueCreate { creation_id, .. } = &failure
                        && let Some(new_issue_component) =
                            self.new_issue_component_mut(*creation_id)
                    {
                        new_issue_component.finish_submitting();
                    }
                    self.toast_list.push_failure(&failure);
                }
            }
        }
    }

    pub fn notify_image_display_unavailable(&mut self, reason: &str) {
        self.toast_list.push_image_display_unavailable(reason);
    }

    fn cursor_position(&self, store: &Store, area: Rect) -> Option<Position> {
        if let Some(popup_component) = self.popup_components.back() {
            match popup_component {
                // ratatui_textarea::TextAreaが表示するカーソルをそのまま使用する
                PopupComponent::AttachmentInput(_) => None,
                PopupComponent::SelectBox(..) => None,
                PopupComponent::SpentTimeInput(popup_component) => {
                    popup_component.cursor_position(area)
                }
                PopupComponent::DatePicker(_) => None,
                // ratatui_textarea::TextAreaが表示するカーソルをそのまま使用する
                PopupComponent::NumberInput(_) => None,
                PopupComponent::IssueSelect(_) => None,
                PopupComponent::IssuePropertyConflict(component) => {
                    component.cursor_position(store, area)
                }
                PopupComponent::RemoteJournalConflict(component) => component.cursor_position(area),
                PopupComponent::JournalDelete(component) => component.cursor_position(area),
            }
        } else {
            self.main_component
                .as_ref()
                .and_then(|issue_component| issue_component.calc_cursor_position(store, area))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::editor::can_start_editing;
    use super::*;
    use crate::vos::{CustomFieldId, JournalId};
    use std::num::NonZeroUsize;

    use crate::components::attachment_input_popup::AttachmentDestination;
    use crate::entities::{Issue, ProjectIssuesPage};
    use crate::platform::input::{InputEvent, KeyCode, KeyEvent, KeyModifiers};
    use crate::stores::{
        Action, IssueAction, JournalAction, JournalFetchedAction, ProjectIssuesAction,
    };
    use crate::usecases::DraftAttachment;
    use crate::vos::ProjectId;

    const AREA: Rect = Rect {
        x: 0,
        y: 0,
        width: 80,
        height: 24,
    };

    fn assert_no_requests(sink: &mut RequestSink) {
        assert_eq!(sink.take_usecases(), []);
        assert!(sink.take_editor().is_none());
    }

    fn key_event(code: KeyCode) -> InputEvent {
        InputEvent::Key(KeyEvent::new(code, KeyModifiers::none()))
    }

    fn ctrl_s_event() -> InputEvent {
        InputEvent::Key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::control()))
    }

    #[test]
    fn can_start_editing_issue_body_and_custom_field_unless_issue_is_uploading() {
        let id = IssueId::new(3);
        let contexts = [
            EditorTarget::IssueBody { id },
            EditorTarget::CustomField {
                issue_id: id,
                id: CustomFieldId::new(10),
                is_single_line: true,
            },
        ];
        let mut store = Store::new();
        crate::test_support::load_issue(&mut store, crate::test_support::sample_parent_issue());

        for context in &contexts {
            assert!(can_start_editing(context, false, &store), "{context:?}");
        }

        store.consume_action(
            IssueAction::UpdateDescription {
                id,
                body: "updated body".to_string(),
            }
            .into(),
        );
        store.consume_action(IssueAction::StartUpload { id }.into());

        for context in &contexts {
            assert!(!can_start_editing(context, false, &store), "{context:?}");
        }
    }

    #[test]
    fn submitted_empty_issue_body_is_applied_and_releases_editor_context() {
        let mut sink = RequestSink::default();
        let dispatcher = loaded_dispatcher();
        let mut app = AppComponent::new(
            dispatcher.clone(),
            Some(3.into()),
            CursorRendering::Terminal,
            &mut sink,
        );
        app.pending_editor_context = Some(EditorTarget::IssueBody { id: 3.into() });

        app.handle_editor_completion(Ok(String::new()));

        assert!(app.pending_editor_context.is_none());
        dispatcher.borrow_mut().consume_action();
        assert_eq!(dispatcher.borrow().store().get_issue(3).0.description(), "");
    }

    #[test]
    fn failed_editor_releases_context_without_dispatching_for_each_context() {
        let mut sink = RequestSink::default();
        let dispatcher = loaded_dispatcher();
        let mut app = AppComponent::new(
            dispatcher.clone(),
            Some(3.into()),
            CursorRendering::Terminal,
            &mut sink,
        );
        for context in [
            EditorTarget::IssueBody { id: 3.into() },
            EditorTarget::RemoteJournal {
                issue_id: 3.into(),
                journal_id: 1.into(),
            },
            EditorTarget::LocalJournal { issue_id: 3.into() },
        ] {
            app.pending_editor_context = Some(context);
            app.handle_editor_completion(Err(&"boom"));
            assert!(app.pending_editor_context.is_none());
        }
        assert_eq!(dispatcher.borrow().pending_action_count(), 0);
    }

    #[test]
    fn can_start_editing_remote_journal_unless_it_is_uploading() {
        let issue_id = IssueId::new(3);
        let journal_id = JournalId::new(1);
        let context = EditorTarget::RemoteJournal {
            issue_id,
            journal_id,
        };
        let mut store = Store::new();
        let mut issue = crate::test_support::sample_parent_issue();
        issue.journals = vec![crate::test_support::sample_parent_issue_journals().remove(0)];
        crate::test_support::load_issue(&mut store, issue);

        assert!(can_start_editing(&context, false, &store));

        store.consume_action(
            JournalAction::EditRemoteNotes {
                issue_id,
                journal_id,
                notes: "edited notes".to_string(),
            }
            .into(),
        );

        assert!(can_start_editing(&context, false, &store));

        store.consume_action(
            JournalAction::StartRemoteUpload {
                issue_id,
                journal_id,
            }
            .into(),
        );

        assert!(!can_start_editing(&context, false, &store));
    }

    #[test]
    fn cannot_start_editing_a_remote_journal_while_it_is_deleting() {
        let issue_id = IssueId::new(3);
        let journal_id = JournalId::new(1);
        let mut store = Store::new();
        let mut issue = crate::test_support::sample_parent_issue();
        issue.journals = vec![crate::test_support::sample_parent_issue_journals().remove(0)];
        crate::test_support::load_issue(&mut store, issue);
        store.consume_action(
            JournalAction::StartRemoteDeletion {
                issue_id,
                journal_id,
            }
            .into(),
        );

        let context = EditorTarget::RemoteJournal {
            issue_id,
            journal_id,
        };
        assert!(!can_start_editing(&context, false, &store));
    }

    #[test]
    fn can_start_editing_local_journal_only_when_it_is_local_only() {
        let issue_id = IssueId::new(3);
        let context = EditorTarget::LocalJournal { issue_id };
        let mut store = Store::new();
        crate::test_support::load_issue(&mut store, crate::test_support::sample_parent_issue());

        assert!(!can_start_editing(&context, false, &store));

        store.consume_action(JournalAction::CreateLocal { issue_id }.into());

        assert!(can_start_editing(&context, false, &store));

        store.consume_action(JournalAction::StartLocalUpload { issue_id }.into());

        assert!(!can_start_editing(&context, false, &store));
    }

    fn loaded_dispatcher() -> Rc<RefCell<Dispatcher>> {
        let dispatcher = Rc::new(RefCell::new(Dispatcher::new()));
        {
            let mut dispatcher_ref = dispatcher.borrow_mut();
            crate::test_support::dispatch_sample_masters(&mut dispatcher_ref);
            for action in
                crate::test_support::fetch_issue_actions(crate::test_support::sample_parent_issue())
            {
                dispatcher_ref.dispatch(action);
            }
            while dispatcher_ref.pending_action_count() > 0 {
                dispatcher_ref.consume_action();
            }
        }
        dispatcher
    }

    fn mark_issue_edited(dispatcher: Rc<RefCell<Dispatcher>>, id: IssueId) {
        dispatcher
            .borrow_mut()
            .dispatch(IssueAction::UpdateDescription {
                id,
                body: "updated body".to_string(),
            });
        dispatcher.borrow_mut().consume_action();
    }

    fn loaded_dispatcher_with_edited_issue() -> Rc<RefCell<Dispatcher>> {
        let dispatcher = loaded_dispatcher();
        mark_issue_edited(dispatcher.clone(), IssueId::new(3));
        dispatcher
    }

    fn dispatcher_with_selectable_issues() -> Rc<RefCell<Dispatcher>> {
        let dispatcher = Rc::new(RefCell::new(Dispatcher::new()));
        {
            let mut dispatcher_ref = dispatcher.borrow_mut();
            crate::test_support::dispatch_sample_masters(&mut dispatcher_ref);
            for issue in [
                crate::test_support::sample_open_child_issue(),
                crate::test_support::sample_parent_issue(),
            ] {
                for action in crate::test_support::fetch_issue_actions(issue) {
                    dispatcher_ref.dispatch(action);
                }
            }
            while dispatcher_ref.pending_action_count() > 0 {
                dispatcher_ref.consume_action();
            }
            let request_id = crate::stores::ProjectIssuesRequestId::new();
            dispatcher_ref.dispatch(ProjectIssuesAction::StartLoading {
                request_id,
                project_id: 1.into(),
                page: NonZeroUsize::MIN,
            });
            dispatcher_ref.dispatch(ProjectIssuesAction::LoadSucceeded {
                request_id,
                project_id: 1.into(),
                page: NonZeroUsize::MIN,
                result: selectable_project_issues_page(),
            });
            dispatcher_ref.consume_action();
            dispatcher_ref.consume_action();
        }
        dispatcher
    }

    fn selectable_project_issues_page() -> ProjectIssuesPage {
        ProjectIssuesPage {
            issues: [1_u32, 3_u32, 42_u32]
                .into_iter()
                .map(|id| Issue {
                    id: id.into(),
                    project_id: 1.into(),
                    subject: format!("issue{id}"),
                    description: "body".to_string(),
                    status_id: 1.into(),
                })
                .collect(),
            total_count: 3,
            offset: 0,
            limit: 50,
        }
    }

    fn complete_initial_popup_page_fetch(
        app: &mut AppComponent<'_>,
        dispatcher: Rc<RefCell<Dispatcher>>,
        sink: &mut RequestSink,
    ) {
        let [UsecaseRequest::FetchProjectIssuesPage { project_id, page }] =
            sink.take_usecases()[..]
        else {
            panic!("expected the popup's initial project page request")
        };
        assert_eq!(dispatcher.borrow().pending_action_count(), 0);
        let request_id = crate::stores::ProjectIssuesRequestId::new();
        dispatcher
            .borrow_mut()
            .dispatch(ProjectIssuesAction::StartLoading {
                request_id,
                project_id,
                page,
            });
        dispatcher.borrow_mut().consume_action();
        app.update(dispatcher.clone(), dispatcher.borrow().store(), AREA);
        dispatcher
            .borrow_mut()
            .dispatch(ProjectIssuesAction::LoadSucceeded {
                request_id,
                project_id,
                page,
                result: selectable_project_issues_page(),
            });
        dispatcher.borrow_mut().consume_action();
        app.update(dispatcher.clone(), dispatcher.borrow().store(), AREA);
    }

    fn loaded_dispatcher_with_journals() -> Rc<RefCell<Dispatcher>> {
        let dispatcher = Rc::new(RefCell::new(Dispatcher::new()));
        {
            let mut dispatcher_ref = dispatcher.borrow_mut();
            crate::test_support::dispatch_sample_masters(&mut dispatcher_ref);
            for action in crate::test_support::fetch_sample_parent_issue_actions(
                crate::test_support::sample_parent_issue_journals(),
            ) {
                dispatcher_ref.dispatch(action);
            }
            while dispatcher_ref.pending_action_count() > 0 {
                dispatcher_ref.consume_action();
            }
        }
        dispatcher
    }

    /// Property(2カラム時の左カラム8行) -> Body -> ChildrenList -> JournalsList(先頭Journalのdetail)
    /// の順にフォーカスを送り、JournalsList内の1件目JournalのNotes位置に到達させる
    fn focus_first_journal_notes(app: &mut AppComponent<'_>, dispatcher: Rc<RefCell<Dispatcher>>) {
        let mut sink = RequestSink::default();
        for _ in 0..48 {
            app.process_event(key_event(KeyCode::Char('j')), dispatcher.clone(), &mut sink);
            app.update(dispatcher.clone(), dispatcher.borrow().store(), AREA);
        }
    }

    #[test]
    fn new_with_loaded_initial_issue_creates_issue_component() {
        let mut sink = RequestSink::default();
        let dispatcher = loaded_dispatcher();
        let app = AppComponent::new(
            dispatcher,
            Some(3.into()),
            CursorRendering::Terminal,
            &mut sink,
        );

        assert_eq!(app.shown_issue_id(), Some(IssueId::new(3)));
        assert_eq!(
            sink.take_usecases(),
            [UsecaseRequest::FetchIssue {
                id: IssueId::new(3),
                with_parent: true,
            }]
        );
    }

    #[test]
    fn process_event_returns_true_when_issue_detail_moves_focus() {
        let mut sink = RequestSink::default();
        let dispatcher = loaded_dispatcher();
        let mut app = AppComponent::new(
            dispatcher.clone(),
            Some(3.into()),
            CursorRendering::Terminal,
            &mut sink,
        );
        app.update(dispatcher.clone(), dispatcher.borrow().store(), AREA);

        assert!(app.process_event(key_event(KeyCode::Char('j')), dispatcher.clone(), &mut sink));
    }

    /// 印字できるASCII文字と`あ`、文字以外の全KeyCodeを、修飾なし・Ctrl・Shiftのそれぞれと組み合わせて列挙する。
    fn every_key_event() -> Vec<InputEvent> {
        let codes = (' '..='~').chain(['あ']).map(KeyCode::Char).chain([
            KeyCode::Enter,
            KeyCode::Esc,
            KeyCode::Tab,
            KeyCode::BackTab,
            KeyCode::Backspace,
            KeyCode::Delete,
            KeyCode::Left,
            KeyCode::Right,
            KeyCode::Home,
            KeyCode::End,
        ]);
        codes
            .flat_map(|code| {
                [
                    KeyModifiers::none(),
                    KeyModifiers::control(),
                    KeyModifiers::shift(),
                ]
                .map(|modifiers| InputEvent::Key(KeyEvent::new(code, modifiers)))
            })
            .collect()
    }

    fn render_app(
        app: &mut AppComponent<'_>,
        dispatcher: Rc<RefCell<Dispatcher>>,
    ) -> ratatui::buffer::Buffer {
        app.update(dispatcher.clone(), dispatcher.borrow().store(), AREA);
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(AREA.width, AREA.height))
                .unwrap();
        terminal
            .draw(|frame| app.render(dispatcher.borrow().store(), frame, frame.area()))
            .unwrap();
        terminal.backend().buffer().clone()
    }

    type CloseEditor = fn(&mut AppComponent<'_>);

    /// 下書きの件名でeを押し、editorを開いた状態のAppを返す。
    fn app_editing_draft_subject(
        dispatcher: Rc<RefCell<Dispatcher>>,
        sink: &mut RequestSink,
    ) -> AppComponent<'static> {
        let mut app = app_with_draft(dispatcher.clone(), sink);
        app.process_event(key_event(KeyCode::Char('e')), dispatcher, sink);
        // runnerと同じく、editorを起動するときに要求を取り出す。
        assert!(sink.take_editor().is_some());
        app
    }

    #[test]
    fn every_key_leaves_the_screen_and_the_store_unchanged_while_the_editor_is_open() {
        let mut sink = RequestSink::default();
        let dispatcher = loaded_dispatcher();
        let mut app = app_editing_draft_subject(dispatcher.clone(), &mut sink);
        let before = render_app(&mut app, dispatcher.clone());

        for event in every_key_event() {
            app.process_event(event, dispatcher.clone(), &mut sink);

            assert_eq!(
                render_app(&mut app, dispatcher.clone()),
                before,
                "{event:?}"
            );
            assert_eq!(dispatcher.borrow().pending_action_count(), 0, "{event:?}");
        }
    }

    #[test]
    fn closing_the_editor_lets_every_key_act_as_if_it_had_never_opened() {
        let closings: [(&str, CloseEditor); 2] = [
            // 件名の初期値は空なので、そのまま送り返しても下書きは変わらない。
            ("submitted unchanged", |app| {
                app.handle_editor_completion(Ok(String::new()))
            }),
            // editorが失敗したときのtoastは、表示期間の5秒が過ぎてから比べる。
            ("failed", |app| {
                app.handle_editor_completion(Err(&"boom"));
                app.tick(chrono::Duration::seconds(5));
            }),
        ];
        for (closing, close) in closings {
            for event in every_key_event() {
                let mut closed_sink = RequestSink::default();
                let closed_dispatcher = loaded_dispatcher();
                let mut closed =
                    app_editing_draft_subject(closed_dispatcher.clone(), &mut closed_sink);
                close(&mut closed);
                let mut never_opened_sink = RequestSink::default();
                let never_opened_dispatcher = loaded_dispatcher();
                let mut never_opened =
                    app_with_draft(never_opened_dispatcher.clone(), &mut never_opened_sink);

                closed.process_event(event, closed_dispatcher.clone(), &mut closed_sink);
                never_opened.process_event(
                    event,
                    never_opened_dispatcher.clone(),
                    &mut never_opened_sink,
                );

                assert_eq!(
                    render_app(&mut closed, closed_dispatcher),
                    render_app(&mut never_opened, never_opened_dispatcher),
                    "{closing} then {event:?}"
                );
            }
        }
    }

    #[test]
    fn new_with_unknown_initial_issue_requests_it_with_its_parent() {
        let mut sink = RequestSink::default();
        let dispatcher = Rc::new(RefCell::new(Dispatcher::new()));
        let app = AppComponent::new(
            dispatcher,
            Some(42.into()),
            CursorRendering::Terminal,
            &mut sink,
        );

        assert_eq!(app.shown_issue_id(), Some(IssueId::new(42)));
        assert_eq!(
            sink.take_usecases(),
            [UsecaseRequest::FetchIssue {
                id: IssueId::new(42),
                with_parent: true,
            }]
        );
    }

    /// 子のIssue 1(親はIssue 3)だけを取得済みにする。
    fn dispatcher_with_loaded_child_only() -> Rc<RefCell<Dispatcher>> {
        let dispatcher = Rc::new(RefCell::new(Dispatcher::new()));
        crate::test_support::dispatch_loaded_issue(
            &mut dispatcher.borrow_mut(),
            crate::test_support::sample_open_child_issue(),
        );
        dispatcher
    }

    #[test]
    fn opening_a_fetched_issue_also_requests_its_parent() {
        let mut sink = RequestSink::default();
        let dispatcher = dispatcher_with_loaded_child_only();
        let _app = AppComponent::new(
            dispatcher.clone(),
            Some(1.into()),
            CursorRendering::Terminal,
            &mut sink,
        );

        assert_eq!(
            sink.take_usecases(),
            [
                UsecaseRequest::FetchIssue {
                    id: IssueId::new(1),
                    with_parent: true,
                },
                UsecaseRequest::FetchIssue {
                    id: IssueId::new(3),
                    with_parent: false,
                },
            ]
        );
    }

    #[test]
    fn process_event_without_initial_issue_ignores_issue_detail_keys() {
        let mut sink = RequestSink::default();
        let dispatcher = loaded_dispatcher();
        let mut app = AppComponent::new(
            dispatcher.clone(),
            None,
            CursorRendering::Terminal,
            &mut sink,
        );
        app.process_event(key_event(KeyCode::Char('q')), dispatcher.clone(), &mut sink);
        sink.take_usecases();

        for code in [
            KeyCode::Char('j'),
            KeyCode::Char('k'),
            KeyCode::Char('e'),
            KeyCode::Char('u'),
        ] {
            app.process_event(key_event(code), dispatcher.clone(), &mut sink);
        }

        assert!(app.main_component.is_none());
        assert!(app.popup_components.is_empty());
        assert_no_requests(&mut sink);
    }

    #[test]
    fn update_opens_issue_property_conflict_popup_only_once() {
        let mut sink = RequestSink::default();
        let dispatcher = loaded_dispatcher_with_edited_issue();
        let mut app = AppComponent::new(
            dispatcher.clone(),
            Some(3.into()),
            CursorRendering::Terminal,
            &mut sink,
        );
        let conflicts = dispatcher
            .borrow()
            .store()
            .get_issue_property_diffs(IssueId::new(3))
            .to_vec();
        let server_issue = crate::test_support::sample_parent_issue();
        {
            let mut dispatcher = dispatcher.borrow_mut();
            dispatcher.dispatch(IssueAction::StartUpload { id: 3.into() });
            dispatcher.dispatch(IssueAction::UploadConflictsDetected {
                server_issue,
                conflicts,
                children: vec![],
            });
            dispatcher.consume_action();
            dispatcher.consume_action();
        }

        app.update(dispatcher.clone(), dispatcher.borrow().store(), AREA);
        app.update(dispatcher.clone(), dispatcher.borrow().store(), AREA);

        assert_eq!(app.popup_components.len(), 1);
        assert!(matches!(
            app.popup_components.back().unwrap(),
            PopupComponent::IssuePropertyConflict(component)
                if component.issue_id() == IssueId::new(3)
        ));
    }

    #[test]
    fn e_and_ctrl_s_on_uploading_local_journal_notes_request_nothing() {
        let mut sink = RequestSink::default();
        let dispatcher = loaded_dispatcher();
        for action in [
            JournalAction::CreateLocal {
                issue_id: IssueId::new(3),
            },
            JournalAction::EditLocalNotes {
                issue_id: IssueId::new(3),
                notes: "local notes".to_string(),
            },
            JournalAction::StartLocalUpload {
                issue_id: IssueId::new(3),
            },
        ] {
            dispatcher.borrow_mut().dispatch(Action::Journal(action));
            dispatcher.borrow_mut().consume_action();
        }

        let mut app = AppComponent::new(
            dispatcher.clone(),
            Some(3.into()),
            CursorRendering::Terminal,
            &mut sink,
        );
        app.update(dispatcher.clone(), dispatcher.borrow().store(), AREA);
        sink.take_usecases();
        for _ in 0..100 {
            app.process_event(key_event(KeyCode::Char('j')), dispatcher.clone(), &mut sink);
        }
        app.process_event(key_event(KeyCode::Char('k')), dispatcher.clone(), &mut sink);
        app.process_event(key_event(KeyCode::Char('e')), dispatcher.clone(), &mut sink);

        assert_no_requests(&mut sink);

        app.process_event(ctrl_s_event(), dispatcher.clone(), &mut sink);

        assert_no_requests(&mut sink);
        assert_eq!(dispatcher.borrow().pending_action_count(), 0);
    }

    #[test]
    fn ctrl_s_on_synced_journal_notes_requests_nothing() {
        let mut sink = RequestSink::default();
        let dispatcher = loaded_dispatcher_with_journals();
        let mut app = AppComponent::new(
            dispatcher.clone(),
            Some(3.into()),
            CursorRendering::Terminal,
            &mut sink,
        );
        app.update(dispatcher.clone(), dispatcher.borrow().store(), AREA);
        sink.take_usecases();

        focus_first_journal_notes(&mut app, dispatcher.clone());
        app.process_event(ctrl_s_event(), dispatcher.clone(), &mut sink);

        assert_no_requests(&mut sink);
    }

    /// updateでキャッシュしたプレビューがrenderで実際に描画されることを確認する
    #[test]
    fn startup_issue_select_popup_requests_its_initial_page_once() {
        let mut sink = RequestSink::default();
        let dispatcher = loaded_dispatcher();
        let _app = AppComponent::new(dispatcher, None, CursorRendering::Terminal, &mut sink);

        assert_eq!(
            sink.take_usecases(),
            [UsecaseRequest::FetchProjectIssuesPage {
                project_id: ProjectId::new(1),
                page: NonZeroUsize::MIN,
            }]
        );
    }

    #[test]
    fn startup_without_initial_issue_selects_first_project_even_when_issue_store_has_other_projects()
     {
        let mut sink = RequestSink::default();
        let dispatcher = Rc::new(RefCell::new(Dispatcher::new()));
        {
            let mut dispatcher_ref = dispatcher.borrow_mut();
            crate::test_support::dispatch_sample_masters(&mut dispatcher_ref);
            let mut lower_id_issue = crate::test_support::sample_issue_aggregate(
                1,
                "project two issue",
                1.into(),
                None,
                None,
                None,
                0,
            );
            lower_id_issue.issue.project_id = 2.into();
            let higher_id_issue = crate::test_support::sample_issue_aggregate(
                3,
                "project one issue",
                1.into(),
                None,
                None,
                None,
                0,
            );
            for issue in [lower_id_issue, higher_id_issue] {
                for action in crate::test_support::fetch_issue_actions(issue) {
                    dispatcher_ref.dispatch(action);
                }
            }
            while dispatcher_ref.pending_action_count() > 0 {
                dispatcher_ref.consume_action();
            }
        }

        let _app = AppComponent::new(dispatcher, None, CursorRendering::Terminal, &mut sink);

        assert_eq!(
            sink.take_usecases(),
            [UsecaseRequest::FetchProjectIssuesPage {
                project_id: ProjectId::new(1),
                page: NonZeroUsize::MIN,
            }]
        );
    }

    #[test]
    fn startup_issue_select_popup_exposes_fetch_without_dispatching_project_issues_action() {
        let mut sink = RequestSink::default();
        let dispatcher = dispatcher_with_selectable_issues();
        let _app = AppComponent::new(
            dispatcher.clone(),
            None,
            CursorRendering::Terminal,
            &mut sink,
        );

        assert_eq!(dispatcher.borrow().pending_action_count(), 0);
        assert_eq!(
            sink.take_usecases(),
            [UsecaseRequest::FetchProjectIssuesPage {
                project_id: ProjectId::new(1),
                page: NonZeroUsize::MIN,
            }]
        );
        assert_eq!(dispatcher.borrow().pending_action_count(), 0);
    }

    fn new_issue_component<'b>(app: &'b AppComponent<'_>) -> Option<&'b NewIssueComponent> {
        app.main_component.as_ref().and_then(IssueComponent::draft)
    }

    #[test]
    fn n_on_issue_select_popup_opens_a_draft_in_the_focused_project() {
        let mut sink = RequestSink::default();
        let dispatcher = loaded_dispatcher();
        let mut app = AppComponent::new(
            dispatcher.clone(),
            None,
            CursorRendering::Terminal,
            &mut sink,
        );
        complete_initial_popup_page_fetch(&mut app, dispatcher.clone(), &mut sink);

        app.process_event(key_event(KeyCode::Char('n')), dispatcher.clone(), &mut sink);

        assert!(app.popup_components.is_empty());
        let draft = new_issue_component(&app)
            .expect("the draft should replace the main component")
            .draft();
        assert_eq!(draft.borrow().project_id, ProjectId::new(1));
        assert_eq!(draft.borrow().parent_issue_id, None);
        assert_no_requests(&mut sink);
    }

    fn app_with_draft(
        dispatcher: Rc<RefCell<Dispatcher>>,
        sink: &mut RequestSink,
    ) -> AppComponent<'static> {
        let mut app = AppComponent::new(dispatcher.clone(), None, CursorRendering::Terminal, sink);
        complete_initial_popup_page_fetch(&mut app, dispatcher.clone(), sink);
        app.process_event(key_event(KeyCode::Char('n')), dispatcher, sink);
        app
    }

    /// 新規作成画面で、`update`を挟みながらキーを押す。
    fn press_on_draft(
        app: &mut AppComponent<'_>,
        dispatcher: &Rc<RefCell<Dispatcher>>,
        sink: &mut RequestSink,
        codes: &[KeyCode],
    ) {
        for code in codes {
            app.update(dispatcher.clone(), dispatcher.borrow().store(), AREA);
            app.process_event(key_event(*code), dispatcher.clone(), sink);
        }
    }

    #[test]
    fn editor_edits_the_draft_subject_as_a_single_line() {
        let mut sink = RequestSink::default();
        let dispatcher = loaded_dispatcher();
        let mut app = app_with_draft(dispatcher.clone(), &mut sink);

        press_on_draft(&mut app, &dispatcher, &mut sink, &[KeyCode::Char('e')]);
        assert_eq!(
            sink.take_editor().map(|request| request.initial_text),
            Some(String::new())
        );
        app.handle_editor_completion(Ok("  ログイン\n画面の  不具合\n".to_string()));

        let draft = new_issue_component(&app).unwrap().draft();
        assert_eq!(draft.borrow().subject, "ログイン 画面の 不具合");
    }

    #[test]
    fn editor_edits_the_draft_description_from_its_current_text() {
        let mut sink = RequestSink::default();
        let dispatcher = loaded_dispatcher();
        let mut app = app_with_draft(dispatcher.clone(), &mut sink);
        new_issue_component(&app)
            .unwrap()
            .draft()
            .borrow_mut()
            .description = "before".to_string();

        // Header -> Property(2カラム時の左カラム6行) -> Body
        press_on_draft(&mut app, &dispatcher, &mut sink, &[KeyCode::Char('j'); 7]);
        press_on_draft(&mut app, &dispatcher, &mut sink, &[KeyCode::Char('e')]);
        assert_eq!(
            sink.take_editor().map(|request| request.initial_text),
            Some("before".to_string())
        );
        app.handle_editor_completion(Ok("1行目\n2行目\n".to_string()));

        let draft = new_issue_component(&app).unwrap().draft();
        assert_eq!(draft.borrow().description, "1行目\n2行目\n");
    }

    #[test]
    fn confirming_a_selection_closes_the_popup_and_dispatches_once_for_the_requested_issue() {
        use crate::components::{IssueSelection, PopupRequest, SelectionTarget};
        let mut sink = RequestSink::default();
        let dispatcher = loaded_dispatcher();
        let mut app = AppComponent::new(
            dispatcher.clone(),
            Some(3.into()),
            CursorRendering::Terminal,
            &mut sink,
        );
        app.push_popup(PopupRequest::SelectBox {
            items: vec![(1, "Bug".into())],
            focused_index: Some(0),
            include_none: false,
            target: SelectionTarget::Issue {
                id: 3.into(),
                field: IssueSelection::Tracker,
            },
        });

        app.handle_key_event(key_event(KeyCode::Enter), dispatcher.clone(), &mut sink);

        assert!(app.popup_components.is_empty());
        let mut dispatcher = dispatcher.borrow_mut();
        assert_eq!(dispatcher.pending_action_count(), 1);
        dispatcher.consume_action();
        assert_eq!(
            dispatcher.store().get_issue(3).0.tracker_id(),
            crate::vos::TrackerId::new(1)
        );
    }

    #[test]
    fn confirming_a_custom_field_selection_writes_the_focused_candidate() {
        use crate::components::{PopupRequest, SelectionTarget};
        use crate::entities::IssueCustomValue;

        const SEVERITY: CustomFieldId = CustomFieldId::new(10);
        let mut sink = RequestSink::default();
        let dispatcher = Rc::new(RefCell::new(Dispatcher::new()));
        let mut issue = crate::test_support::sample_parent_issue();
        issue.custom_values = vec![IssueCustomValue::single(SEVERITY, None)];
        crate::test_support::dispatch_loaded_issue(&mut dispatcher.borrow_mut(), issue);
        let mut app = AppComponent::new(
            dispatcher.clone(),
            Some(3.into()),
            CursorRendering::Terminal,
            &mut sink,
        );
        app.push_popup(PopupRequest::SelectBox {
            items: vec![(0, "Low".into()), (1, "High".into())],
            focused_index: Some(1),
            include_none: true,
            target: SelectionTarget::CustomField {
                issue_id: 3.into(),
                id: SEVERITY,
                name: "Severity".into(),
                candidates: vec!["Low".into(), "High".into()],
            },
        });

        app.handle_key_event(key_event(KeyCode::Enter), dispatcher.clone(), &mut sink);

        assert!(app.popup_components.is_empty());
        dispatcher.borrow_mut().consume_action();
        assert_eq!(
            dispatcher.borrow().store().get_issue(3).0.custom_values(),
            [IssueCustomValue::single(SEVERITY, Some("High".to_string()))]
        );
    }

    #[test]
    fn editor_result_is_written_to_the_custom_field() {
        use crate::entities::IssueCustomValue;

        const MEMO: CustomFieldId = CustomFieldId::new(10);
        let cases = [
            (
                true,
                "  ログイン\n画面の  不具合\n",
                Some("ログイン 画面の 不具合"),
            ),
            (false, "1行目\n  2行目\n\n", Some("1行目\n  2行目")),
            (true, "\n", None),
            (false, "\n", None),
        ];
        for (is_single_line, edited_text, expected) in cases {
            let mut sink = RequestSink::default();
            let dispatcher = Rc::new(RefCell::new(Dispatcher::new()));
            let mut issue = crate::test_support::sample_parent_issue();
            issue.custom_values = vec![IssueCustomValue::single(MEMO, Some("before".to_string()))];
            crate::test_support::dispatch_loaded_issue(&mut dispatcher.borrow_mut(), issue);
            let mut app = AppComponent::new(
                dispatcher.clone(),
                Some(3.into()),
                CursorRendering::Terminal,
                &mut sink,
            );
            app.pending_editor_context = Some(EditorTarget::CustomField {
                issue_id: 3.into(),
                id: MEMO,
                is_single_line,
            });

            app.handle_editor_completion(Ok(edited_text.to_string()));

            dispatcher.borrow_mut().consume_action();
            assert_eq!(
                dispatcher.borrow().store().get_issue(3).0.custom_values(),
                [IssueCustomValue::single(MEMO, expected.map(String::from))],
                "{edited_text:?}"
            );
        }
    }

    #[test]
    fn emptying_a_required_custom_field_in_the_editor_keeps_the_value_and_tells_it() {
        use crate::entities::{CustomField, CustomFieldFormat, IssueCustomValue};

        const MEMO: CustomFieldId = CustomFieldId::new(10);
        let mut sink = RequestSink::default();
        let dispatcher = Rc::new(RefCell::new(Dispatcher::new()));
        dispatcher.borrow_mut().dispatch(Action::SyncCustomFields {
            custom_fields: vec![CustomField {
                id: MEMO,
                name: "Memo".to_string(),
                format: CustomFieldFormat::Text,
                multiple: false,
                is_required: true,
                possible_values: vec![],
            }],
        });
        dispatcher.borrow_mut().consume_action();
        let mut issue = crate::test_support::sample_parent_issue();
        issue.custom_values = vec![IssueCustomValue::single(MEMO, Some("before".to_string()))];
        crate::test_support::dispatch_loaded_issue(&mut dispatcher.borrow_mut(), issue);
        let mut app = AppComponent::new(
            dispatcher.clone(),
            Some(3.into()),
            CursorRendering::Terminal,
            &mut sink,
        );
        app.pending_editor_context = Some(EditorTarget::CustomField {
            issue_id: 3.into(),
            id: MEMO,
            is_single_line: false,
        });

        app.handle_editor_completion(Ok(String::new()));

        assert_eq!(dispatcher.borrow().pending_action_count(), 0);
        assert_eq!(
            app.toast_list.create_widget().messages,
            ["Memo is required and cannot be empty"]
        );
    }

    #[test]
    fn select_box_popup_sets_the_draft_tracker() {
        let mut sink = RequestSink::default();
        let dispatcher = loaded_dispatcher();
        let mut app = app_with_draft(dispatcher.clone(), &mut sink);

        // Header -> 状態 -> トラッカーと移る。未設定のトラッカーでは「選択なし」にフォーカスするため、
        // jで先頭のBugへ移る。
        press_on_draft(
            &mut app,
            &dispatcher,
            &mut sink,
            &[
                KeyCode::Char('j'),
                KeyCode::Char('j'),
                KeyCode::Char('e'),
                KeyCode::Char('j'),
                KeyCode::Enter,
            ],
        );

        assert!(app.popup_components.is_empty());
        let draft = new_issue_component(&app).unwrap().draft();
        assert_eq!(
            draft.borrow().tracker_id,
            Some(crate::vos::TrackerId::new(1))
        );
        assert_no_requests(&mut sink);
    }

    #[test]
    fn enter_on_an_unset_draft_property_keeps_the_server_default() {
        let mut sink = RequestSink::default();
        let dispatcher = loaded_dispatcher();
        let mut app = app_with_draft(dispatcher.clone(), &mut sink);

        press_on_draft(
            &mut app,
            &dispatcher,
            &mut sink,
            &[
                KeyCode::Char('j'),
                KeyCode::Char('j'),
                KeyCode::Char('e'),
                KeyCode::Enter,
            ],
        );

        assert!(app.popup_components.is_empty());
        let draft = new_issue_component(&app).unwrap().draft();
        assert_eq!(draft.borrow().tracker_id, None);
    }

    #[test]
    fn dates_and_estimated_hours_of_the_draft_open_their_input_popups() {
        let mut sink = RequestSink::default();
        let dispatcher = loaded_dispatcher();
        let mut app = app_with_draft(dispatcher.clone(), &mut sink);
        // 2カラム時の右カラムは開始日・期日・進捗率・予定工数の順に並ぶ。状態の行からlで開始日へ移る。
        let (j, l, e) = (KeyCode::Char('j'), KeyCode::Char('l'), KeyCode::Char('e'));
        press_on_draft(&mut app, &dispatcher, &mut sink, &[j, l, e]);
        assert!(matches!(
            app.popup_components.back().unwrap(),
            PopupComponent::DatePicker(_)
        ));
        app.popup_components.clear();
        press_on_draft(&mut app, &dispatcher, &mut sink, &[j, j, j, e]);

        assert!(matches!(
            app.popup_components.back().unwrap(),
            PopupComponent::NumberInput(_)
        ));
    }

    #[test]
    fn attachment_input_on_a_draft_adds_the_file_to_the_draft_without_uploading() {
        let mut sink = RequestSink::default();
        let dispatcher = loaded_dispatcher();
        let mut app = app_with_draft(dispatcher.clone(), &mut sink);
        // Header -> Property(2カラム時の左カラム6行) -> Body -> 添付ファイルの追加行
        press_on_draft(&mut app, &dispatcher, &mut sink, &[KeyCode::Char('j'); 8]);

        for code in [KeyCode::Enter]
            .into_iter()
            .chain("a.png".chars().map(KeyCode::Char))
            .chain([KeyCode::Tab])
            .chain("/tmp/a.png".chars().map(KeyCode::Char))
            .chain([KeyCode::Enter])
        {
            app.process_event(key_event(code), dispatcher.clone(), &mut sink);
        }

        assert!(app.popup_components.is_empty());
        let draft = new_issue_component(&app).unwrap().draft();
        assert_eq!(
            draft.borrow().attachments,
            vec![DraftAttachment {
                filename: "a.png".to_string(),
                path: std::path::PathBuf::from("/tmp/a.png"),
            }]
        );
        assert_no_requests(&mut sink);
    }

    fn ctrl_key(code: KeyCode) -> InputEvent {
        InputEvent::Key(KeyEvent::new(code, KeyModifiers::control()))
    }

    /// 題名を入れた下書きの作成を要求し、その`creation_id`を返す。
    fn submit_draft(
        app: &mut AppComponent<'_>,
        dispatcher: Rc<RefCell<Dispatcher>>,
        sink: &mut RequestSink,
    ) -> IssueCreationId {
        new_issue_component(app)
            .unwrap()
            .draft()
            .borrow_mut()
            .subject = "新しいIssue".to_string();
        app.process_event(ctrl_key(KeyCode::Char('s')), dispatcher, sink);
        match &sink.take_usecases()[..] {
            [UsecaseRequest::CreateIssue { creation_id, draft }] => {
                assert_eq!(draft.subject, "新しいIssue");
                *creation_id
            }
            requests => panic!("expected one CreateIssue request, got {requests:?}"),
        }
    }

    #[test]
    fn ctrl_s_on_a_draft_without_subject_tells_that_the_subject_is_required() {
        let mut sink = RequestSink::default();
        let dispatcher = loaded_dispatcher();
        let mut app = app_with_draft(dispatcher.clone(), &mut sink);

        app.process_event(ctrl_key(KeyCode::Char('s')), dispatcher.clone(), &mut sink);

        assert_no_requests(&mut sink);
        assert_eq!(
            app.toast_list.create_widget().messages,
            ["Enter a subject before creating the issue"]
        );
    }

    #[test]
    fn created_event_replaces_the_submitted_draft_with_the_created_issue() {
        let mut sink = RequestSink::default();
        let dispatcher = loaded_dispatcher();
        let mut app = app_with_draft(dispatcher.clone(), &mut sink);
        let creation_id = submit_draft(&mut app, dispatcher.clone(), &mut sink);

        app.handle_usecase_events(
            vec![UsecaseEvent::IssueCreated {
                creation_id,
                id: IssueId::new(99),
            }],
            dispatcher.borrow().store(),
        );

        assert_eq!(app.shown_issue_id(), Some(IssueId::new(99)));
    }

    #[test]
    fn created_event_of_a_discarded_draft_is_ignored() {
        let mut sink = RequestSink::default();
        let dispatcher = loaded_dispatcher();
        let mut app = app_with_draft(dispatcher.clone(), &mut sink);
        let creation_id = submit_draft(&mut app, dispatcher.clone(), &mut sink);
        app.process_event(key_event(KeyCode::Char('y')), dispatcher.clone(), &mut sink);
        complete_initial_popup_page_fetch(&mut app, dispatcher.clone(), &mut sink);
        app.process_event(key_event(KeyCode::Char('n')), dispatcher.clone(), &mut sink);

        app.handle_usecase_events(
            vec![UsecaseEvent::IssueCreated {
                creation_id,
                id: IssueId::new(99),
            }],
            dispatcher.borrow().store(),
        );

        assert!(new_issue_component(&app).is_some());
    }

    #[test]
    fn create_failure_lets_the_submitted_draft_be_edited_again_and_tells_it() {
        let mut sink = RequestSink::default();
        let dispatcher = loaded_dispatcher();
        let mut app = app_with_draft(dispatcher.clone(), &mut sink);
        let creation_id = submit_draft(&mut app, dispatcher.clone(), &mut sink);

        app.handle_usecase_events(
            vec![UsecaseEvent::Failure(UsecaseFailure::IssueCreate {
                creation_id,
                cause: crate::usecases::IssueCreateFailure::Create {
                    reason: "offline".to_string(),
                },
            })],
            dispatcher.borrow().store(),
        );

        assert_eq!(
            app.toast_list.create_widget().messages,
            ["Failed to create the issue: offline"]
        );
        app.process_event(ctrl_key(KeyCode::Char('s')), dispatcher.clone(), &mut sink);
        assert!(matches!(
            &sink.take_usecases()[..],
            [UsecaseRequest::CreateIssue { .. }]
        ));
    }

    #[test]
    fn add_child_row_opens_a_draft_of_a_child_in_the_parent_project() {
        let mut sink = RequestSink::default();
        let dispatcher = Rc::new(RefCell::new(Dispatcher::new()));
        crate::test_support::dispatch_loaded_issue(
            &mut dispatcher.borrow_mut(),
            crate::test_support::sample_closed_child_issue(),
        );
        let mut app = AppComponent::new(
            dispatcher.clone(),
            Some(2.into()),
            CursorRendering::Terminal,
            &mut sink,
        );
        app.update(dispatcher.clone(), dispatcher.borrow().store(), AREA);
        // 子もJournalもないIssue 2では、12回のjで子一覧の追加行に届く(IssueDetailComponentのテストと同じ)。
        for _ in 0..12 {
            app.process_event(key_event(KeyCode::Char('j')), dispatcher.clone(), &mut sink);
            app.update(dispatcher.clone(), dispatcher.borrow().store(), AREA);
        }
        sink.take_usecases();

        app.process_event(key_event(KeyCode::Enter), dispatcher.clone(), &mut sink);

        let draft = new_issue_component(&app)
            .expect("the child draft should replace the issue")
            .draft();
        let parent_project_id = dispatcher.borrow().store().get_issue(2).0.project_id();
        assert_eq!(draft.borrow().project_id, parent_project_id);
        assert_eq!(draft.borrow().parent_issue_id, Some(IssueId::new(2)));
        assert_no_requests(&mut sink);
    }

    #[test]
    fn selecting_an_issue_from_a_draft_discards_the_draft() {
        let mut sink = RequestSink::default();
        let dispatcher = loaded_dispatcher();
        let mut app = AppComponent::new(
            dispatcher.clone(),
            None,
            CursorRendering::Terminal,
            &mut sink,
        );
        complete_initial_popup_page_fetch(&mut app, dispatcher.clone(), &mut sink);
        app.process_event(key_event(KeyCode::Char('n')), dispatcher.clone(), &mut sink);

        app.process_event(key_event(KeyCode::Char('y')), dispatcher.clone(), &mut sink);
        complete_initial_popup_page_fetch(&mut app, dispatcher.clone(), &mut sink);
        app.process_event(key_event(KeyCode::Char('q')), dispatcher.clone(), &mut sink);
        assert!(new_issue_component(&app).is_some());

        app.process_event(key_event(KeyCode::Char('y')), dispatcher.clone(), &mut sink);
        complete_initial_popup_page_fetch(&mut app, dispatcher.clone(), &mut sink);
        for code in [KeyCode::Char('l'), KeyCode::Enter] {
            app.process_event(key_event(code), dispatcher.clone(), &mut sink);
        }

        assert!(new_issue_component(&app).is_none());
        assert_eq!(app.shown_issue_id(), Some(IssueId::new(1)));
    }

    #[test]
    fn q_closes_issue_select_popup_without_dispatching_project_issues_action() {
        let mut sink = RequestSink::default();
        let dispatcher = loaded_dispatcher();
        let mut app = AppComponent::new(
            dispatcher.clone(),
            None,
            CursorRendering::Terminal,
            &mut sink,
        );
        complete_initial_popup_page_fetch(&mut app, dispatcher.clone(), &mut sink);

        let should_continue =
            app.handle_key_event(key_event(KeyCode::Char('q')), dispatcher.clone(), &mut sink);

        assert!(should_continue);
        assert!(app.popup_components.is_empty());
        assert_eq!(dispatcher.borrow().pending_action_count(), 0);
    }

    #[test]
    fn q_on_calendar_day_leaves_only_day_selection_without_quitting() {
        let mut sink = RequestSink::default();
        let dispatcher = loaded_dispatcher();
        let mut app = AppComponent::new(
            dispatcher.clone(),
            Some(3.into()),
            CursorRendering::Terminal,
            &mut sink,
        );
        app.popup_components
            .push_back(PopupComponent::DatePicker(DatePickerPopupComponent::new(
                None,
                Box::new(|_| Ok(())),
            )));
        for code in [KeyCode::Char('j'), KeyCode::Enter] {
            app.handle_key_event(key_event(code), dispatcher.clone(), &mut sink);
        }

        let should_continue =
            app.handle_key_event(key_event(KeyCode::Char('q')), dispatcher.clone(), &mut sink);

        assert!(should_continue);
        assert!(matches!(
            app.popup_components.back().unwrap(),
            PopupComponent::DatePicker(_)
        ));
    }

    fn app_with_remote_journal_conflict_popup() -> (Rc<RefCell<Dispatcher>>, AppComponent<'static>)
    {
        let mut sink = RequestSink::default();
        let dispatcher = loaded_dispatcher_with_journals();
        let mut app = AppComponent::new(
            dispatcher.clone(),
            Some(3.into()),
            CursorRendering::Terminal,
            &mut sink,
        );
        app.update(dispatcher.clone(), dispatcher.borrow().store(), AREA);
        {
            let mut dispatcher_ref = dispatcher.borrow_mut();
            dispatcher_ref.dispatch(Action::Journal(JournalAction::EditRemoteNotes {
                issue_id: IssueId::new(3),
                journal_id: JournalId::new(1),
                notes: "edited notes".to_string(),
            }));
            dispatcher_ref.consume_action();
            dispatcher_ref.dispatch(Action::Journal(JournalAction::StartRemoteUpload {
                issue_id: IssueId::new(3),
                journal_id: JournalId::new(1),
            }));
            dispatcher_ref.consume_action();
            let mut server_issue = crate::test_support::sample_parent_issue();
            server_issue.journals = crate::test_support::sample_parent_issue_journals();
            server_issue.journals[0].notes = "server notes".to_string();
            dispatcher_ref.dispatch(Action::JournalFetched(
                JournalFetchedAction::DetectRemoteUploadConflict {
                    journal_id: JournalId::new(1),
                    issue: server_issue,
                    children: crate::test_support::sample_parent_issue_children(),
                },
            ));
            dispatcher_ref.consume_action();
        }
        app.update(dispatcher.clone(), dispatcher.borrow().store(), AREA);
        (dispatcher, app)
    }

    #[test]
    fn update_opens_remote_journal_conflict_popup_only_once() {
        let (dispatcher, mut app) = app_with_remote_journal_conflict_popup();

        app.update(dispatcher.clone(), dispatcher.borrow().store(), AREA);

        assert_eq!(app.popup_components.len(), 1);
        assert!(matches!(
            app.popup_components.back().unwrap(),
            PopupComponent::RemoteJournalConflict(component)
                if component.issue_id() == IssueId::new(3)
                    && component.journal_id() == JournalId::new(1)
        ));
    }

    fn render_loaded_issue(
        cursor_rendering: CursorRendering,
    ) -> ratatui::Terminal<ratatui::backend::TestBackend> {
        let mut sink = RequestSink::default();
        let dispatcher = loaded_dispatcher();
        let mut app = AppComponent::new(
            dispatcher.clone(),
            Some(3.into()),
            cursor_rendering,
            &mut sink,
        );
        app.update(dispatcher.clone(), dispatcher.borrow().store(), AREA);
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(AREA.width, AREA.height))
                .unwrap();
        terminal
            .draw(|frame| app.render(dispatcher.borrow().store(), frame, frame.area()))
            .unwrap();
        terminal
    }

    #[test]
    fn terminal_cursor_rendering_sets_terminal_cursor_without_reversing_cell() {
        let mut terminal = render_loaded_issue(CursorRendering::Terminal);

        // sample_parent_issueを開いた直後のheaderの初期cursor位置。
        assert_eq!(terminal.get_cursor_position().unwrap(), Position::new(4, 0));
        assert!(
            !terminal.backend().buffer()[(4, 0)]
                .modifier
                .contains(Modifier::REVERSED)
        );
    }

    #[test]
    fn emulated_cursor_rendering_reverses_only_the_cursor_cell() {
        let terminal = render_loaded_issue(CursorRendering::Emulated);

        let buffer = terminal.backend().buffer();
        assert!(buffer[(4, 0)].modifier.contains(Modifier::REVERSED));
        assert!(!buffer[(3, 0)].modifier.contains(Modifier::REVERSED));
        assert!(!buffer[(5, 0)].modifier.contains(Modifier::REVERSED));
    }

    #[test]
    fn draft_screen_sets_terminal_cursor_on_the_focused_row() {
        let mut sink = RequestSink::default();
        let dispatcher = loaded_dispatcher();
        let mut app = app_with_draft(dispatcher.clone(), &mut sink);
        press_on_draft(&mut app, &dispatcher, &mut sink, &[KeyCode::Char('j')]);
        app.update(dispatcher.clone(), dispatcher.borrow().store(), AREA);
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(AREA.width, AREA.height))
                .unwrap();

        terminal
            .draw(|frame| app.render(dispatcher.borrow().store(), frame, frame.area()))
            .unwrap();

        // 題名の行と空行の下にある状態の行で、縦線2桁とラベル14桁の後の値の先頭。
        assert_eq!(
            terminal.get_cursor_position().unwrap(),
            Position::new(16, 2)
        );
    }

    fn push_date_picker(app: &mut AppComponent<'static>) {
        app.popup_components
            .push_back(PopupComponent::DatePicker(DatePickerPopupComponent::new(
                None,
                Box::new(|_| Ok(())),
            )));
    }

    fn push_spent_time_input(
        app: &mut AppComponent<'static>,
        dispatcher: &Rc<RefCell<Dispatcher>>,
    ) {
        app.popup_components
            .push_back(PopupComponent::SpentTimeInput(
                SpentTimeInputPopupComponent::new(dispatcher.borrow().store()),
            ));
    }

    #[test]
    fn q_on_date_picker_year_field_is_input_without_quitting() {
        let mut sink = RequestSink::default();
        let dispatcher = loaded_dispatcher();
        let mut app = AppComponent::new(
            dispatcher.clone(),
            Some(3.into()),
            CursorRendering::Terminal,
            &mut sink,
        );
        push_date_picker(&mut app);

        let should_continue =
            app.handle_key_event(key_event(KeyCode::Char('q')), dispatcher.clone(), &mut sink);

        assert!(should_continue);
        assert!(matches!(
            app.popup_components.back().unwrap(),
            PopupComponent::DatePicker(_)
        ));
    }

    #[test]
    fn entering_an_attachment_requests_its_upload_and_closes_the_popup() {
        let mut sink = RequestSink::default();
        let dispatcher = loaded_dispatcher();
        let mut app = AppComponent::new(
            dispatcher.clone(),
            Some(3.into()),
            CursorRendering::Terminal,
            &mut sink,
        );
        sink.take_usecases();
        app.push_attachment_input_popup(AttachmentDestination::Issue(3.into()));
        for code in "a.png"
            .chars()
            .map(KeyCode::Char)
            .chain([KeyCode::Tab])
            .chain("/tmp/a.png".chars().map(KeyCode::Char))
            .chain([KeyCode::Enter])
        {
            app.handle_key_event(key_event(code), dispatcher.clone(), &mut sink);
        }

        assert!(app.popup_components.is_empty());
        assert_eq!(
            sink.take_usecases(),
            vec![UsecaseRequest::StartAttachmentUpload {
                issue_id: 3.into(),
                filename: "a.png".to_string(),
                path: std::path::PathBuf::from("/tmp/a.png"),
            }]
        );
    }

    #[test]
    fn confirming_a_journal_deletion_requests_it_and_closes_the_popup() {
        use crate::components::{JournalDeleteTarget, PopupRequest};

        let mut sink = RequestSink::default();
        let dispatcher = loaded_dispatcher_with_journals();
        let mut app = AppComponent::new(
            dispatcher.clone(),
            Some(3.into()),
            CursorRendering::Terminal,
            &mut sink,
        );
        sink.take_usecases();
        app.push_popup(PopupRequest::JournalDelete(JournalDeleteTarget::Remote {
            issue_id: 3.into(),
            journal_id: 1.into(),
            has_details: true,
            has_unsaved_edit: false,
        }));
        for code in [KeyCode::Char('l'), KeyCode::Enter] {
            app.handle_key_event(key_event(code), dispatcher.clone(), &mut sink);
        }

        assert!(app.popup_components.is_empty());
        assert_eq!(
            sink.take_usecases(),
            vec![UsecaseRequest::DeleteRemoteJournal {
                issue_id: 3.into(),
                journal_id: 1.into(),
            }]
        );
    }

    #[test]
    fn q_on_date_picker_calendar_and_cancel_button_closes_popup_without_quitting() {
        let mut sink = RequestSink::default();
        // Tab3回でカレンダー全体、4回でキャンセルボタン
        for tab_count in [3, 4] {
            let dispatcher = loaded_dispatcher();
            let mut app = AppComponent::new(
                dispatcher.clone(),
                Some(3.into()),
                CursorRendering::Terminal,
                &mut sink,
            );
            push_date_picker(&mut app);
            for _ in 0..tab_count {
                app.handle_key_event(key_event(KeyCode::Tab), dispatcher.clone(), &mut sink);
            }

            let should_continue =
                app.handle_key_event(key_event(KeyCode::Char('q')), dispatcher.clone(), &mut sink);

            assert!(should_continue, "tab_count={tab_count}");
            assert!(app.popup_components.is_empty(), "tab_count={tab_count}");
        }
    }

    #[test]
    fn cancelling_activity_selection_leaves_the_spent_time_popup_open() {
        let mut sink = RequestSink::default();
        let dispatcher = loaded_dispatcher();
        let mut app = AppComponent::new(
            dispatcher.clone(),
            Some(3.into()),
            CursorRendering::Terminal,
            &mut sink,
        );
        push_spent_time_input(&mut app, &dispatcher);

        app.handle_key_event(key_event(KeyCode::Enter), dispatcher.clone(), &mut sink);
        assert!(matches!(
            app.popup_components.back(),
            Some(PopupComponent::SelectBox(..))
        ));
        app.handle_key_event(key_event(KeyCode::Char('q')), dispatcher, &mut sink);

        assert_eq!(app.popup_components.len(), 1);
        assert!(matches!(
            app.popup_components.back(),
            Some(PopupComponent::SpentTimeInput(_))
        ));
    }

    #[test]
    fn q_on_navigating_spent_time_input_closes_popup_without_quitting() {
        let mut sink = RequestSink::default();
        let dispatcher = loaded_dispatcher();
        let mut app = AppComponent::new(
            dispatcher.clone(),
            Some(3.into()),
            CursorRendering::Terminal,
            &mut sink,
        );
        push_spent_time_input(&mut app, &dispatcher);

        let should_continue =
            app.handle_key_event(key_event(KeyCode::Char('q')), dispatcher.clone(), &mut sink);

        assert!(should_continue);
        assert!(app.popup_components.is_empty());
    }

    #[test]
    fn enter_on_spent_time_activity_stacks_select_box_over_spent_time_input() {
        let mut sink = RequestSink::default();
        let dispatcher = loaded_dispatcher();
        let mut app = AppComponent::new(
            dispatcher.clone(),
            Some(3.into()),
            CursorRendering::Terminal,
            &mut sink,
        );
        push_spent_time_input(&mut app, &dispatcher);

        app.handle_key_event(key_event(KeyCode::Enter), dispatcher.clone(), &mut sink);

        assert_eq!(app.popup_components.len(), 2);
        assert!(matches!(
            app.popup_components.front().unwrap(),
            PopupComponent::SpentTimeInput(_)
        ));
        assert!(matches!(
            app.popup_components.back().unwrap(),
            PopupComponent::SelectBox(..)
        ));
    }

    #[test]
    fn q_while_editing_spent_time_memo_is_input_without_quitting() {
        let mut sink = RequestSink::default();
        let dispatcher = loaded_dispatcher();
        let mut app = AppComponent::new(
            dispatcher.clone(),
            Some(3.into()),
            CursorRendering::Terminal,
            &mut sink,
        );
        push_spent_time_input(&mut app, &dispatcher);
        // Activity -> Memo、Enterで編集モードに入る
        for code in [KeyCode::Char('j'), KeyCode::Enter] {
            app.handle_key_event(key_event(code), dispatcher.clone(), &mut sink);
        }

        let should_continue =
            app.handle_key_event(key_event(KeyCode::Char('q')), dispatcher.clone(), &mut sink);

        assert!(should_continue);
        assert!(matches!(
            app.popup_components.back().unwrap(),
            PopupComponent::SpentTimeInput(_)
        ));
    }

    #[test]
    fn q_without_popup_quits() {
        let mut sink = RequestSink::default();
        let dispatcher = loaded_dispatcher();
        let mut app = AppComponent::new(
            dispatcher.clone(),
            Some(3.into()),
            CursorRendering::Terminal,
            &mut sink,
        );
        app.update(dispatcher.clone(), dispatcher.borrow().store(), AREA);

        let should_continue =
            app.handle_key_event(key_event(KeyCode::Char('q')), dispatcher.clone(), &mut sink);

        assert!(!should_continue);
    }
}
