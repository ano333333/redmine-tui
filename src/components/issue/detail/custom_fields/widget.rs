use std::borrow::Cow;

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Stylize;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Widget};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::widgets::gutter::{Gutter, indented_area};
use crate::widgets::theme::MUTED;

use super::super::property::widget::{
    GUTTER_TRAILING_LINES, LABEL_WIDTH, PropertyWidget, pad_label, split_columns,
};

/// 名前と値を表示用の文字列にした1フィールド。値が空なら`None`。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomFieldEntry {
    pub name: String,
    pub value: Option<String>,
}

pub struct CustomFieldsWidget {
    fields: Vec<CustomFieldEntry>,
}

impl CustomFieldsWidget {
    pub fn new(fields: Vec<CustomFieldEntry>) -> Self {
        Self { fields }
    }

    pub fn line_count(&self, width: u16) -> usize {
        if self.fields.is_empty() {
            return 0;
        }
        // 最終行は縦線を引かない余白として使う
        self.field_row_count(width) + GUTTER_TRAILING_LINES as usize
    }

    fn field_row_count(&self, width: u16) -> usize {
        if PropertyWidget::is_two_column(width) {
            self.fields.len().div_ceil(2)
        } else {
            self.fields.len()
        }
    }
}

impl Widget for CustomFieldsWidget {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let line_count = self.line_count(area.width) as u16;
        if line_count == 0 {
            return;
        }

        let gutter_area = Rect::new(
            area.x,
            area.y,
            area.width,
            area.height
                .min(line_count.saturating_sub(GUTTER_TRAILING_LINES)),
        );
        Gutter::line().render(gutter_area, buf);
        let content = indented_area(area);

        if PropertyWidget::is_two_column(area.width) {
            let columns = split_columns(content);
            // 左カラムから埋める。並び順は1カラム時と変えない。
            let (left, right) = self.fields.split_at(self.fields.len().div_ceil(2));
            render_column(left, columns[0], buf);
            render_column(right, columns[1], buf);
        } else {
            render_column(&self.fields, content, buf);
        }
    }
}

fn render_column(fields: &[CustomFieldEntry], area: Rect, buf: &mut Buffer) {
    for (row, field) in fields.iter().enumerate() {
        let row = row as u16;
        if row >= area.height {
            return;
        }
        let value_width = (area.width as usize).saturating_sub(LABEL_WIDTH);
        let line = Line::from(vec![
            Span::from(label(&field.name)).fg(MUTED),
            Span::from(fit_width(
                field.value.as_deref().unwrap_or("-"),
                value_width,
            )),
        ]);
        Paragraph::new(line).render(Rect::new(area.x, area.y + row, area.width, 1), buf);
    }
}

/// propertyと同じ幅に揃え、値をpropertyの値と同じ位置から始める。
/// 値との間に空白を1桁残す。
fn label(name: &str) -> String {
    pad_label(&fit_width(name, LABEL_WIDTH - 1))
}

/// 表示幅が`width`を超える文字列は末尾を`…`にして`width`桁に収める。
/// 全角文字の途中で切れて余る桁は空白で埋める。
fn fit_width(text: &str, width: usize) -> Cow<'_, str> {
    if text.width() <= width {
        return Cow::Borrowed(text);
    }
    // `…`は1桁で表示される。
    let limit = width.saturating_sub(1);
    let mut fitted = String::new();
    let mut fitted_width = 0;
    for c in text.chars() {
        let char_width = c.width().unwrap_or(0);
        if fitted_width + char_width > limit {
            break;
        }
        fitted.push(c);
        fitted_width += char_width;
    }
    fitted.push('…');
    fitted.push_str(&" ".repeat(limit - fitted_width));
    Cow::Owned(fitted)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::render_snapshot;

    /// 2カラムに畳む幅。
    const WIDE: u16 = 80;
    /// 2カラムに畳まない幅。
    const NARROW: u16 = 40;

    fn entry(name: &str, value: Option<&str>) -> CustomFieldEntry {
        CustomFieldEntry {
            name: name.to_string(),
            value: value.map(str::to_string),
        }
    }

    fn five_fields() -> Vec<CustomFieldEntry> {
        vec![
            entry("Reviewers", Some("user1, user2")),
            entry("Release", Some("v2.0.0")),
            entry("Severity", None),
            entry("Approved", Some("Yes")),
            entry("Deadline", Some("2026/01/20")),
        ]
    }

    #[test]
    fn snapshot_fields_fill_the_left_column_first_in_two_columns() {
        let widget = CustomFieldsWidget::new(five_fields());

        // 5フィールドを3行に畳み、末尾に余白1行。
        assert_eq!(widget.line_count(WIDE), 4);
        render_snapshot("custom_fields_two_columns", WIDE, 4, widget);
    }

    #[test]
    fn snapshot_fields_fall_back_to_one_column_on_narrow_width() {
        let widget = CustomFieldsWidget::new(five_fields());

        // 5フィールド + 末尾の余白1行。
        assert_eq!(widget.line_count(NARROW), 6);
        render_snapshot("custom_fields_one_column", NARROW, 6, widget);
    }

    #[test]
    fn snapshot_long_name_is_truncated_to_the_label_width() {
        let widget = CustomFieldsWidget::new(vec![entry("Very long field name", Some("value"))]);

        render_snapshot("custom_fields_long_name", NARROW, 2, widget);
    }

    /// Redmineのフィールド名の上限の30文字。
    const LONG_FULL_WIDTH_NAME: &str =
        "とても長い名前のカスタムフィールドで値が隠れないかを確かめる";

    #[test]
    fn snapshot_long_full_width_name_keeps_values_visible_in_two_columns() {
        let widget = CustomFieldsWidget::new(vec![
            entry(LONG_FULL_WIDTH_NAME, Some("left value")),
            entry(LONG_FULL_WIDTH_NAME, Some("right value")),
        ]);

        render_snapshot(
            "custom_fields_long_full_width_name_two_columns",
            WIDE,
            2,
            widget,
        );
    }

    #[test]
    fn snapshot_long_full_width_name_keeps_the_value_visible_in_one_column() {
        let widget = CustomFieldsWidget::new(vec![entry(LONG_FULL_WIDTH_NAME, Some("value"))]);

        render_snapshot(
            "custom_fields_long_full_width_name_one_column",
            NARROW,
            2,
            widget,
        );
    }

    #[test]
    fn snapshot_full_width_name_cut_with_a_spare_column_is_padded() {
        let widget = CustomFieldsWidget::new(vec![entry("Aとても長い名前です", Some("value"))]);

        render_snapshot("custom_fields_full_width_name_padded", NARROW, 2, widget);
    }

    #[test]
    fn snapshot_narrow_non_ascii_name_is_not_truncated() {
        // `é`は非ASCIIだが1桁で表示されるので、7文字の名前は7桁でラベル幅に収まる。
        let widget = CustomFieldsWidget::new(vec![entry("ééééééé", Some("value"))]);

        render_snapshot("custom_fields_narrow_non_ascii_name", NARROW, 2, widget);
    }

    /// 値の幅24(=80桁の2カラムでも40桁の1カラムでも、カラム幅38-ラベル幅14)を超える値と、ちょうど24桁の値。
    fn long_value_fields() -> Vec<CustomFieldEntry> {
        vec![
            entry(
                "Reviewers",
                Some("user1 Fixture, user2 Fixture, user3 Fixture"),
            ),
            // 全角で切ると23桁に11文字(22桁)しか入らず、`…`の後ろに空白が1桁残る。
            entry("Summary", Some("とても長い値がカラムに収まらない")),
            entry("Exact", Some("abcdefghijklmnopqrstuvwx")),
            entry("Exact Wide", Some("ちょうど二十四桁の全角値")),
        ]
    }

    #[test]
    fn snapshot_long_values_are_truncated_in_two_columns() {
        let widget = CustomFieldsWidget::new(long_value_fields());

        render_snapshot("custom_fields_long_values_two_columns", WIDE, 3, widget);
    }

    #[test]
    fn snapshot_long_values_are_truncated_in_one_column() {
        let widget = CustomFieldsWidget::new(long_value_fields());

        render_snapshot("custom_fields_long_values_one_column", NARROW, 5, widget);
    }

    #[test]
    fn snapshot_one_column_for_the_value_shows_only_an_ellipsis() {
        let widget = CustomFieldsWidget::new(vec![entry("Release", Some("v2.0"))]);

        render_snapshot("custom_fields_one_cell_value", 17, 2, widget);
    }

    #[test]
    fn no_fields_has_no_height() {
        let widget = CustomFieldsWidget::new(vec![]);

        assert_eq!(widget.line_count(WIDE), 0);
        assert_eq!(widget.line_count(NARROW), 0);
    }
}
