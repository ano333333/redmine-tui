//! upload で競合したときに開く popup の Locator。

use testty::frame::CellColor;
use testty::region::Region;

use super::locator::{Element, FOCUS_BG, Frame, Locator, Screen};

const PROPERTY_CONFLICT_TITLE: &str = "Property conflict";
const JOURNAL_CONFLICT_TITLE: &str = "Journal conflict";
/// 属性の競合表の見出し。左から表示順。
const PROPERTY_COLUMNS: [&str; 4] = ["Property", "Before edit", "After edit", "Server"];
const AFTER_EDIT_COLUMN: usize = 2;
const SERVER_COLUMN: usize = 3;
/// 属性の競合 popup で選ばれた側の背景色。正は `src/components/issue_property_conflict_popup/widget.rs` の `FOCUS_BG` で、アプリは lib target を持たないため値を写している。Journal の競合 popup は `FOCUS_BG` を使う。
const PROPERTY_CONFLICT_SELECTED_BG: CellColor = CellColor {
    red: 0x1A,
    green: 0x33,
    blue: 0x22,
};
/// `ConflictRow` の `text` でセルを区切る文字列。
const CELL_SEPARATOR: &str = " | ";
const LOCAL_HEADING: &str = "LOCAL · Your changes";
const REMOTE_HEADING: &str = "REMOTE · Server changes";

/// 競合した値のどちらの側か。`Local` は手元で編集した値、`Remote` はサーバーの値。
#[derive(Clone, Copy)]
pub enum Side {
    Local,
    Remote,
}

/// 属性の競合 popup の表で、先頭のセルが `.0` と完全に一致する行。`text` は見出しの列でセルに分け、前後の空白を除いて ` | ` でつないだもの（`Priority | 1 | 2 | 3`）。
pub struct ConflictRow(pub &'static str);

impl ConflictRow {
    pub fn choice(self, side: Side) -> ConflictChoice {
        ConflictChoice {
            target: ChoiceTarget::Property(self.0),
            side,
        }
    }
}

impl Locator for ConflictRow {
    fn describe(&self) -> String {
        format!("the row {:?} in the property conflict popup", self.0)
    }

    fn resolve(&self, screen: &Screen) -> Vec<Element> {
        property_rows(screen, self.0)
            .into_iter()
            .map(|row| {
                let text = row
                    .cells
                    .iter()
                    .map(|cell| cell_text(screen, cell))
                    .collect::<Vec<_>>()
                    .join(CELL_SEPARATOR);
                Element {
                    focused: screen.has_cursor_in(&row.region),
                    region: row.region,
                    text,
                }
            })
            .collect()
    }
}

/// 競合 popup で選べる値の片側。`text` は値の文字列で、複数行なら行ごとに前後の空白を除いて改行でつなぐ。`focused` は端末のカーソルがその側にあるか。
///
/// 属性の競合では `Local` が見出し `After edit`、`Remote` が見出し `Server` の列のセル。Journal の競合では `Local` が見出し `LOCAL`、`Remote` が見出し `REMOTE` の下の notes。
pub struct ConflictChoice {
    target: ChoiceTarget,
    side: Side,
}

enum ChoiceTarget {
    Property(&'static str),
    JournalNotes,
}

impl ConflictChoice {
    pub fn journal_notes(side: Side) -> Self {
        Self {
            target: ChoiceTarget::JournalNotes,
            side,
        }
    }

    /// 採用する値として選ばれているときだけ見つかる。
    pub fn selected(self) -> SelectedConflictChoice {
        SelectedConflictChoice(self)
    }

    fn regions(&self, screen: &Screen) -> Vec<Region> {
        match self.target {
            ChoiceTarget::Property(label) => {
                let column = match self.side {
                    Side::Local => AFTER_EDIT_COLUMN,
                    Side::Remote => SERVER_COLUMN,
                };
                property_rows(screen, label)
                    .into_iter()
                    .map(|row| row.cells[column])
                    .collect()
            }
            ChoiceTarget::JournalNotes => journal_notes(screen)
                .into_iter()
                .map(|notes| match self.side {
                    Side::Local => notes.local,
                    Side::Remote => notes.remote,
                })
                .collect(),
        }
    }
}

impl Locator for ConflictChoice {
    fn describe(&self) -> String {
        let side = match self.side {
            Side::Local => "local",
            Side::Remote => "remote",
        };
        match self.target {
            ChoiceTarget::Property(label) => {
                format!("the {side} value of {label:?} in the property conflict popup")
            }
            ChoiceTarget::JournalNotes => format!("the {side} notes in the journal conflict popup"),
        }
    }

    fn resolve(&self, screen: &Screen) -> Vec<Element> {
        self.regions(screen)
            .into_iter()
            .map(|region| Element {
                text: cell_text(screen, &region),
                focused: screen.has_cursor_in(&region),
                region,
            })
            .collect()
    }
}

/// `ConflictChoice::selected` が返す。選ばれている側は popup ごとの選択の背景色を持つ。Markdown の見出しなども背景色を持つが色が違うので、色で区別する。
pub struct SelectedConflictChoice(ConflictChoice);

impl Locator for SelectedConflictChoice {
    fn describe(&self) -> String {
        format!("{} selected to keep", self.0.describe())
    }

    fn resolve(&self, screen: &Screen) -> Vec<Element> {
        let selected_bg = match self.0.target {
            ChoiceTarget::Property(_) => PROPERTY_CONFLICT_SELECTED_BG,
            ChoiceTarget::JournalNotes => FOCUS_BG,
        };
        self.0
            .resolve(screen)
            .into_iter()
            .filter(|element| screen.has_bg_in(&element.region, selected_bg))
            .collect()
    }
}

struct PropertyRow {
    region: Region,
    /// `PROPERTY_COLUMNS` の順のセル。
    cells: Vec<Region>,
}

/// 属性の競合 popup で、見出しの行より下にあり、先頭のセルが `label` の行。値が折り返されていれば、先頭のセルに文字がある次の行か、ボタンの手前までを1つの行とする。末尾の空白だけの行は含めない。
fn property_rows(screen: &Screen, label: &str) -> Vec<PropertyRow> {
    popups(screen, PROPERTY_CONFLICT_TITLE)
        .into_iter()
        .flat_map(|popup| {
            let inner = popup.inner();
            let Some((header_row, starts)) = (inner.row..inner.bottom())
                .find_map(|row| column_starts(screen, &inner, row).map(|starts| (row, starts)))
            else {
                return Vec::new();
            };
            let body_top = header_row + 1;
            let body_bottom = buttons_top(screen, &popup, body_top);
            let label_cell = |row: u16| Region::new(inner.col, row, starts[1] - inner.col, 1);
            let label_rows: Vec<u16> = (body_top..body_bottom)
                .filter(|&row| !cell_text(screen, &label_cell(row)).is_empty())
                .collect();
            label_rows
                .iter()
                .enumerate()
                .filter(|&(_, &row)| cell_text(screen, &label_cell(row)) == label)
                .map(|(index, &top)| {
                    let next = label_rows.get(index + 1).copied().unwrap_or(body_bottom);
                    let bottom = trim_blank_rows(screen, &inner, top, next);
                    let cells = starts
                        .iter()
                        .enumerate()
                        .map(|(column, &start)| {
                            let end = starts.get(column + 1).copied().unwrap_or(inner.right());
                            Region::new(start, top, end - start, bottom - top)
                        })
                        .collect::<Vec<_>>();
                    PropertyRow {
                        region: Region::new(inner.col, top, inner.width, bottom - top),
                        cells,
                    }
                })
                .collect()
        })
        .collect()
}

/// `popup` の中で `top` 行より下にある、いちばん上の入れ子の箱（ボタン）の上端。ボタンがなければ枠の内側の下端。
fn buttons_top(screen: &Screen, popup: &Frame, top: u16) -> u16 {
    screen
        .nested_frames(popup)
        .iter()
        .map(|button| button.region.row)
        .filter(|&row| row >= top)
        .min()
        .unwrap_or(popup.inner().bottom())
}

/// `top` から `bottom` の手前までのうち、末尾の空白だけの行を除いた範囲の下端。`top` の行は残す。
fn trim_blank_rows(screen: &Screen, inner: &Region, top: u16, bottom: u16) -> u16 {
    (top + 1..bottom)
        .rev()
        .find(|&row| {
            !screen
                .text_in_region(&Region::new(inner.col, row, inner.width, 1))
                .trim()
                .is_empty()
        })
        .map_or(top + 1, |row| row + 1)
}

/// `row` に `PROPERTY_COLUMNS` の見出しが左から順に並んでいれば、それぞれの開始列を返す。
fn column_starts(screen: &Screen, inner: &Region, row: u16) -> Option<Vec<u16>> {
    let row_region = Region::new(inner.col, row, inner.width, 1);
    let mut starts: Vec<u16> = Vec::new();
    for heading in PROPERTY_COLUMNS {
        let after = starts.last().copied();
        let start = screen
            .find_text(heading)
            .into_iter()
            .filter(|span| row_region.encloses(span))
            .map(|span| span.col)
            .find(|&col| after.is_none_or(|after| col > after))?;
        starts.push(start);
    }
    (starts[0] == inner.col).then_some(starts)
}

struct JournalConflictNotes {
    local: Region,
    remote: Region,
}

/// Journal の競合 popup で、見出し `LOCAL` と、その右の同じ行にある見出し `REMOTE` の下の notes。下のボタンの手前までを notes とみなし、途中の空行は残して末尾の空白だけの行は含めない。
fn journal_notes(screen: &Screen) -> Vec<JournalConflictNotes> {
    popups(screen, JOURNAL_CONFLICT_TITLE)
        .into_iter()
        .filter_map(|popup| {
            let inner = popup.inner();
            let local = screen
                .find_text(LOCAL_HEADING)
                .into_iter()
                .find(|span| inner.encloses(span))?;
            let remote = screen
                .find_text(REMOTE_HEADING)
                .into_iter()
                .find(|span| span.row == local.row && span.col > local.col)?;
            let top = local.row + 1;
            let bottom = trim_blank_rows(screen, &inner, top, buttons_top(screen, &popup, top));
            Some(JournalConflictNotes {
                local: Region::new(local.col, top, remote.col - local.col, bottom - top),
                remote: Region::new(remote.col, top, inner.right() - remote.col, bottom - top),
            })
        })
        .collect()
}

fn popups(screen: &Screen, title: &str) -> Vec<Frame> {
    screen
        .frames()
        .into_iter()
        .filter(|frame| frame.title.as_deref() == Some(title))
        .collect()
}

/// 行ごとに前後の空白を除いて改行でつなぐ。
fn cell_text(screen: &Screen, region: &Region) -> String {
    screen
        .text_in_region(region)
        .lines()
        .map(str::trim)
        .collect::<Vec<_>>()
        .join("\n")
}
