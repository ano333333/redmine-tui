use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Direction, Layout, Position, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::Line;
use ratatui::widgets::{Block, BorderType, Borders, Clear, Paragraph, Widget, Wrap};

use crate::components::popup_markdown::popup_markdown;
use crate::i18n::tr;
use crate::widgets::VerticalScrollWidget;
use crate::widgets::theme::{ACCENT, FOCUS_BG};

/// 描画と行数の計算で同じ折り返しを使うため、説明文の`Paragraph`はここで作る。
fn message_paragraph() -> Paragraph<'static> {
    Paragraph::new(message()).wrap(Wrap { trim: false })
}

fn message() -> String {
    tr!("journal-conflict-message")
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RemoteJournalConflictChoice {
    Local,
    Server,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RemoteJournalConflictButton {
    Cancel,
    Continue,
}

pub struct RemoteJournalConflictPopupWidget<'a> {
    content: VerticalScrollWidget<'a>,
}

impl<'a> RemoteJournalConflictPopupWidget<'a> {
    pub fn new(content: VerticalScrollWidget<'a>) -> Self {
        Self { content }
    }

    pub fn popup_area(area: Rect) -> Rect {
        let width = area.width.saturating_mul(9) / 10;
        let height = area.height.saturating_mul(4) / 5;
        Rect {
            x: area.x + area.width.saturating_sub(width) / 2,
            y: area.y + area.height.saturating_sub(height) / 2,
            width,
            height,
        }
    }

    pub fn content_area(area: Rect) -> Rect {
        Block::default()
            .borders(Borders::ALL)
            .inner(Self::popup_area(area))
    }
}

impl Widget for RemoteJournalConflictPopupWidget<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let popup_area = Self::popup_area(area);
        if popup_area.width < 3 || popup_area.height < 3 {
            return;
        }
        Clear.render(popup_area, buf);
        let block = Block::default()
            .borders(Borders::ALL)
            .title(format!(" {} ", tr!("journal-conflict-title")))
            .title_style(Style::default().fg(ACCENT).add_modifier(Modifier::BOLD));
        let content_area = block.inner(popup_area);
        block.render(popup_area, buf);
        self.content.render(content_area, buf);
    }
}

/// ローカルとサーバーの本文を左右で比較するWidget。
pub struct RemoteJournalConflictWidget {
    local: String,
    server: String,
    selected_choice: RemoteJournalConflictChoice,
    focused_button: Option<RemoteJournalConflictButton>,
}

impl RemoteJournalConflictWidget {
    pub fn new(
        local: impl Into<String>,
        server: impl Into<String>,
        selected_choice: RemoteJournalConflictChoice,
    ) -> Self {
        Self {
            local: local.into(),
            server: server.into(),
            selected_choice,
            focused_button: None,
        }
    }

    pub fn with_focused_button(
        mut self,
        focused_button: Option<RemoteJournalConflictButton>,
    ) -> Self {
        self.focused_button = focused_button;
        self
    }

    pub fn line_count(&self, width: u16) -> usize {
        if width == 0 {
            return 0;
        }
        let [local, server] = choice_areas(Rect::new(0, 0, width, 1));
        let choices = markdown_line_count(&self.local, local.width)
            .max(markdown_line_count(&self.server, server.width));
        message_paragraph()
            .line_count(width)
            .saturating_add(1)
            .saturating_add(1)
            .saturating_add(choices)
            .saturating_add(1)
            .saturating_add(3)
    }

    pub fn cursor_position_for_choice(
        &self,
        choice: RemoteJournalConflictChoice,
        width: u16,
    ) -> Position {
        let [local, server] = choice_areas(Rect::new(0, 0, width, 1));
        Position {
            x: match choice {
                RemoteJournalConflictChoice::Local => local.x,
                RemoteJournalConflictChoice::Server => server.x,
            },
            y: message_paragraph()
                .line_count(width)
                .saturating_add(1)
                .saturating_add(1) as u16,
        }
    }

    pub fn cursor_position_for_button(
        &self,
        button: RemoteJournalConflictButton,
        width: u16,
    ) -> Position {
        Position {
            x: button_x(button, width),
            y: self.line_count(width).saturating_sub(2) as u16,
        }
    }
}

impl Widget for RemoteJournalConflictWidget {
    fn render(self, area: Rect, buf: &mut Buffer) {
        if area.width == 0 || area.height == 0 {
            return;
        }
        let message_lines = message_paragraph().line_count(area.width) as u16;
        let [local, server] = choice_areas(Rect::new(0, 0, area.width, 1));
        let choice_lines = markdown_line_count(&self.local, local.width)
            .max(markdown_line_count(&self.server, server.width)) as u16;
        let rows = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(message_lines),
                Constraint::Length(1),
                Constraint::Length(1),
                Constraint::Length(choice_lines),
                Constraint::Length(1),
                Constraint::Length(3),
            ])
            .split(area);

        message_paragraph().render(rows[0], buf);
        let [local_label, server_label] = choice_areas(rows[2]);
        render_label(
            tr!("journal-conflict-local"),
            local_label,
            buf,
            Color::LightGreen,
        );
        render_label(
            tr!("journal-conflict-remote"),
            server_label,
            buf,
            Color::LightBlue,
        );
        let [local_area, server_area] = choice_areas(rows[3]);
        render_choice(
            &self.local,
            local_area,
            buf,
            Color::LightGreen,
            self.selected_choice == RemoteJournalConflictChoice::Local,
        );
        render_choice(
            &self.server,
            server_area,
            buf,
            Color::LightBlue,
            self.selected_choice == RemoteJournalConflictChoice::Server,
        );
        render_buttons(rows[5], buf, self.focused_button);
    }
}

fn choice_areas(area: Rect) -> [Rect; 2] {
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage(50),
            Constraint::Length(1),
            Constraint::Percentage(50),
        ])
        .split(area);
    [cols[0], cols[2]]
}

fn render_label(text: String, area: Rect, buf: &mut Buffer, color: Color) {
    Paragraph::new(Line::styled(
        text,
        Style::default()
            .fg(color)
            .add_modifier(Modifier::BOLD | Modifier::UNDERLINED),
    ))
    .render(area, buf);
}

fn render_choice(text: &str, area: Rect, buf: &mut Buffer, color: Color, selected: bool) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let style = if selected {
        Style::default()
            .fg(color)
            .bg(FOCUS_BG)
            .add_modifier(Modifier::BOLD)
    } else if color == Color::LightGreen {
        Style::default().fg(Color::Green)
    } else {
        Style::default().fg(Color::Blue)
    };
    for y in area.y..area.y.saturating_add(area.height) {
        buf.set_line(
            area.x,
            y,
            &Line::styled(" ".repeat(area.width as usize), style),
            area.width,
        );
    }
    Paragraph::new(tui_markdown::from_str(&popup_markdown(text)))
        .style(style)
        .wrap(Wrap { trim: false })
        .render(area, buf);
    if selected {
        // 見出しやコードは独自の背景色を持つので、選んだ側は描いたあとに選択色へ戻す。
        buf.set_style(area, Style::default().bg(FOCUS_BG));
    }
}

fn render_buttons(
    area: Rect,
    buf: &mut Buffer,
    focused_button: Option<RemoteJournalConflictButton>,
) {
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Fill(1),
            Constraint::Length(12),
            Constraint::Length(1),
            Constraint::Length(14),
        ])
        .split(area);
    render_button(
        tr!("button-continue"),
        cols[1],
        buf,
        focused_button == Some(RemoteJournalConflictButton::Continue),
    );
    render_button(
        tr!("button-cancel"),
        cols[3],
        buf,
        focused_button == Some(RemoteJournalConflictButton::Cancel),
    );
}

fn render_button(text: String, area: Rect, buf: &mut Buffer, focused: bool) {
    let style = if focused {
        Style::default().fg(ACCENT)
    } else {
        Style::default().fg(Color::White)
    };
    Paragraph::new(Line::styled(format!(" {text} "), style))
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_type(BorderType::Rounded)
                .border_style(style),
        )
        .render(area, buf);
}

fn markdown_line_count(text: &str, width: u16) -> usize {
    if width == 0 {
        0
    } else {
        Paragraph::new(tui_markdown::from_str(&popup_markdown(text)))
            .wrap(Wrap { trim: false })
            .line_count(width)
    }
}

fn button_x(button: RemoteJournalConflictButton, width: u16) -> u16 {
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Fill(1),
            Constraint::Length(12),
            Constraint::Length(1),
            Constraint::Length(14),
        ])
        .split(Rect::new(0, 0, width, 3));
    match button {
        RemoteJournalConflictButton::Continue => cols[1].x.saturating_add(1),
        RemoteJournalConflictButton::Cancel => cols[3].x.saturating_add(1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{find_text, render_snapshot};

    #[test]
    fn snapshot_remote_journal_conflict_widget_renders_side_by_side_choices() {
        let widget = RemoteJournalConflictWidget::new(
            "# Local\n\n- edited item",
            "# Server\n\n- remote item",
            RemoteJournalConflictChoice::Local,
        );
        render_snapshot(
            "remote_journal_conflict_widget_side_by_side_choices",
            120,
            24,
            widget,
        );
    }

    /// 120桁で左右の領域は59桁ずつになる。見出しとインラインコードの行を59桁ちょうどにして、領域を文字で埋める。
    const FULL_WIDTH_HEADING_AND_CODE: &str = concat!(
        "# HHHHHHHHHHHHHHHHHHHHHHHHHHHHHHHHHHHHHHHHHHHHHHHHHHHHHHHHH\n",
        "\n",
        "`CCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCC`",
    );

    #[test]
    fn snapshot_selected_side_keeps_selection_background_under_full_width_heading_and_code() {
        let widget = RemoteJournalConflictWidget::new(
            FULL_WIDTH_HEADING_AND_CODE,
            FULL_WIDTH_HEADING_AND_CODE,
            RemoteJournalConflictChoice::Local,
        );
        render_snapshot(
            "remote_journal_conflict_widget_full_width_heading_and_code",
            120,
            24,
            widget,
        );
    }

    #[test]
    fn line_count_uses_taller_side_of_comparison() {
        let one_line = RemoteJournalConflictWidget::new(
            "local notes",
            "server notes",
            RemoteJournalConflictChoice::Local,
        );
        let multi_line = RemoteJournalConflictWidget::new(
            "local notes\n\nline two\nline three",
            "server notes",
            RemoteJournalConflictChoice::Local,
        );
        assert_eq!(one_line.line_count(80), 8);
        assert!(multi_line.line_count(80) > one_line.line_count(80));
    }

    #[test]
    fn render_breaks_line_at_single_newline_in_notes() {
        let widget = RemoteJournalConflictWidget::new(
            "first line\nsecond line",
            "server notes",
            RemoteJournalConflictChoice::Local,
        );
        let area = Rect::new(0, 0, 120, 24);
        let mut buffer = Buffer::empty(area);

        widget.render(area, &mut buffer);

        let (x, y) = find_text(&buffer, "first line").expect("first line should be rendered");
        assert_eq!(find_text(&buffer, "second line"), Some((x, y + 1)));
    }

    #[test]
    fn long_notes_are_rendered_to_their_last_wrapped_line() {
        let widget = RemoteJournalConflictWidget::new(
            "local notes",
            "word word word word word word word word word word word word word word TAIL",
            RemoteJournalConflictChoice::Local,
        );
        let area = Rect::new(0, 0, 80, 28);
        let mut buffer = Buffer::empty(area);

        widget.render(area, &mut buffer);

        assert!(find_text(&buffer, "TAIL").is_some());
    }

    #[test]
    fn message_narrower_than_the_width_is_rendered_to_its_last_wrapped_line() {
        let widget = RemoteJournalConflictWidget::new(
            "local notes",
            "server notes",
            RemoteJournalConflictChoice::Local,
        );
        let area = Rect::new(0, 0, 30, 28);
        let mut buffer = Buffer::empty(area);

        widget.render(area, &mut buffer);

        // 英語の説明文の末尾の語。
        assert!(find_text(&buffer, "keep.").is_some());
    }
}
