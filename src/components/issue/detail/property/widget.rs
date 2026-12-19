use std::borrow::Cow;

use chrono::{DateTime, Local};
use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Widget};
use unicode_width::UnicodeWidthStr;

use super::row::PropertyRow;
use crate::i18n::tr;
use crate::widgets::gutter::{GUTTER_WIDTH, Gutter, indented_area};
use crate::widgets::theme::{ACCENT, FOCUS_BG, MUTED};

/// ラベル列の表示幅(全角換算)。値はこの位置から始まる。
pub(in crate::components::issue::detail) const LABEL_WIDTH: usize = 14;
/// 2カラムに畳んだとき、左右カラムの間に空ける桁数。
const COLUMN_GAP: u16 = 2;
/// 2カラムに畳んで表示できる最小の本文幅。これ未満は1カラムへフォールバックする。
const TWO_COLUMN_MIN_WIDTH: u16 = 64;
/// 縦線を引かない末尾の余白行。次のブロックとの区切りになる。
pub(in crate::components::issue::detail) const GUTTER_TRAILING_LINES: u16 = 1;

/// 行に表示する値。行の種類からラベルと見た目を決める。
pub enum PropertyValue<'a> {
    /// `None`は`-`と表示する。
    Text(Option<Cow<'a, str>>),
    Date(Option<DateTime<Local>>),
    Ratio(u16),
    Hours(Option<f64>),
}

pub struct PropertyWidget<'a> {
    rows: Vec<(PropertyRow, PropertyValue<'a>)>,
    focused_y: Option<u16>,
}

impl<'a> Widget for PropertyWidget<'a> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let focused_index = self.focused_y;
        let fields = self.fields();

        let gutter_area = Rect::new(
            area.x,
            area.y,
            area.width,
            area.height
                .min((self.line_count(area.width) as u16).saturating_sub(GUTTER_TRAILING_LINES)),
        );
        Gutter::line().render(gutter_area, buf);
        let content = indented_area(area);

        if !is_two_column(content.width) {
            render_column(&fields, content, buf, focused_index, 0);
            return;
        }

        let columns = split_columns(content);
        // 左カラムに前半、右カラムに後半を積む。項目の並び順は1カラム時と変えない。
        let split_at = Self::left_column_len(fields.len());
        render_column(&fields[..split_at], columns[0], buf, focused_index, 0);
        render_column(
            &fields[split_at..],
            columns[1],
            buf,
            focused_index,
            split_at,
        );
    }
}

/// 幅が足りるときだけ2カラムに畳む。
fn is_two_column(width: u16) -> bool {
    width >= TWO_COLUMN_MIN_WIDTH
}

/// 描画領域を左右2カラム + 間の余白に割る。
pub(in crate::components::issue::detail) fn split_columns(area: Rect) -> std::rc::Rc<[Rect]> {
    Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Fill(1),
            Constraint::Length(COLUMN_GAP),
            Constraint::Fill(1),
        ])
        .split(area)
        .iter()
        // 間の余白は捨て、左右カラムだけを返す
        .enumerate()
        .filter(|(index, _)| *index != 1)
        .map(|(_, rect)| *rect)
        .collect()
}

/// 1つのカラムに項目を縦積みし、フォーカス項目だけ背景を塗る。
fn render_column(
    fields: &[PropertyField],
    area: Rect,
    buf: &mut Buffer,
    focused_index: Option<u16>,
    index_offset: usize,
) {
    for (row, field) in fields.iter().enumerate() {
        let row = row as u16;
        if row >= area.height {
            return;
        }

        let line_area = Rect::new(area.x, area.y + row, area.width, 1);
        Paragraph::new(field.to_line()).render(line_area, buf);

        if focused_index == Some((index_offset + row as usize) as u16) {
            fill_background(buf, line_area);
        }
    }
}

fn fill_background(buf: &mut Buffer, area: Rect) {
    for x in 0..area.width {
        if let Some(cell) = buf.cell_mut((area.x + x, area.y)) {
            cell.set_bg(FOCUS_BG);
        }
    }
}

impl<'a> PropertyWidget<'a> {
    pub fn new(rows: Vec<(PropertyRow, PropertyValue<'a>)>, focused_y: Option<u16>) -> Self {
        Self { rows, focused_y }
    }

    /// 値列が始まる桁。FocusStateのカーソル位置と揃える。
    pub const VALUE_X: u16 = LABEL_WIDTH as u16;

    /// 幅が足りるときだけ2カラムに畳む。判定は縦線を除いた本文幅で行う。
    pub fn is_two_column(width: u16) -> bool {
        is_two_column(width.saturating_sub(GUTTER_WIDTH))
    }

    /// 2カラム時に、右カラムが始まる桁(縦線の字下げを含む)。
    pub fn right_column_x(width: u16) -> u16 {
        let content = indented_area(Rect::new(0, 0, width, 1));
        split_columns(content)[1].x
    }

    /// 2カラム時に左カラムへ積む行数。奇数のときは左カラムを1行長くする。
    pub fn left_column_len(row_count: usize) -> usize {
        row_count.div_ceil(2)
    }

    pub fn line_count(&self, width: u16) -> usize {
        let field_count = self.rows.len();
        let rows = if Self::is_two_column(width) {
            Self::left_column_len(field_count)
        } else {
            field_count
        };
        // 最終行は縦線を引かない余白として使う
        rows + GUTTER_TRAILING_LINES as usize
    }

    fn fields(&self) -> Vec<PropertyField> {
        self.rows
            .iter()
            .map(|(row, value)| PropertyField::new(*row, value))
            .collect()
    }
}

/// 表示用に解決済みの1項目。
///
/// 値が単なる文字列のものと、進捗率のようにSpanを組み立てるものがあるので、
/// 行の作り方ごと保持する。
enum PropertyField {
    Text {
        label: String,
        value: String,
        style: Style,
    },
    Progress {
        progress: u16,
    },
}

impl PropertyField {
    fn new(row: PropertyRow, value: &PropertyValue) -> Self {
        let value = match value {
            PropertyValue::Ratio(progress) => {
                return Self::Progress {
                    progress: *progress,
                };
            }
            PropertyValue::Text(text) => text.as_deref().unwrap_or("-").to_string(),
            PropertyValue::Date(date) => format_date(date),
            PropertyValue::Hours(hours) => {
                let hours = hours.map_or_else(|| "-".to_string(), |hours| hours.to_string());
                format!("{hours} h")
            }
        };
        let style = match row {
            PropertyRow::Status => Style::default().blue().bold(),
            PropertyRow::AssignedTo => Style::default().blue(),
            _ => Style::default(),
        };
        Self::Text {
            label: tr!(match row {
                PropertyRow::Author => "property-author",
                PropertyRow::CreatedOn => "property-created-on",
                PropertyRow::UpdatedOn => "property-updated-on",
                PropertyRow::Status => "property-status",
                PropertyRow::Tracker => "property-tracker",
                PropertyRow::Priority => "property-priority",
                PropertyRow::Project => "property-project",
                PropertyRow::AssignedTo => "property-assignee",
                PropertyRow::TargetVersion => "property-target-version",
                PropertyRow::StartDate => "property-start-date",
                PropertyRow::DueDate => "property-due-date",
                PropertyRow::DoneRatio => "property-done-ratio",
                PropertyRow::EstimatedHours => "property-estimated-hours",
                PropertyRow::SpentHours => "property-spent-hours",
                PropertyRow::Category => "property-category",
            }),
            value,
            style,
        }
    }

    fn to_line(&self) -> Line<'_> {
        match self {
            Self::Text {
                label,
                value,
                style,
            } => Line::from(vec![
                Span::from(pad_label(label)).fg(MUTED),
                Span::from(value.as_str()).style(*style),
            ]),
            Self::Progress { progress } => progress_line(*progress),
        }
    }
}

/// ラベルを表示幅 LABEL_WIDTH まで空白で埋める。
pub(in crate::components::issue::detail) fn pad_label(label: &str) -> String {
    let display_width = label.width();
    format!(
        "{}{}",
        label,
        " ".repeat(LABEL_WIDTH.saturating_sub(display_width))
    )
}

fn format_date(date_opt: &Option<DateTime<Local>>) -> String {
    match date_opt {
        Some(d) => d.format("%Y/%m/%d").to_string(),
        None => "-".to_string(),
    }
}

/// 進捗率を数値と塗り分けたバーで示す。行の高さは増やさない。
fn progress_line<'a>(progress: u16) -> Line<'a> {
    const BAR_LEN: u16 = 12;
    let filled = (progress.min(100) * BAR_LEN / 100) as usize;
    Line::from(vec![
        Span::from(pad_label(&tr!("property-done-ratio"))).fg(MUTED),
        Span::from(format!("{progress:>3}%  ")),
        Span::from("━".repeat(filled)).fg(ACCENT),
        Span::from("─".repeat(BAR_LEN as usize - filled)).fg(MUTED),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::issue::detail::property::row::DRAFT_ROWS;
    use crate::test_support::{local_datetime, render_snapshot};

    fn text(value: &'static str) -> PropertyValue<'static> {
        PropertyValue::Text(Some(value.into()))
    }

    fn full_rows() -> Vec<(PropertyRow, PropertyValue<'static>)> {
        vec![
            (PropertyRow::Author, text("author")),
            (
                PropertyRow::CreatedOn,
                PropertyValue::Date(Some(local_datetime("2026-01-10T00:00:00+09:00"))),
            ),
            (
                PropertyRow::UpdatedOn,
                PropertyValue::Date(Some(local_datetime("2026-01-15T00:00:00+09:00"))),
            ),
            (PropertyRow::Status, text("In Progress")),
            (PropertyRow::Tracker, text("Bug")),
            (PropertyRow::Priority, text("critical")),
            (PropertyRow::Project, text("Sample Project")),
            (PropertyRow::AssignedTo, text("alice")),
            (PropertyRow::TargetVersion, text("2026 Spring")),
            (
                PropertyRow::StartDate,
                PropertyValue::Date(Some(local_datetime("2026-01-10T00:00:00+09:00"))),
            ),
            (
                PropertyRow::DueDate,
                PropertyValue::Date(Some(local_datetime("2026-01-20T00:00:00+09:00"))),
            ),
            (PropertyRow::DoneRatio, PropertyValue::Ratio(65)),
            (
                PropertyRow::EstimatedHours,
                PropertyValue::Hours(Some(13.0)),
            ),
            (PropertyRow::SpentHours, PropertyValue::Hours(Some(8.5))),
            (PropertyRow::Category, text("Admin UI")),
        ]
    }

    fn all_optional_none_rows(
        priority: &'static str,
    ) -> Vec<(PropertyRow, PropertyValue<'static>)> {
        vec![
            (PropertyRow::Author, text("author")),
            (
                PropertyRow::CreatedOn,
                PropertyValue::Date(Some(local_datetime("2026-01-10T00:00:00+09:00"))),
            ),
            (
                PropertyRow::UpdatedOn,
                PropertyValue::Date(Some(local_datetime("2026-01-15T00:00:00+09:00"))),
            ),
            (PropertyRow::Status, text("Waiting for external review")),
            (PropertyRow::Tracker, text("Support")),
            (PropertyRow::Priority, text(priority)),
            (PropertyRow::Project, text("Sample Project")),
            (PropertyRow::AssignedTo, PropertyValue::Text(None)),
            (PropertyRow::TargetVersion, PropertyValue::Text(None)),
            (PropertyRow::StartDate, PropertyValue::Date(None)),
            (PropertyRow::DueDate, PropertyValue::Date(None)),
            (PropertyRow::DoneRatio, PropertyValue::Ratio(0)),
            (PropertyRow::EstimatedHours, PropertyValue::Hours(None)),
            (PropertyRow::SpentHours, PropertyValue::Hours(None)),
            (PropertyRow::Category, text("Operations Integration")),
        ]
    }

    #[test]
    fn snapshot_property_two_column_wide() {
        let widget = PropertyWidget::new(full_rows(), Some(3));
        let line_count = widget.line_count(100) as u16;
        // 15項目を8行に畳み、末尾に余白1行。
        assert_eq!(line_count, 9);
        render_snapshot("property_two_column_wide", 100, line_count, widget);
    }

    #[test]
    fn snapshot_property_full_values_wide() {
        render_snapshot(
            "property_full_values_wide",
            40,
            15,
            PropertyWidget::new(full_rows(), Some(3)),
        );
    }

    #[test]
    fn snapshot_property_all_optional_none() {
        render_snapshot(
            "property_all_optional_none",
            22,
            17,
            PropertyWidget::new(all_optional_none_rows("major"), None),
        );
    }

    #[test]
    fn line_count_property_current_values() {
        let widget = PropertyWidget::new(all_optional_none_rows("minor"), None);
        // 幅40/22はどちらも2カラムに畳まないので、15項目 + 末尾の余白1行。
        assert_eq!(widget.line_count(40), 16);
        assert_eq!(widget.line_count(22), 16);
    }

    #[test]
    fn line_count_property_is_stable_without_wrap() {
        let widget = PropertyWidget::new(all_optional_none_rows("blocker"), None);
        assert_eq!(widget.line_count(40), widget.line_count(22));
    }

    #[test]
    fn line_count_follows_the_number_of_rows() {
        let rows = full_rows()
            .into_iter()
            .filter(|(row, _)| DRAFT_ROWS.contains(row))
            .collect();
        let widget = PropertyWidget::new(rows, None);
        // 11項目 + 末尾の余白1行。2カラムでは6行 + 余白1行。
        assert_eq!(widget.line_count(40), 12);
        assert_eq!(widget.line_count(100), 7);
    }
}
