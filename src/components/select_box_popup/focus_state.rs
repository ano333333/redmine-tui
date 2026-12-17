use crate::platform::input::KeyCode;

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Operation {
    Confirm,
    Cancel,
    Handled,
}

pub(super) struct FocusState {
    pub(super) index: usize,
    last: usize,
}

impl FocusState {
    pub(super) fn new(count: usize, focused_index: Option<usize>, include_none: bool) -> Self {
        let last = count.saturating_sub(1);
        let index = focused_index.map_or(0, |i| i.saturating_add(usize::from(include_none)));
        Self {
            index: index.min(last),
            last,
        }
    }

    pub(super) fn process_event(&mut self, code: KeyCode) -> Option<Operation> {
        match code {
            KeyCode::Char('j') => self.index = (self.index + 1).min(self.last),
            KeyCode::Char('k') => self.index = self.index.saturating_sub(1),
            KeyCode::Enter => return Some(Operation::Confirm),
            KeyCode::Char('q') => return Some(Operation::Cancel),
            _ => return None,
        }
        Some(Operation::Handled)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn movement_stops_at_both_ends() {
        let mut focus = FocusState::new(2, Some(0), false);
        for (key, expected) in [('j', 1), ('j', 1), ('k', 0), ('k', 0)] {
            assert_eq!(
                focus.process_event(KeyCode::Char(key)),
                Some(Operation::Handled)
            );
            assert_eq!(focus.index, expected);
        }
    }

    #[test]
    fn initial_focus_is_clamped_to_the_last_row() {
        assert_eq!(FocusState::new(3, Some(usize::MAX), true).index, 2);
        assert_eq!(FocusState::new(0, Some(1), false).index, 0);
    }

    #[test]
    fn confirm_cancel_and_unrelated_keys_are_distinct() {
        let mut focus = FocusState::new(1, None, false);
        assert_eq!(
            focus.process_event(KeyCode::Enter),
            Some(Operation::Confirm)
        );
        assert_eq!(
            focus.process_event(KeyCode::Char('q')),
            Some(Operation::Cancel)
        );
        assert_eq!(focus.process_event(KeyCode::Char('x')), None);
    }
}
