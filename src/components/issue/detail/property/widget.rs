use std::borrow::Cow;

use chrono::{DateTime, Local};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::Widget;

use super::super::field_grid::widget::{FieldGridWidget, GridField, pad_label};
use super::row::PropertyRow;
use crate::i18n::tr;
use crate::widgets::theme::{ACCENT, MUTED};

/// 行に表示する値。行の種類からラベルと見た目を決める。
pub enum PropertyValue<'a> {
    /// `None`は`-`と表示する。
    Text(Option<Cow<'a, str>>),
    Date(Option<DateTime<Local>>),
    Ratio(u16),
    Hours(Option<f64>),
}

pub struct PropertyWidget<'a> {
    grid: FieldGridWidget<(PropertyRow, PropertyValue<'a>)>,
}

impl<'a> PropertyWidget<'a> {
    pub fn new(rows: Vec<(PropertyRow, PropertyValue<'a>)>, focused_y: Option<u16>) -> Self {
        Self {
            grid: FieldGridWidget::new(rows, focused_y.map(usize::from)),
        }
    }

    pub fn line_count(&self, width: u16) -> usize {
        self.grid.line_count(width)
    }
}

impl Widget for PropertyWidget<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        self.grid.render(area, buf);
    }
}

impl GridField for (PropertyRow, PropertyValue<'_>) {
    fn to_line(&self, _width: u16) -> Line<'_> {
        let (row, value) = self;
        let value = match value {
            PropertyValue::Ratio(progress) => return progress_line(*progress),
            PropertyValue::Text(text) => Cow::Borrowed(text.as_deref().unwrap_or("-")),
            PropertyValue::Date(date) => format_date(date).into(),
            PropertyValue::Hours(hours) => {
                let hours = hours.map_or_else(|| "-".to_string(), |hours| hours.to_string());
                format!("{hours} h").into()
            }
        };
        let style = match row {
            PropertyRow::Status => Style::default().blue().bold(),
            PropertyRow::AssignedTo => Style::default().blue(),
            _ => Style::default(),
        };
        let label = tr!(match row {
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
        });
        Line::from(vec![
            Span::from(pad_label(&label)).fg(MUTED),
            Span::from(value).style(style),
        ])
    }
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
}
