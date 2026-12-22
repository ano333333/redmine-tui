use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Style;
use ratatui::text::Line;
use ratatui::widgets::{Paragraph, Widget};
use unicode_width::UnicodeWidthStr;

use crate::widgets::gutter::{GUTTER_WIDTH, Gutter, indented_area};
use crate::widgets::theme::FOCUS_BG;

/// ラベル列の表示幅(全角換算)。値はこの位置から始まる。
pub const LABEL_WIDTH: usize = 14;
/// 値列が始まる桁。FocusStateのカーソル位置と揃える。
pub const VALUE_X: u16 = LABEL_WIDTH as u16;
/// 2カラムに畳んだとき、左右カラムの間に空ける桁数。
const COLUMN_GAP: u16 = 2;
/// 2カラムに畳んで表示できる最小の本文幅。これ未満は1カラムへフォールバックする。
const TWO_COLUMN_MIN_WIDTH: u16 = 64;
/// 縦線を引かない末尾の余白行。次のブロックとの区切りになる。
const GUTTER_TRAILING_LINES: u16 = 1;

pub trait GridField {
    /// `width`は縦線の字下げを除いた、1カラムの幅。
    fn to_line(&self, width: u16) -> Line<'_>;
}

pub struct FieldGridWidget<F> {
    fields: Vec<F>,
    focused_index: Option<usize>,
}

impl<F: GridField> FieldGridWidget<F> {
    pub fn new(fields: Vec<F>, focused_index: Option<usize>) -> Self {
        Self {
            fields,
            focused_index,
        }
    }

    /// 項目がなければ、末尾の余白も含めず0を返す。
    pub fn line_count(&self, width: u16) -> usize {
        if self.fields.is_empty() {
            return 0;
        }
        self.row_count(width) + usize::from(GUTTER_TRAILING_LINES)
    }

    fn row_count(&self, width: u16) -> usize {
        if is_two_column(width) {
            left_column_len(self.fields.len())
        } else {
            self.fields.len()
        }
    }
}

impl<F: GridField> Widget for FieldGridWidget<F> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let row_count = self.row_count(area.width);
        let gutter_area = Rect {
            height: area.height.min(row_count as u16),
            ..area
        };
        Gutter::line().render(gutter_area, buf);

        let content = indented_area(area);
        let columns = if is_two_column(area.width) {
            split_columns(content).to_vec()
        } else {
            vec![content]
        };
        // 左カラムから埋める。項目の並び順は1カラム時と変えない。
        for (index, field) in self.fields.iter().enumerate() {
            let column = columns[index / row_count];
            let row = (index % row_count) as u16;
            if row >= column.height {
                continue;
            }
            let line_area = Rect::new(column.x, column.y + row, column.width, 1);
            Paragraph::new(field.to_line(column.width)).render(line_area, buf);
            if self.focused_index == Some(index) {
                buf.set_style(line_area, Style::default().bg(FOCUS_BG));
            }
        }
    }
}

/// 幅が足りるときだけ2カラムに畳む。判定は縦線を除いた本文幅で行う。
pub fn is_two_column(width: u16) -> bool {
    width.saturating_sub(GUTTER_WIDTH) >= TWO_COLUMN_MIN_WIDTH
}

/// 2カラム時に、右カラムが始まる桁(縦線の字下げを含む)。
pub fn right_column_x(width: u16) -> u16 {
    let [_, right] = split_columns(indented_area(Rect::new(0, 0, width, 1)));
    right.x
}

/// 2カラム時に左カラムへ積む行数。奇数のときは左カラムを1行長くする。
pub fn left_column_len(field_count: usize) -> usize {
    field_count.div_ceil(2)
}

/// ラベルを表示幅 LABEL_WIDTH まで空白で埋める。
pub fn pad_label(label: &str) -> String {
    let display_width = label.width();
    format!(
        "{}{}",
        label,
        " ".repeat(LABEL_WIDTH.saturating_sub(display_width))
    )
}

fn split_columns(area: Rect) -> [Rect; 2] {
    let [left, _, right] = Layout::horizontal([
        Constraint::Fill(1),
        Constraint::Length(COLUMN_GAP),
        Constraint::Fill(1),
    ])
    .areas(area);
    [left, right]
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::style::Color;

    struct TestField;

    impl GridField for TestField {
        fn to_line(&self, _width: u16) -> Line<'_> {
            Line::from("field")
        }
    }

    fn widget(field_count: usize, focused_index: Option<usize>) -> FieldGridWidget<TestField> {
        let fields = (0..field_count).map(|_| TestField).collect();
        FieldGridWidget::new(fields, focused_index)
    }

    #[test]
    fn line_count_folds_fields_into_two_columns_when_wide() {
        // 縦線2桁を除いた本文幅が64桁になる66桁から、2カラムに畳む。
        for (field_count, width, expected) in [
            (15, 22, 16),
            (15, 65, 16),
            (15, 66, 9),
            (11, 40, 12),
            (11, 100, 7),
            (1, 40, 2),
            (1, 100, 2),
        ] {
            assert_eq!(
                widget(field_count, None).line_count(width),
                expected,
                "{field_count} fields, width {width}"
            );
        }
    }

    #[test]
    fn no_fields_has_no_height() {
        assert_eq!(widget(0, None).line_count(40), 0);
        assert_eq!(widget(0, None).line_count(100), 0);
    }

    #[test]
    fn rendering_no_fields_draws_nothing() {
        let area = Rect::new(0, 0, 80, 2);
        let mut buf = Buffer::empty(area);

        widget(0, None).render(area, &mut buf);

        assert_eq!(buf, Buffer::empty(area));
    }

    #[test]
    fn focus_background_covers_only_the_focused_field_in_the_right_column() {
        let area = Rect::new(0, 0, 80, 4);
        let mut buf = Buffer::empty(area);

        // 5項目は左3行・右2行に分かれるので、index 4は右カラムの2行目。
        widget(5, Some(4)).render(area, &mut buf);

        for y in 0..4 {
            for x in 0..80 {
                // 本文78桁から間の2桁を除き、38桁ずつに分ける。右カラムは42桁目から始まる。
                let expected = if y == 1 && x >= 42 {
                    FOCUS_BG
                } else {
                    Color::Reset
                };
                assert_eq!(buf[(x, y)].bg, expected, "({x}, {y})");
            }
        }
    }
}
