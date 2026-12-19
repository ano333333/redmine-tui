//! Issue 詳細画面の Locator。

use testty::region::Region;

use super::locator::{Element, FOCUS_BG, Locator, Screen};

const HEADER_ROW: u16 = 0;
/// 属性の行の左端の線。左列のラベルはこの線と空白1つの後ろに置かれる。
const PROPERTY_GUTTER: &str = "│";
const LEFT_COLUMN_LABEL_COL: u16 = 2;
/// 2列の属性を区切る空白。値の中には空白が2つ続かないものとして、ここを値の終わりとみなす。
const COLUMN_GAP: &str = "  ";

/// 先頭行の ID バッジ（`#2  issue2` の `#2`）。popup が開いている間も popup 越しに見える。
pub struct DetailHeader {
    id: Option<u32>,
}

impl DetailHeader {
    pub fn issue(id: u32) -> Self {
        Self { id: Some(id) }
    }

    pub fn any() -> Self {
        Self { id: None }
    }
}

impl Locator for DetailHeader {
    fn describe(&self) -> String {
        match self.id {
            Some(id) => format!("the detail header of issue #{id}"),
            None => "the detail header of any issue".to_string(),
        }
    }

    fn resolve(&self, screen: &Screen) -> Vec<Element> {
        let text = screen.row_text(HEADER_ROW);
        let Some(id) = text
            .split_once("  ")
            .and_then(|(badge, _)| badge.strip_prefix('#')?.parse::<u32>().ok())
        else {
            return Vec::new();
        };
        if self.id.is_some_and(|expected| expected != id) {
            return Vec::new();
        }
        vec![Element {
            region: Region::new(0, HEADER_ROW, screen.cols(), 1),
            text,
            focused: false,
        }]
    }
}

/// 属性の行で、ラベルが完全に一致する項目の値。`text` は値だけで、`region` と `focused` はラベルのセルで決める。
///
/// 詳細画面に重なる popup や通知の箱の中の一致は除く。
pub struct PropertyField(pub &'static str);

impl Locator for PropertyField {
    fn describe(&self) -> String {
        format!("the property {:?} in the issue detail", self.0)
    }

    fn resolve(&self, screen: &Screen) -> Vec<Element> {
        let frames = screen.frames();
        screen
            .find_text(self.0)
            .into_iter()
            .filter(|label| !frames.iter().any(|frame| frame.region.encloses(label)))
            .filter(|label| is_property_label(screen, label))
            .map(|label| {
                let after = Region::new(label.right(), label.row, screen.cols() - label.right(), 1);
                let text = screen
                    .text_in_region(&after)
                    .trim_start()
                    .split(COLUMN_GAP)
                    .next()
                    .unwrap_or_default()
                    .trim()
                    .to_string();
                Element {
                    text,
                    focused: screen.has_bg_in(&label, FOCUS_BG),
                    region: label,
                }
            })
            .collect()
    }
}

/// 左列は行頭の線と空白1つの直後、右列は空白2つの直後にあり、どちらも後ろに空白が続く。popup の題名（`┌ Estimate ─`）のような一致を除く。
fn is_property_label(screen: &Screen, label: &Region) -> bool {
    let cell = |col: u16| screen.cell_text(label.row, col);
    let starts_column = match label.col {
        0 | 1 => false,
        LEFT_COLUMN_LABEL_COL => cell(0) == PROPERTY_GUTTER && cell(1) == " ",
        col => cell(col - 2) == " " && cell(col - 1) == " ",
    };
    starts_column && cell(label.right()) == " "
}
