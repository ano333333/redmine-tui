//! Issue 詳細画面の Locator。

use std::ops::Range;

use testty::region::Region;

use super::locator::{Element, FOCUS_BG, Locator, Screen};

const HEADER_ROW: u16 = 0;
/// 新規作成の下書きの見出しのバッジ。
const DRAFT_BADGE: &str = "New";
/// 属性の行の左端の線。左列のラベルはこの線と空白1つの後ろに置かれる。
const PROPERTY_GUTTER: &str = "│";
const LEFT_COLUMN_LABEL_COL: u16 = 2;
/// 2列の属性を区切る空白。値の中には空白が2つ続かないものとして、ここを値の終わりとみなす。
const COLUMN_GAP: &str = "  ";
const PARENT_PREFIX: &str = "Parent #";
const SECTION_MARK: &str = "▌ ";
/// 見出しの下に並ぶ節の名前。上から下への表示順。
const SECTIONS: [&str; 4] = ["Description", "Attachments", "Subtasks", "History"];
const DESCRIPTION: &str = "Description";
const ATTACHMENTS: &str = "Attachments";
const SUBTASKS: &str = "Subtasks";
const HISTORY: &str = "History";
/// 節の中身の行の左端の線。中身の文字列はこの線と空白1つの後ろから始まる。
const CONTENT_GUTTER: &str = "│";
/// 添付・子 Issue・Journal の追加行の先頭。
const ADD_ROW_PREFIX: &str = "+ ";
const JOURNAL_MARK: &str = "● ";
/// Journal の変更の行の先頭の印。
const CHANGE_MARK: &str = "・ ";
const LOCAL_JOURNAL_HEADING: &str = "Local comment";

/// 先頭行の見出し。既存の Issue は ID バッジ（`#2  issue2` の `#2`）、新規作成の下書きはバッジ `New`（`New  e2e created issue`）で始まる。`text` は行の文字列で、題名や作成中などの飾りを含む。popup が開いている間も popup 越しに見える。
pub struct DetailHeader {
    kind: HeaderKind,
}

enum HeaderKind {
    Issue(u32),
    Draft,
    Any,
}

impl DetailHeader {
    pub fn issue(id: u32) -> Self {
        Self {
            kind: HeaderKind::Issue(id),
        }
    }

    pub fn draft() -> Self {
        Self {
            kind: HeaderKind::Draft,
        }
    }

    /// 既存の Issue と下書きのどちらの見出しにも一致する。
    pub fn any() -> Self {
        Self {
            kind: HeaderKind::Any,
        }
    }
}

impl Locator for DetailHeader {
    fn describe(&self) -> String {
        match self.kind {
            HeaderKind::Issue(id) => format!("the detail header of issue #{id}"),
            HeaderKind::Draft => "the detail header of the new issue draft".to_string(),
            HeaderKind::Any => "the detail header of any issue or draft".to_string(),
        }
    }

    fn resolve(&self, screen: &Screen) -> Vec<Element> {
        let text = screen.row_text(HEADER_ROW);
        // 下書きは題名が空だとバッジだけの行になる。
        let badge = text
            .split_once("  ")
            .map_or(text.as_str(), |(badge, _)| badge);
        let is_draft = badge == DRAFT_BADGE;
        let id = badge
            .strip_prefix('#')
            .and_then(|id| id.parse::<u32>().ok());
        let matches = match self.kind {
            HeaderKind::Issue(expected) => id == Some(expected),
            HeaderKind::Draft => is_draft,
            HeaderKind::Any => is_draft || id.is_some(),
        };
        if !matches {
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
/// 属性は本文の節の見出しより上に並ぶので、その見出しが見えていないときは見つからない。Journal の変更の行（`・ Priority changed from …`）のような、見出しより下の一致を除く。詳細画面に重なる popup や通知の箱の中の一致も除く。
pub struct PropertyField(pub &'static str);

impl Locator for PropertyField {
    fn describe(&self) -> String {
        format!("the property {:?} in the issue detail", self.0)
    }

    fn resolve(&self, screen: &Screen) -> Vec<Element> {
        let Some(description) = headings(screen)
            .into_iter()
            .find(|heading| heading.name == DESCRIPTION)
        else {
            return Vec::new();
        };
        let frames = screen.frames();
        screen
            .find_text(self.0)
            .into_iter()
            .filter(|label| label.row < description.row)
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

/// 題名の下にある `Parent #n …` の行。`text` は行の文字列で、`focused` は行が `FOCUS_BG` を持つか。
pub struct ParentRow;

impl Locator for ParentRow {
    fn describe(&self) -> String {
        "the parent issue row in the issue detail".to_string()
    }

    fn resolve(&self, screen: &Screen) -> Vec<Element> {
        (0..screen.rows())
            .filter(|&row| screen.row_text(row).starts_with(PARENT_PREFIX))
            .map(|row| row_element(screen, row, screen.row_text(row)))
            .collect()
    }
}

/// `▌` の付いた節の見出しで、名前が `.0` のもの（`Attachments` など）。`text` は `▌` の後ろの文字列で、件数を含む（`Attachments 2`）。
pub struct Section(pub &'static str);

impl Locator for Section {
    fn describe(&self) -> String {
        format!("the section heading {:?} in the issue detail", self.0)
    }

    fn resolve(&self, screen: &Screen) -> Vec<Element> {
        headings(screen)
            .into_iter()
            .filter(|heading| heading.name == self.0)
            .map(|heading| Element {
                region: Region::new(0, heading.row, screen.cols(), 1),
                text: heading.text,
                focused: false,
            })
            .collect()
    }
}

/// 本文の節の中身の行のうち、`.0` を含むもの。`text` は左端の線を除いた行の文字列。
///
/// 本文は全体をまとめて強調するので、`focused` は行が `FOCUS_BG` を持ち、端末のカーソルがその行にあるか。
pub struct BodyLine(pub &'static str);

impl Locator for BodyLine {
    fn describe(&self) -> String {
        format!("the body line containing {:?}", self.0)
    }

    fn resolve(&self, screen: &Screen) -> Vec<Element> {
        content_rows(screen, DESCRIPTION)
            .into_iter()
            .filter(|&row| content_text(screen, row).contains(self.0))
            .map(|row| {
                let element = row_element(screen, row, content_text(screen, row));
                Element {
                    focused: element.focused && screen.has_cursor_in(&element.region),
                    ..element
                }
            })
            .collect()
    }
}

/// 本文の節の、見えている中身の行の全体。`text` は左端の線を除いた行を改行でつないだもの。本文が空だと中身の行がないので見つからない。
///
/// `focused` は中身の行のどれかが `FOCUS_BG` を持つか。本文は全体をまとめて強調する。
pub struct Body;

impl Locator for Body {
    fn describe(&self) -> String {
        "the body in the issue detail".to_string()
    }

    fn resolve(&self, screen: &Screen) -> Vec<Element> {
        let rows = content_rows(screen, DESCRIPTION);
        let (Some(&first), Some(&last)) = (rows.first(), rows.last()) else {
            return Vec::new();
        };
        let region = Region::new(0, first, screen.cols(), last - first + 1);
        let text = rows
            .iter()
            .map(|&row| content_text(screen, row))
            .collect::<Vec<_>>()
            .join("\n");
        vec![Element {
            focused: screen.has_bg_in(&region, FOCUS_BG),
            region,
            text,
        }]
    }
}

/// 添付ファイルの節の行で、ファイル名が `.0` と完全に一致するもの。`text` は左端の線を除いた行の文字列で、`focused` は行が `FOCUS_BG` を持つか。
pub struct AttachmentRow(pub &'static str);

impl Locator for AttachmentRow {
    fn describe(&self) -> String {
        format!("the attachment row of {:?}", self.0)
    }

    fn resolve(&self, screen: &Screen) -> Vec<Element> {
        content_rows(screen, ATTACHMENTS)
            .into_iter()
            .filter(|&row| starts_with_word(&content_text(screen, row), self.0))
            .map(|row| row_element(screen, row, content_text(screen, row)))
            .collect()
    }
}

/// 名前が `.0` の節の末尾にある `+ …` の追加行（`Attachments` の `+ Add file` など）。`text` は左端の線を除いた行の文字列で、`focused` は行が `FOCUS_BG` を持つか。
pub struct AddRow(pub &'static str);

impl Locator for AddRow {
    fn describe(&self) -> String {
        format!("the add row of the section {:?}", self.0)
    }

    fn resolve(&self, screen: &Screen) -> Vec<Element> {
        content_rows(screen, self.0)
            .into_iter()
            .filter(|&row| content_text(screen, row).starts_with(ADD_ROW_PREFIX))
            .map(|row| row_element(screen, row, content_text(screen, row)))
            .collect()
    }
}

/// 履歴の節の末尾の `+ Add comment` の行。押すと Local Journal を作る。
pub struct AddCommentButton;

impl Locator for AddCommentButton {
    fn describe(&self) -> String {
        "the add comment button".to_string()
    }

    fn resolve(&self, screen: &Screen) -> Vec<Element> {
        AddRow(HISTORY).resolve(screen)
    }
}

/// 子 Issue の節で `#n` の後に空白が続く行。`text` は左端の線を除いた行の文字列（`#1      issue1 (+1)   No data`）で、`focused` は行が `FOCUS_BG` を持つか。
pub struct ChildRow {
    id: u32,
}

impl ChildRow {
    pub fn id(id: u32) -> Self {
        Self { id }
    }
}

impl Locator for ChildRow {
    fn describe(&self) -> String {
        format!("the subtask row of issue #{}", self.id)
    }

    fn resolve(&self, screen: &Screen) -> Vec<Element> {
        let badge = format!("#{}", self.id);
        content_rows(screen, SUBTASKS)
            .into_iter()
            .filter(|&row| starts_with_word(&content_text(screen, row), &badge))
            .map(|row| row_element(screen, row, content_text(screen, row)))
            .collect()
    }
}

/// `●` の付いた Journal の見出しの行。`text` は `●` の後ろの文字列で、`(edited)` などの状態の表示を含む。`focused` は見出しの行が `FOCUS_BG` を持つか。
///
/// 画面に Journal の ID は出ていないので、見出しの文字列で探す。
pub struct Journal {
    heading: String,
    status: Option<&'static str>,
    index: Option<usize>,
}

impl Journal {
    /// 見出しが `{user} updated on {date}` の Remote Journal。
    pub fn by(user: &str, date: &str) -> Self {
        Self::headed(format!("{user} updated on {date}"))
    }

    /// 見出しが `{user} updated on` で始まる Remote Journal。サーバーで更新した Journal は日付が更新した日に変わるので、日付を問わずに探す。
    pub fn by_user(user: &str) -> Self {
        Self::headed(format!("{user} updated on"))
    }

    /// 見出しが `Local comment` の Local Journal。
    pub fn local() -> Self {
        Self::headed(LOCAL_JOURNAL_HEADING.to_string())
    }

    /// 見出しが状態の表示 `status`（`(edited)` など）で終わるものに絞る。
    pub fn with_status(self, status: &'static str) -> Self {
        Self {
            status: Some(status),
            ..self
        }
    }

    /// 同じ見出しの Journal が並ぶときに、画面に見えているうち上から `index` 番目（0始まり）を選ぶ。
    pub fn nth(self, index: usize) -> Self {
        Self {
            index: Some(index),
            ..self
        }
    }

    pub fn notes(self) -> JournalNotes {
        JournalNotes { journal: self }
    }

    pub fn changes(self) -> JournalChanges {
        JournalChanges { journal: self }
    }

    fn headed(heading: String) -> Self {
        Self {
            heading,
            status: None,
            index: None,
        }
    }

    fn heading_rows(&self, screen: &Screen) -> Vec<u16> {
        let rows = (0..screen.rows()).filter(|&row| {
            screen
                .row_text(row)
                .strip_prefix(JOURNAL_MARK)
                .is_some_and(|text| {
                    starts_with_word(text, &self.heading)
                        && self
                            .status
                            .is_none_or(|status| text.trim_end().ends_with(status))
                })
        });
        match self.index {
            Some(index) => rows.skip(index).take(1).collect(),
            None => rows.collect(),
        }
    }
}

impl Locator for Journal {
    fn describe(&self) -> String {
        let status = self
            .status
            .map(|status| format!(" with the status {status:?}"))
            .unwrap_or_default();
        let index = self
            .index
            .map(|index| format!(" (the visible one at index {index})"))
            .unwrap_or_default();
        format!("the journal headed {:?}{status}{index}", self.heading)
    }

    fn resolve(&self, screen: &Screen) -> Vec<Element> {
        self.heading_rows(screen)
            .into_iter()
            .map(|row| {
                let text = screen.row_text(row)[JOURNAL_MARK.len()..].to_string();
                row_element(screen, row, text)
            })
            .collect()
    }
}

/// Journal の notes の行。見出しの下の、線だけの行を2つ越えた先から、左端に線のある行が続く範囲で、画面に見えている部分だけを返す。`text` は左端の線を除いた行を改行でつないだもの（notes が空なら `(none)`）。
///
/// Journal は見出しから notes までをまとめて強調するので、`focused` は見出しが `FOCUS_BG` を持ち、端末のカーソルが notes の行にあるか。
pub struct JournalNotes {
    journal: Journal,
}

impl Locator for JournalNotes {
    fn describe(&self) -> String {
        format!("the notes of {}", self.journal.describe())
    }

    fn resolve(&self, screen: &Screen) -> Vec<Element> {
        let cursor_row = screen.cursor().map(|(row, _)| row);
        self.journal
            .heading_rows(screen)
            .into_iter()
            .filter_map(|heading| {
                let rows = notes_rows(screen, heading)?;
                let text = rows
                    .clone()
                    .map(|row| content_text(screen, row))
                    .collect::<Vec<_>>()
                    .join("\n");
                let heading_region = Region::new(0, heading, screen.cols(), 1);
                let focused = screen.has_bg_in(&heading_region, FOCUS_BG)
                    && cursor_row.is_some_and(|row| rows.contains(&row));
                Some(Element {
                    region: Region::new(0, rows.start, screen.cols(), rows.end - rows.start),
                    text,
                    focused,
                })
            })
            .collect()
    }
}

/// Journal の変更の行。見出しの下の、線だけの2つの行の間にあり、画面に見えている部分だけを返す。`text` は各行の先頭の `・` までを除き、改行でつないだもの（`Severity changed from Medium to High`）。変更のない Journal では見つからない。
pub struct JournalChanges {
    journal: Journal,
}

impl Locator for JournalChanges {
    fn describe(&self) -> String {
        format!("the changes of {}", self.journal.describe())
    }

    fn resolve(&self, screen: &Screen) -> Vec<Element> {
        self.journal
            .heading_rows(screen)
            .into_iter()
            .filter_map(|heading| {
                let first = heading + 2;
                let end = (first..screen.rows())
                    .take_while(|&row| has_gutter(screen, row))
                    .find(|&row| screen.row_text(row) == CONTENT_GUTTER)?;
                (first < end).then(|| {
                    let region = Region::new(0, first, screen.cols(), end - first);
                    let text = (first..end)
                        .map(|row| {
                            let line = content_text(screen, row);
                            let line = line.trim_start();
                            line.strip_prefix(CHANGE_MARK).unwrap_or(line).to_string()
                        })
                        .collect::<Vec<_>>()
                        .join("\n");
                    Element {
                        focused: screen.has_bg_in(&region, FOCUS_BG),
                        region,
                        text,
                    }
                })
            })
            .collect()
    }
}

/// 線だけの行の2つ目の次から notes が始まる。detail のない Journal でも見出しの下に線だけの行が2つ並ぶ。
fn notes_rows(screen: &Screen, heading: u16) -> Option<Range<u16>> {
    let mut separators = 0;
    let mut row = heading + 1;
    while separators < 2 {
        if row >= screen.rows() || !has_gutter(screen, row) {
            return None;
        }
        if screen.row_text(row) == CONTENT_GUTTER {
            separators += 1;
        }
        row += 1;
    }
    let start = row;
    let end = (start..screen.rows())
        .find(|&row| !has_gutter(screen, row))
        .unwrap_or(screen.rows());
    (start < end).then_some(start..end)
}

struct Heading {
    row: u16,
    name: &'static str,
    text: String,
}

/// 行頭に `▌` の付いた節の見出し。上から順に返す。`text` には、行に重なる箱より左の部分だけを入れる。
fn headings(screen: &Screen) -> Vec<Heading> {
    let frames = screen.frames();
    (0..screen.rows())
        .filter_map(|row| {
            let right = frames
                .iter()
                .filter(|frame| frame.region.row <= row && row < frame.region.bottom())
                .map(|frame| frame.region.col)
                .min()
                .unwrap_or(screen.cols());
            let visible = screen.text_in_region(&Region::new(0, row, right, 1));
            let text = visible.strip_prefix(SECTION_MARK)?.trim_end().to_string();
            let name = SECTIONS
                .into_iter()
                .find(|name| starts_with_word(&text, name))?;
            Some(Heading { row, name, text })
        })
        .collect()
}

/// 名前が `name` の節の、見出しより下で次の見出しより上にある行のうち、左端に線のあるもの。
///
/// 見出しが画面より上に流れているときは、画面の最初の見出しが `SECTIONS` で `name` の次のものなら、その上の行を `name` の節とみなす。見出しが1つも見えないときは、どの節の行かわからないので何も返さない。
fn content_rows(screen: &Screen, name: &str) -> Vec<u16> {
    let headings = headings(screen);
    let rows = match headings.iter().position(|heading| heading.name == name) {
        Some(index) => {
            let end = headings
                .get(index + 1)
                .map_or(screen.rows(), |next| next.row);
            headings[index].row + 1..end
        }
        None => {
            let Some(first) = headings.first() else {
                return Vec::new();
            };
            let follows = SECTIONS
                .windows(2)
                .any(|pair| pair[0] == name && pair[1] == first.name);
            if !follows {
                return Vec::new();
            }
            HEADER_ROW + 1..first.row
        }
    };
    rows.filter(|&row| has_gutter(screen, row)).collect()
}

fn has_gutter(screen: &Screen, row: u16) -> bool {
    screen.cell_text(row, 0) == CONTENT_GUTTER
}

/// 左端の線と、その後ろの空白1つを除いた行の文字列。
fn content_text(screen: &Screen, row: u16) -> String {
    let text = screen.row_text(row);
    let rest = text.strip_prefix(CONTENT_GUTTER).unwrap_or(&text);
    rest.strip_prefix(' ').unwrap_or(rest).to_string()
}

/// `text` が `word` で始まり、その後ろが空白か行末か。
fn starts_with_word(text: &str, word: &str) -> bool {
    text.strip_prefix(word)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
}

fn row_element(screen: &Screen, row: u16, text: String) -> Element {
    let region = Region::new(0, row, screen.cols(), 1);
    Element {
        focused: screen.has_bg_in(&region, FOCUS_BG),
        region,
        text,
    }
}
