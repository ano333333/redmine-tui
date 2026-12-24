//! テストから呼べる操作。キーの文字列はこのモジュールにだけ書く。

use std::time::Instant;

use testty::region::Region;

use super::locator::{Locator, Screen};
use super::ui::Ui;
use super::{DetailHeader, FakeEditor, IssueRow, IssueSelectPopup, WAIT_TIMEOUT};

/// `focus` が目的の要素を探して押すキーの上限。
const MAX_FOCUS_STEPS: usize = 200;
/// 端末がカーソル位置の問い合わせ（DSR）に返す応答。位置は使われないので左上にする。
const CURSOR_POSITION_REPORT: &str = "\x1b[1;1R";

pub enum Move {
    Up,
    Down,
    Left,
    Right,
    /// 入力欄とボタンを Tab の順に次へ進む。
    NextField,
}

impl Move {
    fn key(&self) -> &'static str {
        match self {
            Move::Up => "k",
            Move::Down => "j",
            Move::Left => "h",
            Move::Right => "l",
            Move::NextField => "Tab",
        }
    }
}

/// 1つのキーで行う操作。キーの文字列はこの trait の impl にだけ書く。
pub trait Operation {
    const KEY: &'static str;
}

pub struct Activate;
pub struct Close;
/// フォーカス中の Journal や下書きを消す確認 popup を開く。
pub struct Delete;
/// Esc で popup を閉じる。
pub struct Dismiss;
pub struct Edit;
/// Issue 選択 popup から新規作成の下書きを開く。
pub struct NewIssue;
pub struct OpenIssueSelect;
/// 取得に失敗した Issue を取得し直す。
pub struct Retry;
/// 手元の変更や新規作成の下書きを Redmine へ送る。
pub struct Upload;

impl Operation for Activate {
    const KEY: &'static str = "Enter";
}

impl Operation for Close {
    const KEY: &'static str = "q";
}

impl Operation for Delete {
    const KEY: &'static str = "d";
}

impl Operation for Dismiss {
    const KEY: &'static str = "Esc";
}

impl Operation for Edit {
    const KEY: &'static str = "e";
}

impl Operation for NewIssue {
    const KEY: &'static str = "n";
}

impl Operation for OpenIssueSelect {
    const KEY: &'static str = "y";
}

impl Operation for Retry {
    const KEY: &'static str = "r";
}

impl Operation for Upload {
    const KEY: &'static str = "ctrl+s";
}

pub trait UiOperations {
    /// 1歩だけ動く。移動そのものを確かめる When で使う。
    fn step(&mut self, direction: Move);
    /// `direction` のキーだけを、`target` がフォーカスされるまで1歩ずつ押す。
    fn focus<L: Locator>(&mut self, target: L, direction: Move);
    fn perform<O: Operation>(&mut self, operation: O);
    /// 入力欄へ `text` をそのまま送る。キー名としては解釈しない。
    fn type_text(&mut self, text: &str);
    /// フォーカス中の Issue 列で `row` まで `direction` に進んで開き、popup が閉じて詳細の題名に `row` の番号が出るまで待つ。
    fn open_issue(&mut self, row: IssueRow, direction: Move);
    /// 起動直後の Issue 選択 popup で `row` が出るのを待ち、Issue 列へ移ってから `open_issue` で開く。
    fn open_issue_at_startup(&mut self, row: IssueRow, direction: Move);
    /// `FakeEditor` の終了を待ち、アプリが端末を戻すときのカーソル位置の問い合わせに答えて、詳細画面か新規作成画面が描き直されるまで待つ。editor に渡された編集前の内容を返す。
    ///
    /// editor の間はアプリの画面が消えていて、戻って最初に描く画面は編集の結果を反映している。描き直す前に押したキーは届かないことがあるので、ここで待つ。
    ///
    /// testty の仮想端末はカーソル位置の問い合わせに応答しないため、ratatui の `Terminal::clear` が timeout して editor での編集の失敗になる。crossterm は先に届いた応答も保持するため、editor の終了直後に応答を書き込めば問い合わせに間に合う。
    fn finish_editing(&mut self, editor: &FakeEditor) -> String;
}

impl UiOperations for Ui {
    fn step(&mut self, direction: Move) {
        let before = self.capture();
        press_and_wait_for_focus_change(self, &before, direction.key(), "taking a single step");
    }

    fn focus<L: Locator>(&mut self, target: L, direction: Move) {
        let is_focused = |screen: &Screen| matches!(target.resolve(screen).as_slice(), [element] if element.focused);
        let mut screen = self.capture();
        if is_focused(&screen) {
            return;
        }
        let context = format!("looking for {}", target.describe());
        for _ in 0..MAX_FOCUS_STEPS {
            screen = press_and_wait_for_focus_change(self, &screen, direction.key(), &context);
            if is_focused(&screen) {
                return;
            }
        }
        panic!(
            "{} was not focused after pressing {} {MAX_FOCUS_STEPS} times\nterminal frame:\n{}",
            target.describe(),
            direction.key(),
            screen.all_text()
        );
    }

    fn perform<O: Operation>(&mut self, _operation: O) {
        self.press_key(O::KEY);
    }

    fn type_text(&mut self, text: &str) {
        self.write_text(text);
    }

    fn open_issue(&mut self, row: IssueRow, direction: Move) {
        let id = row.number();
        self.focus(row, direction);
        self.perform(Activate);
        self.expect(IssueSelectPopup).to_be_hidden();
        self.expect(DetailHeader::issue(id)).to_be_visible();
    }

    fn open_issue_at_startup(&mut self, row: IssueRow, direction: Move) {
        self.expect(IssueRow::id(row.number())).to_be_visible();
        self.step(Move::Right);
        self.open_issue(row, direction);
    }

    fn finish_editing(&mut self, editor: &FakeEditor) -> String {
        let initial_text = editor.take_initial_text();
        self.write_text(CURSOR_POSITION_REPORT);
        self.expect(DetailHeader::any()).to_be_visible();
        initial_text
    }
}

/// `key` を1回押し、フォーカスの表示が `before` から変わった画面を返す。期限までに変わらなければ押し直さずに失敗する。
fn press_and_wait_for_focus_change(
    ui: &mut Ui,
    before: &Screen,
    key: &str,
    context: &str,
) -> Screen {
    let before_toasts = before.toast_regions();
    ui.press_key(key);
    let deadline = Instant::now() + WAIT_TIMEOUT;
    loop {
        let screen = ui.capture();
        // 待つ間に出入りした通知の枠は、押す前と後の両方で比べない。続けて出ている通知は、中身が変わらないので比べてよい。
        let after_toasts = screen.toast_regions();
        let ignored: Vec<Region> = before_toasts
            .iter()
            .filter(|region| !after_toasts.contains(region))
            .chain(
                after_toasts
                    .iter()
                    .filter(|region| !before_toasts.contains(region)),
            )
            .copied()
            .collect();
        if screen.focus_signature(&ignored) != before.focus_signature(&ignored) {
            return screen;
        }
        if Instant::now() >= deadline {
            panic!(
                "the focus did not move after pressing {key} while {context}\nfocused rows before the key:\n{}\nterminal frame:\n{}",
                before.focus_signature(&[]).describe(),
                screen.all_text()
            );
        }
    }
}
