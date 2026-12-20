use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, Widget};

use crate::i18n::tr;
use crate::widgets::theme::{ACCENT, FOCUS_BG, MUTED};

pub struct SelectBoxPopupWidget<'a> {
    title: &'a str,
    pub items: &'a [String],
    pub focused_index: usize,
}

impl<'a> SelectBoxPopupWidget<'a> {
    pub fn new(title: &'a str, items: &'a [String], focused_index: usize) -> Self {
        Self {
            title,
            items,
            focused_index,
        }
    }

    pub fn popup_area(area: Rect) -> Rect {
        Rect {
            x: area.x + area.width / 4,
            y: area.y + area.height / 4,
            width: area.width / 2,
            height: area.height / 2,
        }
    }
}

impl Widget for SelectBoxPopupWidget<'_> {
    /// クライアント領域に対する描画(したがってClearの責務がある)
    fn render(self, area: Rect, buf: &mut Buffer) {
        let area = Self::popup_area(area);
        if area.width < 2 || area.height < 2 {
            return;
        }

        Clear.render(area, buf);

        let block = Block::default()
            .borders(Borders::ALL)
            .title(
                Line::from(format!(" {} ", self.title))
                    .style(Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)),
            )
            .title_bottom(
                Line::from(format!(" {} ", tr!("select-box-hint")))
                    .style(Style::default().fg(MUTED)),
            );
        let inner = block.inner(area);
        block.render(area, buf);

        if inner.width == 0 || inner.height == 0 {
            return;
        }

        let visible_count = inner.height.min(self.items.len() as u16) as usize;

        for (row, name) in self.items.iter().take(visible_count).enumerate() {
            let y = inner.y + row as u16;
            let focused = row == self.focused_index;
            let style = if focused {
                Style::default().bg(FOCUS_BG).add_modifier(Modifier::BOLD)
            } else {
                Style::default()
            };
            render_single_line(buf, inner.x, y, inner.width, name, style, focused);
        }
    }
}

fn render_single_line(
    buf: &mut Buffer,
    x: u16,
    y: u16,
    width: u16,
    text: &str,
    style: Style,
    focused: bool,
) {
    let blank = " ".repeat(width as usize);
    buf.set_line(x, y, &Line::styled(blank, style), width);

    let marker = if focused { "› " } else { "  " };
    let clipped = text
        .chars()
        .take(width.saturating_sub(2) as usize)
        .collect::<String>();
    buf.set_line(
        x,
        y,
        &Line::from(vec![
            Span::styled(marker, style.fg(if focused { ACCENT } else { MUTED })),
            Span::styled(clipped, style),
        ]),
        width,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::render_snapshot;

    #[test]
    fn snapshot_select_box_popup_renders_focus_and_clips_without_wrap() {
        let items = vec![
            "New".to_string(),
            "In Progress".to_string(),
            "Waiting for external review with long label".to_string(),
            "Closed".to_string(),
        ];

        render_snapshot(
            "select_box_popup_focus_and_clip",
            40,
            12,
            SelectBoxPopupWidget::new("Status", &items, 2),
        );
    }
}
