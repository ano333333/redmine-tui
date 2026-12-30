use ratatui::layout::{Position, Rect, Size};

use crate::components::{ComponentRequest, PopupResponse};
use crate::usecases::UsecaseRequest;
use crate::vos::{IssueId, JournalId, JournalNotesDiff};
use crate::widgets::{VerticalScrollWidget, VerticalScrollWidgetState};

use super::focus_state::{EventProcessResult as RawEventProcessResult, FocusState, FocusTarget};
use super::widget::{
    RemoteJournalConflictChoice, RemoteJournalConflictPopupWidget, RemoteJournalConflictWidget,
    RemoteJournalConflictWidgetState,
};
use crate::platform::input::InputEvent;

/// Remote Journal本文の競合解決popupを管理するComponent。
pub struct RemoteJournalConflictComponent {
    issue_id: IssueId,
    journal_id: JournalId,
    diff: JournalNotesDiff,
    server_notes: String,
    selected_choice: RemoteJournalConflictChoice,
    focus_state: FocusState,
    widget_state: RemoteJournalConflictWidgetState,
    vertical_scroll_state: VerticalScrollWidgetState,
}

impl RemoteJournalConflictComponent {
    /// `issue_id`の`journal_id`のuploadで競合した、編集前、ローカル編集後、サーバー現在値から
    /// Componentを作成する。
    ///
    /// 初期状態ではローカル編集後の本文を採用値として選択する。
    pub fn new(
        issue_id: IssueId,
        journal_id: JournalId,
        diff: JournalNotesDiff,
        server_notes: String,
    ) -> Self {
        Self {
            issue_id,
            journal_id,
            diff,
            server_notes,
            selected_choice: RemoteJournalConflictChoice::Local,
            focus_state: FocusState::new(2, 0),
            widget_state: RemoteJournalConflictWidgetState::new(),
            vertical_scroll_state: VerticalScrollWidgetState::new(),
        }
    }

    /// 描画領域に合わせて本文を描き直し、現在のフォーカスが見えるようスクロール状態を更新する。
    pub fn update(&mut self, area: Rect) {
        let content_area = RemoteJournalConflictPopupWidget::content_area(area);
        self.widget_state.update(
            content_area.width,
            &self.diff.after,
            &self.server_notes,
            self.selected_choice,
        );
        let cursor = self.cursor_global_position(content_area.width);
        self.vertical_scroll_state
            .update(cursor, content_area.height);
    }

    pub fn issue_id(&self) -> IssueId {
        self.issue_id
    }

    pub fn journal_id(&self) -> JournalId {
        self.journal_id
    }

    /// キーイベントを処理し、取消しと続行ではuploadの中止か選択した本文での再試行を要求してpopupを閉じる。
    pub fn process_event(&mut self, event: InputEvent) -> Option<PopupResponse> {
        self.focus_state
            .process_event(event)
            .map(|result| match result {
                RawEventProcessResult::Selected(index) => {
                    self.selected_choice = self.choice_at(index);
                    PopupResponse::keep(ComponentRequest::Handled)
                }
                RawEventProcessResult::Canceled => PopupResponse::close(ComponentRequest::Usecase(
                    UsecaseRequest::CancelRemoteJournalUpload {
                        issue_id: self.issue_id,
                        journal_id: self.journal_id,
                    },
                )),
                RawEventProcessResult::Continued => PopupResponse::close(
                    ComponentRequest::Usecase(UsecaseRequest::ContinueRemoteJournalUpload {
                        issue_id: self.issue_id,
                        journal_id: self.journal_id,
                        resolved_notes: self.selected_notes(),
                    }),
                ),
                RawEventProcessResult::Handled => PopupResponse::keep(ComponentRequest::Handled),
            })
    }

    /// 現在の採用値、フォーカス、スクロール状態を反映したWidgetを作成する。
    pub fn create_widget(&self, area: Rect) -> RemoteJournalConflictPopupWidget<'_> {
        let content_area = RemoteJournalConflictPopupWidget::content_area(area);
        let widget = RemoteJournalConflictWidget::new(&self.widget_state, self.selected_choice)
            .with_focused_button(self.focus_state.focused_button());
        let line_count = widget.line_count(content_area.width) as u16;
        let mut scroll_widget = VerticalScrollWidget::new(
            &self.vertical_scroll_state,
            Size::new(content_area.width, content_area.height),
        );
        scroll_widget.render_widget(widget, line_count);
        RemoteJournalConflictPopupWidget::new(scroll_widget)
    }

    /// スクロール適用後の画面上カーソル位置を返す。
    ///
    /// カーソルが描画領域外にある場合は `None` を返す。
    pub fn cursor_position(&self, area: Rect) -> Option<Position> {
        let content_area = RemoteJournalConflictPopupWidget::content_area(area);
        let cursor = self.cursor_global_position(content_area.width);
        let position = self
            .vertical_scroll_state
            .calc_cursor_area_position(cursor, content_area);
        if position.y >= content_area.y
            && position.y < content_area.y.saturating_add(content_area.height)
        {
            Some(position)
        } else {
            None
        }
    }

    fn cursor_global_position(&self, width: u16) -> Position {
        let widget = RemoteJournalConflictWidget::new(&self.widget_state, self.selected_choice);
        match self.focus_state.target() {
            FocusTarget::Choice(choice_index) => {
                widget.cursor_position_for_choice(self.choice_at(choice_index), width)
            }
            FocusTarget::Button(button) => widget.cursor_position_for_button(button, width),
        }
    }

    fn choice_at(&self, choice_index: usize) -> RemoteJournalConflictChoice {
        match choice_index {
            0 => RemoteJournalConflictChoice::Local,
            1 => RemoteJournalConflictChoice::Server,
            _ => panic!("choice index must be 0..=1"),
        }
    }

    fn selected_notes(&self) -> String {
        match self.selected_choice {
            RemoteJournalConflictChoice::Local => self.diff.after.clone(),
            RemoteJournalConflictChoice::Server => self.server_notes.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::platform::input::{InputEvent, KeyCode, KeyEvent, KeyModifiers};
    use ratatui::layout::{Position, Rect};

    use crate::components::remote_journal_conflict_popup::widget::RemoteJournalConflictButton;
    use crate::test_support::render_snapshot;
    use crate::vos::JournalNotesDiff;

    const AREA: Rect = Rect {
        x: 0,
        y: 0,
        width: 80,
        height: 10,
    };

    fn key_event(code: KeyCode) -> InputEvent {
        InputEvent::Key(KeyEvent::new(code, KeyModifiers::none()))
    }

    fn component() -> RemoteJournalConflictComponent {
        RemoteJournalConflictComponent::new(
            IssueId::new(3),
            JournalId::new(1),
            JournalNotesDiff {
                before: "before notes".to_string(),
                after: "local notes".to_string(),
            },
            "server notes".to_string(),
        )
    }

    fn widget_position(target: FocusTarget, _width: u16) -> Position {
        let content_area = RemoteJournalConflictPopupWidget::content_area(AREA);
        let mut state = RemoteJournalConflictWidgetState::new();
        state.update(
            content_area.width,
            "local notes",
            "server notes",
            RemoteJournalConflictChoice::Local,
        );
        let widget = RemoteJournalConflictWidget::new(&state, RemoteJournalConflictChoice::Local);
        let mut position = match target {
            FocusTarget::Choice(0) => widget
                .cursor_position_for_choice(RemoteJournalConflictChoice::Local, content_area.width),
            FocusTarget::Choice(1) => widget.cursor_position_for_choice(
                RemoteJournalConflictChoice::Server,
                content_area.width,
            ),
            FocusTarget::Choice(_) => panic!("choice index must be 0..=1"),
            FocusTarget::Button(button) => {
                widget.cursor_position_for_button(button, content_area.width)
            }
        };
        position.x = position.x.saturating_add(content_area.x);
        position.y = position.y.saturating_add(content_area.y);
        position
    }

    #[test]
    fn new_focuses_local_choice() {
        let mut component = component();
        component.update(AREA);

        assert_eq!(
            component.cursor_position(AREA),
            Some(widget_position(FocusTarget::Choice(0), AREA.width))
        );
    }

    #[test]
    fn h_and_l_move_cursor_between_choices() {
        let mut component = component();
        component.update(AREA);

        assert!(matches!(
            component.process_event(key_event(KeyCode::Char('l'))),
            Some(PopupResponse {
                request: ComponentRequest::Handled,
                keep: true
            })
        ));
        component.update(AREA);
        assert_eq!(
            component.cursor_position(AREA),
            Some(widget_position(FocusTarget::Choice(1), AREA.width))
        );

        assert!(matches!(
            component.process_event(key_event(KeyCode::Char('h'))),
            Some(PopupResponse {
                request: ComponentRequest::Handled,
                keep: true
            })
        ));
        component.update(AREA);
        assert_eq!(
            component.cursor_position(AREA),
            Some(widget_position(FocusTarget::Choice(0), AREA.width))
        );
    }

    fn assert_button_cursor(cursor: Option<Position>, button: RemoteJournalConflictButton) {
        let expected_x = widget_position(FocusTarget::Button(button), AREA.width).x;
        let cursor = cursor.expect("button cursor should be visible");
        assert_eq!(cursor.x, expected_x);
    }

    #[test]
    fn h_and_l_move_cursor_between_cancel_and_continue_buttons() {
        let mut component = component();
        component.update(AREA);

        assert!(matches!(
            component.process_event(key_event(KeyCode::Char('j'))),
            Some(PopupResponse {
                request: ComponentRequest::Handled,
                keep: true
            })
        ));
        assert!(matches!(
            component.process_event(key_event(KeyCode::Char('l'))),
            Some(PopupResponse {
                request: ComponentRequest::Handled,
                keep: true
            })
        ));
        component.update(AREA);
        assert_button_cursor(
            component.cursor_position(AREA),
            RemoteJournalConflictButton::Cancel,
        );

        assert!(matches!(
            component.process_event(key_event(KeyCode::Char('h'))),
            Some(PopupResponse {
                request: ComponentRequest::Handled,
                keep: true
            })
        ));
        component.update(AREA);
        assert_button_cursor(
            component.cursor_position(AREA),
            RemoteJournalConflictButton::Continue,
        );
    }

    #[test]
    fn j_from_choice_focuses_continue_button() {
        let mut component = component();
        component.update(AREA);

        component.process_event(key_event(KeyCode::Char('j')));
        component.update(AREA);

        assert_button_cursor(
            component.cursor_position(AREA),
            RemoteJournalConflictButton::Continue,
        );
    }

    #[test]
    fn enter_on_choice_changes_selected_notes() {
        let mut component = component();

        component.process_event(key_event(KeyCode::Char('l')));
        component.process_event(key_event(KeyCode::Enter));
        let result = component.process_event(key_event(KeyCode::Char('j')));
        assert!(matches!(
            result,
            Some(PopupResponse {
                request: ComponentRequest::Handled,
                keep: true
            })
        ));

        let Some(PopupResponse {
            request:
                ComponentRequest::Usecase(UsecaseRequest::ContinueRemoteJournalUpload {
                    issue_id,
                    journal_id,
                    resolved_notes,
                }),
            keep: false,
        }) = component.process_event(key_event(KeyCode::Enter))
        else {
            panic!("continue should return selected notes");
        };
        assert_eq!((issue_id, journal_id), (IssueId::new(3), JournalId::new(1)));
        assert_eq!(resolved_notes, "server notes");
    }

    #[test]
    fn q_and_esc_request_popup_close() {
        let mut component = component();

        assert!(matches!(
            component.process_event(key_event(KeyCode::Char('q'))),
            Some(PopupResponse { request: ComponentRequest::Usecase(UsecaseRequest::CancelRemoteJournalUpload { issue_id, journal_id }), keep: false }) if issue_id == IssueId::new(3) && journal_id == JournalId::new(1)
        ));
        assert!(matches!(
            component.process_event(key_event(KeyCode::Esc)),
            Some(PopupResponse { request: ComponentRequest::Usecase(UsecaseRequest::CancelRemoteJournalUpload { issue_id, journal_id }), keep: false }) if issue_id == IssueId::new(3) && journal_id == JournalId::new(1)
        ));
    }

    #[test]
    fn enter_on_cancel_requests_popup_close() {
        let mut component = component();

        component.process_event(key_event(KeyCode::Char('j')));
        component.process_event(key_event(KeyCode::Char('l')));
        assert!(matches!(
            component.process_event(key_event(KeyCode::Enter)),
            Some(PopupResponse { request: ComponentRequest::Usecase(UsecaseRequest::CancelRemoteJournalUpload { issue_id, journal_id }), keep: false }) if issue_id == IssueId::new(3) && journal_id == JournalId::new(1)
        ));
    }

    #[test]
    fn enter_on_continue_returns_local_notes_by_default() {
        let mut component = component();

        component.process_event(key_event(KeyCode::Char('j')));
        let result = component.process_event(key_event(KeyCode::Enter));

        let Some(PopupResponse {
            request:
                ComponentRequest::Usecase(UsecaseRequest::ContinueRemoteJournalUpload {
                    issue_id,
                    journal_id,
                    resolved_notes,
                }),
            keep: false,
        }) = result
        else {
            panic!("continue should return selected notes");
        };
        assert_eq!((issue_id, journal_id), (IssueId::new(3), JournalId::new(1)));
        assert_eq!(resolved_notes, "local notes");
    }

    #[test]
    fn update_keeps_cursor_visible_when_notes_wrap() {
        let mut component = RemoteJournalConflictComponent::new(
            IssueId::new(3),
            JournalId::new(1),
            JournalNotesDiff {
                before: "before notes".to_string(),
                after: "local notes that are long enough to wrap over several lines".to_string(),
            },
            "server notes".to_string(),
        );
        component.update(AREA);
        for _ in 0..2 {
            component.process_event(key_event(KeyCode::Char('j')));
            component.update(AREA);
        }

        let cursor = component
            .cursor_position(AREA)
            .expect("cursor should be visible after scroll update");
        assert!(cursor.y < AREA.y + AREA.height);
    }

    #[test]
    fn snapshot_create_widget_renders_vertical_scroll_widget_with_button_focus() {
        let mut component = component();
        component.process_event(key_event(KeyCode::Char('j')));
        component.update(AREA);

        render_snapshot(
            "remote_journal_conflict_component_vertical_scroll_widget_continue_focus",
            AREA.width,
            AREA.height,
            component.create_widget(AREA),
        );
    }
}
