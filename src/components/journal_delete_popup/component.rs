use ratatui::layout::{Position, Rect};

use crate::components::{ComponentRequest, JournalDeleteTarget, PopupResponse};
use crate::i18n::tr;
use crate::platform::input::InputEvent;
use crate::stores::Store;
use crate::usecases::UsecaseRequest;

use super::focus_state::{EventProcessResult, FocusState};
use super::widget::JournalDeletePopupWidget;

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

    pub fn process_event(&mut self, event: InputEvent, store: &Store) -> Option<PopupResponse> {
        Some(match self.focus_state.process_event(event)? {
            EventProcessResult::Handled => PopupResponse::keep(ComponentRequest::Handled),
            EventProcessResult::Canceled => PopupResponse::close(ComponentRequest::Handled),
            EventProcessResult::Confirmed => PopupResponse::close(self.delete_request(store)),
        })
    }

    pub fn create_widget(&self) -> JournalDeletePopupWidget {
        JournalDeletePopupWidget::new(self.message(), self.focus_state.focused_button())
    }

    pub fn cursor_position(&self, area: Rect) -> Option<Position> {
        self.create_widget().cursor_position(area)
    }

    fn delete_request(&self, store: &Store) -> ComponentRequest {
        match self.target {
            JournalDeleteTarget::Remote {
                issue_id,
                journal_id,
                ..
            } => {
                // popupを開いた後に終わった取得で、対象が消えていることがある。
                if !store.can_delete_remote_journal(issue_id, journal_id) {
                    return ComponentRequest::Handled;
                }
                ComponentRequest::Usecase(UsecaseRequest::DeleteRemoteJournal {
                    issue_id,
                    journal_id,
                })
            }
        }
    }

    fn message(&self) -> String {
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
                message
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::input::{KeyCode, KeyEvent, KeyModifiers};
    use crate::stores::JournalAction;
    use crate::test_support::{
        load_issue, render_snapshot, sample_parent_issue, sample_parent_issue_journals,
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

    fn loaded_store() -> Store {
        let mut store = Store::new();
        let mut issue = sample_parent_issue();
        issue.journals = sample_parent_issue_journals();
        load_issue(&mut store, issue);
        store
    }

    fn press(
        component: &mut JournalDeletePopupComponent,
        code: KeyCode,
        store: &Store,
    ) -> Option<PopupResponse> {
        component.process_event(
            InputEvent::Key(KeyEvent::new(code, KeyModifiers::none())),
            store,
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
                &loaded_store()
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
            press(&mut component(true, false), KeyCode::Enter, &loaded_store()),
            Some(PopupResponse {
                request: ComponentRequest::Handled,
                keep: false,
            })
        ));
    }

    #[test]
    fn confirming_closes_without_a_usecase_when_the_journal_can_no_longer_be_deleted() {
        let mut store = loaded_store();
        store.consume_action(
            JournalAction::StartRemoteDeletion {
                issue_id: ISSUE_ID,
                journal_id: JOURNAL_ID,
            }
            .into(),
        );
        let mut component = component(true, false);
        press(&mut component, KeyCode::Char('l'), &store);

        assert!(matches!(
            press(&mut component, KeyCode::Enter, &store),
            Some(PopupResponse {
                request: ComponentRequest::Handled,
                keep: false,
            })
        ));
    }
}
