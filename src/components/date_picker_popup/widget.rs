use chrono::{DateTime, Local};
use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Direction, Flex, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::Line;
use ratatui::widgets::{Block, BorderType, Borders, Clear, Paragraph, Widget, Wrap};
use ratatui_textarea::TextArea;

use crate::i18n::tr;
use crate::widgets::monthly_calendar_widget::MonthlyCalendarWidget;
use crate::widgets::theme::{ACCENT, MUTED, TIMELINE_FG};

const POPUP_WIDTH: u16 = 31;
const INPUT_HEIGHT: u16 = 3;
/// 枠2行 + 月1行 + 曜日1行 + 最大6週。
const CALENDAR_BOX_HEIGHT: u16 = 10;
/// 7日 x 3桁。
const CALENDAR_WIDTH: u16 = 21;
const BUTTON_HEIGHT: u16 = 3;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DatePickerPopupFocus {
    Year,
    Month,
    Day,
    Calendar,
    CalendarDay,
    Clear,
    Cancel,
}

pub struct DatePickerPopupWidget<'a> {
    year_textarea: &'a TextArea<'a>,
    month_textarea: &'a TextArea<'a>,
    day_textarea: &'a TextArea<'a>,
    focus: DatePickerPopupFocus,
    focused_date: DateTime<Local>,
    selected_date: Option<DateTime<Local>>,
    is_invalid: bool,
}

impl<'a> DatePickerPopupWidget<'a> {
    /// カレンダーは `focused_date` の月を表示し、`selected_date` に印を付ける。
    /// `is_invalid` のときは案内の代わりに入力欄の日付が不正だと表示する。
    pub fn new(
        year_textarea: &'a TextArea<'a>,
        month_textarea: &'a TextArea<'a>,
        day_textarea: &'a TextArea<'a>,
        focus: DatePickerPopupFocus,
        focused_date: DateTime<Local>,
        selected_date: Option<DateTime<Local>>,
        is_invalid: bool,
    ) -> Self {
        Self {
            year_textarea,
            month_textarea,
            day_textarea,
            focus,
            focused_date,
            selected_date,
            is_invalid,
        }
    }

    pub fn popup_area(area: Rect) -> Rect {
        let width = area.width.min(POPUP_WIDTH);
        let popup_height = 2
            + INPUT_HEIGHT
            + CALENDAR_BOX_HEIGHT
            + BUTTON_HEIGHT
            + hint_height(width.saturating_sub(2));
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
        let area = Self::popup_area(area);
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

        let rows = Layout::default()
            .direction(Direction::Vertical)
            // 画面がpopupより低いときは、カレンダーを先に縮めてボタンと案内・エラーの行を残す
            .constraints([
                Constraint::Length(INPUT_HEIGHT),
                Constraint::Fill(1),
                Constraint::Length(BUTTON_HEIGHT),
                Constraint::Length(hint_height(inner.width)),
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

        let choosing_day = self.focus == DatePickerPopupFocus::CalendarDay;
        render_calendar(
            MonthlyCalendarWidget::new(self.focused_date, self.selected_date, choosing_day),
            rows[1],
            buf,
            matches!(
                self.focus,
                DatePickerPopupFocus::Calendar | DatePickerPopupFocus::CalendarDay
            ),
        );
        render_buttons(rows[2], buf, self.focus);
        if self.is_invalid {
            error_paragraph(tr!("date-picker-invalid-date")).render(rows[3], buf);
        } else {
            hint_paragraph(match self.focus {
                DatePickerPopupFocus::Calendar => tr!("date-picker-calendar-whole-hint"),
                DatePickerPopupFocus::CalendarDay => tr!("date-picker-calendar-hint"),
                _ => tr!("date-picker-hint"),
            })
            .render(rows[3], buf);
        }
    }
}

/// focusやエラーで案内の行が変わってもpopupの高さを変えないよう、いちばん長い文に合わせる。
fn hint_height(width: u16) -> u16 {
    [
        hint_paragraph(tr!("date-picker-hint")),
        hint_paragraph(tr!("date-picker-calendar-whole-hint")),
        hint_paragraph(tr!("date-picker-calendar-hint")),
        error_paragraph(tr!("date-picker-invalid-date")),
    ]
    .into_iter()
    .map(|paragraph| paragraph.line_count(width))
    .max()
    .unwrap_or(0) as u16
}

fn hint_paragraph(hint: String) -> Paragraph<'static> {
    wrapped_paragraph(hint, Style::default().fg(MUTED))
}

fn error_paragraph(message: String) -> Paragraph<'static> {
    wrapped_paragraph(message, Style::default().fg(Color::Red))
}

fn wrapped_paragraph(text: String, style: Style) -> Paragraph<'static> {
    Paragraph::new(Line::styled(text, style)).wrap(Wrap { trim: true })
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

fn render_calendar(calendar: MonthlyCalendarWidget, area: Rect, buf: &mut Buffer, focused: bool) {
    let block = Block::default()
        .borders(Borders::ALL)
        .title(format!(" {} ", tr!("date-picker-calendar")))
        .border_style(border_style(focused));
    let inner = block.inner(area);
    block.render(area, buf);

    let [calendar_area] = Layout::horizontal([Constraint::Length(CALENDAR_WIDTH)])
        .flex(Flex::Center)
        .areas(inner);
    calendar.render(calendar_area, buf);
}

fn border_style(focused: bool) -> Style {
    if focused {
        Style::default().fg(ACCENT)
    } else {
        Style::default().fg(TIMELINE_FG)
    }
}

fn render_buttons(area: Rect, buf: &mut Buffer, focus: DatePickerPopupFocus) {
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
    render_button(
        tr!("date-picker-clear"),
        cols[0],
        buf,
        focus == DatePickerPopupFocus::Clear,
    );
    render_button(
        tr!("button-cancel"),
        cols[1],
        buf,
        focus == DatePickerPopupFocus::Cancel,
    );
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
    use crate::test_support::{find_text, local_datetime, render_snapshot};
    use ratatui::{Terminal, backend::TestBackend};

    fn textarea_with_value(value: &str) -> TextArea<'static> {
        let mut textarea = TextArea::default();
        textarea.insert_str(value);
        textarea
    }

    /// 入力欄は `date` の日付で、カレンダーの印も `date` に付ける。
    fn render_popup_snapshot(
        name: &str,
        width: u16,
        height: u16,
        focus: DatePickerPopupFocus,
        (year, month, day): (&str, &str, &str),
        focused_date: &str,
    ) {
        let year_textarea = textarea_with_value(year);
        let month_textarea = textarea_with_value(month);
        let day_textarea = textarea_with_value(day);
        let selected_date = local_datetime(&format!("{year}-{month}-{day}T00:00:00+09:00"));

        render_snapshot(
            name,
            width,
            height,
            DatePickerPopupWidget::new(
                &year_textarea,
                &month_textarea,
                &day_textarea,
                focus,
                local_datetime(focused_date),
                Some(selected_date),
                false,
            ),
        );
    }

    #[test]
    fn snapshot_date_picker_popup_shows_calendar_while_date_input_is_focused() {
        render_popup_snapshot(
            "date_picker_popup_date_focus_60x24",
            60,
            24,
            DatePickerPopupFocus::Year,
            ("2026", "02", "16"),
            "2026-02-16T00:00:00+09:00",
        );
    }

    #[test]
    fn snapshot_date_picker_popup_highlights_calendar_border_while_whole_calendar_is_focused() {
        render_popup_snapshot(
            "date_picker_popup_calendar_focus_60x24",
            60,
            24,
            DatePickerPopupFocus::Calendar,
            ("2026", "02", "16"),
            "2026-02-16T00:00:00+09:00",
        );
    }

    #[test]
    fn snapshot_date_picker_popup_shows_cursor_and_hint_while_choosing_day() {
        render_popup_snapshot(
            "date_picker_popup_calendar_day_focus_60x24",
            60,
            24,
            DatePickerPopupFocus::CalendarDay,
            ("2026", "02", "16"),
            "2026-02-19T00:00:00+09:00",
        );
    }

    #[test]
    fn snapshot_date_picker_popup_highlights_clear_button_while_focused() {
        render_popup_snapshot(
            "date_picker_popup_clear_focus_60x24",
            60,
            24,
            DatePickerPopupFocus::Clear,
            ("2026", "02", "16"),
            "2026-02-16T00:00:00+09:00",
        );
    }

    #[test]
    fn snapshot_date_picker_popup_fits_six_week_month_in_exact_client_size() {
        // 2026-08-01 は土曜日で、8月は6週にまたがる。popupの幅31・高さ20に収まる。
        render_popup_snapshot(
            "date_picker_popup_six_week_month_31x20",
            31,
            20,
            DatePickerPopupFocus::CalendarDay,
            ("2026", "08", "01"),
            "2026-08-31T00:00:00+09:00",
        );
    }

    #[test]
    fn snapshot_date_picker_popup_shows_invalid_date_error_in_place_of_hint() {
        let year_textarea = textarea_with_value("2026");
        let month_textarea = textarea_with_value("13");
        let day_textarea = textarea_with_value("01");

        render_snapshot(
            "date_picker_popup_invalid_date_60x24",
            60,
            24,
            DatePickerPopupWidget::new(
                &year_textarea,
                &month_textarea,
                &day_textarea,
                DatePickerPopupFocus::Month,
                local_datetime("2026-02-16T00:00:00+09:00"),
                None,
                true,
            ),
        );
    }

    fn invalid_date_widget<'a>(
        year_textarea: &'a TextArea<'a>,
        month_textarea: &'a TextArea<'a>,
        day_textarea: &'a TextArea<'a>,
    ) -> DatePickerPopupWidget<'a> {
        DatePickerPopupWidget::new(
            year_textarea,
            month_textarea,
            day_textarea,
            DatePickerPopupFocus::Day,
            local_datetime("2026-02-28T00:00:00+09:00"),
            None,
            true,
        )
    }

    #[test]
    fn render_keeps_invalid_date_error_when_terminal_is_shorter_than_popup() {
        let year_textarea = textarea_with_value("2026");
        let month_textarea = textarea_with_value("02");
        let day_textarea = textarea_with_value("30");

        // popupの高さ20より低い画面
        for height in [18, 17] {
            let mut terminal = Terminal::new(TestBackend::new(80, height)).unwrap();
            terminal
                .draw(|frame| {
                    frame.render_widget(
                        invalid_date_widget(&year_textarea, &month_textarea, &day_textarea),
                        frame.area(),
                    )
                })
                .unwrap();

            let buffer = terminal.backend().buffer();
            let position = find_text(buffer, "Not a valid date");
            assert!(position.is_some(), "80x{height}");
            assert_eq!(buffer[position.unwrap()].fg, Color::Red, "80x{height}");
            assert!(find_text(buffer, "Clear").is_some(), "80x{height}");
        }
    }

    #[test]
    fn snapshot_date_picker_popup_shrinks_calendar_to_keep_error_on_short_terminal() {
        let year_textarea = textarea_with_value("2026");
        let month_textarea = textarea_with_value("02");
        let day_textarea = textarea_with_value("30");

        render_snapshot(
            "date_picker_popup_invalid_date_80x17",
            80,
            17,
            invalid_date_widget(&year_textarea, &month_textarea, &day_textarea),
        );
    }

    #[test]
    fn render_highlights_only_focused_textarea_border() {
        let year_textarea = textarea_with_value("2026");
        let month_textarea = textarea_with_value("02");
        let day_textarea = textarea_with_value("16");
        let date = local_datetime("2026-02-16T00:00:00+09:00");
        let mut terminal = Terminal::new(TestBackend::new(60, 24)).unwrap();

        terminal
            .draw(|frame| {
                frame.render_widget(
                    DatePickerPopupWidget::new(
                        &year_textarea,
                        &month_textarea,
                        &day_textarea,
                        DatePickerPopupFocus::Month,
                        date,
                        Some(date),
                        false,
                    ),
                    frame.area(),
                )
            })
            .unwrap();

        let buffer = terminal.backend().buffer();
        let popup_area = DatePickerPopupWidget::popup_area(buffer.area);
        let input_y = popup_area.y + 1;
        let input_x = popup_area.x + 1;

        assert_eq!(buffer[(input_x, input_y)].fg, TIMELINE_FG);
        assert_eq!(buffer[(input_x + 11, input_y)].fg, ACCENT);
        assert_eq!(buffer[(input_x + 17, input_y)].fg, TIMELINE_FG);
        // カレンダーの枠
        assert_eq!(buffer[(input_x, input_y + 3)].fg, TIMELINE_FG);
    }

    #[test]
    fn popup_height_fits_the_longer_hint_at_the_popup_width() {
        // 枠2行 + 入力欄3行 + カレンダー10行 + ボタン3行 + 幅29で2行に折り返す案内
        assert_eq!(
            DatePickerPopupWidget::popup_area(Rect::new(0, 0, 60, 24)).height,
            20
        );
    }
}
