use ratatui::layout::Position;

use crate::i18n::tr;
use crate::platform::input::InputEvent;
use crate::stores::{LocalJournalEntry, LocalJournalState};

use super::journals_list_item::focus_state;
use super::journals_list_item::focus_state::{FocusEvent, FocusState};
use super::journals_list_item::widget::local_state_marker;
use super::journals_list_item::{JournalItemWidget, JournalItemWidgetState, LocalJournalItemView};
use crate::components::issue::detail::markdown_view::MarkdownImages;

pub enum EventProcessResult {
    CursorLeavedFromBelow { x: u16 },
    CursorLeavedFromAbove { x: u16 },
    EditRequested { notes: String },
    SaveRequested,
    DiscardRequested,
    Handled,
}

/// Local Journalの表示内容、本文の描画cache、focus状態を保持するcomponent。
pub struct LocalJournalItemComponent {
    notes: String,
    state_marker: String,
    comment_line_count: u16,
    editable: bool,
    focus_state: FocusState,
    widget_state: JournalItemWidgetState,
}

impl LocalJournalItemComponent {
    pub fn new() -> Self {
        Self {
            notes: String::new(),
            state_marker: tr!("journal-state-local"),
            comment_line_count: 0,
            editable: false,
            focus_state: FocusState::new(),
            widget_state: JournalItemWidgetState::new(),
        }
    }

    #[cfg(test)]
    pub fn update(&mut self, entry: &LocalJournalEntry, width: u16) {
        self.update_with_images(entry, width, &MarkdownImages::none());
    }

    pub fn update_with_images(
        &mut self,
        entry: &LocalJournalEntry,
        width: u16,
        images: &MarkdownImages,
    ) {
        self.notes.clone_from(&entry.journal.notes);
        self.state_marker = local_state_marker(&entry.state);
        self.widget_state
            .update_with_images(width, &self.notes, images);
        self.comment_line_count = self.widget_state.comment_line_count();
        self.editable = matches!(entry.state, LocalJournalState::LocalOnly { .. });
        self.focus_state
            .update(width, 0, self.comment_line_count, !self.editable);
    }

    pub fn process_event(&mut self, event: InputEvent) -> Option<EventProcessResult> {
        match self.focus_state.process_event(event)? {
            focus_state::EventProcessResult::CursorLeavedFromBelow { x } => {
                Some(EventProcessResult::CursorLeavedFromBelow { x })
            }
            focus_state::EventProcessResult::CursorLeavedFromAbove { x } => {
                Some(EventProcessResult::CursorLeavedFromAbove { x })
            }
            focus_state::EventProcessResult::Edit if self.editable => {
                Some(EventProcessResult::EditRequested {
                    notes: self.notes.clone(),
                })
            }
            // 見出しの行でなければ、割り当てのないキーと同じく処理しない
            focus_state::EventProcessResult::Toggle { row } => self
                .widget_state
                .toggle_at(row)
                .then_some(EventProcessResult::Handled),
            focus_state::EventProcessResult::SaveRequested if self.editable => {
                Some(EventProcessResult::SaveRequested)
            }
            focus_state::EventProcessResult::DiscardRequested if self.editable => {
                Some(EventProcessResult::DiscardRequested)
            }
            focus_state::EventProcessResult::Edit
            | focus_state::EventProcessResult::SaveRequested
            | focus_state::EventProcessResult::DiscardRequested
            | focus_state::EventProcessResult::Handled => Some(EventProcessResult::Handled),
        }
    }

    pub fn focus_event(&mut self, event: FocusEvent) {
        self.focus_state.focus_event(event);
    }

    pub fn create_widget(&self, focused: bool) -> JournalItemWidget<'_> {
        JournalItemWidget::new(
            LocalJournalItemView {
                state_marker: &self.state_marker,
            },
            vec![],
            &self.widget_state,
            focused,
        )
    }

    pub fn line_count(&self, _: u16) -> u16 {
        self.comment_line_count.saturating_add(1 + 1 + 1 + 1)
    }

    pub fn get_cursor_position(&self) -> Position {
        self.focus_state.get_cursor_position()
    }
}

#[cfg(test)]
mod tests {
    use crate::platform::input::{InputEvent, KeyCode, KeyEvent, KeyModifiers};

    use super::*;
    use crate::entities::LocalJournal;
    use crate::stores::{JournalUploadFailure, LocalJournalState};

    fn key_event(code: KeyCode, modifiers: KeyModifiers) -> InputEvent {
        InputEvent::Key(KeyEvent::new(code, modifiers))
    }

    #[test]
    fn process_event_e_on_focused_local_item_returns_edit_requested() {
        let entry = LocalJournalEntry {
            journal: LocalJournal {
                notes: "local notes".to_string(),
            },
            state: LocalJournalState::LocalOnly { failure: None },
        };
        let mut component = LocalJournalItemComponent::new();
        component.update(&entry, 32);
        component.focus_event(FocusEvent::CursorEnteredFromAbove { x: 0 });

        match component.process_event(key_event(KeyCode::Char('e'), KeyModifiers::none())) {
            Some(EventProcessResult::EditRequested { notes }) => assert_eq!(notes, "local notes"),
            _ => panic!("expected edit request"),
        }
    }

    #[test]
    fn process_event_ctrl_s_on_focused_local_only_item_returns_save_requested() {
        let entry = LocalJournalEntry {
            journal: LocalJournal {
                notes: "local notes".to_string(),
            },
            state: LocalJournalState::LocalOnly { failure: None },
        };
        let mut component = LocalJournalItemComponent::new();
        component.update(&entry, 32);
        component.focus_event(FocusEvent::CursorEnteredFromAbove { x: 0 });

        assert!(matches!(
            component.process_event(key_event(KeyCode::Char('s'), KeyModifiers::control())),
            Some(EventProcessResult::SaveRequested)
        ));
    }

    #[test]
    fn d_on_an_empty_or_failed_local_only_item_requests_discarding() {
        for (case, notes, failure) in [
            ("empty", "", None),
            (
                "failed",
                "local notes",
                Some(JournalUploadFailure {
                    message: "network error".to_string(),
                }),
            ),
        ] {
            let entry = LocalJournalEntry {
                journal: LocalJournal {
                    notes: notes.to_string(),
                },
                state: LocalJournalState::LocalOnly { failure },
            };
            let mut component = LocalJournalItemComponent::new();
            component.update(&entry, 32);
            component.focus_event(FocusEvent::CursorEnteredFromAbove { x: 0 });

            assert!(
                matches!(
                    component.process_event(key_event(KeyCode::Char('d'), KeyModifiers::none())),
                    Some(EventProcessResult::DiscardRequested)
                ),
                "{case}"
            );
        }
    }

    #[test]
    fn process_event_e_ctrl_s_and_d_on_uploading_local_item_return_handled() {
        let entry = LocalJournalEntry {
            journal: LocalJournal {
                notes: "local notes".to_string(),
            },
            state: LocalJournalState::Uploading,
        };
        let mut component = LocalJournalItemComponent::new();
        component.update(&entry, 32);
        component.focus_event(FocusEvent::CursorEnteredFromAbove { x: 0 });

        assert!(matches!(
            component.process_event(key_event(KeyCode::Char('e'), KeyModifiers::none())),
            Some(EventProcessResult::Handled)
        ));
        assert!(matches!(
            component.process_event(key_event(KeyCode::Char('s'), KeyModifiers::control())),
            Some(EventProcessResult::Handled)
        ));
        assert!(matches!(
            component.process_event(key_event(KeyCode::Char('d'), KeyModifiers::none())),
            Some(EventProcessResult::Handled)
        ));
    }

    #[test]
    fn process_event_enter_on_summary_row_is_handled() {
        let entry = LocalJournalEntry {
            journal: LocalJournal {
                notes: "{{collapse(More)\nhidden\n}}".to_string(),
            },
            state: LocalJournalState::LocalOnly { failure: None },
        };
        let mut component = LocalJournalItemComponent::new();
        component.update(&entry, 32);
        component.focus_event(FocusEvent::CursorEnteredFromAbove { x: 0 });

        assert!(matches!(
            component.process_event(key_event(KeyCode::Enter, KeyModifiers::none())),
            Some(EventProcessResult::Handled)
        ));
        component.update(&entry, 32);
        // 1(header) + 1(空行) + 1(空行) + 3(見出し・空行・中身) + 1(末尾の余白)
        assert_eq!(component.line_count(32), 7);
    }
}
