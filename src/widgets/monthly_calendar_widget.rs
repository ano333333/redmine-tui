use chrono::{DateTime, Datelike, Local};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use ratatui::widgets::Widget;
use ratatui::widgets::calendar::{CalendarEventStore, Monthly};
use time::{Date, Month};

const FOCUSED_DATE_BG: Color = Color::Rgb(0x1A, 0x33, 0x22);
const SELECTED_DATE_BG: Color = Color::Rgb(0x33, 0x26, 0x1A);

/// `focused_date` を含む月を表示する。
pub struct MonthlyCalendarWidget {
    focused_date: DateTime<Local>,
    selected_date: Option<DateTime<Local>>,
}

impl MonthlyCalendarWidget {
    pub fn new(focused_date: DateTime<Local>, selected_date: Option<DateTime<Local>>) -> Self {
        Self {
            focused_date,
            selected_date,
        }
    }
}

impl Widget for MonthlyCalendarWidget {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let Some(focused_date) = chrono_to_time_date(self.focused_date) else {
            return;
        };
        let mut events = CalendarEventStore::default();
        if let Some(selected_date) = self.selected_date.and_then(chrono_to_time_date) {
            events.add(
                selected_date,
                Style::default().fg(Color::White).bg(SELECTED_DATE_BG),
            );
        }
        events.add(
            focused_date,
            Style::default().fg(Color::White).bg(FOCUSED_DATE_BG),
        );

        Monthly::new(focused_date, events)
            .show_month_header(Style::default().fg(Color::LightGreen))
            .show_weekdays_header(Style::default().fg(Color::DarkGray))
            .show_surrounding(Style::default().fg(Color::DarkGray))
            .render(area, buf);
    }
}

fn chrono_to_time_date(value: DateTime<Local>) -> Option<Date> {
    let date = value.date_naive();
    let month = Month::try_from(date.month() as u8).expect("chrono month is in 1..=12");

    Date::from_calendar_date(date.year(), month, date.day() as u8).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{find_text, local_datetime, render_snapshot};
    use ratatui::{Terminal, backend::TestBackend};

    fn render(widget: MonthlyCalendarWidget) -> Buffer {
        let mut terminal = Terminal::new(TestBackend::new(25, 8)).unwrap();
        terminal
            .draw(|frame| frame.render_widget(widget, frame.area()))
            .unwrap();
        terminal.backend().buffer().clone()
    }

    fn count_cells_with_bg(buffer: &Buffer, bg: Color) -> usize {
        buffer.content.iter().filter(|cell| cell.bg == bg).count()
    }

    #[test]
    fn snapshot_monthly_calendar_renders_selected_day() {
        let focused_date = local_datetime("2026-02-16T00:00:00+09:00");
        let selected_date = local_datetime("2026-02-16T00:00:00+09:00");

        render_snapshot(
            "monthly_calendar_selected_day",
            25,
            8,
            MonthlyCalendarWidget::new(focused_date, Some(selected_date)),
        );
    }

    #[test]
    fn snapshot_monthly_calendar_renders_at_minimum_useful_size() {
        let focused_date = local_datetime("2026-04-30T00:00:00+09:00");
        let selected_date = local_datetime("2026-04-30T00:00:00+09:00");

        render_snapshot(
            "monthly_calendar_minimum_useful_size",
            21,
            7,
            MonthlyCalendarWidget::new(focused_date, Some(selected_date)),
        );
    }

    #[test]
    fn render_shows_month_of_focused_date_even_when_first_day_is_not_sunday() {
        // 2026-04-01 は水曜日
        let focused_date = local_datetime("2026-04-02T00:00:00+09:00");

        let buffer = render(MonthlyCalendarWidget::new(focused_date, None));

        assert_eq!(find_text(&buffer, "April 2026").map(|(_, y)| y), Some(0));
        assert_eq!(find_text(&buffer, "March"), None);
    }

    #[test]
    fn render_does_not_draw_popup_border_or_title() {
        let focused_date = local_datetime("2026-02-16T00:00:00+09:00");
        let selected_date = local_datetime("2026-02-16T00:00:00+09:00");

        let buffer = render(MonthlyCalendarWidget::new(
            focused_date,
            Some(selected_date),
        ));

        let rendered_text = buffer
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();
        assert!(!rendered_text.contains('┌'));
        assert!(!rendered_text.contains('┐'));
        assert!(!rendered_text.contains('└'));
        assert!(!rendered_text.contains('┘'));
        assert!(!rendered_text.contains("日付選択"));
    }

    #[test]
    fn render_uses_different_backgrounds_for_focused_and_selected_dates() {
        let focused_date = local_datetime("2026-02-16T00:00:00+09:00");
        let selected_date = local_datetime("2026-02-20T00:00:00+09:00");

        let buffer = render(MonthlyCalendarWidget::new(
            focused_date,
            Some(selected_date),
        ));

        assert_eq!(count_cells_with_bg(&buffer, FOCUSED_DATE_BG), 2);
        assert_eq!(count_cells_with_bg(&buffer, SELECTED_DATE_BG), 2);
    }

    #[test]
    fn render_does_not_draw_selected_background_when_selected_date_is_none() {
        let focused_date = local_datetime("2026-02-16T00:00:00+09:00");

        let buffer = render(MonthlyCalendarWidget::new(focused_date, None));

        assert_eq!(count_cells_with_bg(&buffer, FOCUSED_DATE_BG), 2);
        assert_eq!(count_cells_with_bg(&buffer, SELECTED_DATE_BG), 0);
    }
}
