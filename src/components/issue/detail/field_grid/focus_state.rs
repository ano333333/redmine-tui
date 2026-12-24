use ratatui::layout::Position;

use super::widget::{VALUE_X, is_two_column, left_column_len, right_column_x};
use crate::platform::input::{InputEvent, KeyCode};
use crate::widgets::gutter::GUTTER_WIDTH;

pub enum FocusEvent {
    Unfocused,
    CursorEnteredFromAbove,
    CursorEnteredFromBelow,
}

#[derive(Debug, PartialEq, Eq)]
pub enum EventProcessResult {
    CursorLeavedFromAbove,
    CursorLeavedFromBelow,
    /// focus中の項目の位置を持つ。
    EditRequested(usize),
    Handled,
}

pub struct FieldGridFocusState {
    field_count: usize,
    is_two_column: bool,
    focused_index: Option<usize>,
}

impl FieldGridFocusState {
    pub fn new(field_count: usize) -> Self {
        Self {
            field_count,
            is_two_column: false,
            focused_index: None,
        }
    }

    /// focus中の項目がなくなったときは最後の項目へ寄せ、項目が0件ならfocusを外す。
    pub fn update(&mut self, field_count: usize, is_two_column: bool) {
        self.field_count = field_count;
        self.is_two_column = is_two_column;
        self.focused_index = self
            .focused_index
            .zip(field_count.checked_sub(1))
            .map(|(index, last_index)| index.min(last_index));
    }

    pub fn process_event(&mut self, event: InputEvent) -> Option<EventProcessResult> {
        let InputEvent::Key(key) = event;
        let index = self.focused_index?;
        let first_column_len = self.first_column_len();
        let is_column_top = index == 0 || index == first_column_len;
        let is_column_bottom = index + 1 == first_column_len || index + 1 == self.field_count;

        let next_index = match key.code {
            KeyCode::Char('j') if is_column_bottom => {
                return Some(EventProcessResult::CursorLeavedFromBelow);
            }
            KeyCode::Char('j') => index + 1,
            KeyCode::Char('k') if is_column_top => {
                return Some(EventProcessResult::CursorLeavedFromAbove);
            }
            KeyCode::Char('k') => index - 1,
            KeyCode::Char('h') if index >= first_column_len => index - first_column_len,
            KeyCode::Char('l') if self.is_two_column && index < first_column_len => {
                // 項目数が奇数だと右カラムは1行少ないので、左カラム最下行からは右カラム最下行へ寄せる
                (index + first_column_len).min(self.field_count - 1)
            }
            KeyCode::Char('h' | 'l') => index,
            KeyCode::Char('e') => return Some(EventProcessResult::EditRequested(index)),
            _ => return None,
        };
        self.focused_index = Some(next_index);
        Some(EventProcessResult::Handled)
    }

    /// 項目が0件のときはfocusを受け取らない。
    pub fn focus_event(&mut self, event: FocusEvent) {
        self.focused_index = match event {
            FocusEvent::Unfocused => None,
            FocusEvent::CursorEnteredFromAbove => self.has_fields().then_some(0),
            // 2カラム時は左カラムの最下行へ入る
            FocusEvent::CursorEnteredFromBelow => self.first_column_len().checked_sub(1),
        };
    }

    /// 2カラム表示では、フォーカス項目のインデックスを (列, 行) へ写す。
    pub fn get_cursor_position(&self, width: u16) -> Position {
        let index = self.focused_index.unwrap_or(0);
        let split_at = left_column_len(self.field_count);
        let (column_x, row) = if is_two_column(width) && index >= split_at {
            (right_column_x(width), index - split_at)
        } else {
            (GUTTER_WIDTH, index)
        };
        Position::new(column_x + VALUE_X, row as u16)
    }

    pub fn focused_index(&self) -> Option<usize> {
        self.focused_index
    }

    pub fn has_fields(&self) -> bool {
        self.field_count > 0
    }

    fn first_column_len(&self) -> usize {
        if self.is_two_column {
            left_column_len(self.field_count)
        } else {
            self.field_count
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::input::{KeyEvent, KeyModifiers};

    /// 2カラムに畳まない幅。
    const NARROW_WIDTH: u16 = 40;
    /// 2カラムに畳む幅。
    const WIDE_WIDTH: u16 = 100;

    fn state(field_count: usize, is_two_column: bool, focused_index: usize) -> FieldGridFocusState {
        FieldGridFocusState {
            field_count,
            is_two_column,
            focused_index: Some(focused_index),
        }
    }

    fn press(state: &mut FieldGridFocusState, key: char) -> Option<EventProcessResult> {
        state.process_event(InputEvent::Key(KeyEvent::new(
            KeyCode::Char(key),
            KeyModifiers::none(),
        )))
    }

    /// 15項目は左8行・右7行、11項目は左6行・右5行に分かれる。
    fn assert_moves(is_two_column: bool, key: char, cases: &[(usize, usize, usize)]) {
        for &(field_count, from, to) in cases {
            let mut state = state(field_count, is_two_column, from);

            let result = press(&mut state, key);

            let case = format!("{key} from {from} of {field_count}");
            assert_eq!(result, Some(EventProcessResult::Handled), "{case}");
            assert_eq!(state.focused_index(), Some(to), "{case}");
        }
    }

    #[test]
    fn keys_are_ignored_when_unfocused() {
        for key in ['h', 'j', 'k', 'l', 'e'] {
            let mut state = FieldGridFocusState::new(15);

            assert_eq!(press(&mut state, key), None);
            assert_eq!(state.focused_index(), None);
        }
    }

    #[test]
    fn unknown_key_is_not_handled() {
        let mut state = state(15, false, 3);

        assert_eq!(press(&mut state, 'x'), None);
        assert_eq!(state.focused_index(), Some(3));
    }

    #[test]
    fn e_requests_editing_the_focused_field_without_moving_focus() {
        let mut state = state(15, true, 11);

        assert_eq!(
            press(&mut state, 'e'),
            Some(EventProcessResult::EditRequested(11))
        );
        assert_eq!(state.focused_index(), Some(11));
    }

    #[test]
    fn unfocused_event_clears_focus() {
        let mut state = state(15, false, 3);

        state.focus_event(FocusEvent::Unfocused);

        assert_eq!(state.focused_index(), None);
    }

    #[test]
    fn entering_from_above_focuses_the_first_field() {
        for is_two_column in [false, true] {
            let mut state = FieldGridFocusState::new(15);
            state.update(15, is_two_column);

            state.focus_event(FocusEvent::CursorEnteredFromAbove);

            assert_eq!(state.focused_index(), Some(0));
        }
    }

    #[test]
    fn entering_from_below_focuses_the_bottom_of_the_first_column() {
        for (field_count, is_two_column, expected) in [
            (15, false, 14),
            (15, true, 7),
            (11, false, 10),
            (11, true, 5),
            (1, false, 0),
            (1, true, 0),
        ] {
            let mut state = FieldGridFocusState::new(field_count);
            state.update(field_count, is_two_column);

            state.focus_event(FocusEvent::CursorEnteredFromBelow);

            assert_eq!(
                state.focused_index(),
                Some(expected),
                "{field_count} fields, two columns: {is_two_column}"
            );
        }
    }

    #[test]
    fn entering_a_grid_without_fields_does_not_focus() {
        for is_two_column in [false, true] {
            let mut state = FieldGridFocusState::new(0);
            state.update(0, is_two_column);

            state.focus_event(FocusEvent::CursorEnteredFromAbove);
            assert_eq!(state.focused_index(), None);

            state.focus_event(FocusEvent::CursorEnteredFromBelow);
            assert_eq!(state.focused_index(), None);
        }
    }

    #[test]
    fn update_keeps_focus_within_the_new_field_count() {
        for (from, field_count, expected) in [
            (4, 3, Some(2)),
            (2, 3, Some(2)),
            (4, 1, Some(0)),
            (4, 8, Some(4)),
            (4, 0, None),
        ] {
            let mut state = state(5, false, from);

            state.update(field_count, false);

            assert_eq!(
                state.focused_index(),
                expected,
                "{from} of 5 fields, updated to {field_count}"
            );
        }
    }

    #[test]
    fn update_does_not_focus_an_unfocused_grid() {
        let mut state = FieldGridFocusState::new(0);

        state.update(5, false);

        assert_eq!(state.focused_index(), None);
    }

    #[test]
    fn j_and_k_move_within_a_column() {
        // 1カラムでは、2カラム時の境目(7と8の間)も続けて移動する。
        assert_moves(false, 'j', &[(15, 0, 1), (15, 7, 8)]);
        assert_moves(false, 'k', &[(15, 14, 13), (15, 8, 7)]);
        assert_moves(true, 'j', &[(15, 0, 1), (15, 8, 9)]);
        assert_moves(true, 'k', &[(15, 7, 6), (15, 14, 13)]);
    }

    #[test]
    fn j_on_column_bottom_leaves_from_below_keeping_focus() {
        for (field_count, is_two_column, bottom) in [
            (15, false, 14),
            (15, true, 7),
            (15, true, 14),
            (11, true, 5),
            (11, true, 10),
            (1, false, 0),
            (1, true, 0),
        ] {
            let mut state = state(field_count, is_two_column, bottom);

            assert_eq!(
                press(&mut state, 'j'),
                Some(EventProcessResult::CursorLeavedFromBelow),
                "{bottom} of {field_count}, two columns: {is_two_column}"
            );
            assert_eq!(state.focused_index(), Some(bottom));
        }
    }

    #[test]
    fn k_on_column_top_leaves_from_above_keeping_focus() {
        for (field_count, is_two_column, top) in [
            (15, false, 0),
            (15, true, 0),
            (15, true, 8),
            (11, true, 0),
            (11, true, 6),
            (1, false, 0),
            (1, true, 0),
        ] {
            let mut state = state(field_count, is_two_column, top);

            assert_eq!(
                press(&mut state, 'k'),
                Some(EventProcessResult::CursorLeavedFromAbove),
                "{top} of {field_count}, two columns: {is_two_column}"
            );
            assert_eq!(state.focused_index(), Some(top));
        }
    }

    #[test]
    fn l_and_h_switch_columns_keeping_the_row() {
        assert_moves(true, 'l', &[(15, 3, 11), (11, 2, 8)]);
        assert_moves(true, 'h', &[(15, 11, 3), (11, 8, 2)]);
    }

    #[test]
    fn l_on_the_left_bottom_without_a_right_row_moves_to_the_right_bottom() {
        assert_moves(true, 'l', &[(15, 7, 14), (11, 5, 10)]);
    }

    #[test]
    fn h_and_l_without_a_column_to_move_to_keep_focus() {
        assert_moves(true, 'h', &[(15, 2, 2), (1, 0, 0)]);
        assert_moves(true, 'l', &[(15, 10, 10), (1, 0, 0)]);
        assert_moves(false, 'h', &[(15, 3, 3), (15, 11, 11)]);
        assert_moves(false, 'l', &[(15, 3, 3), (1, 0, 0)]);
    }

    #[test]
    fn cursor_is_at_the_value_of_the_focused_field() {
        // 左カラムの値は、縦線2桁 + ラベル14桁の16桁目から始まる。
        // 幅100の本文98桁は、間の2桁を除いて48桁ずつに分かれる。
        // 右カラムの値は、2 + 48 + 2 + 14 = 66桁目から始まる。
        for (width, focused_index, expected) in [
            (NARROW_WIDTH, 0, Position::new(16, 0)),
            (NARROW_WIDTH, 14, Position::new(16, 14)),
            (WIDE_WIDTH, 7, Position::new(16, 7)),
            (WIDE_WIDTH, 8, Position::new(66, 0)),
            (WIDE_WIDTH, 14, Position::new(66, 6)),
        ] {
            let state = state(15, false, focused_index);

            assert_eq!(state.get_cursor_position(width), expected);
        }
    }

    #[test]
    fn cursor_is_at_the_first_value_when_unfocused() {
        let state = FieldGridFocusState::new(15);

        assert_eq!(
            state.get_cursor_position(NARROW_WIDTH),
            Position::new(16, 0)
        );
    }
}
