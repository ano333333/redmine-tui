use ratatui::layout::Position;

use super::row::PropertyRow;
use super::widget::PropertyWidget;
use crate::platform::input::{InputEvent, KeyCode};
use crate::widgets::gutter::GUTTER_WIDTH;

pub enum FocusEvent {
    Unfocused,
    CursorEnteredFromAbove,
    CursorEnteredFromBelow,
}

/// 子Issueがあると子から計算され、編集できなくなる属性。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ComputedProperty {
    Priority,
    StartDate,
    DueDate,
    DoneRatio,
}

pub enum EventProcessResult {
    CursorLeavedFromAbove,
    CursorLeavedFromBelow,
    EditRequested(PropertyRow),
    /// 子Issueから計算される属性を編集しようとした。
    ComputedPropertyNotEditable {
        property: ComputedProperty,
    },
    Handled,
}

enum Action {
    MoveDown,
    MoveUp,
    MoveLeft,
    MoveRight,
    Edit,
}

pub struct FocusState {
    rows: &'static [PropertyRow],
    is_two_column: bool,
    focused_y: Option<u16>,
}

impl FocusState {
    pub fn new(rows: &'static [PropertyRow]) -> Self {
        Self {
            rows,
            is_two_column: false,
            focused_y: None,
        }
    }

    pub fn update(&mut self, is_two_column: bool) {
        self.is_two_column = is_two_column;
    }

    pub fn process_event(&mut self, event: InputEvent) -> Option<EventProcessResult> {
        let action = self.action_from_event(event)?;
        self.apply_action(action)
    }

    pub fn focus_event(&mut self, event: FocusEvent) {
        match event {
            FocusEvent::Unfocused => {
                self.focused_y = None;
            }
            FocusEvent::CursorEnteredFromAbove => {
                self.focused_y = Some(0);
            }
            FocusEvent::CursorEnteredFromBelow => {
                // 2カラム時は左カラムの最下行へ入る
                self.focused_y = Some(if self.is_two_column {
                    self.right_column_first_line() - 1
                } else {
                    self.line_count() - 1
                });
            }
        }
    }

    /// 2カラム表示では、フォーカス項目のインデックスを (列, 行) へ写す。
    pub fn get_cursor_position(&self, width: u16) -> Position {
        let index = self.focused_y.unwrap_or(0);

        // 左カラムの値は、縦線の字下げ分だけ右へずれる
        let left_column_x = GUTTER_WIDTH + PropertyWidget::VALUE_X;

        if !PropertyWidget::is_two_column(width) {
            return Position {
                x: left_column_x,
                y: index,
            };
        }

        let split_at = self.right_column_first_line();
        if index < split_at {
            Position {
                x: left_column_x,
                y: index,
            }
        } else {
            Position {
                // right_column_x は字下げを含んだ桁を返す
                x: PropertyWidget::right_column_x(width) + PropertyWidget::VALUE_X,
                y: index - split_at,
            }
        }
    }

    pub fn focused_y(&self) -> Option<u16> {
        self.focused_y
    }

    fn line_count(&self) -> u16 {
        self.rows.len() as u16
    }

    /// 2カラム表示で右カラムの先頭になる項目インデックス。
    fn right_column_first_line(&self) -> u16 {
        PropertyWidget::left_column_len(self.rows.len()) as u16
    }

    fn action_from_event(&self, event: InputEvent) -> Option<Action> {
        let InputEvent::Key(key) = event;
        self.focused_y?;

        match key.code {
            KeyCode::Char('j') => Some(Action::MoveDown),
            KeyCode::Char('k') => Some(Action::MoveUp),
            KeyCode::Char('h') => Some(Action::MoveLeft),
            KeyCode::Char('l') => Some(Action::MoveRight),
            KeyCode::Char('e') => Some(Action::Edit),
            _ => None,
        }
    }

    fn apply_action(&mut self, action: Action) -> Option<EventProcessResult> {
        let line_count = self.line_count();
        let right_column_first_line = self.right_column_first_line();
        match action {
            Action::MoveDown => {
                let focused_y = self.focused_y.as_mut()?;
                let is_column_bottom = *focused_y + 1 == line_count
                    || (self.is_two_column && *focused_y + 1 == right_column_first_line);
                if is_column_bottom {
                    return Some(EventProcessResult::CursorLeavedFromBelow);
                }
                *focused_y += 1;
                Some(EventProcessResult::Handled)
            }
            Action::MoveUp => {
                let focused_y = self.focused_y.as_mut()?;
                let is_column_top = *focused_y == 0
                    || (self.is_two_column && *focused_y == right_column_first_line);
                if is_column_top {
                    return Some(EventProcessResult::CursorLeavedFromAbove);
                }
                *focused_y -= 1;
                Some(EventProcessResult::Handled)
            }
            Action::MoveLeft => {
                if !self.is_two_column {
                    return Some(EventProcessResult::Handled);
                }
                let focused_y = self.focused_y.as_mut()?;
                if *focused_y >= right_column_first_line {
                    *focused_y -= right_column_first_line;
                }
                Some(EventProcessResult::Handled)
            }
            Action::MoveRight => {
                if !self.is_two_column {
                    return Some(EventProcessResult::Handled);
                }
                let focused_y = self.focused_y.as_mut()?;
                if *focused_y < right_column_first_line {
                    // 行数が奇数だと右カラムは1行少ないので、左カラム最下行からは右カラム最下行へ寄せる
                    *focused_y = (*focused_y + right_column_first_line).min(line_count - 1);
                }
                Some(EventProcessResult::Handled)
            }
            Action::Edit => {
                let row = *self.rows.get(usize::from(self.focused_y?))?;
                Some(EventProcessResult::EditRequested(row))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::issue::detail::property::row::{DETAIL_ROWS, DRAFT_ROWS};
    use crate::platform::input::{InputEvent, KeyEvent, KeyModifiers};

    fn key_event(code: KeyCode) -> InputEvent {
        InputEvent::Key(KeyEvent::new(code, KeyModifiers::none()))
    }

    #[test]
    fn process_event_ignores_key_when_unfocused() {
        let mut state = FocusState::new(DETAIL_ROWS);

        let result = state.process_event(key_event(KeyCode::Char('j')));

        assert!(result.is_none());
        assert_eq!(state.focused_y(), None);
    }

    #[test]
    fn focus_event_unfocused_clears_focus() {
        let mut state = FocusState::new(DETAIL_ROWS);
        state.focus_event(FocusEvent::CursorEnteredFromAbove);

        state.focus_event(FocusEvent::Unfocused);

        assert_eq!(state.focused_y(), None);
    }

    /// 2カラムに畳まない幅。
    const NARROW_WIDTH: u16 = 40;
    /// 左カラムの値が始まる桁(縦線の字下げ + ラベル幅)。
    const LEFT_COLUMN_VALUE_X: u16 = GUTTER_WIDTH + PropertyWidget::VALUE_X;
    /// 2カラムに畳む幅。
    const WIDE_WIDTH: u16 = 100;

    #[test]
    fn get_cursor_position_maps_later_fields_to_the_right_column_when_wide() {
        // 15行を左8行・右7行に分ける
        let split_at = 8;

        // 分割位置の手前は左カラムに残る
        let state = FocusState {
            rows: DETAIL_ROWS,
            is_two_column: false,
            focused_y: Some(split_at - 1),
        };
        assert_eq!(
            state.get_cursor_position(WIDE_WIDTH),
            Position {
                x: LEFT_COLUMN_VALUE_X,
                y: split_at - 1,
            }
        );

        // 分割位置の項目は右カラムの先頭へ回る
        let state = FocusState {
            rows: DETAIL_ROWS,
            is_two_column: false,
            focused_y: Some(split_at),
        };
        assert_eq!(
            state.get_cursor_position(WIDE_WIDTH),
            Position {
                x: PropertyWidget::right_column_x(WIDE_WIDTH) + PropertyWidget::VALUE_X,
                y: 0,
            }
        );

        // 最後の項目は右カラムの最下行
        let state = FocusState {
            rows: DETAIL_ROWS,
            is_two_column: false,
            focused_y: Some(14),
        };
        assert_eq!(state.get_cursor_position(WIDE_WIDTH).y, 6);
    }

    #[test]
    fn get_cursor_position_stays_in_one_column_when_narrow() {
        let state = FocusState {
            rows: DETAIL_ROWS,
            is_two_column: false,
            focused_y: Some(14),
        };

        assert_eq!(
            state.get_cursor_position(NARROW_WIDTH),
            Position {
                x: LEFT_COLUMN_VALUE_X,
                y: 14,
            }
        );
    }

    #[test]
    fn get_cursor_position_returns_default_when_unfocused() {
        let state = FocusState::new(DETAIL_ROWS);

        assert_eq!(
            state.get_cursor_position(NARROW_WIDTH),
            Position {
                x: LEFT_COLUMN_VALUE_X,
                y: 0
            }
        );
    }

    #[test]
    fn get_cursor_position_tracks_focus_event_changes() {
        let mut state = FocusState::new(DETAIL_ROWS);

        state.focus_event(FocusEvent::CursorEnteredFromAbove);
        assert_eq!(
            state.get_cursor_position(NARROW_WIDTH),
            Position {
                x: LEFT_COLUMN_VALUE_X,
                y: 0
            }
        );

        state.focus_event(FocusEvent::CursorEnteredFromBelow);
        assert_eq!(
            state.get_cursor_position(NARROW_WIDTH),
            Position {
                x: LEFT_COLUMN_VALUE_X,
                y: 14
            }
        );

        state.focus_event(FocusEvent::Unfocused);
        assert_eq!(
            state.get_cursor_position(NARROW_WIDTH),
            Position {
                x: LEFT_COLUMN_VALUE_X,
                y: 0
            }
        );
    }

    #[test]
    fn get_cursor_position_tracks_process_event_changes() {
        let mut state = FocusState::new(DETAIL_ROWS);
        state.focus_event(FocusEvent::CursorEnteredFromAbove);

        state.process_event(key_event(KeyCode::Char('j')));

        assert_eq!(
            state.get_cursor_position(NARROW_WIDTH),
            Position {
                x: LEFT_COLUMN_VALUE_X,
                y: 1
            }
        );

        state.focus_event(FocusEvent::CursorEnteredFromBelow);

        state.process_event(key_event(KeyCode::Char('k')));

        assert_eq!(
            state.get_cursor_position(NARROW_WIDTH),
            Position {
                x: LEFT_COLUMN_VALUE_X,
                y: 13
            }
        );
    }

    #[test]
    fn process_event_j_moves_focus_down() {
        let mut state = FocusState::new(DETAIL_ROWS);
        state.focus_event(FocusEvent::CursorEnteredFromAbove);

        let result = state.process_event(key_event(KeyCode::Char('j')));

        assert!(matches!(result, Some(EventProcessResult::Handled)));
        assert_eq!(state.focused_y(), Some(1));
    }

    #[test]
    fn process_event_j_on_last_line_returns_leave_from_below() {
        let mut state = FocusState::new(DETAIL_ROWS);
        state.focus_event(FocusEvent::CursorEnteredFromBelow);

        let result = state.process_event(key_event(KeyCode::Char('j')));

        assert!(matches!(
            result,
            Some(EventProcessResult::CursorLeavedFromBelow)
        ));
        assert_eq!(state.focused_y(), Some(14));
        assert_eq!(
            state.get_cursor_position(NARROW_WIDTH),
            Position {
                x: LEFT_COLUMN_VALUE_X,
                y: 14
            }
        );
    }

    #[test]
    fn process_event_k_on_first_line_returns_leave_from_above() {
        let mut state = FocusState::new(DETAIL_ROWS);
        state.focus_event(FocusEvent::CursorEnteredFromAbove);

        let result = state.process_event(key_event(KeyCode::Char('k')));

        assert!(matches!(
            result,
            Some(EventProcessResult::CursorLeavedFromAbove)
        ));
        assert_eq!(state.focused_y(), Some(0));
        assert_eq!(
            state.get_cursor_position(NARROW_WIDTH),
            Position {
                x: LEFT_COLUMN_VALUE_X,
                y: 0
            }
        );
    }

    #[test]
    fn process_event_e_returns_the_focused_row_without_moving_focus() {
        for (focused_y, expected) in [
            (0, PropertyRow::Author),
            (1, PropertyRow::CreatedOn),
            (2, PropertyRow::UpdatedOn),
            (3, PropertyRow::Status),
            (4, PropertyRow::Tracker),
            (5, PropertyRow::Priority),
            (6, PropertyRow::Project),
            (7, PropertyRow::AssignedTo),
            (8, PropertyRow::TargetVersion),
            (9, PropertyRow::StartDate),
            (10, PropertyRow::DueDate),
            (11, PropertyRow::DoneRatio),
            (12, PropertyRow::EstimatedHours),
            (13, PropertyRow::SpentHours),
            (14, PropertyRow::Category),
        ] {
            let mut state = FocusState {
                rows: DETAIL_ROWS,
                is_two_column: false,
                focused_y: Some(focused_y),
            };

            let result = state.process_event(key_event(KeyCode::Char('e')));

            assert!(
                matches!(result, Some(EventProcessResult::EditRequested(row)) if row == expected),
                "{focused_y}"
            );
            assert_eq!(state.focused_y(), Some(focused_y));
        }
    }

    #[test]
    fn process_event_e_on_draft_rows_returns_the_row_of_that_layout() {
        for (focused_y, expected) in [
            (0, PropertyRow::Status),
            (3, PropertyRow::Project),
            (10, PropertyRow::Category),
        ] {
            let mut state = FocusState {
                rows: DRAFT_ROWS,
                is_two_column: false,
                focused_y: Some(focused_y),
            };

            let result = state.process_event(key_event(KeyCode::Char('e')));

            assert!(
                matches!(result, Some(EventProcessResult::EditRequested(row)) if row == expected),
                "{focused_y}"
            );
        }
    }

    fn two_column_state(focused_y: u16) -> FocusState {
        two_column_state_with(DETAIL_ROWS, focused_y)
    }

    fn two_column_state_with(rows: &'static [PropertyRow], focused_y: u16) -> FocusState {
        let mut state = FocusState::new(rows);
        state.update(true);
        state.focused_y = Some(focused_y);
        state
    }

    #[test]
    fn process_event_l_and_h_switch_columns_keeping_row_when_wide() {
        let mut state = two_column_state(3);

        state.process_event(key_event(KeyCode::Char('l')));
        assert_eq!(state.focused_y(), Some(11));

        state.process_event(key_event(KeyCode::Char('h')));
        assert_eq!(state.focused_y(), Some(3));
    }

    #[test]
    fn process_event_l_on_left_bottom_moves_to_right_bottom_when_wide() {
        let mut state = two_column_state(7);

        state.process_event(key_event(KeyCode::Char('l')));

        assert_eq!(state.focused_y(), Some(14));
    }

    #[test]
    fn process_event_h_on_left_column_and_l_on_right_column_keep_focus_when_wide() {
        let mut state = two_column_state(2);
        state.process_event(key_event(KeyCode::Char('h')));
        assert_eq!(state.focused_y(), Some(2));

        let mut state = two_column_state(10);
        state.process_event(key_event(KeyCode::Char('l')));
        assert_eq!(state.focused_y(), Some(10));
    }

    #[test]
    fn process_event_h_and_l_are_ignored_when_narrow() {
        let mut state = FocusState {
            rows: DETAIL_ROWS,
            is_two_column: false,
            focused_y: Some(3),
        };

        state.process_event(key_event(KeyCode::Char('l')));
        assert_eq!(state.focused_y(), Some(3));

        state.process_event(key_event(KeyCode::Char('h')));
        assert_eq!(state.focused_y(), Some(3));
    }

    #[test]
    fn process_event_j_on_column_bottom_returns_leave_from_below_when_wide() {
        for bottom in [7, 14] {
            let mut state = two_column_state(bottom);

            let result = state.process_event(key_event(KeyCode::Char('j')));

            assert!(matches!(
                result,
                Some(EventProcessResult::CursorLeavedFromBelow)
            ));
            assert_eq!(state.focused_y(), Some(bottom));
        }
    }

    #[test]
    fn process_event_k_on_column_top_returns_leave_from_above_when_wide() {
        for top in [0, 8] {
            let mut state = two_column_state(top);

            let result = state.process_event(key_event(KeyCode::Char('k')));

            assert!(matches!(
                result,
                Some(EventProcessResult::CursorLeavedFromAbove)
            ));
            assert_eq!(state.focused_y(), Some(top));
        }
    }

    #[test]
    fn focus_event_from_below_enters_left_column_bottom_when_wide() {
        let mut state = FocusState::new(DETAIL_ROWS);
        state.update(true);

        state.focus_event(FocusEvent::CursorEnteredFromBelow);

        assert_eq!(state.focused_y(), Some(7));
    }

    // 下書きの11行は左6行・右5行に分かれる
    #[test]
    fn draft_rows_l_and_h_switch_columns_keeping_row_when_wide() {
        let mut state = two_column_state_with(DRAFT_ROWS, 2);

        state.process_event(key_event(KeyCode::Char('l')));
        assert_eq!(state.focused_y(), Some(8));

        state.process_event(key_event(KeyCode::Char('h')));
        assert_eq!(state.focused_y(), Some(2));
    }

    #[test]
    fn draft_rows_l_on_left_bottom_moves_to_right_bottom_when_wide() {
        let mut state = two_column_state_with(DRAFT_ROWS, 5);

        state.process_event(key_event(KeyCode::Char('l')));

        assert_eq!(state.focused_y(), Some(10));
    }

    #[test]
    fn draft_rows_j_on_column_bottom_returns_leave_from_below_when_wide() {
        for bottom in [5, 10] {
            let mut state = two_column_state_with(DRAFT_ROWS, bottom);

            let result = state.process_event(key_event(KeyCode::Char('j')));

            assert!(matches!(
                result,
                Some(EventProcessResult::CursorLeavedFromBelow)
            ));
            assert_eq!(state.focused_y(), Some(bottom));
        }
    }

    #[test]
    fn draft_rows_k_on_column_top_returns_leave_from_above_when_wide() {
        for top in [0, 6] {
            let mut state = two_column_state_with(DRAFT_ROWS, top);

            let result = state.process_event(key_event(KeyCode::Char('k')));

            assert!(matches!(
                result,
                Some(EventProcessResult::CursorLeavedFromAbove)
            ));
            assert_eq!(state.focused_y(), Some(top));
        }
    }

    #[test]
    fn draft_rows_focus_event_from_below_enters_left_column_bottom_when_wide() {
        let mut state = FocusState::new(DRAFT_ROWS);
        state.update(true);

        state.focus_event(FocusEvent::CursorEnteredFromBelow);

        assert_eq!(state.focused_y(), Some(5));
    }

    #[test]
    fn draft_rows_focus_event_from_below_enters_last_row_when_narrow() {
        let mut state = FocusState::new(DRAFT_ROWS);

        state.focus_event(FocusEvent::CursorEnteredFromBelow);

        assert_eq!(state.focused_y(), Some(10));
    }
}
