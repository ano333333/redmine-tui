//! 画面のどこに出たかを問わない文の Locator。

use testty::region::Region;

use super::locator::{Element, Locator, Screen};

/// 画面の行のうち、`.0` を含むもの。右端の列まで文字のある行は端末が折り返したものとみなし、次の行とつないで1つの行として扱う。`text` はつないだ行の文字列。
///
/// アプリが終了した後に端末へ書いたエラーのように、どの領域に属するかを持たない文に使う。
pub struct Text(pub &'static str);

impl Locator for Text {
    fn describe(&self) -> String {
        format!("the text {:?} on the screen", self.0)
    }

    fn resolve(&self, screen: &Screen) -> Vec<Element> {
        let last_col = screen.cols() - 1;
        let mut elements = Vec::new();
        let mut row = 0;
        while row < screen.rows() {
            let start = row;
            let mut text = screen.row_text(row);
            while row + 1 < screen.rows() && !screen.cell_text(row, last_col).trim().is_empty() {
                row += 1;
                text.push_str(&screen.row_text(row));
            }
            row += 1;
            if text.contains(self.0) {
                elements.push(Element {
                    region: Region::new(0, start, screen.cols(), row - start),
                    text,
                    focused: false,
                });
            }
        }
        elements
    }
}
