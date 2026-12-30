use super::focus_state;
use super::focus_state::FocusState;
use super::widget::{BodyWidget, BodyWidgetState};
use crate::components::markdown_view::MarkdownImages;
use ratatui::layout::Position;

use crate::platform::input::InputEvent;

pub enum EventProcessResult {
    CursorLeavedFromBelow,
    CursorLeavedFromAbove,
    EditRequested { body: String },
    Handled,
}

pub struct BodyComponent {
    focus_state: FocusState,
    body: String,
    widget_state: BodyWidgetState,
}

impl BodyComponent {
    pub fn new() -> Self {
        Self {
            focus_state: FocusState::new(),
            body: String::new(),
            widget_state: BodyWidgetState::new(),
        }
    }

    pub fn process_event(&mut self, event: InputEvent) -> Option<EventProcessResult> {
        Some(match self.focus_state.process_event(event)? {
            focus_state::EventProcessResult::CursorLeavedFromBelow => {
                EventProcessResult::CursorLeavedFromBelow
            }
            focus_state::EventProcessResult::CursorLeavedFromAbove => {
                EventProcessResult::CursorLeavedFromAbove
            }
            focus_state::EventProcessResult::Edit => EventProcessResult::EditRequested {
                body: self.body.clone(),
            },
            // 見出しの行でなければ、割り当てのないキーと同じく処理しない
            focus_state::EventProcessResult::Toggle { row } => {
                if !self.widget_state.toggle_at(row) {
                    return None;
                }
                EventProcessResult::Handled
            }
            focus_state::EventProcessResult::Handled => EventProcessResult::Handled,
        })
    }

    pub fn focus_event(&mut self, event: super::FocusEvent) {
        self.focus_state.focus_event(event);
    }

    pub fn update(&mut self, description: &str, width: u16, images: &MarkdownImages) {
        self.body = description.to_string();
        self.widget_state
            .update_with_images(width, &self.body, images);
        // フォーカスは本文の行だけを対象にする。line_count は末尾の余白行を
        // 含むので、そのまま渡すと空行にカーソルが乗る。
        let height = u16::try_from(self.widget_state.text_line_count()).unwrap_or(u16::MAX);
        self.focus_state.update(width, height);
    }

    pub fn line_count(&self, width: u16) -> u16 {
        u16::try_from(self.widget_state.line_count(width)).unwrap_or(u16::MAX)
    }

    pub fn create_widget<'a>(&'a self) -> BodyWidget<'a> {
        BodyWidget::new(&self.widget_state, self.focus_state.is_focused())
    }

    pub fn get_cursor_position(&self) -> Position {
        self.focus_state.get_cursor_position()
    }
}

#[cfg(test)]
mod tests {
    use super::super::focus_state::FocusEvent;
    use super::*;
    use crate::platform::input::{InputEvent, KeyCode, KeyEvent, KeyModifiers};
    use crate::test_support::render_snapshot;
    use crate::widgets::gutter::GUTTER_WIDTH;
    use ratatui::layout::Position;

    /// BodyWidgetが末尾に空ける、縦線を引かない余白行。
    const GUTTER_TRAILING_LINES: u16 = 1;

    const WIDE_WIDTH: u16 = 32;
    const NARROW_WIDTH: u16 = 16;
    /// 本文は縦線の字下げを除いた幅(WIDE_WIDTH - 2)で折り返す。
    const WIDE_LINE_COUNT: u16 = 7;
    /// 本文の最終行。
    const WIDE_LAST_LINE: u16 = WIDE_LINE_COUNT - 1;
    /// 同上(NARROW_WIDTH - 2)。
    const NARROW_LINE_COUNT: u16 = 8;

    fn key_event(code: KeyCode) -> InputEvent {
        InputEvent::Key(KeyEvent::new(code, KeyModifiers::none()))
    }

    fn wrapping_body() -> &'static str {
        "# Heading\n\n- first item\n- second item\n\nParagraph text that should wrap."
    }

    fn edited_body() -> &'static str {
        "# Updated\n\nA different issue body is now rendered and used for editing."
    }

    fn move_right(component: &mut BodyComponent, columns: u16) {
        for _ in 0..columns {
            component.process_event(key_event(KeyCode::Char('l')));
        }
    }

    fn focus_at(component: &mut BodyComponent, x: u16, y: u16) {
        component.focus_event(FocusEvent::CursorEnteredFromAbove);
        move_right(component, x);
        for _ in 0..y {
            component.process_event(key_event(KeyCode::Char('j')));
        }
    }

    fn updated_component(width: u16, body: &str) -> BodyComponent {
        let mut component = BodyComponent::new();
        component.update(body, width, &MarkdownImages::none());
        component
    }

    fn assert_layout_contract(
        component: &BodyComponent,
        width: u16,
        line_count: u16,
        cursor: Position,
    ) {
        // line_count は末尾の余白1行、cursor は本文内の座標
        assert_eq!(
            component.line_count(width),
            line_count + GUTTER_TRAILING_LINES
        );
        assert_eq!(
            component.get_cursor_position(),
            Position {
                x: cursor.x + GUTTER_WIDTH,
                y: cursor.y,
            }
        );
    }

    #[test]
    fn focus_event_position_after_update_is_reflected_in_widget_and_cursor() {
        let mut component = updated_component(WIDE_WIDTH, wrapping_body());

        focus_at(&mut component, 6, 2);

        assert_layout_contract(&component, WIDE_WIDTH, WIDE_LINE_COUNT, Position::new(6, 2));
        render_snapshot(
            "body_component_focus_position_after_update",
            WIDE_WIDTH,
            component.line_count(WIDE_WIDTH),
            component.create_widget(),
        );
    }

    #[test]
    fn process_event_j_moves_cursor_down_and_keeps_widget_focused() {
        let mut component = updated_component(WIDE_WIDTH, wrapping_body());
        focus_at(&mut component, 6, 1);

        let result = component.process_event(key_event(KeyCode::Char('j')));

        assert!(matches!(result, Some(EventProcessResult::Handled)));
        assert_layout_contract(&component, WIDE_WIDTH, WIDE_LINE_COUNT, Position::new(6, 2));
        render_snapshot(
            "body_component_process_j",
            WIDE_WIDTH,
            component.line_count(WIDE_WIDTH),
            component.create_widget(),
        );
    }

    #[test]
    fn process_event_j_on_bottom_line_returns_leave_from_below_and_keeps_state() {
        let mut component = updated_component(WIDE_WIDTH, wrapping_body());
        component.focus_event(FocusEvent::CursorEnteredFromBelow);
        move_right(&mut component, 6);

        let result = component.process_event(key_event(KeyCode::Char('j')));

        assert!(matches!(
            result,
            Some(EventProcessResult::CursorLeavedFromBelow)
        ));
        assert_layout_contract(
            &component,
            WIDE_WIDTH,
            WIDE_LINE_COUNT,
            Position::new(6, WIDE_LAST_LINE),
        );
        render_snapshot(
            "body_component_process_j_on_bottom_line",
            WIDE_WIDTH,
            component.line_count(WIDE_WIDTH),
            component.create_widget(),
        );
    }

    #[test]
    fn process_event_k_on_top_line_returns_leave_from_above_and_keeps_state() {
        let mut component = updated_component(WIDE_WIDTH, wrapping_body());
        component.focus_event(FocusEvent::CursorEnteredFromAbove);
        move_right(&mut component, 6);

        let result = component.process_event(key_event(KeyCode::Char('k')));

        assert!(matches!(
            result,
            Some(EventProcessResult::CursorLeavedFromAbove)
        ));
        assert_layout_contract(&component, WIDE_WIDTH, WIDE_LINE_COUNT, Position::new(6, 0));
        render_snapshot(
            "body_component_process_k_on_top_line",
            WIDE_WIDTH,
            component.line_count(WIDE_WIDTH),
            component.create_widget(),
        );
    }

    #[test]
    fn process_event_e_returns_current_issue_body_without_moving_cursor() {
        let body = wrapping_body();
        let mut component = updated_component(WIDE_WIDTH, body);
        focus_at(&mut component, 5, 1);

        let result = component.process_event(key_event(KeyCode::Char('e')));

        match result {
            Some(EventProcessResult::EditRequested { body: edit_body }) => {
                assert_eq!(edit_body, body);
            }
            _ => panic!("expected edit request"),
        }
        assert_layout_contract(&component, WIDE_WIDTH, WIDE_LINE_COUNT, Position::new(5, 1));
        render_snapshot(
            "body_component_process_e",
            WIDE_WIDTH,
            component.line_count(WIDE_WIDTH),
            component.create_widget(),
        );
    }

    const COLLAPSE_BODY: &str = "{{collapse(More)\nhidden\n}}";

    #[test]
    fn process_event_enter_on_summary_row_opens_the_collapse() {
        let mut component = updated_component(WIDE_WIDTH, COLLAPSE_BODY);
        component.focus_event(FocusEvent::CursorEnteredFromAbove);

        let result = component.process_event(key_event(KeyCode::Enter));
        component.update(COLLAPSE_BODY, WIDE_WIDTH, &MarkdownImages::none());

        assert!(matches!(result, Some(EventProcessResult::Handled)));
        render_snapshot(
            "body_component_enter_opens_collapse",
            WIDE_WIDTH,
            component.line_count(WIDE_WIDTH),
            component.create_widget(),
        );
    }

    #[test]
    fn process_event_enter_on_open_summary_row_closes_the_collapse() {
        let mut component = updated_component(WIDE_WIDTH, COLLAPSE_BODY);
        component.focus_event(FocusEvent::CursorEnteredFromAbove);
        component.process_event(key_event(KeyCode::Enter));
        component.update(COLLAPSE_BODY, WIDE_WIDTH, &MarkdownImages::none());

        let result = component.process_event(key_event(KeyCode::Enter));
        component.update(COLLAPSE_BODY, WIDE_WIDTH, &MarkdownImages::none());

        assert!(matches!(result, Some(EventProcessResult::Handled)));
        render_snapshot(
            "body_component_enter_closes_collapse",
            WIDE_WIDTH,
            component.line_count(WIDE_WIDTH),
            component.create_widget(),
        );
    }

    #[test]
    fn process_event_enter_on_non_summary_row_is_not_handled() {
        let mut component = updated_component(WIDE_WIDTH, COLLAPSE_BODY);
        component.focus_event(FocusEvent::CursorEnteredFromAbove);
        component.process_event(key_event(KeyCode::Enter));
        component.update(COLLAPSE_BODY, WIDE_WIDTH, &MarkdownImages::none());
        // 開いた後の2行目は見出しと中身の間の空行
        component.process_event(key_event(KeyCode::Char('j')));

        let result = component.process_event(key_event(KeyCode::Enter));

        assert!(result.is_none());
    }

    /// 開くと見出しが2行に折り返し、閉じると1行になる本文。
    const SHRINKING_COLLAPSE_WIDTH: u16 = 12;
    const SHRINKING_COLLAPSE_BODY: &str = "{{collapse(x, 1 2 3 4 5 6 7 8)\na\n}}";

    #[test]
    fn closing_a_collapse_from_its_wrapped_summary_row_keeps_cursor_on_the_text() {
        let mut component = updated_component(SHRINKING_COLLAPSE_WIDTH, SHRINKING_COLLAPSE_BODY);
        component.focus_event(FocusEvent::CursorEnteredFromAbove);
        component.process_event(key_event(KeyCode::Enter));
        component.update(
            SHRINKING_COLLAPSE_BODY,
            SHRINKING_COLLAPSE_WIDTH,
            &MarkdownImages::none(),
        );
        // 開いた見出しの折り返した2行目
        component.process_event(key_event(KeyCode::Char('j')));
        component.process_event(key_event(KeyCode::Enter));

        component.update(
            SHRINKING_COLLAPSE_BODY,
            SHRINKING_COLLAPSE_WIDTH,
            &MarkdownImages::none(),
        );

        // 閉じた本文は見出しの1行だけなので、カーソルはその行に戻る
        assert_layout_contract(&component, SHRINKING_COLLAPSE_WIDTH, 1, Position::new(0, 0));
    }

    #[test]
    fn enter_after_closing_from_a_wrapped_summary_row_opens_the_collapse_again() {
        let mut component = updated_component(SHRINKING_COLLAPSE_WIDTH, SHRINKING_COLLAPSE_BODY);
        component.focus_event(FocusEvent::CursorEnteredFromAbove);
        component.process_event(key_event(KeyCode::Enter));
        component.update(
            SHRINKING_COLLAPSE_BODY,
            SHRINKING_COLLAPSE_WIDTH,
            &MarkdownImages::none(),
        );
        component.process_event(key_event(KeyCode::Char('j')));
        component.process_event(key_event(KeyCode::Enter));
        component.update(
            SHRINKING_COLLAPSE_BODY,
            SHRINKING_COLLAPSE_WIDTH,
            &MarkdownImages::none(),
        );

        let result = component.process_event(key_event(KeyCode::Enter));

        assert!(matches!(result, Some(EventProcessResult::Handled)));
    }

    #[test]
    fn update_to_narrower_width_tracks_line_count_and_current_cursor_clamp() {
        let mut component = BodyComponent::new();
        component.update(wrapping_body(), WIDE_WIDTH, &MarkdownImages::none());
        focus_at(&mut component, 31, WIDE_LAST_LINE);

        component.update(wrapping_body(), NARROW_WIDTH, &MarkdownImages::none());

        assert_layout_contract(
            &component,
            NARROW_WIDTH,
            NARROW_LINE_COUNT,
            Position::new(16, WIDE_LAST_LINE),
        );
        render_snapshot(
            "body_component_update_narrower_width",
            NARROW_WIDTH,
            component.line_count(NARROW_WIDTH),
            component.create_widget(),
        );
    }

    #[test]
    fn update_to_different_issue_body_changes_widget_and_edit_body() {
        let mut component = updated_component(WIDE_WIDTH, wrapping_body());
        focus_at(&mut component, 6, 2);

        component.update(edited_body(), WIDE_WIDTH, &MarkdownImages::none());
        let result = component.process_event(key_event(KeyCode::Char('e')));

        match result {
            Some(EventProcessResult::EditRequested { body }) => {
                assert_eq!(body, edited_body());
            }
            _ => panic!("expected edit request"),
        }
        assert_layout_contract(&component, WIDE_WIDTH, 4, Position::new(6, 2));
        render_snapshot(
            "body_component_update_different_issue_body",
            WIDE_WIDTH,
            component.line_count(WIDE_WIDTH),
            component.create_widget(),
        );
    }
}
