use super::widget::JournalDeleteButton;
use crate::platform::input::{InputEvent, KeyCode};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EventProcessResult {
    Canceled,
    Confirmed,
    Handled,
}

pub struct FocusState {
    focused_button: JournalDeleteButton,
}

impl FocusState {
    /// 誤ったEnterで削除しないよう、キャンセルにfocusして始める。
    pub fn new() -> Self {
        Self {
            focused_button: JournalDeleteButton::Cancel,
        }
    }

    pub fn focused_button(&self) -> JournalDeleteButton {
        self.focused_button
    }

    pub fn process_event(&mut self, event: InputEvent) -> Option<EventProcessResult> {
        let InputEvent::Key(key) = event;
        match key.code {
            KeyCode::Char('h') | KeyCode::BackTab => {
                self.focused_button = JournalDeleteButton::Cancel;
                Some(EventProcessResult::Handled)
            }
            KeyCode::Char('l') | KeyCode::Tab => {
                self.focused_button = JournalDeleteButton::Delete;
                Some(EventProcessResult::Handled)
            }
            KeyCode::Enter => Some(match self.focused_button {
                JournalDeleteButton::Cancel => EventProcessResult::Canceled,
                JournalDeleteButton::Delete => EventProcessResult::Confirmed,
            }),
            KeyCode::Esc | KeyCode::Char('q') => Some(EventProcessResult::Canceled),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::input::{KeyEvent, KeyModifiers};

    fn press(state: &mut FocusState, code: KeyCode) -> Option<EventProcessResult> {
        state.process_event(InputEvent::Key(KeyEvent::new(code, KeyModifiers::none())))
    }

    #[test]
    fn enter_without_moving_cancels() {
        let mut state = FocusState::new();

        assert_eq!(state.focused_button(), JournalDeleteButton::Cancel);
        assert_eq!(
            press(&mut state, KeyCode::Enter),
            Some(EventProcessResult::Canceled)
        );
    }

    #[test]
    fn enter_on_delete_confirms() {
        let mut state = FocusState::new();
        press(&mut state, KeyCode::Char('l'));

        assert_eq!(
            press(&mut state, KeyCode::Enter),
            Some(EventProcessResult::Confirmed)
        );
    }

    #[test]
    fn navigation_keys_move_between_buttons_and_stop_at_the_ends() {
        for (forward, backward) in [
            (KeyCode::Char('l'), KeyCode::Char('h')),
            (KeyCode::Tab, KeyCode::BackTab),
        ] {
            let mut state = FocusState::new();
            for (code, expected) in [
                (backward, JournalDeleteButton::Cancel),
                (forward, JournalDeleteButton::Delete),
                (forward, JournalDeleteButton::Delete),
                (backward, JournalDeleteButton::Cancel),
            ] {
                assert_eq!(press(&mut state, code), Some(EventProcessResult::Handled));
                assert_eq!(state.focused_button(), expected);
            }
        }
    }

    #[test]
    fn esc_and_q_cancel_even_on_delete() {
        for code in [KeyCode::Esc, KeyCode::Char('q')] {
            let mut state = FocusState::new();
            press(&mut state, KeyCode::Tab);

            assert_eq!(press(&mut state, code), Some(EventProcessResult::Canceled));
        }
    }

    #[test]
    fn other_keys_are_not_interpreted() {
        let mut state = FocusState::new();

        assert_eq!(press(&mut state, KeyCode::Char('x')), None);
    }
}
