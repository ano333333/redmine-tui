use std::cell::RefCell;
use std::rc::Rc;

use ratatui::layout::{Offset, Position, Rect};

use crate::components::{
    ComponentRequest, EditorIntent, EditorTarget, JournalDeleteTarget, NavigationRequest,
    PopupRequest, ToastRequest,
};
use crate::platform::input::{InputEvent, KeyCode};
use crate::stores::{Action, Dispatcher, IssueState, JournalAction, RemoteJournalState, Store};
use crate::usecases::UsecaseRequest;
use crate::vos::{IssueId, JournalId};

use super::attachments_list::AttachmentsListComponent;
use super::attachments_list::EventProcessResult as AttachmentsListEventProcessResult;
use super::attachments_list::FocusEvent as AttachmentsListFocusEvent;
use super::body::BodyComponent;
use super::body::EventProcessResult as BodyEventProcessResult;
use super::body::FocusEvent as BodyFocusEvent;
use super::children_list::ChildrenListComponent;
use super::children_list::EventProcessResult as ChildrenListEventProcessResult;
use super::children_list::FocusEvent as ChildrenListFocusEvent;
use super::custom_fields::{CustomFieldsComponent, edit_request as custom_field_edit_request};
use super::field_grid::focus_state::EventProcessResult as FieldGridEventProcessResult;
use super::field_grid::focus_state::FocusEvent as FieldGridFocusEvent;
use super::header::EventProcessResult as HeaderEventProcessResult;
use super::header::FocusEvent as HeaderFocusEvent;
use super::header::HeaderComponent;
use super::journals_list::EventProcessResult as JournalsListEventProcessResult;
use super::journals_list::FocusEvent as JournalsListFocusEvent;
use super::journals_list::JournalsListComponent;
use super::markdown_view::MarkdownImages;
use super::property::EventProcessResult as PropertyEventProcessResult;
use super::property::{PropertyComponent, popup_request as property_popup_request};
use super::{IssueDetailWidget, IssueDetailWidgetState};

#[cfg(test)]
mod tests {
    use super::*;

    use crate::platform::input::{InputEvent, KeyCode, KeyEvent, KeyModifiers};
    use crate::stores::IssueAction;
    use crate::vos::{IssueStatusId, JournalDetail, JournalDetailAttr, ProjectId};

    fn key_event(code: KeyCode) -> InputEvent {
        InputEvent::Key(KeyEvent::new(code, KeyModifiers::none()))
    }

    fn ctrl_s_event() -> InputEvent {
        InputEvent::Key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::control()))
    }

    fn usecase_request(request: Option<ComponentRequest>) -> UsecaseRequest {
        match request {
            Some(ComponentRequest::Usecase(request)) => request,
            request => panic!("expected a usecase request, got {request:?}"),
        }
    }

    fn editor_intent(request: Option<ComponentRequest>) -> EditorIntent {
        match request {
            Some(ComponentRequest::Editor(intent)) => intent,
            request => panic!("expected an editor request, got {request:?}"),
        }
    }

    fn navigation_request(request: Option<ComponentRequest>) -> NavigationRequest {
        match request {
            Some(ComponentRequest::Navigation(request)) => request,
            request => panic!("expected a navigation request, got {request:?}"),
        }
    }

    fn assert_handled(request: Option<ComponentRequest>) {
        assert!(
            matches!(request, Some(ComponentRequest::Handled)),
            "{request:?}"
        );
    }

    fn assert_attachment_input_popup(request: Option<ComponentRequest>, issue_id: u32) {
        assert!(
            matches!(
                request,
                Some(ComponentRequest::Popup(PopupRequest::AttachmentInput { issue_id: id }))
                    if id == IssueId::new(issue_id)
            ),
            "{request:?}"
        );
    }

    fn edit_first_journal(dispatcher: &Rc<RefCell<Dispatcher>>) {
        dispatcher
            .borrow_mut()
            .dispatch(crate::stores::Action::Journal(
                crate::stores::JournalAction::EditRemoteNotes {
                    issue_id: IssueId::new(3),
                    journal_id: JournalId::new(1),
                    notes: "edited notes".to_string(),
                },
            ));
        dispatcher.borrow_mut().consume_action();
    }

    fn dispatcher() -> Rc<RefCell<Dispatcher>> {
        Rc::new(RefCell::new(Dispatcher::new()))
    }

    fn dispatcher_with_issue() -> Rc<RefCell<Dispatcher>> {
        let dispatcher = dispatcher();
        crate::test_support::dispatch_loaded_issue(
            &mut dispatcher.borrow_mut(),
            crate::test_support::sample_parent_issue(),
        );
        dispatcher
    }

    /// `sample.png`を添付ファイルとして持ち、その画像（テスト用のencoderで3x2セル）を読み込み済みのIssue 3。
    fn dispatcher_with_ready_image(
        description: &str,
        journals: Vec<crate::entities::Journal>,
    ) -> Rc<RefCell<Dispatcher>> {
        use std::path::PathBuf;

        use crate::stores::{
            AttachmentImageAction, ImageAction, ImageDisplay, ImageKey, SettingsAction,
        };
        use crate::test_support::{sample_attachment, sample_prepared_image, test_image_encoder};
        use crate::vos::AttachmentId;

        let dispatcher = dispatcher();
        let mut issue = crate::test_support::sample_parent_issue();
        issue.issue.description = description.to_string();
        issue.journals = journals;
        let mut attachment = sample_attachment(1, Some("image/png"), false);
        attachment.filename = "sample.png".to_string();
        issue.attachments = vec![attachment];
        crate::test_support::dispatch_loaded_issue(&mut dispatcher.borrow_mut(), issue);
        let key = ImageKey::AttachmentOriginal {
            id: AttachmentId::new(1),
        };
        let actions: [crate::stores::Action; 4] = [
            SettingsAction::SetImageDisplay(ImageDisplay::Enabled {
                encoder: test_image_encoder(),
            })
            .into(),
            AttachmentImageAction::Start {
                attachment_id: AttachmentId::new(1),
                key,
            }
            .into(),
            ImageAction::Loaded {
                key,
                path: PathBuf::from("/tmp/image"),
            }
            .into(),
            ImageAction::Prepared {
                key,
                image: sample_prepared_image(30, 40),
            }
            .into(),
        ];
        for action in actions {
            dispatcher.borrow_mut().dispatch(action);
            dispatcher.borrow_mut().consume_action();
        }
        dispatcher
    }

    fn render_issue_detail_snapshot(name: &str, dispatcher: &Rc<RefCell<Dispatcher>>, height: u16) {
        let mut component = IssueDetailComponent::new(3);
        component.update(
            dispatcher.clone(),
            dispatcher.borrow().store(),
            (40, height),
        );
        let store = dispatcher.borrow();
        crate::test_support::render_snapshot(
            name,
            40,
            height,
            component.create_widget(store.store()),
        );
    }

    fn render_issue_detail(
        dispatcher: &Rc<RefCell<Dispatcher>>,
        component: &IssueDetailComponent,
        height: u16,
    ) -> String {
        use ratatui::{buffer::Buffer, widgets::Widget};

        let area = Rect::new(0, 0, 40, height);
        let mut buffer = Buffer::empty(area);
        component
            .create_widget(dispatcher.borrow().store())
            .render(area, &mut buffer);
        (0..height)
            .map(|y| (0..40).map(|x| buffer[(x, y)].symbol()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn journal_with_notes(notes: String) -> crate::entities::Journal {
        crate::entities::Journal {
            id: JournalId::new(1),
            issue_id: IssueId::new(3),
            user: "alice".to_string(),
            updated_on: None,
            details: vec![],
            notes,
        }
    }

    fn list_body(line_count: usize) -> String {
        (1..=line_count)
            .map(|i| format!("- item{i:02}"))
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Header -> Property(1カラムの15行) -> 本文40行の最終行
    const J_PRESSES_TO_LAST_OF_40_BODY_LINES: usize = 55;

    /// 40行の本文の最終行にfocusを置いてから、本文を`line_count`行に書き換えた幅40の詳細画面を返す。
    fn component_after_shortening_body_from_its_last_line(
        dispatcher: &Rc<RefCell<Dispatcher>>,
        height: u16,
        line_count: usize,
    ) -> IssueDetailComponent {
        let mut issue = crate::test_support::sample_parent_issue();
        issue.issue.description = list_body(40);
        crate::test_support::dispatch_loaded_issue(&mut dispatcher.borrow_mut(), issue);
        let mut component = IssueDetailComponent::new(3);
        component.update(
            dispatcher.clone(),
            dispatcher.borrow().store(),
            (40, height),
        );
        for _ in 0..J_PRESSES_TO_LAST_OF_40_BODY_LINES {
            component.process_event(key_event(KeyCode::Char('j')), dispatcher.clone());
            component.update(
                dispatcher.clone(),
                dispatcher.borrow().store(),
                (40, height),
            );
        }
        dispatcher
            .borrow_mut()
            .dispatch(IssueAction::UpdateDescription {
                id: IssueId::new(3),
                body: list_body(line_count),
            });
        dispatcher.borrow_mut().consume_action();
        component.update(
            dispatcher.clone(),
            dispatcher.borrow().store(),
            (40, height),
        );
        component
    }

    /// 画面の`first_row`行目から下の各行。行末の空白は除く。
    fn screen_rows_from(
        dispatcher: &Rc<RefCell<Dispatcher>>,
        component: &IssueDetailComponent,
        height: u16,
        first_row: usize,
    ) -> Vec<String> {
        render_issue_detail(dispatcher, component, height)
            .lines()
            .skip(first_row)
            .map(|line| line.trim_end().to_string())
            .collect()
    }

    fn cursor_on_screen(
        dispatcher: &Rc<RefCell<Dispatcher>>,
        component: &IssueDetailComponent,
        height: u16,
    ) -> Position {
        component.calc_cursor_position(dispatcher.borrow().store(), Rect::new(0, 0, 40, height))
    }

    #[test]
    fn body_shortened_from_its_last_line_to_fit_the_screen_is_shown_down_to_the_cursor() {
        let dispatcher = dispatcher();

        let component = component_after_shortening_body_from_its_last_line(&dispatcher, 24, 3);

        assert_eq!(
            screen_rows_from(&dispatcher, &component, 24, 19),
            [
                "▌ Description",
                "",
                "│ - item01",
                "│ - item02",
                "│ - item03"
            ]
        );
        assert_eq!(
            cursor_on_screen(&dispatcher, &component, 24),
            Position::new(2, 23)
        );
    }

    #[test]
    fn body_emptied_from_its_last_line_keeps_its_section_on_the_screen() {
        let dispatcher = dispatcher();

        let component = component_after_shortening_body_from_its_last_line(&dispatcher, 24, 0);

        assert_eq!(
            screen_rows_from(&dispatcher, &component, 24, 21),
            ["▌ Description", "", ""]
        );
        assert_eq!(
            cursor_on_screen(&dispatcher, &component, 24),
            Position::new(2, 23)
        );
    }

    #[test]
    fn body_shortened_from_its_last_line_is_shown_when_the_header_scrolls_with_it() {
        let dispatcher = dispatcher();

        // Header 5行は6行の半分を超えるので固定されない。
        let component = component_after_shortening_body_from_its_last_line(&dispatcher, 6, 2);

        assert_eq!(
            screen_rows_from(&dispatcher, &component, 6, 0),
            ["", "", "▌ Description", "", "│ - item01", "│ - item02"]
        );
        assert_eq!(
            cursor_on_screen(&dispatcher, &component, 6),
            Position::new(2, 5)
        );
    }

    #[test]
    fn body_shortened_with_its_new_last_line_still_on_the_screen_does_not_scroll() {
        let dispatcher = dispatcher();

        // 編集前は固定したHeader 5行の下にitem22〜item40が見えている。
        let component = component_after_shortening_body_from_its_last_line(&dispatcher, 24, 30);

        assert_eq!(
            screen_rows_from(&dispatcher, &component, 24, 5)[..9],
            [
                "│ - item22",
                "│ - item23",
                "│ - item24",
                "│ - item25",
                "│ - item26",
                "│ - item27",
                "│ - item28",
                "│ - item29",
                "│ - item30"
            ]
        );
        assert_eq!(
            cursor_on_screen(&dispatcher, &component, 24),
            Position::new(2, 13)
        );
    }

    #[test]
    fn journal_notes_shortened_from_their_last_line_are_shown_with_the_journal_heading() {
        let dispatcher =
            dispatcher_with_ready_image("BODY", vec![journal_with_notes(list_body(40))]);
        let mut component = IssueDetailComponent::new(3);
        component.update(dispatcher.clone(), dispatcher.borrow().store(), (40, 24));
        // 最下行のコメント追加ボタンまで下り、1つ上のnotesの最終行へ戻る。
        for key in "j".repeat(200).chars().chain(['k']) {
            component.process_event(key_event(KeyCode::Char(key)), dispatcher.clone());
            component.update(dispatcher.clone(), dispatcher.borrow().store(), (40, 24));
        }

        dispatcher
            .borrow_mut()
            .dispatch(Action::Journal(JournalAction::EditRemoteNotes {
                issue_id: IssueId::new(3),
                journal_id: JournalId::new(1),
                notes: list_body(3),
            }));
        dispatcher.borrow_mut().consume_action();
        component.update(dispatcher.clone(), dispatcher.borrow().store(), (40, 24));

        assert_eq!(
            screen_rows_from(&dispatcher, &component, 24, 18),
            [
                "● alice updated on (unknown) (edited)",
                "│",
                "│",
                "│ - item01",
                "│ - item02",
                "│ - item03"
            ]
        );
    }

    #[test]
    fn body_longer_than_u16_rows_stays_visible_while_moving_down() {
        let dispatcher = dispatcher_with_ready_image(&"BODY\n\n".repeat(40_000), vec![]);
        let mut component = IssueDetailComponent::new(3);
        component.update(dispatcher.clone(), dispatcher.borrow().store(), (40, 24));

        for _ in 0..60 {
            component.process_event(key_event(KeyCode::Char('j')), dispatcher.clone());
            component.update(dispatcher.clone(), dispatcher.borrow().store(), (40, 24));
        }

        assert!(render_issue_detail(&dispatcher, &component, 24).contains("BODY"));
    }

    #[test]
    fn image_after_notes_longer_than_u16_rows_does_not_panic() {
        let notes = "NOTE\n\n".repeat(40_000) + "![](sample.png)";
        let dispatcher = dispatcher_with_ready_image("BODY", vec![journal_with_notes(notes)]);
        let mut component = IssueDetailComponent::new(3);
        component.update(dispatcher.clone(), dispatcher.borrow().store(), (40, 48));

        assert!(render_issue_detail(&dispatcher, &component, 48).contains("NOTE"));
    }

    #[test]
    fn snapshot_issue_detail_draws_a_ready_image_in_the_body() {
        let dispatcher = dispatcher_with_ready_image("before\n\n![](sample.png)\n\nafter", vec![]);

        render_issue_detail_snapshot(
            "issue_detail_draws_a_ready_image_in_the_body",
            &dispatcher,
            30,
        );
    }

    #[test]
    fn snapshot_issue_detail_draws_a_ready_image_in_journal_notes() {
        let journal = crate::entities::Journal {
            id: JournalId::new(1),
            issue_id: IssueId::new(3),
            user: "alice".to_string(),
            updated_on: Some(crate::test_support::local_datetime(
                "2026-02-10T00:00:00+09:00",
            )),
            details: vec![],
            notes: "see below\n\n![](sample.png)".to_string(),
        };
        let dispatcher = dispatcher_with_ready_image("", vec![journal]);

        render_issue_detail_snapshot(
            "issue_detail_draws_a_ready_image_in_journal_notes",
            &dispatcher,
            48,
        );
    }

    #[test]
    fn process_event_j_moving_focus_returns_handled() {
        let dispatcher = dispatcher_with_issue();
        let mut component = IssueDetailComponent::new(3);
        component.update(dispatcher.clone(), dispatcher.borrow().store(), (80, 24));

        // Header -> Property
        let result = component.process_event(key_event(KeyCode::Char('j')), dispatcher.clone());

        assert_handled(result);
    }

    #[test]
    fn process_event_y_is_not_owned_by_issue_detail() {
        let dispatcher = dispatcher_with_issue();
        let mut component = IssueDetailComponent::new(3);

        assert!(
            component
                .process_event(key_event(KeyCode::Char('y')), dispatcher)
                .is_none()
        );
    }

    /// Property(2カラム時の左カラム8行) -> Body -> AttachmentsList(追加行) -> ChildrenList(追加行)
    /// -> JournalsList(先頭Journalのdetail)の順にフォーカスを送り、JournalsList内の1件目Journalの
    /// Notes位置に到達させる
    const J_PRESSES_TO_FIRST_JOURNAL_NOTES: usize = 49;

    fn dispatcher_with_issue_and_journals() -> Rc<RefCell<Dispatcher>> {
        let dispatcher = dispatcher();
        {
            let mut d = dispatcher.borrow_mut();
            crate::test_support::dispatch_sample_masters(&mut d);
            for action in crate::test_support::fetch_sample_parent_issue_actions(
                crate::test_support::sample_parent_issue_journals(),
            ) {
                d.dispatch(action);
            }
            while d.pending_action_count() > 0 {
                d.consume_action();
            }
        }
        dispatcher
    }

    /// 先頭のJournalを編集済みにし、そのNotesへfocusを送った詳細画面を返す。
    fn component_focused_on_edited_first_journal(
        dispatcher: &Rc<RefCell<Dispatcher>>,
    ) -> IssueDetailComponent {
        let mut component = IssueDetailComponent::new(3);
        component.update(dispatcher.clone(), dispatcher.borrow().store(), (80, 24));
        edit_first_journal(dispatcher);
        component.update(dispatcher.clone(), dispatcher.borrow().store(), (80, 24));

        for _ in 0..J_PRESSES_TO_FIRST_JOURNAL_NOTES {
            component.process_event(key_event(KeyCode::Char('j')), dispatcher.clone());
            component.update(dispatcher.clone(), dispatcher.borrow().store(), (80, 24));
        }
        component
    }

    #[test]
    fn process_event_ctrl_s_on_edited_journals_list_notes_requests_remote_journal_upload() {
        let dispatcher = dispatcher_with_issue_and_journals();
        let mut component = component_focused_on_edited_first_journal(&dispatcher);

        let result = component.process_event(ctrl_s_event(), dispatcher.clone());

        assert_eq!(
            usecase_request(result),
            UsecaseRequest::StartRemoteJournalUpload {
                issue_id: IssueId::new(3),
                journal_id: JournalId::new(1),
            }
        );
    }

    #[test]
    fn ctrl_s_on_a_journal_reverted_to_synced_before_update_requests_nothing() {
        let dispatcher = dispatcher_with_issue_and_journals();
        let mut component = component_focused_on_edited_first_journal(&dispatcher);
        // 取得時のnotesに戻すとSyncedになる。Journalの子Componentはupdateまで編集済みとみなす。
        dispatcher
            .borrow_mut()
            .dispatch(Action::Journal(JournalAction::EditRemoteNotes {
                issue_id: IssueId::new(3),
                journal_id: JournalId::new(1),
                notes: String::new(),
            }));
        dispatcher.borrow_mut().consume_action();

        let result = component.process_event(ctrl_s_event(), dispatcher.clone());

        assert_handled(result);
    }

    /// 下書きへfocusした画面。
    fn component_focused_on_local_journal() -> (IssueDetailComponent, Rc<RefCell<Dispatcher>>) {
        let dispatcher = dispatcher_with_issue_and_journals();
        for action in [
            crate::stores::JournalAction::CreateLocal {
                issue_id: IssueId::new(3),
            },
            crate::stores::JournalAction::EditLocalNotes {
                issue_id: IssueId::new(3),
                notes: "local notes".to_string(),
            },
        ] {
            dispatcher
                .borrow_mut()
                .dispatch(crate::stores::Action::Journal(action));
            dispatcher.borrow_mut().consume_action();
        }
        let mut component = IssueDetailComponent::new(3);
        component.update(dispatcher.clone(), dispatcher.borrow().store(), (80, 24));

        for _ in 0..200 {
            component.process_event(key_event(KeyCode::Char('j')), dispatcher.clone());
            component.update(dispatcher.clone(), dispatcher.borrow().store(), (80, 24));
        }
        component.process_event(key_event(KeyCode::Char('k')), dispatcher.clone());
        component.update(dispatcher.clone(), dispatcher.borrow().store(), (80, 24));
        (component, dispatcher)
    }

    #[test]
    fn process_event_ctrl_s_on_local_journal_notes_requests_local_journal_upload() {
        let (mut component, dispatcher) = component_focused_on_local_journal();

        let result = component.process_event(ctrl_s_event(), dispatcher.clone());

        assert_eq!(
            usecase_request(result),
            UsecaseRequest::StartLocalJournalUpload {
                issue_id: IssueId::new(3)
            }
        );
    }

    #[test]
    fn d_on_the_local_journal_opens_the_delete_popup_for_the_draft() {
        let (mut component, dispatcher) = component_focused_on_local_journal();

        let result = component.process_event(key_event(KeyCode::Char('d')), dispatcher);

        assert!(matches!(
            result,
            Some(ComponentRequest::Popup(PopupRequest::JournalDelete(
                JournalDeleteTarget::Local { issue_id }
            ))) if issue_id == IssueId::new(3)
        ));
    }

    #[test]
    fn process_event_ctrl_s_on_synced_journals_list_notes_returns_handled() {
        let dispatcher = dispatcher_with_issue_and_journals();
        let mut component = IssueDetailComponent::new(3);
        component.update(dispatcher.clone(), dispatcher.borrow().store(), (80, 24));

        for _ in 0..J_PRESSES_TO_FIRST_JOURNAL_NOTES {
            component.process_event(key_event(KeyCode::Char('j')), dispatcher.clone());
            component.update(dispatcher.clone(), dispatcher.borrow().store(), (80, 24));
        }

        let result = component.process_event(ctrl_s_event(), dispatcher.clone());

        assert_handled(result);
    }

    #[test]
    fn process_event_ctrl_s_during_remote_journal_upload_returns_handled() {
        let dispatcher = dispatcher_with_issue_and_journals();
        edit_first_journal(&dispatcher);
        dispatcher
            .borrow_mut()
            .dispatch(crate::stores::Action::Journal(
                crate::stores::JournalAction::StartRemoteUpload {
                    issue_id: IssueId::new(3),
                    journal_id: JournalId::new(1),
                },
            ));
        dispatcher.borrow_mut().consume_action();
        let mut component = IssueDetailComponent::new(3);
        component.update(dispatcher.clone(), dispatcher.borrow().store(), (80, 24));

        let result = component.process_event(ctrl_s_event(), dispatcher);

        assert_handled(result);
    }

    #[test]
    fn process_event_ctrl_s_during_issue_upload_returns_handled() {
        let dispatcher = dispatcher_with_issue_and_journals();
        dispatcher
            .borrow_mut()
            .dispatch(IssueAction::UpdateDescription {
                id: IssueId::new(3),
                body: "edited body".to_string(),
            });
        dispatcher.borrow_mut().consume_action();
        dispatcher.borrow_mut().dispatch(IssueAction::StartUpload {
            id: IssueId::new(3),
        });
        dispatcher.borrow_mut().consume_action();
        let mut component = IssueDetailComponent::new(3);

        let result = component.process_event(ctrl_s_event(), dispatcher);

        assert_handled(result);
    }

    #[test]
    fn process_event_ctrl_s_on_header_requests_issue_upload() {
        let dispatcher = dispatcher_with_issue_and_journals();
        let mut component = IssueDetailComponent::new(3);

        let result = component.process_event(ctrl_s_event(), dispatcher.clone());

        assert_eq!(
            usecase_request(result),
            UsecaseRequest::StartIssueUpload {
                id: IssueId::new(3)
            }
        );
    }

    /// Property(2カラム時の左カラム8行) -> Body -> AttachmentsList(追加行)の順にフォーカスを送る
    const J_PRESSES_TO_ADD_ATTACHMENT_ROW: usize = J_PRESSES_TO_FIRST_JOURNAL_NOTES - 5;

    fn press_j_to_add_attachment_row(
        component: &mut IssueDetailComponent,
        dispatcher: &Rc<RefCell<Dispatcher>>,
    ) {
        for _ in 0..J_PRESSES_TO_ADD_ATTACHMENT_ROW {
            component.process_event(key_event(KeyCode::Char('j')), dispatcher.clone());
            component.update(dispatcher.clone(), dispatcher.borrow().store(), (80, 24));
        }
    }

    #[test]
    fn process_event_enter_on_add_attachment_row_requests_attachment_input_popup() {
        let dispatcher = dispatcher_with_issue_and_journals();
        let mut component = IssueDetailComponent::new(3);
        component.update(dispatcher.clone(), dispatcher.borrow().store(), (80, 24));
        press_j_to_add_attachment_row(&mut component, &dispatcher);

        let result = component.process_event(key_event(KeyCode::Enter), dispatcher.clone());

        assert_attachment_input_popup(result, 3);
    }

    #[test]
    fn process_event_during_attachment_upload_consumes_enter_and_ctrl_s() {
        let dispatcher = dispatcher_with_issue_and_journals();
        let mut component = IssueDetailComponent::new(3);
        component.update(dispatcher.clone(), dispatcher.borrow().store(), (80, 24));
        press_j_to_add_attachment_row(&mut component, &dispatcher);
        dispatcher
            .borrow_mut()
            .dispatch(crate::stores::AttachmentAction::StartUpload {
                issue_id: IssueId::new(3),
                filename: "a.png".to_string(),
            });
        dispatcher.borrow_mut().consume_action();
        component.update(dispatcher.clone(), dispatcher.borrow().store(), (80, 24));
        // 追加中の行が増えたため、追加行へ移る。
        component.process_event(key_event(KeyCode::Char('j')), dispatcher.clone());

        let enter = component.process_event(key_event(KeyCode::Enter), dispatcher.clone());
        let ctrl_s = component.process_event(ctrl_s_event(), dispatcher.clone());

        assert_handled(enter);
        assert_handled(ctrl_s);
    }

    #[test]
    fn long_subject_keeps_the_focused_property_on_a_short_screen() {
        const WIDTH: u16 = 40;
        const HEIGHT: u16 = 6;
        let dispatcher = dispatcher();
        let mut issue = crate::test_support::sample_parent_issue();
        issue.issue.subject = "long ".repeat(40);
        crate::test_support::dispatch_loaded_issue(&mut dispatcher.borrow_mut(), issue);
        let mut component = IssueDetailComponent::new(3);
        component.update(
            dispatcher.clone(),
            dispatcher.borrow().store(),
            (WIDTH, HEIGHT),
        );

        component.process_event(key_event(KeyCode::Char('j')), dispatcher.clone());
        component.update(
            dispatcher.clone(),
            dispatcher.borrow().store(),
            (WIDTH, HEIGHT),
        );

        // Headerは6行の半分を超えるので、本文と一緒にスクロールする。
        // Propertyの1行目(Author)を最下行に入れ、カーソルは値の先頭に乗る。
        let area = Rect::new(0, 0, WIDTH, HEIGHT);
        let store = dispatcher.borrow();
        let cursor = component.calc_cursor_position(store.store(), area);
        assert_eq!(cursor, Position::new(16, 5));
        let mut buffer = ratatui::buffer::Buffer::empty(area);
        ratatui::widgets::Widget::render(component.create_widget(store.store()), area, &mut buffer);
        let row: String = (0..WIDTH).map(|x| buffer[(x, cursor.y)].symbol()).collect();
        assert_eq!(row, "│ Author        (unknown)               ");
    }

    fn issue_with_custom_fields(field_count: u32) -> crate::entities::IssueAggregate {
        use crate::entities::IssueCustomValue;
        use crate::vos::CustomFieldId;

        let mut issue = crate::test_support::sample_parent_issue();
        issue.custom_values = (1..=field_count)
            .map(|id| IssueCustomValue::single(CustomFieldId::new(id), Some(format!("value{id}"))))
            .collect();
        issue
    }

    fn dispatcher_with_custom_fields(field_count: u32) -> Rc<RefCell<Dispatcher>> {
        let dispatcher = dispatcher();
        crate::test_support::dispatch_loaded_issue(
            &mut dispatcher.borrow_mut(),
            issue_with_custom_fields(field_count),
        );
        dispatcher
    }

    /// Issueを保存し、保存後の再取得でカスタムフィールドを`from`件から`to`件にする。
    fn upload_issue_changing_custom_fields(
        dispatcher: &Rc<RefCell<Dispatcher>>,
        from: u32,
        to: u32,
    ) {
        let mut d = dispatcher.borrow_mut();
        d.dispatch(IssueAction::UpdateDescription {
            id: IssueId::new(3),
            body: "saved body".to_string(),
        });
        d.consume_action();
        crate::test_support::dispatch_issue_upload_until_confirming(
            &mut d,
            issue_with_custom_fields(from),
        );
        d.dispatch(IssueAction::UploadSucceeded {
            issue: issue_with_custom_fields(to),
            children: vec![],
        });
        d.consume_action();
    }

    /// `keys`を順に押し、各キーの後のカーソル位置を返す。
    fn cursors_after_keys(
        component: &mut IssueDetailComponent,
        dispatcher: &Rc<RefCell<Dispatcher>>,
        keys: &str,
        (width, height): (u16, u16),
    ) -> Vec<Position> {
        keys.chars()
            .map(|key| {
                component.process_event(key_event(KeyCode::Char(key)), dispatcher.clone());
                component.update(
                    dispatcher.clone(),
                    dispatcher.borrow().store(),
                    (width, height),
                );
                component.calc_cursor_position(
                    dispatcher.borrow().store(),
                    Rect::new(0, 0, width, height),
                )
            })
            .collect()
    }

    /// 幅80で、Header -> Property(左カラム8行)の最下行の順にフォーカスを送るキー。
    const KEYS_TO_PROPERTY_BOTTOM: &str = "jjjjjjjj";

    #[test]
    fn j_and_k_move_between_property_custom_fields_and_body() {
        const SIZE: (u16, u16) = (80, 60);
        // Header 4行の下に、Property 8行 + 余白1行、カスタムフィールド、SectionHeader 3行、Bodyが並ぶ。
        // xは、値が縦線2桁 + ラベル14桁の16桁目、Bodyが縦線の字下げの2桁目。
        let property_bottom = Position::new(16, 11);
        for (field_count, keys, expected) in [
            // 3フィールドは左2行・右1行に分かれ、余白1行が続く。
            (
                3,
                "jjjkkk",
                vec![
                    Position::new(16, 13),
                    Position::new(16, 14),
                    Position::new(2, 19),
                    Position::new(16, 14),
                    Position::new(16, 13),
                    property_bottom,
                ],
            ),
            (0, "jk", vec![Position::new(2, 16), property_bottom]),
        ] {
            let dispatcher = dispatcher_with_custom_fields(field_count);
            let mut component = IssueDetailComponent::new(3);
            component.update(dispatcher.clone(), dispatcher.borrow().store(), SIZE);
            cursors_after_keys(&mut component, &dispatcher, KEYS_TO_PROPERTY_BOTTOM, SIZE);

            let cursors = cursors_after_keys(&mut component, &dispatcher, keys, SIZE);

            assert_eq!(cursors, expected, "{field_count} fields");
        }
    }

    #[test]
    fn refetch_changing_the_field_count_keeps_focus_on_an_existing_field_or_property() {
        const SIZE: (u16, u16) = (80, 60);
        for (field_count, expected, after_k) in [
            // 1フィールドだけ残ると、カスタムフィールドの1行目に寄せる。
            (1, Position::new(16, 13), Position::new(16, 11)),
            // すべてなくなると、Propertyの左カラムの最下行に移る。
            (0, Position::new(16, 11), Position::new(16, 10)),
        ] {
            let dispatcher = dispatcher_with_custom_fields(3);
            let mut component = IssueDetailComponent::new(3);
            component.update(dispatcher.clone(), dispatcher.borrow().store(), SIZE);
            cursors_after_keys(&mut component, &dispatcher, KEYS_TO_PROPERTY_BOTTOM, SIZE);
            cursors_after_keys(&mut component, &dispatcher, "jj", SIZE);

            upload_issue_changing_custom_fields(&dispatcher, 3, field_count);
            component.update(dispatcher.clone(), dispatcher.borrow().store(), SIZE);

            assert_eq!(
                component.calc_cursor_position(
                    dispatcher.borrow().store(),
                    Rect::new(0, 0, SIZE.0, SIZE.1)
                ),
                expected,
                "{field_count} fields remain"
            );
            assert_eq!(
                cursors_after_keys(&mut component, &dispatcher, "k", SIZE),
                [after_k],
                "{field_count} fields remain"
            );
        }
    }

    #[test]
    fn each_custom_field_scrolls_into_view_on_a_screen_shorter_than_the_block() {
        // 1カラムの幅。Header 4行を固定した残りの6行に、12フィールドは収まらない。
        const SIZE: (u16, u16) = (40, 10);
        let dispatcher = dispatcher_with_custom_fields(12);
        let mut component = IssueDetailComponent::new(3);
        component.update(dispatcher.clone(), dispatcher.borrow().store(), SIZE);
        // Header -> Property 15行の最下行
        cursors_after_keys(&mut component, &dispatcher, &"j".repeat(15), SIZE);

        for value in [
            "value1", "value2", "value3", "value4", "value5", "value6", "value7", "value8",
            "value9", "value10", "value11", "value12",
        ] {
            let cursor = cursors_after_keys(&mut component, &dispatcher, "j", SIZE)[0];

            let screen = render_issue_detail(&dispatcher, &component, SIZE.1);
            let from_cursor: String = screen
                .lines()
                .nth(usize::from(cursor.y))
                .unwrap()
                .chars()
                .skip(usize::from(cursor.x))
                .collect();
            assert_eq!(from_cursor.trim_end(), value, "{screen}");
        }
    }

    #[test]
    fn e_on_a_custom_field_requests_editing_the_focused_field() {
        use crate::components::SelectionTarget;
        use crate::entities::{CustomField, CustomFieldFormat, CustomFieldPossibleValue};
        use crate::vos::CustomFieldId;

        const SIZE: (u16, u16) = (80, 60);
        let dispatcher = dispatcher_with_custom_fields(3);
        dispatcher.borrow_mut().dispatch(Action::SyncCustomFields {
            custom_fields: vec![CustomField {
                id: CustomFieldId::new(2),
                name: "Severity".to_string(),
                format: CustomFieldFormat::List,
                multiple: false,
                is_required: false,
                possible_values: vec![CustomFieldPossibleValue {
                    value: "value2".to_string(),
                    label: "value2".to_string(),
                }],
            }],
        });
        dispatcher.borrow_mut().consume_action();
        let mut component = IssueDetailComponent::new(3);
        component.update(dispatcher.clone(), dispatcher.borrow().store(), SIZE);
        cursors_after_keys(&mut component, &dispatcher, KEYS_TO_PROPERTY_BOTTOM, SIZE);

        // 1件目は定義がなく、編集できない。
        cursors_after_keys(&mut component, &dispatcher, "j", SIZE);
        let undefined = component.process_event(key_event(KeyCode::Char('e')), dispatcher.clone());
        let Some(ComponentRequest::Toast(toast)) = undefined else {
            panic!("expected a toast, got {undefined:?}");
        };
        assert_eq!(
            toast,
            ToastRequest::CustomFieldNotEditable {
                field: "#1".to_string()
            }
        );

        cursors_after_keys(&mut component, &dispatcher, "j", SIZE);
        let result = component.process_event(key_event(KeyCode::Char('e')), dispatcher.clone());
        let Some(ComponentRequest::Popup(PopupRequest::SelectBox { target, .. })) = result else {
            panic!("expected a select box popup, got {result:?}");
        };
        assert_eq!(
            target,
            SelectionTarget::CustomField {
                issue_id: IssueId::new(3),
                id: CustomFieldId::new(2),
                name: "Severity".to_string(),
                candidates: vec!["value2".to_string()],
            }
        );
    }

    #[test]
    fn e_on_a_custom_field_during_issue_upload_returns_handled() {
        use crate::entities::{CustomField, CustomFieldFormat};
        use crate::vos::CustomFieldId;

        const SIZE: (u16, u16) = (80, 60);
        for format in [
            CustomFieldFormat::List,
            CustomFieldFormat::Date,
            CustomFieldFormat::Int,
            CustomFieldFormat::String,
        ] {
            let dispatcher = dispatcher_with_custom_fields(1);
            {
                let mut d = dispatcher.borrow_mut();
                d.dispatch(Action::SyncCustomFields {
                    custom_fields: vec![CustomField {
                        id: CustomFieldId::new(1),
                        name: "Field".to_string(),
                        format: format.clone(),
                        multiple: false,
                        is_required: false,
                        possible_values: vec![],
                    }],
                });
                d.consume_action();
                d.dispatch(IssueAction::UpdateDescription {
                    id: IssueId::new(3),
                    body: "edited body".to_string(),
                });
                d.consume_action();
                d.dispatch(IssueAction::StartUpload {
                    id: IssueId::new(3),
                });
                d.consume_action();
            }
            let mut component = IssueDetailComponent::new(3);
            component.update(dispatcher.clone(), dispatcher.borrow().store(), SIZE);
            cursors_after_keys(&mut component, &dispatcher, KEYS_TO_PROPERTY_BOTTOM, SIZE);
            cursors_after_keys(&mut component, &dispatcher, "j", SIZE);

            let result = component.process_event(key_event(KeyCode::Char('e')), dispatcher);

            assert!(
                matches!(result, Some(ComponentRequest::Handled)),
                "{format:?}: {result:?}"
            );
        }
    }

    /// 子もJournalもないIssue 2で、Header -> 親Issue -> Property(左カラム8行) -> Body(空の1行)
    /// -> AttachmentsList(追加行) -> ChildrenList(追加行)の順にフォーカスを送る
    const J_PRESSES_TO_CHILDLESS_ADD_CHILD_ROW: usize = 12;

    #[test]
    fn childless_issue_moves_through_add_child_row_to_create_journal_button_and_back() {
        let dispatcher = dispatcher();
        crate::test_support::dispatch_loaded_issue(
            &mut dispatcher.borrow_mut(),
            crate::test_support::sample_closed_child_issue(),
        );
        let mut component = IssueDetailComponent::new(2);
        component.update(dispatcher.clone(), dispatcher.borrow().store(), (80, 24));
        let mut press = |code: KeyCode| {
            let result = component.process_event(key_event(code), dispatcher.clone());
            component.update(dispatcher.clone(), dispatcher.borrow().store(), (80, 24));
            result
        };
        for _ in 0..J_PRESSES_TO_CHILDLESS_ADD_CHILD_ROW {
            press(KeyCode::Char('j'));
        }

        // Issue 2はプロジェクト1にある。子は親と同じプロジェクトに作る。
        assert_eq!(
            navigation_request(press(KeyCode::Enter)),
            NavigationRequest::NewIssue {
                project_id: ProjectId::new(1),
                parent_issue_id: Some(IssueId::new(2)),
            }
        );
        press(KeyCode::Char('j'));
        assert_eq!(
            editor_intent(press(KeyCode::Enter)),
            EditorIntent::CreateLocalJournal {
                issue_id: IssueId::new(2)
            }
        );
        press(KeyCode::Char('k'));
        press(KeyCode::Char('k'));
        assert_attachment_input_popup(press(KeyCode::Enter), 2);
    }

    /// Header -> Property(先頭行)の後、Propertyの行を`line`行下へ送る
    fn focus_property_line(
        component: &mut IssueDetailComponent,
        dispatcher: &Rc<RefCell<Dispatcher>>,
        line: usize,
    ) {
        component.update(dispatcher.clone(), dispatcher.borrow().store(), (80, 24));
        for _ in 0..=line {
            component.process_event(key_event(KeyCode::Char('j')), dispatcher.clone());
            component.update(dispatcher.clone(), dispatcher.borrow().store(), (80, 24));
        }
    }

    #[test]
    fn e_on_the_title_requests_nothing() {
        let dispatcher = dispatcher_with_issue_and_journals();
        let mut component = IssueDetailComponent::new(3);
        component.update(dispatcher.clone(), dispatcher.borrow().store(), (80, 24));

        let result = component.process_event(key_event(KeyCode::Char('e')), dispatcher.clone());

        assert!(result.is_none(), "{result:?}");
    }

    #[test]
    fn e_on_the_body_requests_editing_the_body_of_this_issue() {
        let dispatcher = dispatcher_with_issue_and_journals();
        let mut component = IssueDetailComponent::new(3);
        component.update(dispatcher.clone(), dispatcher.borrow().store(), (80, 24));
        // Headerから1回でPropertyへ、幅80では2カラムの左8行を抜けるのに8回。
        for _ in 0..9 {
            component.process_event(key_event(KeyCode::Char('j')), dispatcher.clone());
            component.update(dispatcher.clone(), dispatcher.borrow().store(), (80, 24));
        }

        let result = component.process_event(key_event(KeyCode::Char('e')), dispatcher.clone());

        assert!(matches!(
            editor_intent(result),
            EditorIntent::Edit {
                target: EditorTarget::IssueBody { id },
                ..
            } if id == IssueId::new(3)
        ));
    }

    /// Propertyのトラッカーの行。
    const TRACKER_LINE: usize = 4;
    /// Propertyの優先度の行。
    const PRIORITY_LINE: usize = 5;

    #[test]
    fn e_on_tracker_requests_a_select_box_on_the_current_tracker() {
        let dispatcher = dispatcher_with_issue_and_journals();
        let mut component = IssueDetailComponent::new(3);
        focus_property_line(&mut component, &dispatcher, TRACKER_LINE);

        let result = component.process_event(key_event(KeyCode::Char('e')), dispatcher.clone());

        let Some(ComponentRequest::Popup(PopupRequest::SelectBox {
            items,
            focused_index,
            include_none,
            target,
        })) = result
        else {
            panic!("expected a select box popup, got {result:?}");
        };
        assert_eq!(
            items,
            [
                (1, "Bug".to_string()),
                (2, "Feature".to_string()),
                (3, "Support".to_string()),
            ]
        );
        // sample_parent_issueのトラッカーはSupport。
        assert_eq!(focused_index, Some(2));
        assert!(!include_none);
        assert_eq!(
            target,
            crate::components::SelectionTarget::Issue {
                id: 3.into(),
                field: crate::components::IssueSelection::Tracker
            }
        );
    }

    #[test]
    fn e_on_the_priority_of_a_parent_issue_requests_a_toast_instead_of_a_popup() {
        let dispatcher = dispatcher_with_issue_and_journals();
        let mut component = IssueDetailComponent::new(3);
        focus_property_line(&mut component, &dispatcher, PRIORITY_LINE);

        let result = component.process_event(key_event(KeyCode::Char('e')), dispatcher.clone());

        let Some(ComponentRequest::Toast(toast)) = result else {
            panic!("expected a toast, got {result:?}");
        };
        assert_eq!(
            toast,
            ToastRequest::ComputedPropertyNotEditable {
                issue_id: IssueId::new(3),
                property: "Priority".to_string(),
            }
        );
    }

    /// 先頭のJournalを編集した後、Issueの保存の確認の取得でそのJournalが消え、退避された状態にする。
    fn dispatcher_with_deleted_first_journal() -> Rc<RefCell<Dispatcher>> {
        let dispatcher = dispatcher_with_issue_and_journals();
        edit_first_journal(&dispatcher);
        let issue_with = |journals| {
            let mut issue = crate::test_support::sample_parent_issue();
            issue.journals = journals;
            issue
        };
        {
            let mut d = dispatcher.borrow_mut();
            d.dispatch(IssueAction::UpdateDescription {
                id: IssueId::new(3),
                body: "saved body".to_string(),
            });
            d.consume_action();
            crate::test_support::dispatch_issue_upload_until_confirming(
                &mut d,
                issue_with(crate::test_support::sample_parent_issue_journals()),
            );
            let mut remaining = crate::test_support::sample_parent_issue_journals();
            remaining.retain(|journal| journal.id != JournalId::new(1));
            d.dispatch(IssueAction::UploadSucceeded {
                issue: issue_with(remaining),
                children: vec![],
            });
            d.consume_action();
        }
        dispatcher
    }

    #[test]
    fn d_on_a_deleted_journal_discards_it_without_requesting_anything_from_the_app() {
        let dispatcher = dispatcher_with_deleted_first_journal();
        assert_eq!(dispatcher.borrow().store().get_deleted_journals(3).len(), 1);
        let mut component = IssueDetailComponent::new(3);
        component.update(dispatcher.clone(), dispatcher.borrow().store(), (80, 24));
        // 末尾の作成ボタンまで送り、1つ戻ると最後のJournalである退避したJournalに着く。
        for code in std::iter::repeat_n(KeyCode::Char('j'), 200).chain([KeyCode::Char('k')]) {
            component.process_event(key_event(code), dispatcher.clone());
            component.update(dispatcher.clone(), dispatcher.borrow().store(), (80, 24));
        }

        let result = component.process_event(key_event(KeyCode::Char('d')), dispatcher.clone());

        assert_handled(result);
        dispatcher.borrow_mut().consume_action();
        assert!(
            dispatcher
                .borrow()
                .store()
                .get_deleted_journals(3)
                .is_empty()
        );
    }

    /// Journalへfocusし、`action`でStoreだけを変え、`update`前に`d`を押す。
    fn press_d_on_journal_changed_after_update(
        details: Vec<JournalDetail>,
        notes: &str,
        action: Option<JournalAction>,
    ) -> Option<ComponentRequest> {
        let dispatcher = dispatcher();
        let mut issue = crate::test_support::sample_parent_issue();
        issue.journals = vec![crate::entities::Journal {
            details,
            ..journal_with_notes(notes.to_string())
        }];
        crate::test_support::dispatch_loaded_issue(&mut dispatcher.borrow_mut(), issue);
        let mut component = IssueDetailComponent::new(3);
        component.update(dispatcher.clone(), dispatcher.borrow().store(), (80, 24));
        // 末尾の作成ボタンまで送り、1つ戻ると唯一のJournalに着く。
        for code in std::iter::repeat_n(KeyCode::Char('j'), 200).chain([KeyCode::Char('k')]) {
            component.process_event(key_event(code), dispatcher.clone());
            component.update(dispatcher.clone(), dispatcher.borrow().store(), (80, 24));
        }
        if let Some(action) = action {
            dispatcher.borrow_mut().dispatch(Action::Journal(action));
            dispatcher.borrow_mut().consume_action();
        }

        component.process_event(key_event(KeyCode::Char('d')), dispatcher)
    }

    fn status_change() -> Vec<JournalDetail> {
        vec![JournalDetail::Attr(JournalDetailAttr::StatusId {
            old: IssueStatusId::new(1),
            new: IssueStatusId::new(2),
        })]
    }

    fn edit_notes_action() -> JournalAction {
        JournalAction::EditRemoteNotes {
            issue_id: IssueId::new(3),
            journal_id: JournalId::new(1),
            notes: "edited notes".to_string(),
        }
    }

    #[test]
    fn d_on_a_remote_journal_opens_the_delete_popup_with_what_remains_and_what_is_lost() {
        for (case, details, notes, action, expected_has_details, expected_has_unsaved_edit) in [
            ("notes only", vec![], "notes", None, false, false),
            ("with details", status_change(), "notes", None, true, false),
            (
                "edited",
                vec![],
                "notes",
                Some(edit_notes_action()),
                false,
                true,
            ),
            (
                "edited from blank",
                status_change(),
                "",
                Some(edit_notes_action()),
                true,
                true,
            ),
        ] {
            let result = press_d_on_journal_changed_after_update(details, notes, action);

            let Some(ComponentRequest::Popup(PopupRequest::JournalDelete(target))) = result else {
                panic!("{case}: expected the delete popup, got {result:?}");
            };
            assert_eq!(
                target,
                JournalDeleteTarget::Remote {
                    issue_id: IssueId::new(3),
                    journal_id: JournalId::new(1),
                    has_details: expected_has_details,
                    has_unsaved_edit: expected_has_unsaved_edit,
                },
                "{case}"
            );
        }
    }

    #[test]
    fn d_on_a_remote_journal_with_blank_notes_is_only_consumed() {
        assert_handled(press_d_on_journal_changed_after_update(
            status_change(),
            " \n",
            None,
        ));
    }

    #[test]
    fn d_on_a_remote_journal_that_cannot_be_deleted_is_only_consumed() {
        assert_handled(press_d_on_journal_changed_after_update(
            vec![],
            "notes",
            Some(JournalAction::StartRemoteDeletion {
                issue_id: IssueId::new(3),
                journal_id: JournalId::new(1),
            }),
        ));
    }

    #[test]
    fn process_event_e_on_journals_list_notes_requests_editing_the_journal_notes() {
        let dispatcher = dispatcher_with_issue_and_journals();
        let mut component = IssueDetailComponent::new(3);
        component.update(dispatcher.clone(), dispatcher.borrow().store(), (80, 24));

        for _ in 0..J_PRESSES_TO_FIRST_JOURNAL_NOTES {
            component.process_event(key_event(KeyCode::Char('j')), dispatcher.clone());
            component.update(dispatcher.clone(), dispatcher.borrow().store(), (80, 24));
        }

        let result = component.process_event(key_event(KeyCode::Char('e')), dispatcher.clone());

        assert_eq!(
            editor_intent(result),
            EditorIntent::Edit {
                target: EditorTarget::RemoteJournal {
                    issue_id: IssueId::new(3),
                    journal_id: JournalId::new(1),
                },
                initial_text: String::new(),
            }
        );
    }
}

/// IssueDetailWidgetがブロック間に差し込むSectionHeaderの行数。
/// カーソル位置計算とrenderの積み上げを揃えるための定数。
const SECTION_HEADER_LINES: i32 = 3;

#[derive(PartialEq)]
enum FocusedComponent {
    Header,
    Property,
    CustomFields,
    Body,
    AttachmentsList,
    ChildrenList,
    JournalsList,
}

pub struct IssueDetailComponent {
    id: IssueId,
    header: HeaderComponent,
    property: PropertyComponent,
    custom_fields: CustomFieldsComponent,
    body: BodyComponent,
    attachments_list: AttachmentsListComponent,
    children_list: ChildrenListComponent,
    journals_list: JournalsListComponent,
    widget_state: IssueDetailWidgetState,
    /// 描画横幅(render時のフレーム描画領域のwidthと一致)
    width: u16,
    /// 描画縦幅(render時のフレーム描画領域のheightと一致)
    height: u16,
    focused_component: FocusedComponent,
}

impl IssueDetailComponent {
    pub fn new(issue_id: impl Into<IssueId>) -> Self {
        let issue_id = issue_id.into();
        let mut i = IssueDetailComponent {
            id: issue_id,
            header: HeaderComponent::new(issue_id),
            property: PropertyComponent::new(issue_id),
            custom_fields: CustomFieldsComponent::new(issue_id),
            body: BodyComponent::new(),
            attachments_list: AttachmentsListComponent::new(issue_id),
            children_list: ChildrenListComponent::new(issue_id),
            journals_list: JournalsListComponent::new(issue_id),
            widget_state: IssueDetailWidgetState::new(),
            // 初期化の直後のupdateに初期化を遅延する
            width: 0,
            height: 0,
            focused_component: FocusedComponent::Header,
        };
        i.header.focus_event(HeaderFocusEvent::Focused);
        i
    }

    /// 共通の入力イベントを同期的に処理する。updateとrenderがこの順で後続する
    pub fn process_event(
        &mut self,
        event: InputEvent,
        dispatcher: Rc<RefCell<Dispatcher>>,
    ) -> Option<ComponentRequest> {
        let InputEvent::Key(key) = event;
        match key.code {
            KeyCode::Char('s') if key.modifiers.is_control() => {
                // 同じIssueの保存中に重複したCtrl+Sをusecaseへ到達させないため、
                // 保存操作を統括するこのComponentで入力を正常なno-opとして消費する。
                let store = dispatcher.borrow();
                if matches!(
                    store.store().try_get_issue_state(self.id),
                    Some(IssueState::Uploading)
                ) || store.store().has_uploading_journal(self.id)
                    || store.store().try_get_attachment_upload(self.id).is_some()
                {
                    return Some(ComponentRequest::Handled);
                }
                drop(store);
                if self.focused_component == FocusedComponent::JournalsList {
                    let result = self.journals_list.process_event(event);
                    return match result {
                        Some(JournalsListEventProcessResult::SaveRequested { id }) => {
                            Some(self.remote_journal_save_request(id, &dispatcher))
                        }
                        Some(JournalsListEventProcessResult::SaveLocalJournalRequested) => {
                            Some(ComponentRequest::Usecase(
                                UsecaseRequest::StartLocalJournalUpload { issue_id: self.id },
                            ))
                        }
                        Some(JournalsListEventProcessResult::SaveDeletedJournalRequested {
                            original_id,
                        }) => Some(ComponentRequest::Usecase(
                            UsecaseRequest::StartDeletedJournalUpload {
                                issue_id: self.id,
                                original_id,
                            },
                        )),
                        Some(JournalsListEventProcessResult::Handled) => {
                            Some(ComponentRequest::Handled)
                        }
                        _ => None,
                    };
                }
                return Some(ComponentRequest::Usecase(
                    UsecaseRequest::StartIssueUpload { id: self.id },
                ));
            }
            _ => {}
        }

        // FIXME:
        // process_eventでComponentのprocess_event呼び出しからその結果に基づくフォーカス処理を行っているが、
        // Storeの更新契機で子componentからイベントが来る可能性を踏まえ、updateがフォーカス関連を含めたイベントを返すようにしたい
        // ActionとしてStoreに流すか？(直接の親子関係があるComponent同士のイベント受け渡しにStoreを使いたくないが)
        match self.focused_component {
            FocusedComponent::Header => {
                let result = self.header.process_event(event);
                match result {
                    Some(HeaderEventProcessResult::CursorLeavedFromBelow) => {
                        self.header.focus_event(HeaderFocusEvent::Unfocused);
                        self.focused_component = FocusedComponent::Property;
                        self.property
                            .focus_event(FieldGridFocusEvent::CursorEnteredFromAbove);
                        return Some(ComponentRequest::Handled);
                    }
                    Some(HeaderEventProcessResult::OpenIssueRequested { id }) => {
                        return Some(ComponentRequest::Navigation(NavigationRequest::OpenIssue {
                            id,
                        }));
                    }
                    // 詳細画面では題名を編集しない
                    Some(HeaderEventProcessResult::EditTitleRequested) => return None,
                    Some(HeaderEventProcessResult::Handled) => {
                        return Some(ComponentRequest::Handled);
                    }
                    None => {}
                }
            }
            FocusedComponent::Property => {
                let result = self.property.process_event(event, dispatcher.clone());
                match result {
                    Some(PropertyEventProcessResult::CursorLeavedFromAbove) => {
                        self.property.focus_event(FieldGridFocusEvent::Unfocused);
                        self.focused_component = FocusedComponent::Header;
                        self.header
                            .focus_event(HeaderFocusEvent::CursorEnteredFromBelow);
                        return Some(ComponentRequest::Handled);
                    }
                    Some(PropertyEventProcessResult::CursorLeavedFromBelow) => {
                        self.property.focus_event(FieldGridFocusEvent::Unfocused);
                        self.focus_custom_fields_or(
                            FieldGridFocusEvent::CursorEnteredFromAbove,
                            Self::focus_body_from_above,
                        );
                        return Some(ComponentRequest::Handled);
                    }
                    Some(PropertyEventProcessResult::ComputedPropertyNotEditable { property }) => {
                        return Some(ComponentRequest::Toast(
                            ToastRequest::ComputedPropertyNotEditable {
                                issue_id: self.id,
                                property: property.label(),
                            },
                        ));
                    }
                    Some(PropertyEventProcessResult::Handled) => {
                        return Some(ComponentRequest::Handled);
                    }
                    Some(PropertyEventProcessResult::EditRequested(row)) => {
                        return property_popup_request(row, self.id, &dispatcher)
                            .map(ComponentRequest::Popup);
                    }
                    None => {}
                }
            }
            FocusedComponent::CustomFields => {
                let result = self.custom_fields.process_event(event);
                match result {
                    Some(FieldGridEventProcessResult::CursorLeavedFromAbove) => {
                        self.custom_fields
                            .focus_event(FieldGridFocusEvent::Unfocused);
                        self.focus_property_from_below();
                        return Some(ComponentRequest::Handled);
                    }
                    Some(FieldGridEventProcessResult::CursorLeavedFromBelow) => {
                        self.custom_fields
                            .focus_event(FieldGridFocusEvent::Unfocused);
                        self.focus_body_from_above();
                        return Some(ComponentRequest::Handled);
                    }
                    Some(FieldGridEventProcessResult::EditRequested(index)) => {
                        // 保存中のIssueに値を積むと、Storeが不正な遷移としてpanicする。
                        if matches!(
                            dispatcher.borrow().store().try_get_issue_state(self.id),
                            Some(IssueState::Uploading)
                        ) {
                            return Some(ComponentRequest::Handled);
                        }
                        return custom_field_edit_request(index, self.id, &dispatcher);
                    }
                    Some(FieldGridEventProcessResult::Handled) => {
                        return Some(ComponentRequest::Handled);
                    }
                    None => {}
                }
            }
            FocusedComponent::Body => {
                // FIXME: widthの受け渡し方、StoreにIssueDetailCompnent用の子Storeを作成？
                let result = self.body.process_event(event);
                match result {
                    Some(BodyEventProcessResult::CursorLeavedFromAbove) => {
                        self.body.focus_event(BodyFocusEvent::Unfocused);
                        self.focus_custom_fields_or(
                            FieldGridFocusEvent::CursorEnteredFromBelow,
                            Self::focus_property_from_below,
                        );
                        return Some(ComponentRequest::Handled);
                    }
                    Some(BodyEventProcessResult::CursorLeavedFromBelow) => {
                        self.body.focus_event(BodyFocusEvent::Unfocused);
                        self.focused_component = FocusedComponent::AttachmentsList;
                        self.attachments_list
                            .focus_event(AttachmentsListFocusEvent::CursorEnteredFromAbove);
                        return Some(ComponentRequest::Handled);
                    }
                    Some(BodyEventProcessResult::EditRequested { body }) => {
                        return Some(ComponentRequest::Editor(EditorIntent::Edit {
                            target: EditorTarget::IssueBody { id: self.id },
                            initial_text: body,
                        }));
                    }
                    Some(BodyEventProcessResult::Handled) => {
                        return Some(ComponentRequest::Handled);
                    }
                    None => {}
                }
            }
            FocusedComponent::AttachmentsList => {
                let result = self.attachments_list.process_event(&event);
                match result {
                    Some(AttachmentsListEventProcessResult::CursorLeavedFromAbove) => {
                        self.attachments_list
                            .focus_event(AttachmentsListFocusEvent::Unfocused);
                        self.focused_component = FocusedComponent::Body;
                        self.body
                            .focus_event(BodyFocusEvent::CursorEnteredFromBelow);
                        return Some(ComponentRequest::Handled);
                    }
                    Some(AttachmentsListEventProcessResult::CursorLeavedFromBelow) => {
                        self.attachments_list
                            .focus_event(AttachmentsListFocusEvent::Unfocused);
                        self.focused_component = FocusedComponent::ChildrenList;
                        self.children_list
                            .focus_event(ChildrenListFocusEvent::CursorEnteredFromAbove);
                        return Some(ComponentRequest::Handled);
                    }
                    Some(AttachmentsListEventProcessResult::AddRequested) => {
                        // 保存中は追加行が無効なので、押下を消費するだけにする
                        if !self.attachments_list.can_add(dispatcher.borrow().store()) {
                            return Some(ComponentRequest::Handled);
                        }
                        return Some(ComponentRequest::Popup(PopupRequest::AttachmentInput {
                            issue_id: self.id,
                        }));
                    }
                    Some(AttachmentsListEventProcessResult::Handled) => {
                        return Some(ComponentRequest::Handled);
                    }
                    None => {}
                }
            }
            FocusedComponent::ChildrenList => {
                let result = self.children_list.process_event(&event);
                match result {
                    Some(ChildrenListEventProcessResult::CursorLeavedFromAbove) => {
                        self.children_list
                            .focus_event(ChildrenListFocusEvent::Unfocused);
                        self.focused_component = FocusedComponent::AttachmentsList;
                        self.attachments_list
                            .focus_event(AttachmentsListFocusEvent::CursorEnteredFromBelow);
                        return Some(ComponentRequest::Handled);
                    }
                    Some(ChildrenListEventProcessResult::CursorLeavedFromBelow) => {
                        self.children_list
                            .focus_event(ChildrenListFocusEvent::Unfocused);
                        self.focused_component = FocusedComponent::JournalsList;
                        self.journals_list
                            .focus_event(JournalsListFocusEvent::CursorEnteredFromAbove);
                        return Some(ComponentRequest::Handled);
                    }
                    Some(ChildrenListEventProcessResult::OpenRequested { id }) => {
                        return Some(ComponentRequest::Navigation(NavigationRequest::OpenIssue {
                            id,
                        }));
                    }
                    Some(ChildrenListEventProcessResult::CreateRequested) => {
                        // 子は親と同じプロジェクトに作る。
                        let project_id = dispatcher
                            .borrow()
                            .store()
                            .get_issue(self.id)
                            .0
                            .project_id();
                        return Some(ComponentRequest::Navigation(NavigationRequest::NewIssue {
                            project_id,
                            parent_issue_id: Some(self.id),
                        }));
                    }
                    Some(ChildrenListEventProcessResult::Handled) => {
                        return Some(ComponentRequest::Handled);
                    }
                    None => {}
                }
            }
            FocusedComponent::JournalsList => {
                let result = self.journals_list.process_event(event);
                match result {
                    Some(JournalsListEventProcessResult::CursorLeavedFromBelow) => {
                        return Some(ComponentRequest::Handled);
                    }
                    Some(JournalsListEventProcessResult::CursorLeavedFromAbove) => {
                        self.journals_list
                            .focus_event(JournalsListFocusEvent::Unfocused);
                        self.focused_component = FocusedComponent::ChildrenList;
                        self.children_list
                            .focus_event(ChildrenListFocusEvent::CursorEnteredFromBelow);
                        return Some(ComponentRequest::Handled);
                    }
                    Some(JournalsListEventProcessResult::EditRequested { id, notes }) => {
                        return Some(ComponentRequest::Editor(EditorIntent::Edit {
                            target: EditorTarget::RemoteJournal {
                                issue_id: self.id,
                                journal_id: id,
                            },
                            initial_text: notes,
                        }));
                    }
                    Some(JournalsListEventProcessResult::EditLocalJournalRequested { notes }) => {
                        return Some(ComponentRequest::Editor(EditorIntent::Edit {
                            target: EditorTarget::LocalJournal { issue_id: self.id },
                            initial_text: notes,
                        }));
                    }
                    Some(JournalsListEventProcessResult::CreateLocalJournalRequested) => {
                        return Some(ComponentRequest::Editor(EditorIntent::CreateLocalJournal {
                            issue_id: self.id,
                        }));
                    }
                    Some(JournalsListEventProcessResult::SaveRequested { id }) => {
                        return Some(self.remote_journal_save_request(id, &dispatcher));
                    }
                    Some(JournalsListEventProcessResult::DeleteRequested { id }) => {
                        return Some(
                            self.remote_journal_delete_request(id, dispatcher.borrow().store()),
                        );
                    }
                    // Local Journal側が保存可能な状態でだけ要求を返すため、ここでは状態を再検査しない。
                    Some(JournalsListEventProcessResult::SaveLocalJournalRequested) => {
                        return Some(ComponentRequest::Usecase(
                            UsecaseRequest::StartLocalJournalUpload { issue_id: self.id },
                        ));
                    }
                    Some(JournalsListEventProcessResult::DiscardLocalJournalRequested) => {
                        return Some(ComponentRequest::Popup(PopupRequest::JournalDelete(
                            JournalDeleteTarget::Local { issue_id: self.id },
                        )));
                    }
                    Some(JournalsListEventProcessResult::Handled) => {
                        return Some(ComponentRequest::Handled);
                    }
                    Some(JournalsListEventProcessResult::EditDeletedJournalRequested {
                        original_id,
                        notes,
                    }) => {
                        return Some(ComponentRequest::Editor(EditorIntent::Edit {
                            target: EditorTarget::DeletedJournal {
                                issue_id: self.id,
                                original_id,
                            },
                            initial_text: notes,
                        }));
                    }
                    // 退避したJournal側が投稿可能な状態でだけ要求を返すため、ここでは状態を再検査しない。
                    Some(JournalsListEventProcessResult::SaveDeletedJournalRequested {
                        original_id,
                    }) => {
                        return Some(ComponentRequest::Usecase(
                            UsecaseRequest::StartDeletedJournalUpload {
                                issue_id: self.id,
                                original_id,
                            },
                        ));
                    }
                    Some(JournalsListEventProcessResult::DiscardDeletedJournalRequested {
                        original_id,
                    }) => {
                        dispatcher.borrow_mut().dispatch(Action::Journal(
                            JournalAction::DiscardDeleted {
                                issue_id: self.id,
                                original_id,
                            },
                        ));
                        return Some(ComponentRequest::Handled);
                    }
                    None => {}
                }
            }
        }
        None
    }

    /// カスタムフィールドがなければ、代わりに`focus_next`でその先のブロックへfocusを移す。
    fn focus_custom_fields_or(&mut self, event: FieldGridFocusEvent, focus_next: fn(&mut Self)) {
        if self.custom_fields.has_fields() {
            self.focused_component = FocusedComponent::CustomFields;
            self.custom_fields.focus_event(event);
        } else {
            focus_next(self);
        }
    }

    fn focus_property_from_below(&mut self) {
        self.focused_component = FocusedComponent::Property;
        self.property
            .focus_event(FieldGridFocusEvent::CursorEnteredFromBelow);
    }

    fn focus_body_from_above(&mut self) {
        self.focused_component = FocusedComponent::Body;
        self.body
            .focus_event(BodyFocusEvent::CursorEnteredFromAbove);
    }

    /// 編集済みのRemote Journalだけ保存を要求し、それ以外の状態では保存キーを消費するだけにする。
    ///
    /// Journalの子Componentは最後の`update`で見た状態で判定するため、Storeの今の状態で確かめ直す。
    fn remote_journal_save_request(
        &self,
        journal_id: JournalId,
        dispatcher: &Rc<RefCell<Dispatcher>>,
    ) -> ComponentRequest {
        let is_edited = matches!(
            dispatcher
                .borrow()
                .store()
                .get_remote_journal(self.id, journal_id)
                .state,
            RemoteJournalState::Edited { .. }
        );
        if is_edited {
            ComponentRequest::Usecase(UsecaseRequest::StartRemoteJournalUpload {
                issue_id: self.id,
                journal_id,
            })
        } else {
            ComponentRequest::Handled
        }
    }

    /// 削除できないJournalと、消すnotesも編集もないJournalでは、キーを消費するだけにする。
    fn remote_journal_delete_request(
        &self,
        journal_id: JournalId,
        store: &Store,
    ) -> ComponentRequest {
        if !store.can_delete_remote_journal(self.id, journal_id) {
            return ComponentRequest::Handled;
        }
        let entry = store.get_remote_journal(self.id, journal_id);
        let has_unsaved_edit = matches!(entry.state, RemoteJournalState::Edited { .. });
        if entry.journal.notes.trim().is_empty() && !has_unsaved_edit {
            return ComponentRequest::Handled;
        }
        ComponentRequest::Popup(PopupRequest::JournalDelete(JournalDeleteTarget::Remote {
            issue_id: self.id,
            journal_id,
            has_details: !entry.journal.details.is_empty(),
            has_unsaved_edit,
        }))
    }

    /// Storeの更新を取得しComponentの状態を更新する。renderが後続する。
    pub fn update(&mut self, _: Rc<RefCell<Dispatcher>>, store: &Store, frame_size: (u16, u16)) {
        let previous_cursor_y = self.calc_cursor_global_position(store).y;
        (self.width, self.height) = frame_size;
        let (issue, _) = store.get_issue(self.id);
        self.header.update(store, self.width);
        self.property.update(self.width);
        self.custom_fields.update(store, self.width);
        if self.focused_component == FocusedComponent::CustomFields
            && !self.custom_fields.has_fields()
        {
            self.focus_property_from_below();
        }
        self.body.update(
            issue.description(),
            self.width,
            &MarkdownImages::new(store, issue.attachments()),
        );
        self.attachments_list.update(store);
        self.children_list.update(store);

        let entries = store.get_remote_journals(self.id);
        self.journals_list.update_with_images(
            &entries,
            store.get_deleted_journals(self.id),
            store.try_get_local_journal(self.id),
            self.width,
            &MarkdownImages::new(store, issue.attachments()),
        );

        let cursor = self.calc_cursor_global_position(store);
        let header_height = self.header.line_count(store, self.width);
        self.widget_state.follow_content_shift(
            previous_cursor_y,
            cursor.y,
            self.height,
            header_height,
        );
        self.widget_state.update(cursor, self.height, header_height);
    }

    pub fn create_widget<'a>(&'a self, store: &'a Store) -> IssueDetailWidget<'a> {
        IssueDetailWidget {
            header: self.header.create_widget(store),
            property: self.property.create_widget(store),
            custom_fields: self.custom_fields.create_widget(store),
            body: self.body.create_widget(),
            attachments_list: self.attachments_list.create_widget(store),
            children_list: self.children_list.create_widget(store),
            journals_list: self.journals_list.create_widget(store),
            state: &self.widget_state,
        }
    }

    pub fn calc_cursor_position(&self, store: &Store, frame_area: Rect) -> Position {
        let header_height = self.header.line_count(store, frame_area.width);
        self.widget_state.calc_cursor_area_position(
            self.calc_cursor_global_position(store),
            frame_area,
            header_height,
        )
    }

    /// IssueDetailComponentの全体を含む仮想バッファから見たカーソル位置を計算する(HeaderWidget含)
    /// render時にクライアント座標への変換とFrame描画位置への加算を行うこと
    fn calc_cursor_global_position(&self, store: &Store) -> Position {
        let mut offset = Offset::default();

        if self.focused_component == FocusedComponent::Header {
            return self.header.get_cursor_position() + offset;
        }
        offset.y += self.header.line_count(store, self.width) as i32;

        if self.focused_component == FocusedComponent::Property {
            return self.property.get_cursor_position(self.width) + offset;
        }
        offset.y += self.property.line_count(store, self.width) as i32;

        if self.focused_component == FocusedComponent::CustomFields {
            return self.custom_fields.get_cursor_position(self.width) + offset;
        }
        offset.y += self.custom_fields.line_count(store, self.width) as i32 + SECTION_HEADER_LINES;

        if self.focused_component == FocusedComponent::Body {
            return self.body.get_cursor_position() + offset;
        }
        offset.y += self.body.line_count(self.width) as i32 + 1;

        if self.focused_component == FocusedComponent::AttachmentsList {
            return self.attachments_list.get_cursor_position() + offset;
        }
        offset.y += self.attachments_list.line_count(store) as i32;

        if self.focused_component == FocusedComponent::ChildrenList {
            return self.children_list.get_cursor_position() + offset;
        }
        offset.y += self.children_list.line_count(store) as i32 + SECTION_HEADER_LINES;

        if self.focused_component == FocusedComponent::JournalsList {
            return self.journals_list.get_cursor_position(self.width) + offset;
        }
        Position { x: 0, y: 0 }
    }
}
