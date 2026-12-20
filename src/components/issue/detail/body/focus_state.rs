use ratatui::layout::Position;

use crate::platform::input::{InputEvent, KeyCode};
use crate::widgets::gutter::GUTTER_WIDTH;

pub enum FocusEvent {
    Unfocused,
    CursorEnteredFromAbove,
    CursorEnteredFromBelow,
}

pub enum EventProcessResult {
    CursorLeavedFromBelow,
    CursorLeavedFromAbove,
    Edit,
    /// カーソルの行(本文の座標)の折りたたみを開閉する。
    Toggle {
        row: u16,
    },
    Handled,
}

enum Action {
    MoveLeft,
    MoveRight,
    MoveDown,
    MoveUp,
    Edit,
    Toggle,
}

pub struct FocusState {
    width: u16,
    height: u16,
    cursor_position: Option<Position>,
}

impl FocusState {
    pub fn new() -> Self {
        Self {
            // アプリ開始直後の新規作成時も、IssueポップアップでのIssue選択時も、
            // process_eventやfocus_eventの前にupdateが呼び出されるので、
            // ターミナル実サイズでの初期化をそこまで遅延する
            width: 0,
            height: 0,
            cursor_position: None,
        }
    }

    pub fn process_event(&mut self, event: InputEvent) -> Option<EventProcessResult> {
        let action = self.action_from_event(event)?;
        self.apply_action(action)
    }

    pub fn focus_event(&mut self, event: FocusEvent) {
        match event {
            FocusEvent::Unfocused => {
                self.cursor_position = None;
            }
            FocusEvent::CursorEnteredFromAbove => {
                self.cursor_position = Some(Position { x: 0, y: 0 });
            }
            FocusEvent::CursorEnteredFromBelow => {
                self.cursor_position = Some(Position {
                    x: 0,
                    y: self.height.saturating_sub(1),
                });
            }
        }
    }

    pub fn update(&mut self, width: u16, height: u16) {
        self.width = width;
        self.height = height;

        if let Some(cursor_position) = &mut self.cursor_position {
            cursor_position.x = cursor_position.x.min(self.width);
            cursor_position.y = cursor_position.y.min(self.height.saturating_sub(1));
        }
    }

    pub fn get_cursor_position(&self) -> Position {
        self.cursor_position
            .map(|position| Position {
                x: position.x + GUTTER_WIDTH,
                y: position.y,
            })
            .unwrap_or(Position::new(0, 0))
    }

    pub fn is_focused(&self) -> bool {
        self.cursor_position.is_some()
    }

    fn action_from_event(&self, event: InputEvent) -> Option<Action> {
        let InputEvent::Key(key) = event;
        self.cursor_position?;

        match key.code {
            KeyCode::Char('h') => Some(Action::MoveLeft),
            KeyCode::Char('l') => Some(Action::MoveRight),
            KeyCode::Char('j') => Some(Action::MoveDown),
            KeyCode::Char('k') => Some(Action::MoveUp),
            KeyCode::Char('e') => Some(Action::Edit),
            KeyCode::Enter => Some(Action::Toggle),
            _ => None,
        }
    }

    fn apply_action(&mut self, action: Action) -> Option<EventProcessResult> {
        let cursor = self.cursor_position?;

        match action {
            Action::MoveLeft => {
                self.cursor_position = Some(Position {
                    x: cursor.x.saturating_sub(1),
                    y: cursor.y,
                });
                Some(EventProcessResult::Handled)
            }
            Action::MoveRight => {
                if cursor.x + 1 < self.width {
                    self.cursor_position = Some(Position {
                        x: cursor.x + 1,
                        y: cursor.y,
                    });
                }
                Some(EventProcessResult::Handled)
            }
            Action::MoveDown => {
                if cursor.y + 1 >= self.height {
                    return Some(EventProcessResult::CursorLeavedFromBelow);
                }
                self.cursor_position = Some(Position {
                    x: cursor.x,
                    y: cursor.y + 1,
                });
                Some(EventProcessResult::Handled)
            }
            Action::MoveUp => {
                if cursor.y == 0 {
                    return Some(EventProcessResult::CursorLeavedFromAbove);
                }
                self.cursor_position = Some(Position {
                    x: cursor.x,
                    y: cursor.y - 1,
                });
                Some(EventProcessResult::Handled)
            }
            Action::Edit => Some(EventProcessResult::Edit),
            Action::Toggle => Some(EventProcessResult::Toggle { row: cursor.y }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::input::{InputEvent, KeyEvent, KeyModifiers};

    fn key_event(code: KeyCode) -> InputEvent {
        InputEvent::Key(KeyEvent::new(code, KeyModifiers::none()))
    }

    fn gutter_indented_position(x: u16, y: u16) -> Position {
        Position::new(x + GUTTER_WIDTH, y)
    }

    fn focus_at(state: &mut FocusState, x: u16, y: u16) {
        state.focus_event(FocusEvent::CursorEnteredFromAbove);
        for _ in 0..x {
            state.process_event(key_event(KeyCode::Char('l')));
        }
        for _ in 0..y {
            state.process_event(key_event(KeyCode::Char('j')));
        }
    }

    #[test]
    fn process_event_ignores_key_when_unfocused() {
        let mut state = FocusState::new();
        state.update(10, 5);

        let result = state.process_event(key_event(KeyCode::Char('j')));

        assert!(result.is_none());
        assert_eq!(state.get_cursor_position(), Position::new(0, 0));
        assert!(!state.is_focused());
    }

    #[test]
    fn process_event_h_moves_cursor_left() {
        let mut state = FocusState::new();
        state.update(10, 5);
        focus_at(&mut state, 3, 2);

        let result = state.process_event(key_event(KeyCode::Char('h')));

        assert!(matches!(result, Some(EventProcessResult::Handled)));
        assert_eq!(state.get_cursor_position(), gutter_indented_position(2, 2));
    }

    #[test]
    fn process_event_l_moves_cursor_right_within_width() {
        let mut state = FocusState::new();
        state.update(10, 5);
        focus_at(&mut state, 3, 2);

        let result = state.process_event(key_event(KeyCode::Char('l')));

        assert!(matches!(result, Some(EventProcessResult::Handled)));
        assert_eq!(state.get_cursor_position(), gutter_indented_position(4, 2));
    }

    #[test]
    fn process_event_j_moves_cursor_down() {
        let mut state = FocusState::new();
        state.update(10, 5);
        focus_at(&mut state, 3, 2);

        let result = state.process_event(key_event(KeyCode::Char('j')));

        assert!(matches!(result, Some(EventProcessResult::Handled)));
        assert_eq!(state.get_cursor_position(), gutter_indented_position(3, 3));
    }

    #[test]
    fn process_event_k_moves_cursor_up() {
        let mut state = FocusState::new();
        state.update(10, 5);
        focus_at(&mut state, 3, 2);

        let result = state.process_event(key_event(KeyCode::Char('k')));

        assert!(matches!(result, Some(EventProcessResult::Handled)));
        assert_eq!(state.get_cursor_position(), gutter_indented_position(3, 1));
    }

    #[test]
    fn process_event_j_on_last_line_returns_leave_from_below() {
        let mut state = FocusState::new();
        state.update(10, 5);
        state.focus_event(FocusEvent::CursorEnteredFromBelow);

        let result = state.process_event(key_event(KeyCode::Char('j')));

        assert!(matches!(
            result,
            Some(EventProcessResult::CursorLeavedFromBelow)
        ));
        assert_eq!(state.get_cursor_position(), gutter_indented_position(0, 4));
    }

    #[test]
    fn process_event_k_on_first_line_returns_leave_from_above() {
        let mut state = FocusState::new();
        state.update(10, 5);
        state.focus_event(FocusEvent::CursorEnteredFromAbove);

        let result = state.process_event(key_event(KeyCode::Char('k')));

        assert!(matches!(
            result,
            Some(EventProcessResult::CursorLeavedFromAbove)
        ));
        assert_eq!(state.get_cursor_position(), gutter_indented_position(0, 0));
    }

    #[test]
    fn process_event_e_returns_edit() {
        let mut state = FocusState::new();
        state.update(10, 5);
        focus_at(&mut state, 3, 2);

        let result = state.process_event(key_event(KeyCode::Char('e')));

        assert!(matches!(result, Some(EventProcessResult::Edit)));
        assert_eq!(state.get_cursor_position(), gutter_indented_position(3, 2));
    }

    #[test]
    fn process_event_enter_returns_toggle_with_cursor_row() {
        let mut state = FocusState::new();
        state.update(10, 5);
        focus_at(&mut state, 3, 2);

        let result = state.process_event(key_event(KeyCode::Enter));

        assert!(matches!(
            result,
            Some(EventProcessResult::Toggle { row: 2 })
        ));
        assert_eq!(state.get_cursor_position(), gutter_indented_position(3, 2));
    }

    #[test]
    fn process_event_enter_is_ignored_when_unfocused() {
        let mut state = FocusState::new();
        state.update(10, 5);

        let result = state.process_event(key_event(KeyCode::Enter));

        assert!(result.is_none());
    }

    #[test]
    fn update_clamps_existing_cursor_to_new_size() {
        let mut state = FocusState::new();
        state.update(10, 5);
        focus_at(&mut state, 8, 4);

        state.update(4, 3);

        assert_eq!(state.get_cursor_position(), gutter_indented_position(4, 2));
    }

    #[test]
    fn focus_event_unfocused_clears_focus() {
        let mut state = FocusState::new();
        state.update(10, 5);
        focus_at(&mut state, 3, 2);

        state.focus_event(FocusEvent::Unfocused);

        assert_eq!(state.get_cursor_position(), Position::new(0, 0));
        assert!(!state.is_focused());
    }
}
