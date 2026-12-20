//! 画面の表示だけから要素を探す `Locator` と、その入力・出力の型。

use testty::frame::{CellColor, TerminalFrame};
use testty::region::Region;

/// 選択中の行の背景色。正は `src/widgets/theme.rs` の `FOCUS_BG` で、アプリは lib target を持たないため値を写している。
pub const FOCUS_BG: CellColor = CellColor {
    red: 0x2E,
    green: 0x3A,
    blue: 0x55,
};

/// フォーカス中の入力欄とボタンの枠線の色。端末の標準色の LightGreen で、testty はこの RGB で返す。
pub const FOCUS_BORDER: CellColor = CellColor {
    red: 0,
    green: 255,
    blue: 0,
};

/// カーソルを隠す制御シーケンス。testty が画面を再現する出力は、カーソルが隠れているときこれで始まる。
const HIDE_CURSOR: &[u8] = b"\x1b[?25l";
/// カーソルの位置を調べるために書く文字。アプリが表示しない私用領域の文字にする。
const CURSOR_PROBE: &str = "\u{E000}";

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

    pub fn fg_color(&self, row: u16, col: u16) -> Option<CellColor> {
        self.frame.fg_color(row, col)
    }

    /// 文字を反転して表示しているか。入力欄の文字カーソルはこの表示になる。
    pub fn is_inverse(&self, row: u16, col: u16) -> bool {
        self.frame
            .cell_style(row, col)
            .is_some_and(|style| style.inverse())
    }

    /// 端末のカーソルの位置（行, 列）。隠れているときは `None`。
    ///
    /// testty は位置を返さないので、画面を再現する出力の末尾に `CURSOR_PROBE` を足して解釈し直し、それが書かれたセルをカーソルの位置とみなす。
    pub fn cursor(&self) -> Option<(u16, u16)> {
        let mut output = self.frame.contents_formatted();
        if output.starts_with(HIDE_CURSOR) {
            return None;
        }
        output.extend_from_slice(CURSOR_PROBE.as_bytes());
        let probe = TerminalFrame::new(self.cols(), self.rows(), &output);
        (0..self.rows())
            .flat_map(|row| (0..self.cols()).map(move |col| (row, col)))
            .find(|&(row, col)| probe.cell_text(row, col) == CURSOR_PROBE)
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

    /// 背景色を持つセル・前景が `FOCUS_BORDER` のセル・反転表示のセルの位置と、それを含む行の文字列、端末のカーソルの位置。フォーカスの表示が変わったかを比べるためだけに使う。
    ///
    /// 背景は `FOCUS_BG` に限らない。日付選択のカレンダーは選んだ日を独自の背景色で示すので、色の値ではなく背景色を持つセルの位置の変化で移動を検出する。
    ///
    /// 詳細画面の本文と Journal は、全体を強調したまま中の行を移るので、背景色が変わらない移動を端末のカーソルで検出する。添付の入力欄は枠線を `FOCUS_BORDER` にしないので、入力欄の移動を反転表示の文字カーソルで検出する。
    pub fn focus_signature(&self) -> FocusSignature {
        let rows = (0..self.rows())
            .filter_map(|row| {
                let cols: Vec<u16> = (0..self.cols())
                    .filter(|&col| {
                        self.bg_color(row, col).is_some()
                            || self.fg_color(row, col) == Some(FOCUS_BORDER)
                            || self.is_inverse(row, col)
                    })
                    .collect();
                (!cols.is_empty()).then(|| FocusedRow {
                    row,
                    cols,
                    text: self.row_text(row),
                })
            })
            .collect();
        FocusSignature {
            rows,
            cursor: self.cursor(),
        }
    }

    /// 閉じた罫線の箱のうち、ほかの箱の内側にない外側の箱。入力欄やボタンの箱は、それを囲む箱があるので含まない。
    ///
    /// FIXME: 通知が popup の辺や角に重なると、popup が閉じた箱に見えず枠として見つからない。今のテストには通知と popup が同時に出るシナリオがない。そのシナリオを移すときに、通知の枠の中のセルを辺の判定から除く。
    ///
    /// 背後の全角文字が popup の左右の辺にまたがる行では辺が描かれず、同じく枠として見つからない。E2E は英語で動かすので、日本語表示のテストを足すまでは起きない。
    pub fn frames(&self) -> Vec<Frame> {
        let boxes = self.boxes();
        self.outermost(&boxes, |_| true)
    }

    /// `parent` の内側にある箱のうち、`parent` の中のほかの箱の内側にないもの。popup の中の入力欄やボタンの箱を返す。
    pub fn nested_frames(&self, parent: &Frame) -> Vec<Frame> {
        let boxes = self.boxes();
        self.outermost(&boxes, |region| {
            *region != parent.region && parent.region.encloses(region)
        })
    }

    fn boxes(&self) -> Vec<Region> {
        (0..self.rows())
            .flat_map(|row| (0..self.cols()).map(move |col| (row, col)))
            .filter_map(|(row, col)| self.box_at(row, col))
            .collect()
    }

    /// `boxes` のうち `within` を満たすものから、同じく `within` を満たすほかの箱の内側にないものを返す。
    fn outermost(&self, boxes: &[Region], within: impl Fn(&Region) -> bool) -> Vec<Frame> {
        let candidates: Vec<&Region> = boxes.iter().filter(|region| within(region)).collect();
        candidates
            .iter()
            .filter(|inner| {
                !candidates
                    .iter()
                    .any(|outer| outer != *inner && outer.encloses(inner))
            })
            .map(|region| Frame {
                title: self.frame_title(region),
                region: **region,
            })
            .collect()
    }

    /// 左上の角 `┌` が `top` 行 `left` 列にある罫線の箱を、枠線を含めて返す。四隅がそろい、左右の辺が途切れていないものだけを箱とみなす。
    fn box_at(&self, top: u16, left: u16) -> Option<Region> {
        if self.cell_text(top, left) != "┌" {
            return None;
        }
        let right = (left + 1..self.cols()).find(|&col| self.cell_text(top, col) == "┐")?;
        let bottom = (top + 1..self.rows()).find(|&row| self.cell_text(row, left) == "└")?;
        let sides_are_closed = self.cell_text(bottom, right) == "┘"
            && (top + 1..bottom)
                .all(|row| self.cell_text(row, left) == "│" && self.cell_text(row, right) == "│");
        sides_are_closed.then(|| Region::new(left, top, right - left + 1, bottom - top + 1))
    }

    /// 上の辺の角と角の間から、罫線と前後の空白を除いた文字列。全角文字の後半のセルは文字を持たないので、セルの位置どおりに読める。
    fn frame_title(&self, region: &Region) -> Option<String> {
        let top_edge = Region::new(region.col + 1, region.row, region.width - 2, 1);
        let title = self
            .text_in_region(&top_edge)
            .trim_matches(|c: char| c == '─' || c.is_whitespace())
            .to_string();
        (!title.is_empty()).then_some(title)
    }

    pub fn has_bg_in(&self, region: &Region, color: CellColor) -> bool {
        (region.row..region.bottom().min(self.rows())).any(|row| {
            (region.col..region.right().min(self.cols()))
                .any(|col| self.bg_color(row, col) == Some(color))
        })
    }
}

/// `Screen::focus_signature` の結果。
#[derive(PartialEq, Eq)]
pub struct FocusSignature {
    rows: Vec<FocusedRow>,
    cursor: Option<(u16, u16)>,
}

#[derive(PartialEq, Eq)]
struct FocusedRow {
    row: u16,
    cols: Vec<u16>,
    text: String,
}

impl FocusSignature {
    /// 失敗メッセージ用に、フォーカスの表示がある行を並べる。
    pub fn describe(&self) -> String {
        let rows = if self.rows.is_empty() {
            "(none)".to_string()
        } else {
            self.rows
                .iter()
                .map(|focused| format!("- row {}: {:?}", focused.row, focused.text))
                .collect::<Vec<_>>()
                .join("\n")
        };
        format!("{rows}\ncursor: {:?}", self.cursor)
    }
}

/// 閉じた罫線の箱。タイトルのある箱は popup の枠、タイトルのない箱は通知の枠として扱う。
pub struct Frame {
    /// 枠線を含む。
    pub region: Region,
    pub title: Option<String>,
}

impl Frame {
    /// 枠線の内側。
    pub fn inner(&self) -> Region {
        let region = &self.region;
        Region::new(
            region.col + 1,
            region.row + 1,
            region.width - 2,
            region.height - 2,
        )
    }

    pub fn is_popup(&self) -> bool {
        self.title.is_some()
    }

    /// 左上の角の前景が `FOCUS_BORDER` か。
    pub fn has_focus_border(&self, screen: &Screen) -> bool {
        screen.fg_color(self.region.row, self.region.col) == Some(FOCUS_BORDER)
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
