use std::cell::RefCell;
use std::rc::Rc;

use ratatui::Frame;
use ratatui::layout::{Offset, Position, Rect};
use ratatui::widgets::Widget;

use crate::platform::input::{InputEvent, KeyCode};
use crate::stores::{Dispatcher, IssueState, Store};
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
use super::custom_fields::CustomFieldsComponent;
use super::header::EventProcessResult as HeaderEventProcessResult;
use super::header::FocusEvent as HeaderFocusEvent;
use super::header::HeaderComponent;
use super::journals_list::EventProcessResult as JournalsListEventProcessResult;
use super::journals_list::FocusEvent as JournalsListFocusEvent;
use super::journals_list::JournalsListComponent;
use super::markdown_view::MarkdownImages;
use super::property::EventProcessResult as PropertyEventProcessResult;
use super::property::FocusEvent as PropertyFocusTransitionEvent;
use super::property::PropertyComponent;
use super::{IssueDetailWidget, IssueDetailWidgetState};

#[derive(Debug, PartialEq, Eq)]
pub enum EventProcessResult {
    EditIssueBodyRequested {
        id: IssueId,
        body: String,
    },
    EditJournalRequested {
        issue_id: IssueId,
        id: JournalId,
        notes: String,
    },
    EditLocalJournalRequested {
        issue_id: IssueId,
        notes: String,
    },
    CreateLocalJournalRequested {
        issue_id: IssueId,
    },
    AddAttachmentRequested {
        issue_id: IssueId,
    },
    SaveLocalJournalRequested {
        issue_id: IssueId,
    },
    EditDeletedJournalRequested {
        issue_id: IssueId,
        original_id: JournalId,
        notes: String,
    },
    SaveDeletedJournalRequested {
        issue_id: IssueId,
        original_id: JournalId,
    },
    DiscardDeletedJournalRequested {
        issue_id: IssueId,
        original_id: JournalId,
    },
    OpenIssueRequested {
        id: IssueId,
    },
    CreateChildRequested {
        parent_id: IssueId,
    },
    OpenIssueStatusPopup,
    OpenTrackerPopup,
    OpenPriorityPopup,
    OpenProjectPopup,
    OpenAssignedToPopup,
    OpenTargetVersionPopup,
    OpenStartDatePopup,
    OpenDueDatePopup,
    OpenDoneRatioPopup,
    OpenEstimatedHoursPopup,
    OpenSpentTimeInputPopup,
    OpenCategoryPopup,
    StartIssueUpload,
    ComputedPropertyNotEditable {
        issue_id: IssueId,
        property: &'static str,
    },
    SaveRequested {
        issue_id: IssueId,
        id: JournalId,
    },
    Handled,
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::platform::input::{InputEvent, KeyCode, KeyEvent, KeyModifiers};
    use crate::stores::IssueAction;

    fn key_event(code: KeyCode) -> InputEvent {
        InputEvent::Key(KeyEvent::new(code, KeyModifiers::none()))
    }

    fn ctrl_s_event() -> InputEvent {
        InputEvent::Key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::control()))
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

        assert_eq!(result, Some(EventProcessResult::Handled));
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
            while d.consume_actinos_len() > 0 {
                d.consume_action();
            }
        }
        dispatcher
    }

    #[test]
    fn process_event_ctrl_s_on_edited_journals_list_notes_returns_save_requested() {
        let dispatcher = dispatcher_with_issue_and_journals();
        let mut component = IssueDetailComponent::new(3);
        component.update(dispatcher.clone(), dispatcher.borrow().store(), (80, 24));
        edit_first_journal(&dispatcher);
        component.update(dispatcher.clone(), dispatcher.borrow().store(), (80, 24));

        for _ in 0..J_PRESSES_TO_FIRST_JOURNAL_NOTES {
            component.process_event(key_event(KeyCode::Char('j')), dispatcher.clone());
            component.update(dispatcher.clone(), dispatcher.borrow().store(), (80, 24));
        }

        let result = component.process_event(ctrl_s_event(), dispatcher.clone());

        match result {
            Some(EventProcessResult::SaveRequested { issue_id, id }) => {
                assert_eq!(issue_id, IssueId::new(3));
                assert_eq!(id, JournalId::new(1));
            }
            _ => panic!("expected save request"),
        }
    }

    #[test]
    fn process_event_ctrl_s_on_local_journal_notes_returns_save_local_journal_requested() {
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

        let result = component.process_event(ctrl_s_event(), dispatcher.clone());

        match result {
            Some(EventProcessResult::SaveLocalJournalRequested { issue_id }) => {
                assert_eq!(issue_id, IssueId::new(3));
            }
            _ => panic!("expected save local journal request"),
        }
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

        assert!(matches!(result, Some(EventProcessResult::Handled)));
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

        assert!(matches!(result, Some(EventProcessResult::Handled)));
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

        assert!(matches!(result, Some(EventProcessResult::Handled)));
    }

    #[test]
    fn process_event_ctrl_s_on_header_returns_start_issue_upload() {
        let dispatcher = dispatcher_with_issue_and_journals();
        let mut component = IssueDetailComponent::new(3);

        let result = component.process_event(ctrl_s_event(), dispatcher.clone());

        assert!(matches!(result, Some(EventProcessResult::StartIssueUpload)));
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
    fn process_event_enter_on_add_attachment_row_returns_add_attachment_requested() {
        let dispatcher = dispatcher_with_issue_and_journals();
        let mut component = IssueDetailComponent::new(3);
        component.update(dispatcher.clone(), dispatcher.borrow().store(), (80, 24));
        press_j_to_add_attachment_row(&mut component, &dispatcher);

        let result = component.process_event(key_event(KeyCode::Enter), dispatcher.clone());

        assert_eq!(
            result,
            Some(EventProcessResult::AddAttachmentRequested {
                issue_id: IssueId::new(3)
            })
        );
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

        assert_eq!(enter, Some(EventProcessResult::Handled));
        assert_eq!(ctrl_s, Some(EventProcessResult::Handled));
    }

    /// Header -> Property(2カラム時の左カラム8行) -> Bodyの順にフォーカスを送る
    const J_PRESSES_TO_BODY: usize = 9;

    #[test]
    fn cursor_moving_down_from_property_skips_custom_fields_into_body() {
        use crate::entities::{CustomValue, IssueCustomValue};
        use crate::vos::CustomFieldId;

        let dispatcher = dispatcher();
        let mut issue = crate::test_support::sample_parent_issue();
        issue.custom_values = [1, 2, 3]
            .map(|id| IssueCustomValue {
                id: CustomFieldId::new(id),
                value: CustomValue::Single("value".to_string()),
            })
            .into();
        crate::test_support::dispatch_loaded_issue(&mut dispatcher.borrow_mut(), issue);
        let mut component = IssueDetailComponent::new(3);
        component.update(dispatcher.clone(), dispatcher.borrow().store(), (80, 60));

        for _ in 0..J_PRESSES_TO_BODY {
            component.process_event(key_event(KeyCode::Char('j')), dispatcher.clone());
            component.update(dispatcher.clone(), dispatcher.borrow().store(), (80, 60));
        }

        // Header 4行 + Property 9行 + カスタムフィールド3行（3フィールドを2行に畳み、余白1行）
        // + SectionHeader 3行の次の行が、Bodyの先頭。xは縦線の字下げ分。
        assert_eq!(
            component.calc_cursor_position(dispatcher.borrow().store(), Rect::new(0, 0, 80, 60)),
            Position::new(2, 19)
        );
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

        assert_eq!(
            press(KeyCode::Enter),
            Some(EventProcessResult::CreateChildRequested {
                parent_id: IssueId::new(2)
            })
        );
        press(KeyCode::Char('j'));
        assert_eq!(
            press(KeyCode::Enter),
            Some(EventProcessResult::CreateLocalJournalRequested {
                issue_id: IssueId::new(2)
            })
        );
        press(KeyCode::Char('k'));
        press(KeyCode::Char('k'));
        assert_eq!(
            press(KeyCode::Enter),
            Some(EventProcessResult::AddAttachmentRequested {
                issue_id: IssueId::new(2)
            })
        );
    }

    #[test]
    fn process_event_e_on_journals_list_notes_returns_edit_journal_requested() {
        let dispatcher = dispatcher_with_issue_and_journals();
        let mut component = IssueDetailComponent::new(3);
        component.update(dispatcher.clone(), dispatcher.borrow().store(), (80, 24));

        for _ in 0..J_PRESSES_TO_FIRST_JOURNAL_NOTES {
            component.process_event(key_event(KeyCode::Char('j')), dispatcher.clone());
            component.update(dispatcher.clone(), dispatcher.borrow().store(), (80, 24));
        }

        let result = component.process_event(key_event(KeyCode::Char('e')), dispatcher.clone());

        match result {
            Some(EventProcessResult::EditJournalRequested {
                issue_id,
                id,
                notes,
            }) => {
                assert_eq!(issue_id, IssueId::new(3));
                assert_eq!(id, JournalId::new(1));
                assert_eq!(notes, "");
            }
            _ => panic!("expected edit journal request"),
        }
    }
}

/// IssueDetailWidgetがブロック間に差し込むSectionHeaderの行数。
/// カーソル位置計算とrenderの積み上げを揃えるための定数。
const SECTION_HEADER_LINES: i32 = 3;

#[derive(PartialEq)]
enum FocusedComponent {
    Header,
    Property,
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
            body: BodyComponent::new(issue_id),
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
    ) -> Option<EventProcessResult> {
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
                    return Some(EventProcessResult::Handled);
                }
                drop(store);
                if self.focused_component == FocusedComponent::JournalsList {
                    let result = self.journals_list.process_event(event);
                    return match result {
                        Some(JournalsListEventProcessResult::SaveRequested { id }) => {
                            Some(EventProcessResult::SaveRequested {
                                issue_id: self.id,
                                id,
                            })
                        }
                        Some(JournalsListEventProcessResult::SaveLocalJournalRequested) => {
                            Some(EventProcessResult::SaveLocalJournalRequested {
                                issue_id: self.id,
                            })
                        }
                        Some(JournalsListEventProcessResult::SaveDeletedJournalRequested {
                            original_id,
                        }) => Some(EventProcessResult::SaveDeletedJournalRequested {
                            issue_id: self.id,
                            original_id,
                        }),
                        Some(JournalsListEventProcessResult::Handled) => {
                            Some(EventProcessResult::Handled)
                        }
                        _ => None,
                    };
                }
                return Some(EventProcessResult::StartIssueUpload);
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
                            .focus_event(PropertyFocusTransitionEvent::CursorEnteredFromAbove);
                        return Some(EventProcessResult::Handled);
                    }
                    Some(HeaderEventProcessResult::OpenIssueRequested { id }) => {
                        return Some(EventProcessResult::OpenIssueRequested { id });
                    }
                    Some(HeaderEventProcessResult::Handled) => {
                        return Some(EventProcessResult::Handled);
                    }
                    None => {}
                }
            }
            FocusedComponent::Property => {
                let result = self.property.process_event(event, dispatcher.clone());
                match result {
                    Some(PropertyEventProcessResult::CursorLeavedFromAbove) => {
                        self.property
                            .focus_event(PropertyFocusTransitionEvent::Unfocused);
                        self.focused_component = FocusedComponent::Header;
                        self.header
                            .focus_event(HeaderFocusEvent::CursorEnteredFromBelow);
                        return Some(EventProcessResult::Handled);
                    }
                    Some(PropertyEventProcessResult::CursorLeavedFromBelow) => {
                        self.property
                            .focus_event(PropertyFocusTransitionEvent::Unfocused);
                        self.focused_component = FocusedComponent::Body;
                        self.body
                            .focus_event(BodyFocusEvent::CursorEnteredFromAbove { x: 0 });
                        return Some(EventProcessResult::Handled);
                    }
                    Some(PropertyEventProcessResult::OpenIssueStatusPopup) => {
                        return Some(EventProcessResult::OpenIssueStatusPopup);
                    }
                    Some(PropertyEventProcessResult::OpenTrackerPopup) => {
                        return Some(EventProcessResult::OpenTrackerPopup);
                    }
                    Some(PropertyEventProcessResult::OpenPriorityPopup) => {
                        return Some(EventProcessResult::OpenPriorityPopup);
                    }
                    Some(PropertyEventProcessResult::OpenProjectPopup) => {
                        return Some(EventProcessResult::OpenProjectPopup);
                    }
                    Some(PropertyEventProcessResult::OpenAssignedToPopup) => {
                        return Some(EventProcessResult::OpenAssignedToPopup);
                    }
                    Some(PropertyEventProcessResult::OpenTargetVersionPopup) => {
                        return Some(EventProcessResult::OpenTargetVersionPopup);
                    }
                    Some(PropertyEventProcessResult::OpenStartDatePopup) => {
                        return Some(EventProcessResult::OpenStartDatePopup);
                    }
                    Some(PropertyEventProcessResult::OpenDueDatePopup) => {
                        return Some(EventProcessResult::OpenDueDatePopup);
                    }
                    Some(PropertyEventProcessResult::OpenDoneRatioPopup) => {
                        return Some(EventProcessResult::OpenDoneRatioPopup);
                    }
                    Some(PropertyEventProcessResult::OpenEstimatedHoursPopup) => {
                        return Some(EventProcessResult::OpenEstimatedHoursPopup);
                    }
                    Some(PropertyEventProcessResult::OpenSpentTimeInputPopup) => {
                        return Some(EventProcessResult::OpenSpentTimeInputPopup);
                    }
                    Some(PropertyEventProcessResult::OpenCategoryPopup) => {
                        return Some(EventProcessResult::OpenCategoryPopup);
                    }
                    Some(PropertyEventProcessResult::ComputedPropertyNotEditable { property }) => {
                        return Some(EventProcessResult::ComputedPropertyNotEditable {
                            issue_id: self.id,
                            property,
                        });
                    }
                    Some(PropertyEventProcessResult::Handled) => {
                        return Some(EventProcessResult::Handled);
                    }
                    None => {}
                }
            }
            FocusedComponent::Body => {
                // FIXME: widthの受け渡し方、StoreにIssueDetailCompnent用の子Storeを作成？
                let result = self.body.process_event(event);
                match result {
                    Some(BodyEventProcessResult::CursorLeavedFromAbove { .. }) => {
                        self.body.focus_event(BodyFocusEvent::Unfocused);
                        self.focused_component = FocusedComponent::Property;
                        self.property
                            .focus_event(PropertyFocusTransitionEvent::CursorEnteredFromBelow);
                        return Some(EventProcessResult::Handled);
                    }
                    Some(BodyEventProcessResult::CursorLeavedFromBelow { .. }) => {
                        self.body.focus_event(BodyFocusEvent::Unfocused);
                        self.focused_component = FocusedComponent::AttachmentsList;
                        self.attachments_list
                            .focus_event(AttachmentsListFocusEvent::CursorEnteredFromAbove);
                        return Some(EventProcessResult::Handled);
                    }
                    Some(BodyEventProcessResult::EditRequested { id, body }) => {
                        return Some(EventProcessResult::EditIssueBodyRequested { id, body });
                    }
                    Some(BodyEventProcessResult::Handled) => {
                        return Some(EventProcessResult::Handled);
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
                            .focus_event(BodyFocusEvent::CursorEnteredFromBelow { x: 0 });
                        return Some(EventProcessResult::Handled);
                    }
                    Some(AttachmentsListEventProcessResult::CursorLeavedFromBelow) => {
                        self.attachments_list
                            .focus_event(AttachmentsListFocusEvent::Unfocused);
                        self.focused_component = FocusedComponent::ChildrenList;
                        self.children_list
                            .focus_event(ChildrenListFocusEvent::CursorEnteredFromAbove);
                        return Some(EventProcessResult::Handled);
                    }
                    Some(AttachmentsListEventProcessResult::AddRequested) => {
                        // 保存中は追加行が無効なので、押下を消費するだけにする
                        if !self.attachments_list.can_add(dispatcher.borrow().store()) {
                            return Some(EventProcessResult::Handled);
                        }
                        return Some(EventProcessResult::AddAttachmentRequested {
                            issue_id: self.id,
                        });
                    }
                    Some(AttachmentsListEventProcessResult::Handled) => {
                        return Some(EventProcessResult::Handled);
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
                        return Some(EventProcessResult::Handled);
                    }
                    Some(ChildrenListEventProcessResult::CursorLeavedFromBelow) => {
                        self.children_list
                            .focus_event(ChildrenListFocusEvent::Unfocused);
                        self.focused_component = FocusedComponent::JournalsList;
                        self.journals_list
                            .focus_event(JournalsListFocusEvent::CursorEnteredFromAbove { x: 0 });
                        return Some(EventProcessResult::Handled);
                    }
                    Some(ChildrenListEventProcessResult::OpenRequested { id }) => {
                        return Some(EventProcessResult::OpenIssueRequested { id });
                    }
                    Some(ChildrenListEventProcessResult::CreateRequested) => {
                        return Some(EventProcessResult::CreateChildRequested {
                            parent_id: self.id,
                        });
                    }
                    Some(ChildrenListEventProcessResult::Handled) => {
                        return Some(EventProcessResult::Handled);
                    }
                    None => {}
                }
            }
            FocusedComponent::JournalsList => {
                let result = self.journals_list.process_event(event);
                match result {
                    Some(JournalsListEventProcessResult::CursorLeavedFromBelow) => {
                        return Some(EventProcessResult::Handled);
                    }
                    Some(JournalsListEventProcessResult::CursorLeavedFromAbove) => {
                        self.journals_list
                            .focus_event(JournalsListFocusEvent::Unfocused);
                        self.focused_component = FocusedComponent::ChildrenList;
                        self.children_list
                            .focus_event(ChildrenListFocusEvent::CursorEnteredFromBelow);
                        return Some(EventProcessResult::Handled);
                    }
                    Some(JournalsListEventProcessResult::EditRequested { id, notes }) => {
                        return Some(EventProcessResult::EditJournalRequested {
                            issue_id: self.id,
                            id,
                            notes,
                        });
                    }
                    Some(JournalsListEventProcessResult::EditLocalJournalRequested { notes }) => {
                        return Some(EventProcessResult::EditLocalJournalRequested {
                            issue_id: self.id,
                            notes,
                        });
                    }
                    Some(JournalsListEventProcessResult::CreateLocalJournalRequested) => {
                        return Some(EventProcessResult::CreateLocalJournalRequested {
                            issue_id: self.id,
                        });
                    }
                    Some(JournalsListEventProcessResult::SaveRequested { id }) => {
                        return Some(EventProcessResult::SaveRequested {
                            issue_id: self.id,
                            id,
                        });
                    }
                    Some(JournalsListEventProcessResult::SaveLocalJournalRequested) => {
                        return Some(EventProcessResult::SaveLocalJournalRequested {
                            issue_id: self.id,
                        });
                    }
                    Some(JournalsListEventProcessResult::Handled) => {
                        return Some(EventProcessResult::Handled);
                    }
                    Some(JournalsListEventProcessResult::EditDeletedJournalRequested {
                        original_id,
                        notes,
                    }) => {
                        return Some(EventProcessResult::EditDeletedJournalRequested {
                            issue_id: self.id,
                            original_id,
                            notes,
                        });
                    }
                    Some(JournalsListEventProcessResult::SaveDeletedJournalRequested {
                        original_id,
                    }) => {
                        return Some(EventProcessResult::SaveDeletedJournalRequested {
                            issue_id: self.id,
                            original_id,
                        });
                    }
                    Some(JournalsListEventProcessResult::DiscardDeletedJournalRequested {
                        original_id,
                    }) => {
                        return Some(EventProcessResult::DiscardDeletedJournalRequested {
                            issue_id: self.id,
                            original_id,
                        });
                    }
                    None => {}
                }
            }
        }
        None
    }

    /// Storeの更新を取得しComponentの状態を更新する。renderが後続する。
    pub fn update(&mut self, _: Rc<RefCell<Dispatcher>>, store: &Store, frame_size: (u16, u16)) {
        (self.width, self.height) = frame_size;
        let (issue, _) = store.get_issue(self.id);
        self.header.update(store, self.width);
        self.property.update(self.width);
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

        self.widget_state.update(
            self.calc_cursor_global_position(store),
            self.height,
            self.header.line_count(store, self.width),
        );
    }

    /// Componentをframeのarea範囲内に描画する。
    pub fn render(&self, store: &Store, frame: &mut Frame, frame_area: Rect) {
        self.create_widget(store)
            .render(frame_area, frame.buffer_mut());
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

    pub fn issue_id(&self) -> IssueId {
        self.id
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
        offset.y += self.property.line_count(store, self.width) as i32
            + self.custom_fields.line_count(store, self.width) as i32
            + SECTION_HEADER_LINES;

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
        offset.y += self.journals_list.line_count(self.width) as i32 + 2;

        Position { x: 0, y: 0 }
    }
}
