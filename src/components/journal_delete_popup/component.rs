use std::cell::RefCell;

use ratatui::layout::{Position, Rect};

use crate::components::{ComponentRequest, JournalDeleteTarget, PopupResponse};
use crate::i18n::tr;
use crate::platform::input::InputEvent;
use crate::stores::{Dispatcher, JournalAction, LocalJournalState};
use crate::usecases::UsecaseRequest;

use super::focus_state::{EventProcessResult, FocusState};
use super::widget::{JournalDeletePopupTexts, JournalDeletePopupWidget};

/// Journalを削除してよいかを確かめるpopup。
pub struct JournalDeletePopupComponent {
    target: JournalDeleteTarget,
    focus_state: FocusState,
}

impl JournalDeletePopupComponent {
    pub fn new(target: JournalDeleteTarget) -> Self {
        Self {
            target,
            focus_state: FocusState::new(),
        }
    }

    pub fn process_event(
        &mut self,
        event: InputEvent,
        dispatcher: &RefCell<Dispatcher>,
    ) -> Option<PopupResponse> {
        Some(match self.focus_state.process_event(event)? {
            EventProcessResult::Handled => PopupResponse::keep(ComponentRequest::Handled),
            EventProcessResult::Canceled => PopupResponse::close(ComponentRequest::Handled),
            EventProcessResult::Confirmed => PopupResponse::close(self.confirm(dispatcher)),
        })
    }

    pub fn create_widget(&self) -> JournalDeletePopupWidget {
        JournalDeletePopupWidget::new(self.texts(), self.focus_state.focused_button())
    }

    pub fn cursor_position(&self, area: Rect) -> Option<Position> {
        self.create_widget().cursor_position(area)
    }

    fn confirm(&self, dispatcher: &RefCell<Dispatcher>) -> ComponentRequest {
        match self.target {
            JournalDeleteTarget::Remote {
                issue_id,
                journal_id,
                ..
            } => {
                // popupを開いた後に終わった取得で、対象が消えていることがある。
                if !dispatcher
                    .borrow()
                    .store()
                    .can_delete_remote_journal(issue_id, journal_id)
                {
                    return ComponentRequest::Handled;
                }
                ComponentRequest::Usecase(UsecaseRequest::DeleteRemoteJournal {
                    issue_id,
                    journal_id,
                })
            }
            JournalDeleteTarget::Local { issue_id } => {
                // 直前の保存キーで、下書きの保存が始まっていることがある。
                let can_discard = dispatcher
                    .borrow()
                    .store()
                    .try_get_local_journal(issue_id)
                    .is_some_and(|entry| {
                        matches!(entry.state, LocalJournalState::LocalOnly { .. })
                    });
                if can_discard {
                    dispatcher
                        .borrow_mut()
                        .dispatch(JournalAction::DiscardLocal { issue_id });
                }
                ComponentRequest::Handled
            }
        }
    }

    fn texts(&self) -> JournalDeletePopupTexts {
        match self.target {
            JournalDeleteTarget::Remote {
                has_details,
                has_unsaved_edit,
                ..
            } => {
                let mut message = if has_details {
                    tr!("journal-delete-message-with-details")
                } else {
                    tr!("journal-delete-message")
                };
                if has_unsaved_edit {
                    message.push('\n');
                    message.push_str(&tr!("journal-delete-unsaved-edit"));
                }
                JournalDeletePopupTexts {
                    title: tr!("journal-delete-title"),
                    message,
                    confirm_label: tr!("button-delete"),
                }
            }
            JournalDeleteTarget::Local { .. } => JournalDeletePopupTexts {
                title: tr!("journal-discard-title"),
                message: tr!("journal-discard-message"),
                confirm_label: tr!("button-discard"),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::input::{KeyCode, KeyEvent, KeyModifiers};
    use crate::test_support::{
        dispatch_loaded_issue, render_snapshot, sample_parent_issue, sample_parent_issue_journals,
    };
    use crate::vos::{IssueId, JournalId};

    const ISSUE_ID: IssueId = IssueId::new(3);
    const JOURNAL_ID: JournalId = JournalId::new(1);

    fn component(has_details: bool, has_unsaved_edit: bool) -> JournalDeletePopupComponent {
        JournalDeletePopupComponent::new(JournalDeleteTarget::Remote {
            issue_id: ISSUE_ID,
            journal_id: JOURNAL_ID,
            has_details,
            has_unsaved_edit,
        })
    }

    fn local_component() -> JournalDeletePopupComponent {
        JournalDeletePopupComponent::new(JournalDeleteTarget::Local { issue_id: ISSUE_ID })
    }

    fn loaded_dispatcher() -> RefCell<Dispatcher> {
        let mut dispatcher = Dispatcher::new();
        let mut issue = sample_parent_issue();
        issue.journals = sample_parent_issue_journals();
        dispatch_loaded_issue(&mut dispatcher, issue);
        RefCell::new(dispatcher)
    }

    fn apply(dispatcher: &RefCell<Dispatcher>, action: JournalAction) {
        let mut dispatcher = dispatcher.borrow_mut();
        dispatcher.dispatch(action);
        dispatcher.consume_action();
    }

    fn dispatcher_with_draft() -> RefCell<Dispatcher> {
        let dispatcher = loaded_dispatcher();
        apply(
            &dispatcher,
            JournalAction::CreateLocal { issue_id: ISSUE_ID },
        );
        dispatcher
    }

    /// 確定ボタンへ移ってEnterを押す。
    fn confirm(
        component: &mut JournalDeletePopupComponent,
        dispatcher: &RefCell<Dispatcher>,
    ) -> Option<PopupResponse> {
        press(component, KeyCode::Char('l'), dispatcher);
        press(component, KeyCode::Enter, dispatcher)
    }

    fn press(
        component: &mut JournalDeletePopupComponent,
        code: KeyCode,
        dispatcher: &RefCell<Dispatcher>,
    ) -> Option<PopupResponse> {
        component.process_event(
            InputEvent::Key(KeyEvent::new(code, KeyModifiers::none())),
            dispatcher,
        )
    }

    #[test]
    fn snapshot_message_of_a_journal_without_details() {
        render_snapshot(
            "journal_delete_popup_without_details",
            80,
            12,
            component(false, false).create_widget(),
        );
    }

    #[test]
    fn snapshot_message_of_a_journal_with_details() {
        render_snapshot(
            "journal_delete_popup_with_details",
            80,
            12,
            component(true, false).create_widget(),
        );
    }

    #[test]
    fn snapshot_message_of_an_edited_journal_without_details() {
        render_snapshot(
            "journal_delete_popup_without_details_unsaved_edit",
            80,
            12,
            component(false, true).create_widget(),
        );
    }

    #[test]
    fn snapshot_message_of_an_edited_journal_with_details() {
        render_snapshot(
            "journal_delete_popup_with_details_unsaved_edit",
            80,
            12,
            component(true, true).create_widget(),
        );
    }

    #[test]
    fn moving_to_delete_keeps_the_popup() {
        assert!(matches!(
            press(
                &mut component(true, false),
                KeyCode::Char('l'),
                &loaded_dispatcher()
            ),
            Some(PopupResponse {
                request: ComponentRequest::Handled,
                keep: true,
            })
        ));
    }

    #[test]
    fn cancelling_closes_without_a_usecase() {
        assert!(matches!(
            press(
                &mut component(true, false),
                KeyCode::Enter,
                &loaded_dispatcher()
            ),
            Some(PopupResponse {
                request: ComponentRequest::Handled,
                keep: false,
            })
        ));
    }

    #[test]
    fn confirming_closes_without_a_usecase_when_the_journal_can_no_longer_be_deleted() {
        let dispatcher = loaded_dispatcher();
        apply(
            &dispatcher,
            JournalAction::StartRemoteDeletion {
                issue_id: ISSUE_ID,
                journal_id: JOURNAL_ID,
            },
        );

        assert!(matches!(
            confirm(&mut component(true, false), &dispatcher),
            Some(PopupResponse {
                request: ComponentRequest::Handled,
                keep: false,
            })
        ));
    }

    #[test]
    fn snapshot_message_of_a_draft() {
        render_snapshot(
            "journal_delete_popup_draft",
            80,
            12,
            local_component().create_widget(),
        );
    }

    #[test]
    fn confirming_discards_the_draft_and_closes() {
        let dispatcher = dispatcher_with_draft();

        assert!(matches!(
            confirm(&mut local_component(), &dispatcher),
            Some(PopupResponse {
                request: ComponentRequest::Handled,
                keep: false,
            })
        ));
        dispatcher.borrow_mut().consume_action();
        assert!(
            dispatcher
                .borrow()
                .store()
                .try_get_local_journal(ISSUE_ID)
                .is_none()
        );
    }

    #[test]
    fn confirming_only_closes_when_the_draft_is_uploading_or_gone() {
        let uploading = dispatcher_with_draft();
        apply(
            &uploading,
            JournalAction::StartLocalUpload { issue_id: ISSUE_ID },
        );

        for (case, dispatcher) in [("uploading", uploading), ("gone", loaded_dispatcher())] {
            assert!(
                matches!(
                    confirm(&mut local_component(), &dispatcher),
                    Some(PopupResponse {
                        request: ComponentRequest::Handled,
                        keep: false,
                    })
                ),
                "{case}"
            );
            assert_eq!(dispatcher.borrow().pending_action_count(), 0, "{case}");
        }
    }
}
