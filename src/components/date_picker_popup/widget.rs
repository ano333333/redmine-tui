use chrono::{DateTime, Local};
use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::Line;
use ratatui::widgets::{Block, BorderType, Borders, Clear, Paragraph, Widget};
use ratatui_textarea::TextArea;

use crate::i18n::tr;
use crate::widgets::monthly_calendar_widget::MonthlyCalendarWidget;
use crate::widgets::theme::{ACCENT, TIMELINE_FG};

const POPUP_WIDTH: u16 = 31;
const POPUP_HEIGHT_WITH_CALENDAR: u16 = 17;
const POPUP_HEIGHT_WITHOUT_CALENDAR: u16 = 8;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DatePickerPopupFocus {
    Year,
    Month,
    Day,
    CalendarButton,
    Cancel,
    /// カレンダーはこのfocusの間だけ表示する。
    Calendar {
        focused_date: DateTime<Local>,
    },
}

pub struct DatePickerPopupWidget<'a> {
    year_textarea: &'a TextArea<'a>,
    month_textarea: &'a TextArea<'a>,
    day_textarea: &'a TextArea<'a>,
    focus: DatePickerPopupFocus,
    selected_date: Option<DateTime<Local>>,
}

impl<'a> DatePickerPopupWidget<'a> {
    pub fn new(
        year_textarea: &'a TextArea<'a>,
        month_textarea: &'a TextArea<'a>,
        day_textarea: &'a TextArea<'a>,
        focus: DatePickerPopupFocus,
        selected_date: Option<DateTime<Local>>,
    ) -> Self {
        Self {
            year_textarea,
            month_textarea,
            day_textarea,
            focus,
            selected_date,
        }
    }

    pub fn popup_area(area: Rect, calendar_visible: bool) -> Rect {
        let popup_height = if calendar_visible {
            POPUP_HEIGHT_WITH_CALENDAR
        } else {
            POPUP_HEIGHT_WITHOUT_CALENDAR
        };
        let width = area.width.min(POPUP_WIDTH);
        let height = area.height.min(popup_height);

        Rect {
            x: area.x.saturating_add(area.width.saturating_sub(width) / 2),
            y: area
                .y
                .saturating_add(area.height.saturating_sub(height) / 2),
            width,
            height,
        }
    }
}

impl Widget for DatePickerPopupWidget<'_> {
    /// クライアント領域に対する描画(したがってClearの責務がある)
    fn render(self, area: Rect, buf: &mut Buffer) {
        let focused_date = match self.focus {
            DatePickerPopupFocus::Calendar { focused_date } => Some(focused_date),
            _ => None,
        };
        let calendar_visible = focused_date.is_some();
        let area = Self::popup_area(area, calendar_visible);
        if area.width < 3 || area.height < 3 {
            return;
        }

        Clear.render(area, buf);

        let block = Block::default()
            .borders(Borders::ALL)
            .title(format!(" {} ", tr!("date-picker-title")))
            .title_style(Style::default().fg(ACCENT).add_modifier(Modifier::BOLD))
            .border_style(Style::default().fg(TIMELINE_FG));
        let inner = block.inner(area);
        block.render(area, buf);

        if inner.width == 0 || inner.height == 0 {
            return;
        }

        let calendar_height = if calendar_visible { 1 } else { 0 };
        let rows = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(3),
                Constraint::Length(calendar_height),
                Constraint::Fill(calendar_height),
                Constraint::Length(3),
            ])
            .split(inner);
        let input_cols = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([
                Constraint::Length(11),
                Constraint::Length(6),
                Constraint::Length(6),
            ])
            .split(rows[0]);

        render_textarea(
            self.year_textarea,
            input_cols[0],
            buf,
            tr!("date-picker-year"),
            self.focus == DatePickerPopupFocus::Year,
        );
        render_textarea(
            self.month_textarea,
            input_cols[1],
            buf,
            tr!("date-picker-month"),
            self.focus == DatePickerPopupFocus::Month,
        );
        render_textarea(
            self.day_textarea,
            input_cols[2],
            buf,
            tr!("date-picker-day"),
            self.focus == DatePickerPopupFocus::Day,
        );

        if let Some(focused_date) = focused_date {
            MonthlyCalendarWidget::new(focused_date, self.selected_date).render(rows[2], buf);
        }
        render_buttons(
            rows[3],
            buf,
            !calendar_visible,
            self.focus == DatePickerPopupFocus::CalendarButton,
            self.focus == DatePickerPopupFocus::Cancel,
        );
    }
}

fn render_textarea(
    textarea: &TextArea<'_>,
    area: Rect,
    buf: &mut Buffer,
    title: String,
    focused: bool,
) {
    if area.width == 0 || area.height == 0 {
        return;
    }

    let mut textarea = textarea.clone();
    textarea.set_block(
        Block::default()
            .borders(Borders::ALL)
            .title(format!(" {title} "))
            .border_style(border_style(focused)),
    );
    (&textarea).render(area, buf);
}

fn border_style(focused: bool) -> Style {
    if focused {
        Style::default().fg(ACCENT)
    } else {
        Style::default().fg(TIMELINE_FG)
    }
}

fn render_buttons(
    area: Rect,
    buf: &mut Buffer,
    calendar_button_visible: bool,
    calendar_button_focused: bool,
    cancel_button_focused: bool,
) {
    if area.width == 0 || area.height == 0 {
        return;
    }

    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Length(12),
            Constraint::Length(12),
            Constraint::Fill(1),
        ])
        .split(area);
    // カレンダー表示中もキャンセルボタンの位置は変えない
    if calendar_button_visible {
        render_button(
            tr!("date-picker-calendar"),
            cols[0],
            buf,
            calendar_button_focused,
        );
    }
    render_button(tr!("button-cancel"), cols[1], buf, cancel_button_focused);
}

fn render_button(label: String, area: Rect, buf: &mut Buffer, focused: bool) {
    let label_style = if focused {
        Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)
    } else {
        Style::default()
    };
    Paragraph::new(Line::styled(format!(" {label} "), label_style))
        .centered()
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_type(BorderType::Rounded)
                .border_style(border_style(focused)),
        )
        .render(area, buf);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{local_datetime, render_snapshot};
    use ratatui::{Terminal, backend::TestBackend};

    fn textarea_with_value(value: &str) -> TextArea<'static> {
        let mut textarea = TextArea::default();
        textarea.insert_str(value);
        textarea
    }

    fn render_popup_snapshot(name: &str, width: u16, height: u16, focus: DatePickerPopupFocus) {
        let year_textarea = textarea_with_value("2026");
        let month_textarea = textarea_with_value("02");
        let day_textarea = textarea_with_value("16");
        let selected_date = local_datetime("2026-02-16T00:00:00+09:00");

        render_snapshot(
            name,
            width,
            height,
            DatePickerPopupWidget::new(
                &year_textarea,
                &month_textarea,
                &day_textarea,
                focus,
                Some(selected_date),
            ),
        );
    }

    #[test]
    fn snapshot_date_picker_popup_renders_whole_widget_for_client_sizes() {
        let focus = DatePickerPopupFocus::Calendar {
            focused_date: local_datetime("2026-02-16T00:00:00+09:00"),
        };
        render_popup_snapshot("date_picker_popup_whole_widget_60x24", 60, 24, focus);
        render_popup_snapshot("date_picker_popup_whole_widget_31x17", 31, 17, focus);
    }

    #[test]
    fn snapshot_date_picker_popup_hides_calendar_while_closed() {
        render_popup_snapshot(
            "date_picker_popup_calendar_closed_60x24",
            60,
            24,
            DatePickerPopupFocus::CalendarButton,
        );
    }

    #[test]
    fn render_highlights_only_focused_textarea_border() {
        let year_textarea = textarea_with_value("2026");
        let month_textarea = textarea_with_value("02");
        let day_textarea = textarea_with_value("16");
        let selected_date = local_datetime("2026-02-16T00:00:00+09:00");
        let mut terminal = Terminal::new(TestBackend::new(60, 24)).unwrap();

        terminal
            .draw(|frame| {
                frame.render_widget(
                    DatePickerPopupWidget::new(
                        &year_textarea,
                        &month_textarea,
                        &day_textarea,
                        DatePickerPopupFocus::Month,
                        Some(selected_date),
                    ),
                    frame.area(),
                )
            })
            .unwrap();

        let buffer = terminal.backend().buffer();
        let popup_area = DatePickerPopupWidget::popup_area(buffer.area, false);
        let input_y = popup_area.y + 1;
        let input_x = popup_area.x + 1;

        assert_eq!(buffer[(input_x, input_y)].fg, TIMELINE_FG);
        assert_eq!(buffer[(input_x + 11, input_y)].fg, ACCENT);
        assert_eq!(buffer[(input_x + 17, input_y)].fg, TIMELINE_FG);
    }
}
