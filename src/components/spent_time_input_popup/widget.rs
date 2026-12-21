use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::Line;
use ratatui::widgets::{Block, Borders, Clear, Paragraph, Widget, Wrap};
use ratatui_textarea::TextArea;

use crate::i18n::tr;
use crate::widgets::theme::{ACCENT, FOCUS_BG, MUTED, TIMELINE_FG};

const SUMMARY_HEIGHT: u16 = 3;
/// 枠の2行と入力1行。
const MEMO_MIN_HEIGHT: u16 = 3;
const ACTIONS_HEIGHT: u16 = 3;

pub struct SpentTimeInputPopupWidget<'a> {
    activity: Option<&'a str>,
    hours_textarea: &'a TextArea<'a>,
    memo_textarea: &'a TextArea<'a>,
    activity_focused: bool,
    hours_textarea_focused: bool,
    memo_textarea_focused: bool,
    submit_button_focused: bool,
    save_without_activity: bool,
}

impl<'a> SpentTimeInputPopupWidget<'a> {
    /// `activity`が`None`なら作業分類がないと表示する。
    pub fn new(
        activity: Option<&'a str>,
        hours_textarea: &'a TextArea<'a>,
        memo_textarea: &'a TextArea<'a>,
        activity_focused: bool,
        hours_textarea_focused: bool,
        memo_textarea_focused: bool,
        submit_button_focused: bool,
    ) -> Self {
        Self {
            activity,
            hours_textarea,
            memo_textarea,
            activity_focused,
            hours_textarea_focused,
            memo_textarea_focused,
            submit_button_focused,
            save_without_activity: false,
        }
    }

    /// 案内の代わりに、作業分類がないため保存できないと表示する。
    pub fn save_without_activity(mut self, save_without_activity: bool) -> Self {
        self.save_without_activity = save_without_activity;
        self
    }

    pub fn popup_area(area: Rect) -> Rect {
        let width = area.width.saturating_mul(4) / 5;
        // 端末が低くても、MEMOの入力行とヒント全体が収まる高さまで広げる。
        let min_height = 2
            + SUMMARY_HEIGHT
            + MEMO_MIN_HEIGHT
            + ACTIONS_HEIGHT
            + Self::hint_height(width.saturating_sub(2));
        let height = (area.height.saturating_mul(3) / 5)
            .max(min_height)
            .min(area.height);
        Rect {
            x: area.x + area.width.saturating_sub(width) / 2,
            y: area.y + area.height.saturating_sub(height) / 2,
            width,
            height,
        }
    }
}

impl Widget for SpentTimeInputPopupWidget<'_> {
    /// クライアント領域に対する描画(したがってClearの責務がある)
    fn render(self, area: Rect, buf: &mut Buffer) {
        let area = Self::popup_area(area);
        if area.width < 3 || area.height < 3 {
            return;
        }

        Clear.render(area, buf);

        let block = Block::default()
            .borders(Borders::ALL)
            .title(format!(" {} ", tr!("spent-time-title")))
            .title_style(Style::default().fg(ACCENT).add_modifier(Modifier::BOLD))
            .border_style(Style::default().fg(TIMELINE_FG));
        let inner = block.inner(area);
        block.render(area, buf);

        if inner.width == 0 || inner.height == 0 {
            return;
        }

        let hint_height = Self::hint_height(inner.width);

        let rows = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(SUMMARY_HEIGHT),
                Constraint::Min(MEMO_MIN_HEIGHT),
                Constraint::Length(ACTIONS_HEIGHT),
                Constraint::Length(hint_height),
            ])
            .split(inner);

        let summary = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Fill(1), Constraint::Length(16)])
            .split(rows[0]);

        let activity_line = match self.activity {
            Some(name) => Line::from(name),
            None => Line::styled(tr!("spent-time-no-activities"), Style::default().fg(MUTED)),
        };
        let activity = Paragraph::new(activity_line).block(
            Block::default()
                .borders(Borders::ALL)
                .title(format!(" {} ", tr!("spent-time-activity")))
                .border_style(Self::border_style(self.activity_focused)),
        );
        activity.render(summary[0], buf);

        let mut hours = self.hours_textarea.clone();
        hours.set_block(
            Block::default()
                .borders(Borders::ALL)
                .title(format!(" {} ", tr!("spent-time-hours")))
                .border_style(Self::border_style(self.hours_textarea_focused)),
        );
        (&hours).render(summary[1], buf);

        let mut memo = self.memo_textarea.clone();
        memo.set_block(
            Block::default()
                .borders(Borders::ALL)
                .title(format!(" {} ", tr!("spent-time-memo")))
                .border_style(Self::border_style(self.memo_textarea_focused)),
        );
        (&memo).render(rows[1], buf);

        let actions = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([
                Constraint::Fill(1),
                Constraint::Length(16),
                Constraint::Length(1),
            ])
            .split(rows[2]);
        let button = Paragraph::new(Line::from(format!(" {} ", tr!("spent-time-save")))).block(
            Block::default()
                .borders(Borders::ALL)
                .border_style(Self::border_style(self.submit_button_focused)),
        );
        button.render(actions[1], buf);
        if self.save_without_activity {
            Self::error().render(rows[3], buf);
        } else {
            Self::hint().render(rows[3], buf);
        }
    }
}

impl<'a> SpentTimeInputPopupWidget<'a> {
    /// エラーに切り替えてもpopupの高さを変えないよう、長い方に合わせる。
    fn hint_height(width: u16) -> u16 {
        Self::hint()
            .line_count(width)
            .max(Self::error().line_count(width)) as u16
    }

    fn hint() -> Paragraph<'static> {
        Self::wrapped_line(tr!("spent-time-hint"), Style::default().fg(MUTED))
    }

    fn error() -> Paragraph<'static> {
        Self::wrapped_line(
            tr!("spent-time-save-without-activity"),
            Style::default().fg(Color::Red),
        )
    }

    fn wrapped_line(text: String, style: Style) -> Paragraph<'static> {
        Paragraph::new(Line::styled(text, style)).wrap(Wrap { trim: true })
    }

    fn border_style(focused: bool) -> Style {
        if focused {
            Style::default().fg(ACCENT).bg(FOCUS_BG)
        } else {
            Style::default().fg(TIMELINE_FG)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::render_snapshot;

    fn textarea_with_value(value: &str) -> TextArea<'static> {
        let mut textarea = TextArea::default();
        textarea.insert_str(value);
        textarea
    }

    #[test]
    fn popup_area_does_not_exceed_a_terminal_lower_than_the_minimum_height() {
        // 30x10では最小の高さ13行（枠2+概要3+MEMO3+SAVE3+折り返したヒント2）が収まらない。
        let area = SpentTimeInputPopupWidget::popup_area(Rect::new(0, 0, 30, 10));

        assert_eq!(area, Rect::new(3, 0, 24, 10));
    }

    #[test]
    fn snapshot_spent_time_input_popup_wide_short_values_all_unfocused() {
        let hours_textarea = textarea_with_value("1.5");
        let memo_textarea = textarea_with_value("朝会対応");
        let widget = SpentTimeInputPopupWidget::new(
            Some("開発"),
            &hours_textarea,
            &memo_textarea,
            false,
            false,
            false,
            false,
        );

        render_snapshot(
            "spent_time_input_popup_wide_short_values_all_unfocused",
            60,
            30,
            widget,
        );
    }

    #[test]
    fn snapshot_spent_time_input_popup_narrow_long_values_all_focused() {
        let hours_textarea = textarea_with_value("1234567890.25h-long-entry");
        let memo_textarea = textarea_with_value(
            "定例確認と関連チケットの調査メモ。表示幅を超える長文入力で先頭側が見切れる状態。",
        );
        let widget = SpentTimeInputPopupWidget::new(
            Some("とても長いアクティビティ名で表示幅を超えるケース"),
            &hours_textarea,
            &memo_textarea,
            true,
            true,
            true,
            true,
        );

        render_snapshot(
            "spent_time_input_popup_narrow_long_values_all_focused",
            30,
            20,
            widget,
        );
    }
}
