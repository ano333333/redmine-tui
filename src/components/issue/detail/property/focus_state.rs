use ratatui::layout::Position;

use super::super::field_grid::focus_state::{
    EventProcessResult as FieldGridEventProcessResult, FieldGridFocusState, FocusEvent,
};
use super::row::PropertyRow;
use crate::platform::input::{InputEvent, KeyCode};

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

impl From<FieldGridEventProcessResult> for EventProcessResult {
    fn from(result: FieldGridEventProcessResult) -> Self {
        match result {
            FieldGridEventProcessResult::CursorLeavedFromAbove => Self::CursorLeavedFromAbove,
            FieldGridEventProcessResult::CursorLeavedFromBelow => Self::CursorLeavedFromBelow,
            FieldGridEventProcessResult::Handled => Self::Handled,
        }
    }
}

pub struct FocusState {
    rows: &'static [PropertyRow],
    grid: FieldGridFocusState,
}

impl FocusState {
    pub fn new(rows: &'static [PropertyRow]) -> Self {
        Self {
            rows,
            grid: FieldGridFocusState::new(rows.len()),
        }
    }

    pub fn update(&mut self, is_two_column: bool) {
        self.grid.update(self.rows.len(), is_two_column);
    }

    pub fn process_event(&mut self, event: InputEvent) -> Option<EventProcessResult> {
        let InputEvent::Key(key) = event;
        if key.code == KeyCode::Char('e') {
            let row = self.rows[self.focused_index()?];
            return Some(EventProcessResult::EditRequested(row));
        }
        self.grid.process_event(event).map(Into::into)
    }

    pub fn focus_event(&mut self, event: FocusEvent) {
        self.grid.focus_event(event);
    }

    pub fn get_cursor_position(&self, width: u16) -> Position {
        self.grid.get_cursor_position(width)
    }

    pub fn focused_index(&self) -> Option<usize> {
        self.grid.focused_index()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::issue::detail::property::row::{DETAIL_ROWS, DRAFT_ROWS};
    use crate::platform::input::{KeyEvent, KeyModifiers};

    fn press(state: &mut FocusState, key: char) -> Option<EventProcessResult> {
        state.process_event(InputEvent::Key(KeyEvent::new(
            KeyCode::Char(key),
            KeyModifiers::none(),
        )))
    }

    fn state_focused_on(rows: &'static [PropertyRow], index: usize) -> FocusState {
        let mut state = FocusState::new(rows);
        state.focus_event(FocusEvent::CursorEnteredFromAbove);
        for _ in 0..index {
            press(&mut state, 'j');
        }
        state
    }

    #[test]
    fn e_is_ignored_when_unfocused() {
        let mut state = FocusState::new(DETAIL_ROWS);

        assert!(press(&mut state, 'e').is_none());
    }

    #[test]
    fn e_returns_the_focused_row_without_moving_focus() {
        for (index, expected) in [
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
            let mut state = state_focused_on(DETAIL_ROWS, index);

            let result = press(&mut state, 'e');

            assert!(
                matches!(result, Some(EventProcessResult::EditRequested(row)) if row == expected),
                "{index}"
            );
            assert_eq!(state.focused_index(), Some(index));
        }
    }

    #[test]
    fn e_on_draft_rows_returns_the_row_of_that_layout() {
        for (index, expected) in [
            (0, PropertyRow::Status),
            (3, PropertyRow::Project),
            (10, PropertyRow::Category),
        ] {
            let mut state = state_focused_on(DRAFT_ROWS, index);

            let result = press(&mut state, 'e');

            assert!(
                matches!(result, Some(EventProcessResult::EditRequested(row)) if row == expected),
                "{index}"
            );
        }
    }

    #[test]
    fn movement_follows_the_number_of_rows_and_columns() {
        let mut state = FocusState::new(DRAFT_ROWS);
        state.update(true);

        // 下書きの11行は左6行・右5行に分かれる。
        state.focus_event(FocusEvent::CursorEnteredFromBelow);
        assert_eq!(state.focused_index(), Some(5));
        assert!(matches!(
            press(&mut state, 'j'),
            Some(EventProcessResult::CursorLeavedFromBelow)
        ));

        assert!(matches!(
            press(&mut state, 'l'),
            Some(EventProcessResult::Handled)
        ));
        assert_eq!(state.focused_index(), Some(10));

        state.focus_event(FocusEvent::CursorEnteredFromAbove);
        assert!(matches!(
            press(&mut state, 'k'),
            Some(EventProcessResult::CursorLeavedFromAbove)
        ));
    }
}
