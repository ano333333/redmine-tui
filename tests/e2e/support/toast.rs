//! 通知の Locator。

use super::locator::{Element, Locator, Screen};

/// タイトルのない外側の箱のうち、枠の中の行をつないだ文字列が `.0` を含むもの。
///
/// 通知は単語ごとに折り返されるので、各行の末尾の空白を除いて空白1つでつなぐ。空白で区切らない言語の文では、折り返した位置に余分な空白が入る。
pub struct Toast(pub &'static str);

impl Locator for Toast {
    fn describe(&self) -> String {
        format!("the toast containing {:?}", self.0)
    }

    fn resolve(&self, screen: &Screen) -> Vec<Element> {
        screen
            .frames()
            .into_iter()
            .filter(|frame| !frame.is_popup())
            .filter_map(|frame| {
                let text = screen
                    .text_in_region(&frame.inner())
                    .lines()
                    .map(str::trim_end)
                    .collect::<Vec<_>>()
                    .join(" ");
                text.contains(self.0).then_some(Element {
                    region: frame.region,
                    text,
                    focused: false,
                })
            })
            .collect()
    }
}
