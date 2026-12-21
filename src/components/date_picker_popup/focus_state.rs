use crate::platform::input::{InputEvent, KeyCode, KeyEvent};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FocusField {
    Date(DateField),
    Calendar(CalendarFocus),
    Clear,
    Cancel,
}

/// 文字を入力できる日付の欄。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DateField {
    Year,
    Month,
    Day,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CalendarFocus {
    /// カレンダー全体を選んでいて、hjklはほかの欄への移動に使う。
    Whole,
    /// 日付を選んでいる間は、hjklなどの操作を抜けるまでカレンダー内に留める。
    Day,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventProcessResult {
    ConfirmInput,
    CalendarDayEntered,
    CalendarDayLeft,
    ConfirmCalendarDate,
    ConfirmClear,
    MoveFocusedDate(i64),
    MoveFocusedMonth(i32),
    Canceled,
    InputKey(DateField, KeyEvent),
    Handled,
}

pub struct FocusState {
    field: FocusField,
}

impl FocusState {
    pub fn new() -> Self {
        Self {
            field: FocusField::Date(DateField::Year),
        }
    }

    pub fn process_event(&mut self, event: InputEvent) -> Option<EventProcessResult> {
        let InputEvent::Key(key) = event;
        match self.field {
            FocusField::Date(field) => Some(self.process_date_key(field, key)),
            FocusField::Calendar(CalendarFocus::Whole) => self.process_whole_calendar_key(key),
            FocusField::Calendar(CalendarFocus::Day) => self.process_calendar_day_key(key),
            FocusField::Clear => self.process_clear_key(key),
            FocusField::Cancel => self.process_cancel_key(key),
        }
    }

    pub fn field(&self) -> FocusField {
        self.field
    }

    fn process_date_key(&mut self, field: DateField, key: KeyEvent) -> EventProcessResult {
        self.field = match (key.code, field) {
            (KeyCode::Enter, _) => return EventProcessResult::ConfirmInput,
            (KeyCode::Esc, _) => return EventProcessResult::Canceled,
            (KeyCode::Tab | KeyCode::Char('l'), DateField::Year) => {
                FocusField::Date(DateField::Month)
            }
            (KeyCode::Tab | KeyCode::Char('l'), DateField::Month) => {
                FocusField::Date(DateField::Day)
            }
            (KeyCode::Tab, DateField::Day) | (KeyCode::Char('j'), _) => {
                FocusField::Calendar(CalendarFocus::Whole)
            }
            (KeyCode::BackTab | KeyCode::Char('h'), DateField::Month) => {
                FocusField::Date(DateField::Year)
            }
            (KeyCode::BackTab | KeyCode::Char('h'), DateField::Day) => {
                FocusField::Date(DateField::Month)
            }
            // 端の欄では移動先がないが、文字として入力しない
            (KeyCode::BackTab | KeyCode::Char('h' | 'k' | 'l'), _) => FocusField::Date(field),
            _ => return EventProcessResult::InputKey(field, key),
        };
        EventProcessResult::Handled
    }

    fn process_whole_calendar_key(&mut self, key: KeyEvent) -> Option<EventProcessResult> {
        self.field = match key.code {
            KeyCode::Enter => {
                self.field = FocusField::Calendar(CalendarFocus::Day);
                return Some(EventProcessResult::CalendarDayEntered);
            }
            KeyCode::Esc | KeyCode::Char('q') => return Some(EventProcessResult::Canceled),
            KeyCode::Char('k') => FocusField::Date(DateField::Year),
            KeyCode::BackTab => FocusField::Date(DateField::Day),
            KeyCode::Char('j') | KeyCode::Tab => FocusField::Clear,
            _ => return None,
        };
        Some(EventProcessResult::Handled)
    }

    fn process_calendar_day_key(&mut self, key: KeyEvent) -> Option<EventProcessResult> {
        let result = match key.code {
            KeyCode::Enter => EventProcessResult::ConfirmCalendarDate,
            KeyCode::Esc | KeyCode::Char('q') => {
                self.field = FocusField::Calendar(CalendarFocus::Whole);
                EventProcessResult::CalendarDayLeft
            }
            KeyCode::Tab | KeyCode::BackTab => EventProcessResult::Handled,
            KeyCode::Char('h') => EventProcessResult::MoveFocusedDate(-1),
            KeyCode::Char('l') => EventProcessResult::MoveFocusedDate(1),
            KeyCode::Char('j') => EventProcessResult::MoveFocusedDate(7),
            KeyCode::Char('k') => EventProcessResult::MoveFocusedDate(-7),
            KeyCode::Char('D') if key.modifiers.is_shift() => {
                EventProcessResult::MoveFocusedMonth(1)
            }
            KeyCode::Char('U') if key.modifiers.is_shift() => {
                EventProcessResult::MoveFocusedMonth(-1)
            }
            _ => return None,
        };
        Some(result)
    }

    fn process_clear_key(&mut self, key: KeyEvent) -> Option<EventProcessResult> {
        self.field = match key.code {
            KeyCode::Enter => return Some(EventProcessResult::ConfirmClear),
            KeyCode::Esc | KeyCode::Char('q') => return Some(EventProcessResult::Canceled),
            KeyCode::Char('l') | KeyCode::Tab => FocusField::Cancel,
            KeyCode::Char('k') | KeyCode::BackTab => FocusField::Calendar(CalendarFocus::Whole),
            _ => return None,
        };
        Some(EventProcessResult::Handled)
    }

    fn process_cancel_key(&mut self, key: KeyEvent) -> Option<EventProcessResult> {
        self.field = match key.code {
            KeyCode::Enter | KeyCode::Esc | KeyCode::Char('q') => {
                return Some(EventProcessResult::Canceled);
            }
            KeyCode::Char('h') | KeyCode::BackTab => FocusField::Clear,
            KeyCode::Char('k') => FocusField::Calendar(CalendarFocus::Whole),
            KeyCode::Tab => FocusField::Cancel,
            _ => return None,
        };
        Some(EventProcessResult::Handled)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::input::KeyModifiers;

    const WHOLE: FocusField = FocusField::Calendar(CalendarFocus::Whole);
    const DAY: FocusField = FocusField::Calendar(CalendarFocus::Day);
    const YEAR: FocusField = FocusField::Date(DateField::Year);
    const MONTH: FocusField = FocusField::Date(DateField::Month);
    const DAY_INPUT: FocusField = FocusField::Date(DateField::Day);

    fn key_event(code: KeyCode) -> InputEvent {
        InputEvent::Key(KeyEvent::new(code, KeyModifiers::none()))
    }

    fn shift_key_event(c: char) -> InputEvent {
        InputEvent::Key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::shift()))
    }

    fn state_at(field: FocusField) -> FocusState {
        FocusState { field }
    }

    fn assert_moves(from: FocusField, code: KeyCode, expected: FocusField) {
        let mut state = state_at(from);

        assert_eq!(
            state.process_event(key_event(code)),
            Some(EventProcessResult::Handled),
            "{from:?} {code:?}"
        );
        assert_eq!(state.field(), expected, "{from:?} {code:?}");
    }

    fn assert_result(from: FocusField, event: InputEvent, expected: Option<EventProcessResult>) {
        let mut state = state_at(from);

        assert_eq!(state.process_event(event), expected, "{from:?} {event:?}");
    }

    #[test]
    fn new_focuses_year_input() {
        assert_eq!(FocusState::new().field(), YEAR);
    }

    #[test]
    fn tab_moves_from_year_to_cancel_through_whole_calendar_and_clear() {
        for (from, expected) in [
            (YEAR, MONTH),
            (MONTH, DAY_INPUT),
            (DAY_INPUT, WHOLE),
            (WHOLE, FocusField::Clear),
            (FocusField::Clear, FocusField::Cancel),
            (FocusField::Cancel, FocusField::Cancel),
        ] {
            assert_moves(from, KeyCode::Tab, expected);
        }
    }

    #[test]
    fn back_tab_moves_from_cancel_to_year_through_clear_and_whole_calendar() {
        for (from, expected) in [
            (FocusField::Cancel, FocusField::Clear),
            (FocusField::Clear, WHOLE),
            (WHOLE, DAY_INPUT),
            (DAY_INPUT, MONTH),
            (MONTH, YEAR),
            (YEAR, YEAR),
        ] {
            assert_moves(from, KeyCode::BackTab, expected);
        }
    }

    #[test]
    fn h_and_l_move_focus_between_date_inputs() {
        for (from, code, expected) in [
            (YEAR, 'l', MONTH),
            (MONTH, 'l', DAY_INPUT),
            (DAY_INPUT, 'l', DAY_INPUT),
            (DAY_INPUT, 'h', MONTH),
            (MONTH, 'h', YEAR),
            (YEAR, 'h', YEAR),
        ] {
            assert_moves(from, KeyCode::Char(code), expected);
        }
    }

    #[test]
    fn j_and_k_move_focus_between_rows() {
        for (from, code, expected) in [
            (YEAR, 'j', WHOLE),
            (MONTH, 'j', WHOLE),
            (DAY_INPUT, 'j', WHOLE),
            (WHOLE, 'j', FocusField::Clear),
            (FocusField::Clear, 'k', WHOLE),
            (FocusField::Cancel, 'k', WHOLE),
            (WHOLE, 'k', YEAR),
            (MONTH, 'k', MONTH),
        ] {
            assert_moves(from, KeyCode::Char(code), expected);
        }
    }

    #[test]
    fn h_and_l_move_focus_between_buttons() {
        for (from, code, expected) in [
            (FocusField::Clear, 'l', FocusField::Cancel),
            (FocusField::Cancel, 'h', FocusField::Clear),
        ] {
            assert_moves(from, KeyCode::Char(code), expected);
        }
    }

    #[test]
    fn enter_on_clear_confirms_clear() {
        assert_result(
            FocusField::Clear,
            key_event(KeyCode::Enter),
            Some(EventProcessResult::ConfirmClear),
        );
    }

    #[test]
    fn enter_on_date_input_confirms_input_without_moving_focus() {
        let mut state = state_at(DAY_INPUT);

        assert_eq!(
            state.process_event(key_event(KeyCode::Enter)),
            Some(EventProcessResult::ConfirmInput)
        );
        assert_eq!(state.field(), DAY_INPUT);
    }

    #[test]
    fn enter_on_whole_calendar_focuses_a_day() {
        let mut state = state_at(WHOLE);

        assert_eq!(
            state.process_event(key_event(KeyCode::Enter)),
            Some(EventProcessResult::CalendarDayEntered)
        );
        assert_eq!(state.field(), DAY);
    }

    #[test]
    fn enter_on_calendar_day_confirms_the_calendar_date() {
        assert_result(
            DAY,
            key_event(KeyCode::Enter),
            Some(EventProcessResult::ConfirmCalendarDate),
        );
    }

    #[test]
    fn q_and_esc_on_calendar_day_return_to_whole_calendar() {
        for code in [KeyCode::Char('q'), KeyCode::Esc] {
            let mut state = state_at(DAY);

            assert_eq!(
                state.process_event(key_event(code)),
                Some(EventProcessResult::CalendarDayLeft),
                "{code:?}"
            );
            assert_eq!(state.field(), WHOLE, "{code:?}");
        }
    }

    #[test]
    fn calendar_day_keeps_focus_on_tab_and_shift_tab() {
        for code in [KeyCode::Tab, KeyCode::BackTab] {
            assert_moves(DAY, code, DAY);
        }
    }

    #[test]
    fn calendar_day_hjkl_and_shift_d_u_move_focused_date() {
        for (event, expected) in [
            (
                key_event(KeyCode::Char('h')),
                EventProcessResult::MoveFocusedDate(-1),
            ),
            (
                key_event(KeyCode::Char('l')),
                EventProcessResult::MoveFocusedDate(1),
            ),
            (
                key_event(KeyCode::Char('j')),
                EventProcessResult::MoveFocusedDate(7),
            ),
            (
                key_event(KeyCode::Char('k')),
                EventProcessResult::MoveFocusedDate(-7),
            ),
            (
                shift_key_event('D'),
                EventProcessResult::MoveFocusedMonth(1),
            ),
            (
                shift_key_event('U'),
                EventProcessResult::MoveFocusedMonth(-1),
            ),
        ] {
            let mut state = state_at(DAY);

            assert_eq!(state.process_event(event), Some(expected));
            assert_eq!(state.field(), DAY);
        }
    }

    #[test]
    fn q_and_esc_outside_date_inputs_and_calendar_day_and_enter_on_cancel_cancel() {
        for (field, code) in [
            (WHOLE, KeyCode::Char('q')),
            (WHOLE, KeyCode::Esc),
            (FocusField::Clear, KeyCode::Char('q')),
            (FocusField::Clear, KeyCode::Esc),
            (FocusField::Cancel, KeyCode::Char('q')),
            (FocusField::Cancel, KeyCode::Esc),
            (FocusField::Cancel, KeyCode::Enter),
        ] {
            assert_result(field, key_event(code), Some(EventProcessResult::Canceled));
        }
    }

    #[test]
    fn esc_on_date_inputs_cancels() {
        for field in [YEAR, MONTH, DAY_INPUT] {
            assert_result(
                field,
                key_event(KeyCode::Esc),
                Some(EventProcessResult::Canceled),
            );
        }
    }

    #[test]
    fn other_keys_on_date_input_are_input_to_that_field() {
        for code in [KeyCode::Char('q'), KeyCode::Char('5'), KeyCode::Backspace] {
            let mut state = state_at(MONTH);

            assert_eq!(
                state.process_event(key_event(code)),
                Some(EventProcessResult::InputKey(
                    DateField::Month,
                    KeyEvent::new(code, KeyModifiers::none())
                ))
            );
            assert_eq!(state.field(), MONTH);
        }
    }

    #[test]
    fn uninterpreted_keys_return_none_without_moving_focus() {
        for (field, event) in [
            (WHOLE, key_event(KeyCode::Char('h'))),
            (WHOLE, key_event(KeyCode::Char('l'))),
            (WHOLE, key_event(KeyCode::Char('5'))),
            (WHOLE, shift_key_event('D')),
            (DAY, key_event(KeyCode::Char('5'))),
            (DAY, key_event(KeyCode::Char('D'))),
            (FocusField::Clear, key_event(KeyCode::Char('h'))),
            (FocusField::Clear, key_event(KeyCode::Char('j'))),
            (FocusField::Clear, key_event(KeyCode::Char('5'))),
            (FocusField::Cancel, key_event(KeyCode::Char('l'))),
            (FocusField::Cancel, key_event(KeyCode::Char('j'))),
            (FocusField::Cancel, key_event(KeyCode::Char('5'))),
        ] {
            let mut state = state_at(field);

            assert_eq!(state.process_event(event), None, "{field:?} {event:?}");
            assert_eq!(state.field(), field, "{field:?} {event:?}");
        }
    }
}
