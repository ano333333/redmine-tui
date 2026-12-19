//! 詳細画面に重なる popup と、選択肢 popup の Locator。

use testty::region::Region;

use super::locator::{Element, FOCUS_BG, Locator, Screen};

/// 選択中の選択肢の先頭に付く印。
const FOCUS_MARKER: char = '›';

/// タイトルが `.0` と完全に一致する外側の箱。`text` は枠の内側の文字列。
pub struct Popup(pub &'static str);

impl Locator for Popup {
    fn describe(&self) -> String {
        format!("the popup titled {:?}", self.0)
    }

    fn resolve(&self, screen: &Screen) -> Vec<Element> {
        screen
            .frames()
            .into_iter()
            .filter(|frame| frame.title.as_deref() == Some(self.0))
            .map(|frame| Element {
                text: screen.text_in_region(&frame.inner()),
                focused: false,
                region: frame.region,
            })
            .collect()
    }
}

/// popup の枠の中で、先頭の印とインデントを除いた選択肢の文字列が完全に一致する行。
pub struct SelectOption(pub &'static str);

impl Locator for SelectOption {
    fn describe(&self) -> String {
        format!("the option {:?} in the select popup", self.0)
    }

    fn resolve(&self, screen: &Screen) -> Vec<Element> {
        screen
            .frames()
            .into_iter()
            .filter(|frame| frame.is_popup())
            .flat_map(|frame| {
                let inner = frame.inner();
                (inner.row..inner.bottom())
                    .map(move |row| Region::new(inner.col, row, inner.width, 1))
            })
            .filter(|region| {
                let text = screen.text_in_region(region);
                text.trim_start_matches(FOCUS_MARKER).trim() == self.0
            })
            .map(|region| Element {
                text: self.0.to_string(),
                focused: screen.has_bg_in(&region, FOCUS_BG),
                region,
            })
            .collect()
    }
}
