//! 画面の表示だけから要素を探す `Locator` と、その入力・出力の型。

use testty::frame::{CellColor, TerminalFrame};
use testty::region::Region;

/// 選択中の行の背景色。正は `src/widgets/theme.rs` の `FOCUS_BG` で、アプリは lib target を持たないため値を写している。
pub const FOCUS_BG: CellColor = CellColor {
    red: 0x2E,
    green: 0x3A,
    blue: 0x55,
};

/// 1回取得した画面。セルの文字・背景色・前景色・装飾を読む。
pub struct Screen {
    frame: TerminalFrame,
}

impl Screen {
    pub fn new(frame: TerminalFrame) -> Self {
        Self { frame }
    }

    pub fn rows(&self) -> u16 {
        self.frame.rows()
    }

    pub fn cols(&self) -> u16 {
        self.frame.cols()
    }

    pub fn all_text(&self) -> String {
        self.frame.all_text()
    }

    pub fn row_text(&self, row: u16) -> String {
        self.frame.row_text(row)
    }

    pub fn cell_text(&self, row: u16, col: u16) -> &str {
        self.frame.cell_text(row, col)
    }

    pub fn bg_color(&self, row: u16, col: u16) -> Option<CellColor> {
        self.frame.bg_color(row, col)
    }

    pub fn text_in_region(&self, region: &Region) -> String {
        self.frame.text_in_region(region)
    }

    /// `needle` が現れた範囲を返す。列はセルの位置で数える。
    pub fn find_text(&self, needle: &str) -> Vec<Region> {
        self.frame
            .find_text(needle)
            .into_iter()
            .map(|span| span.rect)
            .collect()
    }

    pub fn has_bg_in(&self, region: &Region, color: CellColor) -> bool {
        (region.row..region.bottom().min(self.rows())).any(|row| {
            (region.col..region.right().min(self.cols()))
                .any(|col| self.bg_color(row, col) == Some(color))
        })
    }
}

/// Locator が見つけた要素。
pub struct Element {
    pub region: Region,
    pub text: String,
    pub focused: bool,
}

/// 画面の表示だけから要素を探す。待機と再取得はしない（expect の役目）。
pub trait Locator {
    fn describe(&self) -> String;
    fn resolve(&self, screen: &Screen) -> Vec<Element>;
}
