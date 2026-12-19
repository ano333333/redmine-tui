//! Issue 詳細画面の Locator。

use testty::region::Region;

use super::locator::{Element, Locator, Screen};

const HEADER_ROW: u16 = 0;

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
