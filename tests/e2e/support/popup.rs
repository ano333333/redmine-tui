//! 詳細画面に重なる popup と、その中の選択肢・入力欄・ボタンの Locator。

use testty::region::Region;

use super::locator::{Element, FOCUS_BG, Frame, Locator, Screen};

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

/// popup の中の入れ子の箱で、タイトルが `.0` と完全に一致するもの。`text` は箱の内側の文字列から前後の空白を除いたもの。
pub struct TextField(pub &'static str);

impl Locator for TextField {
    fn describe(&self) -> String {
        format!("the text field titled {:?} in the popup", self.0)
    }

    fn resolve(&self, screen: &Screen) -> Vec<Element> {
        boxes_in_popups(screen)
            .into_iter()
            .filter(|frame| frame.title.as_deref() == Some(self.0))
            .map(|frame| Element {
                text: screen.text_in_region(&frame.inner()).trim().to_string(),
                focused: frame.has_focus_border(screen),
                region: frame.region,
            })
            .collect()
    }
}

/// popup の中の入れ子の箱で、内側の文字列から前後の空白を除くと `.0` と完全に一致するもの。
pub struct Button(pub &'static str);

impl Locator for Button {
    fn describe(&self) -> String {
        format!("the button {:?} in the popup", self.0)
    }

    fn resolve(&self, screen: &Screen) -> Vec<Element> {
        boxes_in_popups(screen)
            .into_iter()
            .filter(|frame| screen.text_in_region(&frame.inner()).trim() == self.0)
            .map(|frame| Element {
                text: self.0.to_string(),
                focused: frame.has_focus_border(screen),
                region: frame.region,
            })
            .collect()
    }
}

fn boxes_in_popups(screen: &Screen) -> Vec<Frame> {
    screen
        .frames()
        .into_iter()
        .filter(|frame| frame.is_popup())
        .flat_map(|popup| screen.nested_frames(&popup))
        .collect()
}
