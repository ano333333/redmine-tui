use crate::components::SelectionTarget;
use crate::components::property_options::build_time_entity_activity_options;

use ratatui::layout::Position;
use ratatui::style::{Modifier, Style};
use ratatui_textarea::{Input, Key, TextArea};

use crate::components::{ComponentRequest, PopupRequest, PopupResponse};
use crate::i18n::tr;
use crate::platform::input::{InputEvent, KeyCode, KeyEvent};
use crate::stores::Store;
use crate::vos::TimeEntityActivityId;

use super::widget::SpentTimeInputPopupWidget;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FocusField {
    Activity,
    Hours,
    Memo,
    Submit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputMode {
    Navigating,
    Editing(EditableField),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditableField {
    Hours,
    Memo,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Quit,
    Focus(FocusField),
    /// 移動先がない端での navigation key。状態は変えず`Handled`だけ返す。
    NoOpNavigation,
    Confirm,
    InputKey(KeyEvent),
}

pub struct SpentTimeInputPopupComponent<'a> {
    activity_id: Option<TimeEntityActivityId>,
    // AppComponentがこのstructを保持するためTextareaを'statisで持つ。
    // enum PopupComponentの定義を参照。
    hours_textarea: TextArea<'a>,
    memo_textarea: TextArea<'a>,
    focused_field: FocusField,
    input_mode: InputMode,
    save_without_activity: bool,
}

impl<'a> SpentTimeInputPopupComponent<'a> {
    pub fn new(store: &Store) -> Self {
        let mut hours_textarea = TextArea::default();
        hours_textarea.set_cursor_line_style(Default::default());
        hours_textarea.set_placeholder_text(tr!("spent-time-hours-placeholder"));
        Self::set_textarea_cursor(&mut hours_textarea, false);

        let mut memo_textarea = TextArea::default();
        memo_textarea.set_cursor_line_style(Default::default());
        memo_textarea.set_placeholder_text(tr!("spent-time-memo-placeholder"));
        Self::set_textarea_cursor(&mut memo_textarea, false);

        Self {
            activity_id: Self::initial_activity_id(store),
            hours_textarea,
            memo_textarea,
            focused_field: FocusField::Activity,
            input_mode: InputMode::Navigating,
            save_without_activity: false,
        }
    }

    pub fn process_event(&mut self, event: InputEvent, store: &Store) -> Option<PopupResponse> {
        let InputEvent::Key(key) = event;
        let action = self.interpret_key_event(key);
        if action.is_some() {
            self.save_without_activity = false;
        }
        self.process_action(action, store)
    }

    pub fn create_widget<'b>(&'b self, store: &'b Store) -> SpentTimeInputPopupWidget<'b> {
        let activity = self
            .current_activity_id(store)
            .and_then(|id| store.get_time_entity_activities().get(&id));
        SpentTimeInputPopupWidget::new(
            activity.map(|act| act.name.as_str()),
            &self.hours_textarea,
            &self.memo_textarea,
            self.focused_field == FocusField::Activity,
            self.focused_field == FocusField::Hours,
            self.focused_field == FocusField::Memo,
            self.focused_field == FocusField::Submit,
        )
        .save_without_activity(self.save_without_activity)
    }

    /// クライアント領域全体に対するカーソル位置
    ///
    /// * `area` - クライアント領域
    pub fn cursor_position(&self, area: ratatui::layout::Rect) -> Option<Position> {
        let popup_area = SpentTimeInputPopupWidget::popup_area(area);
        match self.focused_field {
            FocusField::Activity => Some(Position {
                x: popup_area.x + 2,
                y: popup_area.y + 2,
            }),
            // ratatui_textarea::TextAreaが表示するカーソルをそのまま使用する
            _ => None,
        }
    }

    fn interpret_key_event(&self, key: KeyEvent) -> Option<Action> {
        match key.code {
            KeyCode::Esc => Some(Action::Quit),
            KeyCode::Char('q') if self.input_mode == InputMode::Navigating => Some(Action::Quit),
            KeyCode::Char('l') if self.input_mode == InputMode::Navigating => {
                match self.focused_field {
                    FocusField::Activity => Some(Action::Focus(FocusField::Hours)),
                    _ => Some(Action::NoOpNavigation),
                }
            }
            KeyCode::Char('h') if self.input_mode == InputMode::Navigating => {
                match self.focused_field {
                    FocusField::Hours => Some(Action::Focus(FocusField::Activity)),
                    _ => Some(Action::NoOpNavigation),
                }
            }
            KeyCode::Char('j') if self.input_mode == InputMode::Navigating => {
                match self.focused_field {
                    FocusField::Activity | FocusField::Hours => {
                        Some(Action::Focus(FocusField::Memo))
                    }
                    FocusField::Memo => Some(Action::Focus(FocusField::Submit)),
                    FocusField::Submit => Some(Action::NoOpNavigation),
                }
            }
            KeyCode::Char('k') if self.input_mode == InputMode::Navigating => {
                match self.focused_field {
                    FocusField::Memo => Some(Action::Focus(FocusField::Activity)),
                    FocusField::Submit => Some(Action::Focus(FocusField::Memo)),
                    FocusField::Activity | FocusField::Hours => Some(Action::NoOpNavigation),
                }
            }
            KeyCode::Enter => Some(Action::Confirm),
            KeyCode::Char('c') if key.modifiers.is_control() => Some(Action::Quit),
            _ => match self.input_mode {
                InputMode::Editing(EditableField::Hours | EditableField::Memo) => {
                    Some(Action::InputKey(key))
                }
                InputMode::Navigating => None,
            },
        }
    }

    fn process_action(&mut self, action: Option<Action>, store: &Store) -> Option<PopupResponse> {
        let handled = Some(PopupResponse::keep(ComponentRequest::Handled));
        match action {
            Some(Action::Quit) => Some(PopupResponse::close(ComponentRequest::Handled)),
            Some(Action::Focus(field)) => {
                self.focus(field);
                handled
            }
            Some(Action::NoOpNavigation) => handled,
            Some(Action::Confirm) => match self.focused_field {
                FocusField::Activity => match self.activity_select_box(store) {
                    Some(select_box) => {
                        Some(PopupResponse::keep(ComponentRequest::Popup(select_box)))
                    }
                    None => handled,
                },
                FocusField::Hours => {
                    self.toggle_input_mode(EditableField::Hours);
                    handled
                }
                FocusField::Memo => {
                    self.toggle_input_mode(EditableField::Memo);
                    handled
                }
                FocusField::Submit if self.current_activity_id(store).is_none() => {
                    self.save_without_activity = true;
                    handled
                }
                // FIXME: Storeの更新
                FocusField::Submit => Some(PopupResponse::close(ComponentRequest::Handled)),
            },
            Some(Action::InputKey(key)) => {
                match self.input_mode {
                    InputMode::Editing(EditableField::Hours) => {
                        self.hours_textarea.input(Self::textarea_input(key));
                    }
                    InputMode::Editing(EditableField::Memo) => {
                        self.memo_textarea.input(Self::textarea_input(key));
                    }
                    InputMode::Navigating => {}
                }
                handled
            }
            None => None,
        }
    }

    pub fn select_activity(&mut self, selected: Option<u32>) {
        if let Some(id) = selected {
            self.activity_id = Some(TimeEntityActivityId::new(id));
        }
    }

    /// 選んでいなければ、今のStoreから初期の作業分類を決める。
    /// popupを開いた後に届いた作業分類も使うため。
    fn current_activity_id(&self, store: &Store) -> Option<TimeEntityActivityId> {
        self.activity_id
            .or_else(|| Self::initial_activity_id(store))
    }

    fn initial_activity_id(store: &Store) -> Option<TimeEntityActivityId> {
        let (activities, initial_index) = build_time_entity_activity_options(store);
        initial_index.map(|index| TimeEntityActivityId::new(activities[index].0))
    }

    /// 今の選択ではなく既定の作業分類にfocusする。作業分類が0件なら`None`。
    fn activity_select_box(&self, store: &Store) -> Option<PopupRequest> {
        let (items, focused_index) = build_time_entity_activity_options(store);
        focused_index?;
        Some(PopupRequest::SelectBox {
            items,
            focused_index,
            include_none: false,
            target: SelectionTarget::Activity,
        })
    }

    // Componentの入力をplatform非依存に保ち、Textareaへ渡すこの境界でだけ専用型へ変換する。
    fn textarea_input(key: KeyEvent) -> Input {
        let textarea_key = match key.code {
            KeyCode::Char(c) => Key::Char(c),
            KeyCode::Enter => Key::Enter,
            KeyCode::Esc => Key::Esc,
            KeyCode::Tab | KeyCode::BackTab => Key::Tab,
            KeyCode::Backspace => Key::Backspace,
            KeyCode::Delete => Key::Delete,
            KeyCode::Left => Key::Left,
            KeyCode::Right => Key::Right,
            KeyCode::Home => Key::Home,
            KeyCode::End => Key::End,
        };
        Input {
            key: textarea_key,
            ctrl: key.modifiers.is_control(),
            alt: false,
            shift: key.modifiers.is_shift() || key.code == KeyCode::BackTab,
        }
    }

    fn focus(&mut self, field: FocusField) {
        self.input_mode = InputMode::Navigating;
        if self.focused_field == FocusField::Hours {
            Self::set_textarea_cursor(&mut self.hours_textarea, false);
        }
        if self.focused_field == FocusField::Memo {
            Self::set_textarea_cursor(&mut self.memo_textarea, false);
        }
        self.focused_field = field;
    }

    fn toggle_input_mode(&mut self, field: EditableField) {
        let entering = self.input_mode != InputMode::Editing(field);
        self.input_mode = if entering {
            InputMode::Editing(field)
        } else {
            InputMode::Navigating
        };
        match field {
            EditableField::Hours => Self::set_textarea_cursor(&mut self.hours_textarea, entering),
            EditableField::Memo => Self::set_textarea_cursor(&mut self.memo_textarea, entering),
        }
    }

    /// `ratatui_textarea::TextArea`に入力中か否かに合わせてcursor/cursor_line styleを設定する
    fn set_textarea_cursor(textarea: &mut TextArea, entering: bool) {
        textarea.set_cursor_style(Self::cursor_style(entering));
        textarea.set_cursor_line_style(Self::cursor_line_style(entering));
    }

    /// `ratatui_textarea::TextArea`の`set_cursor_style()`に指定する`Style`
    fn cursor_style(entering: bool) -> Style {
        if entering {
            Style::default().add_modifier(Modifier::REVERSED)
        } else {
            Style::default()
        }
    }

    /// `ratatui_textarea::TextArea`の`set_cursor_line_style()`に指定する`Style`
    fn cursor_line_style(entering: bool) -> Style {
        if entering {
            Style::default().add_modifier(Modifier::UNDERLINED)
        } else {
            Style::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::input::KeyModifiers;
    use crate::test_support::{find_text, render_snapshot, sync_sample_masters};
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;
    use ratatui::widgets::Widget;

    fn store_with_time_entity_activities() -> Store {
        let mut store = Store::new();
        sync_sample_masters(&mut store);
        store
    }

    fn key_event(code: KeyCode) -> InputEvent {
        InputEvent::Key(KeyEvent::new(code, KeyModifiers::none()))
    }

    fn key_event_with_modifiers(code: KeyCode, modifiers: KeyModifiers) -> InputEvent {
        InputEvent::Key(KeyEvent::new(code, modifiers))
    }

    fn is_handled(response: &Option<PopupResponse>) -> bool {
        matches!(
            response,
            Some(PopupResponse {
                request: ComponentRequest::Handled,
                keep: true,
            })
        )
    }

    fn is_closed(response: &Option<PopupResponse>) -> bool {
        matches!(
            response,
            Some(PopupResponse {
                request: ComponentRequest::Handled,
                keep: false,
            })
        )
    }

    fn render_widget_text(
        widget: SpentTimeInputPopupWidget<'_>,
        width: u16,
        height: u16,
    ) -> Vec<String> {
        let area = Rect::new(0, 0, width, height);
        let mut buf = Buffer::empty(area);
        widget.render(area, &mut buf);

        (0..height)
            .map(|y| (0..width).map(|x| buf[(x, y)].symbol()).collect::<String>())
            .collect()
    }

    #[test]
    fn new_selects_default_activity_and_focuses_activity() {
        let store = store_with_time_entity_activities();

        let component = SpentTimeInputPopupComponent::new(&store);

        // sample_time_entity_activitiesでは「設計」が既定
        render_snapshot(
            "spent_time_input_popup_default_activity",
            60,
            20,
            component.create_widget(&store),
        );
        assert_eq!(component.focused_field, FocusField::Activity);
        assert_eq!(component.input_mode, InputMode::Navigating);
    }

    #[test]
    fn hours_can_be_entered_without_time_entity_activities() {
        let store = Store::new();
        let mut component = SpentTimeInputPopupComponent::new(&store);

        component.process_event(key_event(KeyCode::Char('l')), &store);
        component.process_event(key_event(KeyCode::Enter), &store);
        assert!(is_handled(
            &component.process_event(key_event(KeyCode::Char('1')), &store)
        ));

        assert_eq!(component.hours_textarea.lines()[0], "1");
    }

    fn render_buffer(component: &SpentTimeInputPopupComponent<'_>, store: &Store) -> Buffer {
        let area = Rect::new(0, 0, 60, 20);
        let mut buf = Buffer::empty(area);
        component.create_widget(store).render(area, &mut buf);
        buf
    }

    fn focus_submit(component: &mut SpentTimeInputPopupComponent<'_>, store: &Store) {
        component.process_event(key_event(KeyCode::Char('j')), store);
        component.process_event(key_event(KeyCode::Char('j')), store);
    }

    #[test]
    fn activity_shows_that_there_are_no_time_entity_activities() {
        let store = Store::new();

        let component = SpentTimeInputPopupComponent::new(&store);

        render_snapshot(
            "spent_time_input_popup_without_activities",
            60,
            20,
            component.create_widget(&store),
        );
    }

    #[test]
    fn enter_on_activity_without_time_entity_activities_opens_nothing() {
        let store = Store::new();
        let mut component = SpentTimeInputPopupComponent::new(&store);

        let response = component.process_event(key_event(KeyCode::Enter), &store);

        assert!(is_handled(&response));
    }

    #[test]
    fn save_without_time_entity_activities_keeps_popup_and_shows_error() {
        let store = Store::new();
        let mut component = SpentTimeInputPopupComponent::new(&store);
        focus_submit(&mut component, &store);

        let response = component.process_event(key_event(KeyCode::Enter), &store);

        assert!(is_handled(&response));
        render_snapshot(
            "spent_time_input_popup_save_without_activity",
            60,
            20,
            component.create_widget(&store),
        );
    }

    #[test]
    fn next_key_after_save_without_activity_clears_error() {
        let store = Store::new();
        let mut component = SpentTimeInputPopupComponent::new(&store);
        focus_submit(&mut component, &store);
        component.process_event(key_event(KeyCode::Enter), &store);

        component.process_event(key_event(KeyCode::Char('k')), &store);

        let buffer = render_buffer(&component, &store);
        assert_eq!(find_text(&buffer, "Cannot save without an activity"), None);
        assert!(find_text(&buffer, "Enter: edit").is_some());
    }

    #[test]
    fn time_entity_activities_loaded_after_opening_can_be_saved() {
        let mut store = Store::new();
        let mut component = SpentTimeInputPopupComponent::new(&store);
        sync_sample_masters(&mut store);
        focus_submit(&mut component, &store);

        assert_eq!(
            find_text(&render_buffer(&component, &store), "No activities"),
            None
        );
        assert!(is_closed(
            &component.process_event(key_event(KeyCode::Enter), &store)
        ));
    }

    #[test]
    fn enter_on_activity_opens_select_box_on_default_activity_over_this_popup() {
        let store = store_with_time_entity_activities();
        let mut component = SpentTimeInputPopupComponent::new(&store);

        let response = component.process_event(key_event(KeyCode::Enter), &store);

        let Some(PopupResponse {
            request:
                ComponentRequest::Popup(PopupRequest::SelectBox {
                    items,
                    focused_index: Some(focused_index),
                    include_none,
                    target: SelectionTarget::Activity,
                }),
            keep,
        }) = response
        else {
            panic!("Enter on activity should open a select box");
        };
        assert!(keep);
        assert!(!include_none);
        assert_eq!(items.len(), 3);
        assert_eq!(items[focused_index].1, "設計");
        assert_eq!(component.focused_field, FocusField::Activity);
        assert_eq!(component.input_mode, InputMode::Navigating);
    }

    #[test]
    fn choosing_activity_in_select_box_changes_displayed_activity() {
        let store = store_with_time_entity_activities();
        let mut component = SpentTimeInputPopupComponent::new(&store);

        component.select_activity(Some(2));

        // sample_time_entity_activitiesではid 2が「実装」
        render_snapshot(
            "spent_time_input_popup_selected_activity",
            60,
            20,
            component.create_widget(&store),
        );
    }

    #[test]
    fn empty_selection_keeps_displayed_activity() {
        let store = store_with_time_entity_activities();
        let mut component = SpentTimeInputPopupComponent::new(&store);
        component.select_activity(Some(2));

        component.select_activity(None);

        render_snapshot(
            "spent_time_input_popup_activity_after_empty_selection",
            60,
            20,
            component.create_widget(&store),
        );
    }

    #[test]
    fn process_event_returns_none_for_non_key_event() {
        let store = store_with_time_entity_activities();
        let mut component = SpentTimeInputPopupComponent::new(&store);

        let result = component.process_event(
            InputEvent::Key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::none())),
            &store,
        );

        assert!(result.is_none());
        assert_eq!(component.focused_field, FocusField::Activity);
        assert_eq!(component.input_mode, InputMode::Navigating);
    }

    #[test]
    fn create_widget_renders_selected_activity_name() {
        let store = store_with_time_entity_activities();
        let component = SpentTimeInputPopupComponent::new(&store);

        let lines = render_widget_text(component.create_widget(&store), 60, 20);
        assert_eq!(lines.len(), 20);
        assert!(lines.iter().any(|line| !line.trim().is_empty()));
    }

    #[test]
    fn cursor_position_points_to_activity_when_activity_is_focused() {
        let store = store_with_time_entity_activities();
        let component = SpentTimeInputPopupComponent::new(&store);
        let area = Rect::new(0, 0, 60, 20);

        let position = component.cursor_position(area);

        assert_eq!(position, Some(Position::new(8, 6)));
    }

    #[test]
    fn navigation_keys_move_focus_while_navigating() {
        let store = store_with_time_entity_activities();
        let mut component = SpentTimeInputPopupComponent::new(&store);

        assert!(is_handled(
            &component.process_event(key_event(KeyCode::Char('l')), &store)
        ));
        assert_eq!(component.focused_field, FocusField::Hours);

        assert!(is_handled(
            &component.process_event(key_event(KeyCode::Char('j')), &store)
        ));
        assert_eq!(component.focused_field, FocusField::Memo);

        assert!(is_handled(
            &component.process_event(key_event(KeyCode::Char('j')), &store)
        ));
        assert_eq!(component.focused_field, FocusField::Submit);

        assert!(is_handled(
            &component.process_event(key_event(KeyCode::Char('j')), &store)
        ));
        assert_eq!(component.focused_field, FocusField::Submit);

        assert!(is_handled(
            &component.process_event(key_event(KeyCode::Char('k')), &store)
        ));
        assert_eq!(component.focused_field, FocusField::Memo);

        assert!(is_handled(
            &component.process_event(key_event(KeyCode::Char('k')), &store)
        ));
        assert_eq!(component.focused_field, FocusField::Activity);

        component.process_event(key_event(KeyCode::Char('l')), &store);
        assert_eq!(component.focused_field, FocusField::Hours);

        assert!(is_handled(
            &component.process_event(key_event(KeyCode::Char('h')), &store)
        ));
        assert_eq!(component.focused_field, FocusField::Activity);

        assert!(is_handled(
            &component.process_event(key_event(KeyCode::Char('k')), &store)
        ));
        assert_eq!(component.focused_field, FocusField::Activity);
    }

    #[test]
    fn l_on_hours_and_h_on_activity_are_handled_without_moving_focus() {
        let store = store_with_time_entity_activities();
        let mut component = SpentTimeInputPopupComponent::new(&store);
        component.process_event(key_event(KeyCode::Char('l')), &store);

        assert!(is_handled(
            &component.process_event(key_event(KeyCode::Char('l')), &store)
        ));
        assert_eq!(component.focused_field, FocusField::Hours);

        component.process_event(key_event(KeyCode::Char('h')), &store);
        assert!(is_handled(
            &component.process_event(key_event(KeyCode::Char('h')), &store)
        ));
        assert_eq!(component.focused_field, FocusField::Activity);
    }

    #[test]
    fn enter_on_hours_toggles_edit_mode_and_inputs_text() {
        let store = store_with_time_entity_activities();
        let mut component = SpentTimeInputPopupComponent::new(&store);
        component.process_event(key_event(KeyCode::Char('l')), &store);

        assert!(is_handled(
            &component.process_event(key_event(KeyCode::Enter), &store)
        ));
        assert_eq!(component.focused_field, FocusField::Hours);
        assert_eq!(
            component.input_mode,
            InputMode::Editing(EditableField::Hours)
        );

        assert!(is_handled(
            &component.process_event(key_event(KeyCode::Char('1')), &store)
        ));
        assert_eq!(component.focused_field, FocusField::Hours);
        assert_eq!(component.hours_textarea.lines()[0], "1");

        assert!(is_handled(
            &component.process_event(key_event(KeyCode::Char('j')), &store)
        ));
        assert_eq!(component.focused_field, FocusField::Hours);
        assert_eq!(component.hours_textarea.lines()[0], "1j");

        assert!(is_handled(
            &component.process_event(key_event(KeyCode::Enter), &store)
        ));
        assert_eq!(component.input_mode, InputMode::Navigating);

        assert!(is_handled(
            &component.process_event(key_event(KeyCode::Char('j')), &store)
        ));
        assert_eq!(component.focused_field, FocusField::Memo);
    }

    #[test]
    fn enter_on_memo_toggles_edit_mode_and_inputs_text() {
        let store = store_with_time_entity_activities();
        let mut component = SpentTimeInputPopupComponent::new(&store);
        component.process_event(key_event(KeyCode::Char('j')), &store);

        assert!(is_handled(
            &component.process_event(key_event(KeyCode::Enter), &store)
        ));
        assert_eq!(component.focused_field, FocusField::Memo);
        assert_eq!(
            component.input_mode,
            InputMode::Editing(EditableField::Memo)
        );

        assert!(is_handled(
            &component.process_event(key_event(KeyCode::Char('a')), &store)
        ));
        assert_eq!(component.memo_textarea.lines()[0], "a");

        assert!(is_handled(
            &component.process_event(key_event(KeyCode::Enter), &store)
        ));
        assert_eq!(component.input_mode, InputMode::Navigating);
    }

    #[test]
    fn enter_on_submit_closes_popup() {
        let store = store_with_time_entity_activities();
        let mut component = SpentTimeInputPopupComponent::new(&store);
        component.process_event(key_event(KeyCode::Char('j')), &store);
        component.process_event(key_event(KeyCode::Char('j')), &store);
        component.process_event(key_event(KeyCode::Char('j')), &store);

        let result = component.process_event(key_event(KeyCode::Enter), &store);

        assert!(is_closed(&result));
        assert_eq!(component.focused_field, FocusField::Submit);
        assert_eq!(component.input_mode, InputMode::Navigating);
    }

    #[test]
    fn q_while_navigating_closes_popup() {
        let store = store_with_time_entity_activities();
        let mut component = SpentTimeInputPopupComponent::new(&store);

        let result = component.process_event(key_event(KeyCode::Char('q')), &store);

        assert!(is_closed(&result));
    }

    #[test]
    fn q_while_editing_memo_is_input_and_handled() {
        let store = store_with_time_entity_activities();
        let mut component = SpentTimeInputPopupComponent::new(&store);
        component.process_event(key_event(KeyCode::Char('j')), &store);
        component.process_event(key_event(KeyCode::Enter), &store);

        let result = component.process_event(key_event(KeyCode::Char('q')), &store);

        assert!(is_handled(&result));
        assert_eq!(component.memo_textarea.lines(), ["q"]);
    }

    #[test]
    fn esc_and_ctrl_c_close_popup() {
        let store = store_with_time_entity_activities();

        let mut component = SpentTimeInputPopupComponent::new(&store);
        let esc_result = component.process_event(key_event(KeyCode::Esc), &store);
        assert!(is_closed(&esc_result));

        let mut component = SpentTimeInputPopupComponent::new(&store);
        let ctrl_c_result = component.process_event(
            key_event_with_modifiers(KeyCode::Char('c'), KeyModifiers::control()),
            &store,
        );
        assert!(is_closed(&ctrl_c_result));
    }
}
