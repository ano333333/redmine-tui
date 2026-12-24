use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Layout, Position, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::Line;
use ratatui::widgets::{Block, BorderType, Borders, Clear, Paragraph, Widget, Wrap};

use crate::i18n::tr;
use crate::widgets::theme::{ACCENT, MUTED, TIMELINE_FG};

const POPUP_WIDTH: u16 = 70;
const BUTTON_HEIGHT: u16 = 3;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum JournalDeleteButton {
    Cancel,
    Delete,
}

/// 削除する対象によって変わる文言。
pub struct JournalDeletePopupTexts {
    pub title: String,
    pub message: String,
    pub confirm_label: String,
}

pub struct JournalDeletePopupWidget {
    texts: JournalDeletePopupTexts,
    focused_button: JournalDeleteButton,
}

/// 枠の内側の区画。
struct ContentAreas {
    message: Rect,
    cancel: Rect,
    delete: Rect,
    hint: Rect,
}

impl JournalDeletePopupWidget {
    pub fn new(texts: JournalDeletePopupTexts, focused_button: JournalDeleteButton) -> Self {
        Self {
            texts,
            focused_button,
        }
    }

    /// ボタンの枠の内側が残らない大きさでは`None`を返す。
    pub fn cursor_position(&self, area: Rect) -> Option<Position> {
        let areas = self.content_areas(Block::bordered().inner(self.popup_area(area)));
        let button = match self.focused_button {
            JournalDeleteButton::Cancel => areas.cancel,
            JournalDeleteButton::Delete => areas.delete,
        };
        (button.height == BUTTON_HEIGHT && button.width > 2).then_some(Position {
            x: button.x + 1,
            y: button.y + 1,
        })
    }

    fn popup_area(&self, area: Rect) -> Rect {
        let width = POPUP_WIDTH.min(area.width);
        let content_width = width.saturating_sub(2);
        // 枠2行と、説明文の下の空行1行を足す。
        let height = (self.message_height(content_width)
            + BUTTON_HEIGHT
            + hint().line_count(content_width) as u16
            + 3)
        .min(area.height);
        Rect {
            x: area.x + (area.width - width) / 2,
            y: area.y + (area.height - height) / 2,
            width,
            height,
        }
    }

    /// 高さが足りなければ、空行、操作の案内、説明文の末尾の順に削る。
    fn content_areas(&self, content: Rect) -> ContentAreas {
        let hint_height = (hint().line_count(content.width) as u16).min(
            content
                .height
                .saturating_sub(BUTTON_HEIGHT + self.message_height(content.width)),
        );
        let [message, buttons, hint] = Layout::vertical([
            Constraint::Fill(1),
            Constraint::Length(BUTTON_HEIGHT),
            Constraint::Length(hint_height),
        ])
        .areas(content);
        let [_, cancel, _, delete] = Layout::horizontal([
            Constraint::Fill(1),
            Constraint::Length(button_width(&tr!("button-cancel"))),
            Constraint::Length(1),
            Constraint::Length(button_width(&self.texts.confirm_label)),
        ])
        .areas(buttons);
        ContentAreas {
            message,
            cancel,
            delete,
            hint,
        }
    }

    fn message_height(&self, width: u16) -> u16 {
        self.message_paragraph().line_count(width) as u16
    }

    fn message_paragraph(&self) -> Paragraph<'_> {
        Paragraph::new(self.texts.message.as_str()).wrap(Wrap { trim: true })
    }
}

impl Widget for JournalDeletePopupWidget {
    /// クライアント領域に対する描画(したがってClearの責務がある)
    fn render(self, area: Rect, buf: &mut Buffer) {
        let popup_area = self.popup_area(area);
        if popup_area.width < 3 || popup_area.height < 3 {
            return;
        }
        Clear.render(popup_area, buf);

        let block = Block::bordered()
            .title(format!(" {} ", self.texts.title))
            .title_style(Style::default().fg(ACCENT).add_modifier(Modifier::BOLD))
            .border_style(Style::default().fg(TIMELINE_FG));
        let areas = self.content_areas(block.inner(popup_area));
        block.render(popup_area, buf);

        self.message_paragraph().render(areas.message, buf);
        render_button(
            tr!("button-cancel"),
            areas.cancel,
            buf,
            self.focused_button == JournalDeleteButton::Cancel,
        );
        render_button(
            self.texts.confirm_label,
            areas.delete,
            buf,
            self.focused_button == JournalDeleteButton::Delete,
        );
        hint().render(areas.hint, buf);
    }
}

fn hint() -> Paragraph<'static> {
    Paragraph::new(Line::styled(
        tr!("journal-delete-hint"),
        Style::default().fg(MUTED),
    ))
    .wrap(Wrap { trim: true })
}

/// 枠と左右の余白を含む幅。
fn button_width(label: &str) -> u16 {
    Line::raw(label).width() as u16 + 4
}

fn render_button(label: String, area: Rect, buf: &mut Buffer, focused: bool) {
    let style = if focused {
        Style::default().fg(ACCENT)
    } else {
        Style::default().fg(Color::White)
    };
    Paragraph::new(Line::styled(format!(" {label} "), style))
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_type(BorderType::Rounded)
                .border_style(style),
        )
        .render(area, buf);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{find_text, render_snapshot};

    const FULL_WIDTH_MESSAGE: &str =
        "コメントだけを削除しますか？変更履歴は残ります。\n未保存の編集も破棄されます。";

    fn texts(message: &str) -> JournalDeletePopupTexts {
        JournalDeletePopupTexts {
            title: "Delete comment".to_string(),
            message: message.to_string(),
            confirm_label: "Delete".to_string(),
        }
    }

    fn render(widget: JournalDeletePopupWidget, area: Rect) -> Buffer {
        let mut buffer = Buffer::empty(area);
        widget.render(area, &mut buffer);
        buffer
    }

    #[test]
    fn snapshot_journal_delete_popup_highlights_the_focused_delete_button() {
        render_snapshot(
            "journal_delete_popup_delete_focus",
            80,
            10,
            JournalDeletePopupWidget::new(texts("message"), JournalDeleteButton::Delete),
        );
    }

    #[test]
    fn snapshot_journal_delete_popup_wraps_a_full_width_message_on_a_narrow_terminal() {
        render_snapshot(
            "journal_delete_popup_narrow_full_width",
            30,
            14,
            JournalDeletePopupWidget::new(texts(FULL_WIDTH_MESSAGE), JournalDeleteButton::Cancel),
        );
    }

    #[test]
    fn buttons_stay_visible_when_the_message_does_not_fit() {
        let widget =
            JournalDeletePopupWidget::new(texts(FULL_WIDTH_MESSAGE), JournalDeleteButton::Cancel);

        // 枠2行、説明文1行、ボタン3行だけが収まる高さ。
        let buffer = render(widget, Rect::new(0, 0, 30, 6));

        assert_eq!(find_text(&buffer, "Cancel"), Some((10, 3)));
        assert_eq!(find_text(&buffer, "Delete │"), Some((21, 3)));
    }

    #[test]
    fn cursor_is_on_the_focused_button() {
        let area = Rect::new(0, 0, 30, 10);
        let position =
            |button| JournalDeletePopupWidget::new(texts("message"), button).cursor_position(area);

        assert_eq!(
            position(JournalDeleteButton::Cancel),
            Some(Position::new(9, 4))
        );
        assert_eq!(
            position(JournalDeleteButton::Delete),
            Some(Position::new(20, 4))
        );
    }

    #[test]
    fn cursor_is_hidden_when_the_buttons_do_not_fit() {
        let widget = JournalDeletePopupWidget::new(texts("message"), JournalDeleteButton::Cancel);

        assert_eq!(widget.cursor_position(Rect::new(0, 0, 30, 4)), None);
        assert_eq!(widget.cursor_position(Rect::new(0, 0, 1, 10)), None);
    }
}
