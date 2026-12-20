use crate::i18n::tr;
use crate::platform::input::InputEvent;

use super::SelectBoxPopupWidget;
use super::focus_state::{FocusState, Operation};

#[derive(Debug, PartialEq, Eq)]
pub enum EventProcessResult {
    Selected(Option<u32>),
    Cancelled,
    Handled,
}

pub struct SelectBoxPopupComponent {
    title: String,
    values: Vec<Option<u32>>,
    labels: Vec<String>,
    focus: FocusState,
}

impl SelectBoxPopupComponent {
    pub fn new(
        title: String,
        items: Vec<(u32, String)>,
        focused_index: Option<usize>,
        include_none: bool,
    ) -> Self {
        let none_choice = include_none.then(|| (None, tr!("select-box-none-choice")));
        let (values, labels): (Vec<_>, Vec<_>) = none_choice
            .into_iter()
            .chain(items.into_iter().map(|(id, name)| (Some(id), name)))
            .unzip();
        let focus = FocusState::new(values.len(), focused_index, include_none);
        Self {
            title,
            values,
            labels,
            focus,
        }
    }

    pub fn process_event(&mut self, event: InputEvent) -> Option<EventProcessResult> {
        let InputEvent::Key(key) = event;
        Some(match self.focus.process_event(key.code)? {
            Operation::Confirm => match self.values.get(self.focus.index) {
                Some(value) => EventProcessResult::Selected(*value),
                None => EventProcessResult::Handled,
            },
            Operation::Cancel => EventProcessResult::Cancelled,
            Operation::Handled => EventProcessResult::Handled,
        })
    }

    pub fn create_widget(&self) -> SelectBoxPopupWidget<'_> {
        SelectBoxPopupWidget::new(&self.title, &self.labels, self.focus.index)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::input::{KeyCode, KeyEvent, KeyModifiers};

    fn key_event(code: KeyCode) -> InputEvent {
        InputEvent::Key(KeyEvent::new(code, KeyModifiers::none()))
    }

    const TITLE: &str = "Status";

    fn items() -> Vec<(u32, String)> {
        vec![(11, "New".into()), (22, "Doing".into())]
    }

    #[test]
    fn enter_returns_the_value_of_the_visible_focused_row() {
        let mut component = SelectBoxPopupComponent::new(TITLE.into(), items(), Some(0), false);
        assert_eq!(
            component.process_event(key_event(KeyCode::Char('j'))),
            Some(EventProcessResult::Handled)
        );
        let widget = component.create_widget();
        assert_eq!(widget.items, ["New", "Doing"]);
        assert_eq!(widget.focused_index, 1);
        assert_eq!(
            component.process_event(key_event(KeyCode::Enter)),
            Some(EventProcessResult::Selected(Some(22)))
        );
    }

    #[test]
    fn adding_none_preserves_the_initial_selection() {
        let mut component = SelectBoxPopupComponent::new(TITLE.into(), items(), Some(1), true);
        let widget = component.create_widget();
        assert_eq!(widget.items, ["No selection (None)", "New", "Doing"]);
        assert_eq!(widget.focused_index, 2);
        assert_eq!(
            component.process_event(key_event(KeyCode::Enter)),
            Some(EventProcessResult::Selected(Some(22)))
        );
    }

    #[test]
    fn selecting_none_is_distinct_from_cancelling() {
        let mut component = SelectBoxPopupComponent::new(TITLE.into(), items(), None, true);
        assert_eq!(component.create_widget().focused_index, 0);
        assert_eq!(
            component.process_event(key_event(KeyCode::Enter)),
            Some(EventProcessResult::Selected(None))
        );
        assert_eq!(
            component.process_event(key_event(KeyCode::Char('q'))),
            Some(EventProcessResult::Cancelled)
        );
    }

    #[test]
    fn empty_list_has_no_selection_unless_none_is_offered() {
        let mut empty = SelectBoxPopupComponent::new(TITLE.into(), vec![], Some(0), false);
        assert_eq!(
            empty.process_event(key_event(KeyCode::Enter)),
            Some(EventProcessResult::Handled)
        );
        let mut optional = SelectBoxPopupComponent::new(TITLE.into(), vec![], Some(0), true);
        assert_eq!(
            optional.process_event(key_event(KeyCode::Enter)),
            Some(EventProcessResult::Selected(None))
        );
    }
}
