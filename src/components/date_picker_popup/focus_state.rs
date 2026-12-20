use crate::platform::input::{InputEvent, KeyCode, KeyEvent};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FocusField {
    Date(DateField),
    CalendarButton,
    Cancel,
    /// 開いている間はhjklなどの操作を閉じるまでカレンダー内に留める
    Calendar,
}

/// 文字を入力できる日付の欄。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DateField {
    Year,
    Month,
    Day,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventProcessResult {
    ConfirmInput,
    CalendarOpened,
    /// カレンダーで選んだ日付を確定して、カレンダーから出た。
    CalendarDateApplied,
    MoveFocusedDate(i64),
    MoveFocusedMonth(i32),
    Canceled,
    InputKey(DateField, KeyEvent),
    Handled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    FocusNext,
    FocusPrevious,
    FocusLeft,
    FocusRight,
    FocusDown,
    FocusUp,
    MoveFocusedDate(i64),
    MoveFocusedMonth(i32),
    Confirm,
    Cancel,
    CloseCalendar,
    InputKey(DateField, KeyEvent),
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
        let action = self.interpret_key_event(key)?;
        Some(self.apply_action(action))
    }

    pub fn field(&self) -> FocusField {
        self.field
    }

    fn interpret_key_event(&self, key: KeyEvent) -> Option<Action> {
        if self.field == FocusField::Calendar {
            return Self::interpret_calendar_key_event(key);
        }
        match key.code {
            KeyCode::Tab => Some(Action::FocusNext),
            KeyCode::BackTab => Some(Action::FocusPrevious),
            KeyCode::Enter => Some(Action::Confirm),
            KeyCode::Esc => Some(Action::Cancel),
            KeyCode::Char('h') => Some(Action::FocusLeft),
            KeyCode::Char('l') => Some(Action::FocusRight),
            KeyCode::Char('j') => Some(Action::FocusDown),
            KeyCode::Char('k') => Some(Action::FocusUp),
            KeyCode::Char('q')
                if matches!(self.field, FocusField::CalendarButton | FocusField::Cancel) =>
            {
                Some(Action::Cancel)
            }
            _ => match self.field {
                FocusField::Date(field) => Some(Action::InputKey(field, key)),
                FocusField::CalendarButton | FocusField::Cancel | FocusField::Calendar => None,
            },
        }
    }

    fn interpret_calendar_key_event(key: KeyEvent) -> Option<Action> {
        match key.code {
            KeyCode::Enter => Some(Action::Confirm),
            KeyCode::Esc | KeyCode::Char('q') => Some(Action::CloseCalendar),
            KeyCode::Char('h') => Some(Action::MoveFocusedDate(-1)),
            KeyCode::Char('l') => Some(Action::MoveFocusedDate(1)),
            KeyCode::Char('j') => Some(Action::MoveFocusedDate(7)),
            KeyCode::Char('k') => Some(Action::MoveFocusedDate(-7)),
            KeyCode::Char('D') if key.modifiers.is_shift() => Some(Action::MoveFocusedMonth(1)),
            KeyCode::Char('U') if key.modifiers.is_shift() => Some(Action::MoveFocusedMonth(-1)),
            _ => None,
        }
    }

    fn apply_action(&mut self, action: Action) -> EventProcessResult {
        match action {
            Action::FocusNext => self.focus_next(),
            Action::FocusPrevious => self.focus_previous(),
            Action::FocusLeft => self.focus_left(),
            Action::FocusRight => self.focus_right(),
            Action::FocusDown => self.focus_down(),
            Action::FocusUp => self.focus_up(),
            Action::MoveFocusedDate(days) => return EventProcessResult::MoveFocusedDate(days),
            Action::MoveFocusedMonth(months) => {
                return EventProcessResult::MoveFocusedMonth(months);
            }
            Action::Confirm => return self.confirm(),
            Action::Cancel => return EventProcessResult::Canceled,
            Action::CloseCalendar => self.field = FocusField::CalendarButton,
            Action::InputKey(field, key) => return EventProcessResult::InputKey(field, key),
        }
        EventProcessResult::Handled
    }

    fn confirm(&mut self) -> EventProcessResult {
        match self.field {
            FocusField::Date(_) => EventProcessResult::ConfirmInput,
            FocusField::CalendarButton => {
                self.field = FocusField::Calendar;
                EventProcessResult::CalendarOpened
            }
            FocusField::Calendar => {
                self.field = FocusField::CalendarButton;
                EventProcessResult::CalendarDateApplied
            }
            FocusField::Cancel => EventProcessResult::Canceled,
        }
    }

    // Calendarは開閉で出入りするため、Tab順に含めない
    fn focus_next(&mut self) {
        self.field = match self.field {
            FocusField::Date(DateField::Year) => FocusField::Date(DateField::Month),
            FocusField::Date(DateField::Month) => FocusField::Date(DateField::Day),
            FocusField::Date(DateField::Day) => FocusField::CalendarButton,
            FocusField::CalendarButton => FocusField::Cancel,
            field => field,
        };
    }

    fn focus_previous(&mut self) {
        self.field = match self.field {
            FocusField::Date(DateField::Month) => FocusField::Date(DateField::Year),
            FocusField::Date(DateField::Day) => FocusField::Date(DateField::Month),
            FocusField::CalendarButton => FocusField::Date(DateField::Day),
            FocusField::Cancel => FocusField::CalendarButton,
            field => field,
        };
    }

    fn focus_left(&mut self) {
        self.field = match self.field {
            FocusField::Date(DateField::Month) => FocusField::Date(DateField::Year),
            FocusField::Date(DateField::Day) => FocusField::Date(DateField::Month),
            FocusField::Cancel => FocusField::CalendarButton,
            field => field,
        };
    }

    fn focus_right(&mut self) {
        self.field = match self.field {
            FocusField::Date(DateField::Year) => FocusField::Date(DateField::Month),
            FocusField::Date(DateField::Month) => FocusField::Date(DateField::Day),
            FocusField::CalendarButton => FocusField::Cancel,
            field => field,
        };
    }

    fn focus_down(&mut self) {
        self.field = match self.field {
            FocusField::Date(_) => FocusField::CalendarButton,
            field => field,
        };
    }

    fn focus_up(&mut self) {
        self.field = match self.field {
            FocusField::CalendarButton | FocusField::Cancel => FocusField::Date(DateField::Year),
            field => field,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::input::KeyModifiers;

    fn key_event(code: KeyCode) -> InputEvent {
        InputEvent::Key(KeyEvent::new(code, KeyModifiers::none()))
    }

    fn shift_key_event(c: char) -> InputEvent {
        InputEvent::Key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::shift()))
    }

    fn state_at(field: FocusField) -> FocusState {
        FocusState { field }
    }

    fn assert_moves(state: &mut FocusState, code: KeyCode, expected: FocusField) {
        assert_eq!(
            state.process_event(key_event(code)),
            Some(EventProcessResult::Handled)
        );
        assert_eq!(state.field(), expected);
    }

    #[test]
    fn new_focuses_year_input() {
        assert_eq!(FocusState::new().field(), FocusField::Date(DateField::Year));
    }

    #[test]
    fn tab_and_shift_tab_move_focus_in_widget_order_without_calendar() {
        let mut state = FocusState::new();

        assert_moves(&mut state, KeyCode::Tab, FocusField::Date(DateField::Month));
        assert_moves(&mut state, KeyCode::Tab, FocusField::Date(DateField::Day));
        assert_moves(&mut state, KeyCode::Tab, FocusField::CalendarButton);
        assert_moves(&mut state, KeyCode::Tab, FocusField::Cancel);
        assert_moves(&mut state, KeyCode::Tab, FocusField::Cancel);

        assert_moves(&mut state, KeyCode::BackTab, FocusField::CalendarButton);
        assert_moves(
            &mut state,
            KeyCode::BackTab,
            FocusField::Date(DateField::Day),
        );
        assert_moves(
            &mut state,
            KeyCode::BackTab,
            FocusField::Date(DateField::Month),
        );
        assert_moves(
            &mut state,
            KeyCode::BackTab,
            FocusField::Date(DateField::Year),
        );
        assert_moves(
            &mut state,
            KeyCode::BackTab,
            FocusField::Date(DateField::Year),
        );
    }

    #[test]
    fn h_and_l_move_focus_between_date_inputs() {
        let mut state = FocusState::new();

        assert_moves(
            &mut state,
            KeyCode::Char('l'),
            FocusField::Date(DateField::Month),
        );
        assert_moves(
            &mut state,
            KeyCode::Char('l'),
            FocusField::Date(DateField::Day),
        );
        assert_moves(
            &mut state,
            KeyCode::Char('l'),
            FocusField::Date(DateField::Day),
        );
        assert_moves(
            &mut state,
            KeyCode::Char('h'),
            FocusField::Date(DateField::Month),
        );
        assert_moves(
            &mut state,
            KeyCode::Char('h'),
            FocusField::Date(DateField::Year),
        );
        assert_moves(
            &mut state,
            KeyCode::Char('h'),
            FocusField::Date(DateField::Year),
        );
    }

    #[test]
    fn h_and_l_move_focus_between_buttons() {
        let mut state = state_at(FocusField::CalendarButton);

        assert_moves(&mut state, KeyCode::Char('l'), FocusField::Cancel);
        assert_moves(&mut state, KeyCode::Char('l'), FocusField::Cancel);
        assert_moves(&mut state, KeyCode::Char('h'), FocusField::CalendarButton);
        assert_moves(&mut state, KeyCode::Char('h'), FocusField::CalendarButton);
    }

    #[test]
    fn j_moves_from_each_date_input_to_calendar_button() {
        for field in [DateField::Year, DateField::Month, DateField::Day] {
            let mut state = state_at(FocusField::Date(field));

            assert_moves(&mut state, KeyCode::Char('j'), FocusField::CalendarButton);
        }
    }

    #[test]
    fn k_moves_from_each_button_to_year_input() {
        for field in [FocusField::CalendarButton, FocusField::Cancel] {
            let mut state = state_at(field);

            assert_moves(
                &mut state,
                KeyCode::Char('k'),
                FocusField::Date(DateField::Year),
            );
        }
    }

    #[test]
    fn enter_on_date_input_confirms_input_without_moving_focus() {
        let mut state = state_at(FocusField::Date(DateField::Day));

        assert_eq!(
            state.process_event(key_event(KeyCode::Enter)),
            Some(EventProcessResult::ConfirmInput)
        );
        assert_eq!(state.field(), FocusField::Date(DateField::Day));
    }

    #[test]
    fn enter_on_calendar_button_enters_calendar() {
        let mut state = state_at(FocusField::CalendarButton);

        assert_eq!(
            state.process_event(key_event(KeyCode::Enter)),
            Some(EventProcessResult::CalendarOpened)
        );
        assert_eq!(state.field(), FocusField::Calendar);
    }

    #[test]
    fn enter_on_calendar_applies_date_and_returns_to_calendar_button() {
        let mut state = state_at(FocusField::Calendar);

        assert_eq!(
            state.process_event(key_event(KeyCode::Enter)),
            Some(EventProcessResult::CalendarDateApplied)
        );
        assert_eq!(state.field(), FocusField::CalendarButton);
    }

    #[test]
    fn q_and_esc_on_calendar_return_to_calendar_button() {
        for code in [KeyCode::Char('q'), KeyCode::Esc] {
            let mut state = state_at(FocusField::Calendar);

            assert_moves(&mut state, code, FocusField::CalendarButton);
        }
    }

    #[test]
    fn calendar_keeps_focus_on_tab_and_shift_tab() {
        for code in [KeyCode::Tab, KeyCode::BackTab] {
            let mut state = state_at(FocusField::Calendar);

            assert_eq!(state.process_event(key_event(code)), None);
            assert_eq!(state.field(), FocusField::Calendar);
        }
    }

    #[test]
    fn calendar_hjkl_and_shift_d_u_move_focused_date() {
        let mut state = state_at(FocusField::Calendar);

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
            assert_eq!(state.process_event(event), Some(expected));
            assert_eq!(state.field(), FocusField::Calendar);
        }
    }

    #[test]
    fn q_and_enter_on_buttons_cancel() {
        for (field, code) in [
            (FocusField::CalendarButton, KeyCode::Char('q')),
            (FocusField::Cancel, KeyCode::Char('q')),
            (FocusField::Cancel, KeyCode::Enter),
        ] {
            let mut state = state_at(field);

            assert_eq!(
                state.process_event(key_event(code)),
                Some(EventProcessResult::Canceled)
            );
        }
    }

    #[test]
    fn esc_on_date_inputs_and_buttons_cancels() {
        for field in [
            FocusField::Date(DateField::Year),
            FocusField::Date(DateField::Month),
            FocusField::Date(DateField::Day),
            FocusField::CalendarButton,
            FocusField::Cancel,
        ] {
            let mut state = state_at(field);

            assert_eq!(
                state.process_event(key_event(KeyCode::Esc)),
                Some(EventProcessResult::Canceled)
            );
        }
    }

    #[test]
    fn other_keys_on_date_input_are_input_to_that_field() {
        for code in [KeyCode::Char('q'), KeyCode::Char('5'), KeyCode::Backspace] {
            let mut state = state_at(FocusField::Date(DateField::Month));

            assert_eq!(
                state.process_event(key_event(code)),
                Some(EventProcessResult::InputKey(
                    DateField::Month,
                    KeyEvent::new(code, KeyModifiers::none())
                ))
            );
            assert_eq!(state.field(), FocusField::Date(DateField::Month));
        }
    }

    #[test]
    fn other_keys_on_buttons_and_calendar_are_not_interpreted() {
        for field in [
            FocusField::CalendarButton,
            FocusField::Cancel,
            FocusField::Calendar,
        ] {
            let mut state = state_at(field);

            assert_eq!(state.process_event(key_event(KeyCode::Char('5'))), None);
            assert_eq!(state.field(), field);
        }
    }
}
