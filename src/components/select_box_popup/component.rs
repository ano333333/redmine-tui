use crate::components::{ComponentRequest, PopupResponse};
use crate::i18n::tr;
use crate::platform::input::{InputEvent, KeyCode};

use super::SelectBoxPopupWidget;

pub struct SelectBoxPopupComponent<'a> {
    items: Vec<(Option<u32>, String)>,
    focused_index: usize,
    observer: Box<dyn FnMut(Option<u32>) + 'a>,
}

impl<'a> SelectBoxPopupComponent<'a> {
    pub fn new(
        items: &[(u32, String)],
        focused_index: usize,
        include_none: bool,
        observer: Box<dyn FnMut(Option<u32>) + 'a>,
    ) -> Self {
        let mut popup_items = Vec::with_capacity(items.len() + usize::from(include_none));
        if include_none {
            popup_items.push((None, tr!("select-box-none-choice")));
        }
        popup_items.extend(items.iter().map(|(id, name)| (Some(*id), name.clone())));

        Self {
            items: popup_items,
            focused_index: focused_index + usize::from(include_none),
            observer,
        }
    }

    /// 先頭の「選択なし」にフォーカスする。
    ///
    /// # Panics
    ///
    /// 「選択なし」を含めずに作った場合にpanicする。
    pub fn focus_none_choice(mut self) -> Self {
        assert!(
            matches!(self.items.first(), Some((None, _))),
            "the popup has no none choice"
        );
        self.focused_index = 0;
        self
    }

    pub fn process_event(&mut self, event: InputEvent) -> Option<PopupResponse> {
        let InputEvent::Key(key) = event;
        match key.code {
            KeyCode::Char('j') => {
                if self.focused_index + 1 < self.items.len() {
                    self.focused_index += 1;
                }
                Some(PopupResponse::keep(ComponentRequest::Handled))
            }
            KeyCode::Char('k') => {
                if self.focused_index > 0 {
                    self.focused_index -= 1;
                }
                Some(PopupResponse::keep(ComponentRequest::Handled))
            }
            KeyCode::Enter => {
                let (id, _) = self.items[self.focused_index];
                (self.observer)(id);
                Some(PopupResponse::close(ComponentRequest::Handled))
            }
            KeyCode::Char('q') => Some(PopupResponse::close(ComponentRequest::Handled)),
            _ => None,
        }
    }

    pub fn create_widget<'b>(&'b self) -> SelectBoxPopupWidget<'b> {
        SelectBoxPopupWidget::new(&self.items, self.focused_index)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stores::Dispatcher;
    use std::cell::RefCell;
    use std::rc::Rc;

    fn key_event(code: KeyCode) -> InputEvent {
        InputEvent::Key(crate::platform::input::KeyEvent::new(
            code,
            crate::platform::input::KeyModifiers::none(),
        ))
    }

    fn items() -> Vec<(u32, String)> {
        vec![
            (1, "New".to_string()),
            (2, "Doing".to_string()),
            (3, "Done".to_string()),
        ]
    }

    fn component_with_observer(
        focused_index: usize,
        include_none: bool,
        selected_id: Rc<RefCell<Option<Option<u32>>>>,
        selected_dispatcher: Rc<RefCell<Option<Rc<RefCell<Dispatcher>>>>>,
    ) -> SelectBoxPopupComponent<'static> {
        SelectBoxPopupComponent::new(
            &items(),
            focused_index,
            include_none,
            Box::new(move |id| {
                *selected_id.borrow_mut() = Some(id);
                *selected_dispatcher.borrow_mut() = None;
            }),
        )
    }

    #[test]
    fn new_sets_widget_properties() {
        let selected_id = Rc::new(RefCell::new(None));
        let selected_dispatcher = Rc::new(RefCell::new(None));
        let component = component_with_observer(1, false, selected_id, selected_dispatcher);

        let widget = component.create_widget();
        assert_eq!(
            widget.items,
            [
                (Some(1), "New".to_string()),
                (Some(2), "Doing".to_string()),
                (Some(3), "Done".to_string())
            ]
        );
        assert_eq!(widget.focused_index, 1);
    }

    #[test]
    fn new_can_include_none_choice_before_items() {
        let selected_id = Rc::new(RefCell::new(None));
        let selected_dispatcher = Rc::new(RefCell::new(None));
        let component = component_with_observer(1, true, selected_id, selected_dispatcher);

        let widget = component.create_widget();
        assert_eq!(
            widget.items,
            [
                (None, "No selection (None)".to_string()),
                (Some(1), "New".to_string()),
                (Some(2), "Doing".to_string()),
                (Some(3), "Done".to_string())
            ]
        );
        assert_eq!(widget.focused_index, 2);
    }

    #[test]
    fn focus_none_choice_focuses_the_leading_none_choice() {
        let selected_id = Rc::new(RefCell::new(None));
        let selected_dispatcher = Rc::new(RefCell::new(None));
        let component =
            component_with_observer(1, true, selected_id, selected_dispatcher).focus_none_choice();

        assert_eq!(component.create_widget().focused_index, 0);
    }

    #[test]
    #[should_panic(expected = "the popup has no none choice")]
    fn focus_none_choice_rejects_a_popup_without_the_none_choice() {
        let selected_id = Rc::new(RefCell::new(None));
        let selected_dispatcher = Rc::new(RefCell::new(None));
        component_with_observer(1, false, selected_id, selected_dispatcher).focus_none_choice();
    }

    #[test]
    fn process_event_j_moves_focus_forward() {
        let selected_id = Rc::new(RefCell::new(None));
        let selected_dispatcher = Rc::new(RefCell::new(None));
        let mut component = component_with_observer(0, false, selected_id, selected_dispatcher);

        let result = component.process_event(key_event(KeyCode::Char('j')));

        assert!(matches!(
            result,
            Some(PopupResponse {
                request: ComponentRequest::Handled,
                keep: true
            })
        ));
        assert_eq!(component.create_widget().focused_index, 1);
    }

    #[test]
    fn process_event_j_stops_at_last_item() {
        let selected_id = Rc::new(RefCell::new(None));
        let selected_dispatcher = Rc::new(RefCell::new(None));
        let mut component = component_with_observer(2, false, selected_id, selected_dispatcher);

        let result = component.process_event(key_event(KeyCode::Char('j')));

        assert!(matches!(
            result,
            Some(PopupResponse {
                request: ComponentRequest::Handled,
                keep: true
            })
        ));
        assert_eq!(component.create_widget().focused_index, 2);
    }

    #[test]
    fn process_event_k_moves_focus_backward() {
        let selected_id = Rc::new(RefCell::new(None));
        let selected_dispatcher = Rc::new(RefCell::new(None));
        let mut component = component_with_observer(2, false, selected_id, selected_dispatcher);

        let result = component.process_event(key_event(KeyCode::Char('k')));

        assert!(matches!(
            result,
            Some(PopupResponse {
                request: ComponentRequest::Handled,
                keep: true
            })
        ));
        assert_eq!(component.create_widget().focused_index, 1);
    }

    #[test]
    fn process_event_k_stops_at_first_item() {
        let selected_id = Rc::new(RefCell::new(None));
        let selected_dispatcher = Rc::new(RefCell::new(None));
        let mut component = component_with_observer(0, false, selected_id, selected_dispatcher);

        let result = component.process_event(key_event(KeyCode::Char('k')));

        assert!(matches!(
            result,
            Some(PopupResponse {
                request: ComponentRequest::Handled,
                keep: true
            })
        ));
        assert_eq!(component.create_widget().focused_index, 0);
    }

    #[test]
    fn process_event_enter_notifies_observer_with_focused_id() {
        let selected_id = Rc::new(RefCell::new(None));
        let selected_dispatcher = Rc::new(RefCell::new(None));
        let mut component =
            component_with_observer(1, false, selected_id.clone(), selected_dispatcher.clone());
        let result = component.process_event(key_event(KeyCode::Enter));

        assert!(matches!(
            result,
            Some(PopupResponse {
                request: ComponentRequest::Handled,
                keep: false
            })
        ));
        assert_eq!(*selected_id.borrow(), Some(Some(2)));
        assert!(selected_dispatcher.borrow().is_none());
        assert_eq!(component.create_widget().focused_index, 1);
    }

    #[test]
    fn process_event_enter_notifies_observer_with_none() {
        let selected_id = Rc::new(RefCell::new(None));
        let selected_dispatcher = Rc::new(RefCell::new(None));
        let mut component =
            component_with_observer(0, true, selected_id.clone(), selected_dispatcher.clone());
        let move_result = component.process_event(key_event(KeyCode::Char('k')));
        let result = component.process_event(key_event(KeyCode::Enter));

        assert!(matches!(
            move_result,
            Some(PopupResponse {
                request: ComponentRequest::Handled,
                keep: true
            })
        ));
        assert!(matches!(
            result,
            Some(PopupResponse {
                request: ComponentRequest::Handled,
                keep: false
            })
        ));
        assert_eq!(*selected_id.borrow(), Some(None));
        assert!(selected_dispatcher.borrow().is_none());
        assert_eq!(component.create_widget().focused_index, 0);
    }

    #[test]
    fn j_on_last_item_returns_handled() {
        let selected_id = Rc::new(RefCell::new(None));
        let selected_dispatcher = Rc::new(RefCell::new(None));
        let mut component = component_with_observer(2, false, selected_id, selected_dispatcher);

        let result = component.process_event(key_event(KeyCode::Char('j')));

        assert!(matches!(
            result,
            Some(PopupResponse {
                request: ComponentRequest::Handled,
                keep: true
            })
        ));
    }

    #[test]
    fn process_event_q_returns_quited() {
        let selected_id = Rc::new(RefCell::new(None));
        let selected_dispatcher = Rc::new(RefCell::new(None));
        let mut component = component_with_observer(1, false, selected_id, selected_dispatcher);

        let result = component.process_event(key_event(KeyCode::Char('q')));

        assert!(matches!(
            result,
            Some(PopupResponse {
                request: ComponentRequest::Handled,
                keep: false
            })
        ));
        assert_eq!(component.create_widget().focused_index, 1);
    }
}
