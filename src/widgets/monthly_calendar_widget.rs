use chrono::{DateTime, Datelike, Local};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::widgets::Widget;
use ratatui::widgets::calendar::{CalendarEventStore, Monthly};
use time::{Date, Month};

use crate::widgets::theme::{ACCENT, FOCUS_BG, MUTED, TIMELINE_FG};

/// `focused_date` を含む月を表示する。
pub struct MonthlyCalendarWidget {
    focused_date: DateTime<Local>,
    selected_date: Option<DateTime<Local>>,
    focused_date_highlighted: bool,
}

impl MonthlyCalendarWidget {
    pub fn new(
        focused_date: DateTime<Local>,
        selected_date: Option<DateTime<Local>>,
        focused_date_highlighted: bool,
    ) -> Self {
        Self {
            focused_date,
            selected_date,
            focused_date_highlighted,
        }
    }
}

impl Widget for MonthlyCalendarWidget {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let Some(focused_date) = chrono_to_time_date(self.focused_date) else {
            return;
        };
        let selected_style = Style::default().fg(ACCENT).add_modifier(Modifier::BOLD);
        let mut events = CalendarEventStore::default();
        let selected_date = self.selected_date.and_then(chrono_to_time_date);
        if let Some(selected_date) = selected_date {
            events.add(selected_date, selected_style);
        }
        if self.focused_date_highlighted {
            let focused_style = Style::default().bg(FOCUS_BG);
            // CalendarEventStoreは同じ日付のstyleを上書きするので、重ねたstyleを登録する。
            let focused_style = if selected_date == Some(focused_date) {
                selected_style.patch(focused_style)
            } else {
                focused_style
            };
            events.add(focused_date, focused_style);
        }

        // Monthlyはareaの下端ではなくBufferの下端まで週を描くため、areaと同じ大きさのBufferに描いてから写す
        let mut calendar_buf = Buffer::empty(Rect::new(0, 0, area.width, area.height));
        Monthly::new(focused_date, events)
            .show_month_header(Style::default().fg(ACCENT).add_modifier(Modifier::BOLD))
            .show_weekdays_header(Style::default().fg(MUTED))
            .show_surrounding(Style::default().fg(TIMELINE_FG))
            .render(calendar_buf.area, &mut calendar_buf);
        for y in 0..area.height {
            for x in 0..area.width {
                if let Some(cell) = buf.cell_mut((area.x + x, area.y + y)) {
                    *cell = calendar_buf[(x, y)].clone();
                }
            }
        }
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
    use ratatui::style::Color;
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
            MonthlyCalendarWidget::new(focused_date, Some(selected_date), true),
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
            MonthlyCalendarWidget::new(focused_date, Some(selected_date), true),
        );
    }

    #[test]
    fn render_shows_month_of_focused_date_even_when_first_day_is_not_sunday() {
        // 2026-04-01 は水曜日
        let focused_date = local_datetime("2026-04-02T00:00:00+09:00");

        let buffer = render(MonthlyCalendarWidget::new(focused_date, None, true));

        assert_eq!(find_text(&buffer, "April 2026").map(|(_, y)| y), Some(0));
        assert_eq!(find_text(&buffer, "March"), None);
    }

    #[test]
    fn render_does_not_draw_weeks_below_its_area() {
        // 2026-08-01 は土曜日。月・曜日の見出しの下に 7/26〜8/1、8/2〜8/8、8/9〜8/15 の3週だけ入る
        let focused_date = local_datetime("2026-08-01T00:00:00+09:00");
        let mut buffer = Buffer::empty(Rect::new(0, 0, 25, 8));

        MonthlyCalendarWidget::new(focused_date, None, false)
            .render(Rect::new(0, 0, 25, 5), &mut buffer);

        assert!(find_text(&buffer, "15").is_some());
        assert_eq!(find_text(&buffer, "16"), None);
    }

    #[test]
    fn render_does_not_draw_popup_border_or_title() {
        let focused_date = local_datetime("2026-02-16T00:00:00+09:00");
        let selected_date = local_datetime("2026-02-16T00:00:00+09:00");

        let buffer = render(MonthlyCalendarWidget::new(
            focused_date,
            Some(selected_date),
            true,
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
    fn render_marks_focused_date_with_background_and_selected_date_with_accent() {
        let focused_date = local_datetime("2026-02-16T00:00:00+09:00");
        let selected_date = local_datetime("2026-02-19T00:00:00+09:00");

        let buffer = render(MonthlyCalendarWidget::new(
            focused_date,
            Some(selected_date),
            true,
        ));

        // 背景を持つのはフォーカス中の日付「16」の2セルだけ。
        assert_eq!(count_cells_with_bg(&buffer, FOCUS_BG), 2);
        let (x, y) = find_text(&buffer, "19").unwrap();
        for cell in [&buffer[(x, y)], &buffer[(x + 1, y)]] {
            assert_eq!(cell.fg, ACCENT);
            assert!(cell.modifier.contains(Modifier::BOLD));
            assert_eq!(cell.bg, Color::Reset);
        }
    }

    #[test]
    fn render_overlays_focused_background_on_selected_style_for_the_same_date() {
        let date = local_datetime("2026-02-16T00:00:00+09:00");

        let buffer = render(MonthlyCalendarWidget::new(date, Some(date), true));

        let (x, y) = find_text(&buffer, "16").unwrap();
        for cell in [&buffer[(x, y)], &buffer[(x + 1, y)]] {
            assert_eq!(cell.fg, ACCENT);
            assert!(cell.modifier.contains(Modifier::BOLD));
            assert_eq!(cell.bg, FOCUS_BG);
        }
    }

    #[test]
    fn render_does_not_draw_selected_style_when_selected_date_is_none() {
        let focused_date = local_datetime("2026-02-16T00:00:00+09:00");

        let buffer = render(MonthlyCalendarWidget::new(focused_date, None, true));

        assert_eq!(count_cells_with_bg(&buffer, FOCUS_BG), 2);
        let (x, y) = find_text(&buffer, "16").unwrap();
        assert_eq!(buffer[(x, y)].fg, Color::Reset);
        assert!(!buffer[(x, y)].modifier.contains(Modifier::BOLD));
    }

    #[test]
    fn render_does_not_draw_background_when_focused_date_is_not_highlighted() {
        let date = local_datetime("2026-02-16T00:00:00+09:00");

        let buffer = render(MonthlyCalendarWidget::new(date, Some(date), false));

        assert_eq!(count_cells_with_bg(&buffer, FOCUS_BG), 0);
        let (x, y) = find_text(&buffer, "16").unwrap();
        assert_eq!(buffer[(x, y)].fg, ACCENT);
        assert!(buffer[(x, y)].modifier.contains(Modifier::BOLD));
    }
}
