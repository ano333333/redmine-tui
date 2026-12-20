//! 条件が満たされるまで画面を取り直して待つ `expect`。

use std::time::Instant;

use super::WAIT_TIMEOUT;
use super::locator::{Element, Locator};
use super::ui::Ui;

/// `Ui::expect` が返す。
pub struct Expectation<'a, L: Locator> {
    ui: &'a mut Ui,
    locator: L,
}

impl<'a, L: Locator> Expectation<'a, L> {
    pub(super) fn new(ui: &'a mut Ui, locator: L) -> Self {
        Self { ui, locator }
    }
}

#[expect(
    clippy::wrong_self_convention,
    reason = "Playwright の expect に合わせた名前で、判定は一度きりなので self を消費する"
)]
impl<L: Locator> Expectation<'_, L> {
    pub fn to_be_visible(self) {
        self.wait("to be visible", |elements| !elements.is_empty());
    }

    pub fn to_be_hidden(self) {
        self.wait("to be hidden", |elements| elements.is_empty());
    }

    /// 2件以上に一致したときは先頭を採用せず失敗にする。
    pub fn to_be_focused(self) {
        self.wait(
            "to be focused",
            |elements| matches!(elements, [element] if element.focused),
        );
    }

    pub fn to_contain_text(self, text: &str) {
        self.wait(
            &format!("to contain {text:?}"),
            |elements| matches!(elements, [element] if element.text.contains(text)),
        );
    }

    /// 要素が見つからないときは成立しない。
    pub fn not_to_contain_text(self, text: &str) {
        self.wait(
            &format!("not to contain {text:?}"),
            |elements| matches!(elements, [element] if !element.text.contains(text)),
        );
    }

    /// 一致がちょうど1件で、その `text` が `value` と完全に一致する。
    pub fn to_have_value(self, value: &str) {
        self.wait(
            &format!("to have the value {value:?}"),
            |elements| matches!(elements, [element] if element.text == value),
        );
    }

    fn wait(self, condition: &str, satisfied: impl Fn(&[Element]) -> bool) {
        let deadline = Instant::now() + WAIT_TIMEOUT;
        loop {
            let screen = self.ui.capture();
            let elements = self.locator.resolve(&screen);
            if satisfied(&elements) {
                return;
            }
            if Instant::now() >= deadline {
                panic!(
                    "expected {} {condition}\nmatched elements:\n{}\nterminal frame:\n{}",
                    self.locator.describe(),
                    describe_elements(&elements),
                    screen.all_text()
                );
            }
        }
    }
}

fn describe_elements(elements: &[Element]) -> String {
    if elements.is_empty() {
        return "(none)".to_string();
    }
    elements
        .iter()
        .map(|element| {
            let region = &element.region;
            format!(
                "- row {} col {} ({}x{}) focused={}: {:?}",
                region.row, region.col, region.width, region.height, element.focused, element.text
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}
