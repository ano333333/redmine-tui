//! Issue 選択 popup の Locator。

use testty::region::Region;

use super::locator::{Element, FOCUS_BG, Locator, Screen};

const PROJECTS_HEADING: &str = "▌ PROJECTS";
const ISSUES_HEADING: &str = "▌ ISSUES";
const PREVIEW_HEADING: &str = "▌ PREVIEW";
const COLUMN_SEPARATOR: &str = "│";

/// 見出し `▌ PROJECTS` と `▌ ISSUES` が同じ行にある枠。
pub struct IssueSelectPopup;

impl Locator for IssueSelectPopup {
    fn describe(&self) -> String {
        "the issue select popup".to_string()
    }

    fn resolve(&self, screen: &Screen) -> Vec<Element> {
        popup_headings(screen)
            .map(|headings| Element {
                region: headings.frame(screen),
                text: String::new(),
                focused: false,
            })
            .into_iter()
            .collect()
    }
}

/// ISSUES 列で `#n` の後に空白が続く行。
pub struct IssueRow {
    id: u32,
}

impl IssueRow {
    pub fn id(id: u32) -> Self {
        Self { id }
    }

    pub(super) fn number(&self) -> u32 {
        self.id
    }
}

impl Locator for IssueRow {
    fn describe(&self) -> String {
        format!("the row of issue #{} in the issue select popup", self.id)
    }

    fn resolve(&self, screen: &Screen) -> Vec<Element> {
        let Some(headings) = popup_headings(screen) else {
            return Vec::new();
        };
        let Some(preview_col) = headings.preview_col else {
            return Vec::new();
        };
        let column = headings.column(screen, headings.issues_col, preview_col);
        let badge = format!("#{} ", self.id);
        screen
            .find_text(&badge)
            .into_iter()
            .filter(|span| span.col == column.col && column.encloses(span))
            .map(|span| {
                let region = Region::new(column.col, span.row, column.width, 1);
                Element {
                    text: screen.text_in_region(&region),
                    focused: screen.has_bg_in(&region, FOCUS_BG),
                    region,
                }
            })
            .collect()
    }
}

/// PREVIEW 列の見出しより下。
pub struct Preview;

impl Locator for Preview {
    fn describe(&self) -> String {
        "the preview in the issue select popup".to_string()
    }

    fn resolve(&self, screen: &Screen) -> Vec<Element> {
        let Some(headings) = popup_headings(screen) else {
            return Vec::new();
        };
        let Some(preview_col) = headings.preview_col else {
            return Vec::new();
        };
        let right = headings.frame(screen).right() - 1;
        let region = headings.column(screen, preview_col, right);
        vec![Element {
            text: screen.text_in_region(&region),
            focused: false,
            region,
        }]
    }
}

struct PopupHeadings {
    row: u16,
    projects_col: u16,
    issues_col: u16,
    preview_col: Option<u16>,
}

impl PopupHeadings {
    /// 枠線を含む popup 全体。
    fn frame(&self, screen: &Screen) -> Region {
        let left = self.projects_col - 1;
        let right = (self.issues_col..screen.cols())
            .find(|&col| screen.cell_text(self.row, col) == COLUMN_SEPARATOR)
            .unwrap_or(screen.cols() - 1);
        let bottom = (self.row..screen.rows())
            .find(|&row| screen.cell_text(row, left) == "└")
            .unwrap_or(screen.rows() - 1);
        Region::new(left, self.row - 1, right - left + 1, bottom - self.row + 2)
    }

    /// `left` から `right` の手前までの列。下端は、枠の下にあるキーのヒント行を含めないよう、列の区切り線が途切れる行の手前にする。
    fn column(&self, screen: &Screen, left: u16, right: u16) -> Region {
        let separator_col = self.issues_col - 1;
        let top = self.row + 1;
        let bottom = (top..screen.rows())
            .find(|&row| screen.cell_text(row, separator_col) != COLUMN_SEPARATOR)
            .unwrap_or(screen.rows());
        Region::new(left, top, right - left, bottom - top)
    }
}

fn popup_headings(screen: &Screen) -> Option<PopupHeadings> {
    screen
        .find_text(PROJECTS_HEADING)
        .into_iter()
        .find_map(|projects| {
            let on_row = |heading: &str| {
                screen
                    .find_text(heading)
                    .into_iter()
                    .find(|span| span.row == projects.row && span.col > projects.col)
                    .map(|span| span.col)
            };
            Some(PopupHeadings {
                row: projects.row,
                projects_col: projects.col,
                issues_col: on_row(ISSUES_HEADING)?,
                preview_col: on_row(PREVIEW_HEADING),
            })
        })
}
