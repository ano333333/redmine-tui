//! テストが触れるアプリの窓口 `Ui`。観測は inherent method、操作は `operations` の trait に置く。

use testty::session::PtySession;

use super::expect::Expectation;
use super::locator::{Locator, Screen};
use super::{POLL_INTERVAL, WAIT_TIMEOUT};

/// アプリを動かしている PTY。テストからはキーも生の画面も触れない。
pub struct Ui {
    session: PtySession,
}

impl Ui {
    pub(super) fn new(session: PtySession) -> Self {
        Self { session }
    }

    pub fn expect<L: Locator>(&mut self, locator: L) -> Expectation<'_, L> {
        Expectation::new(self, locator)
    }

    /// アプリの終了を待ち、終了コードの成否を返す。
    pub fn wait_for_exit(&mut self) -> bool {
        self.session
            .wait_for_exit(WAIT_TIMEOUT)
            .unwrap_or_else(|error| {
                panic!(
                    "redmine-tui did not exit: {error}\nterminal frame:\n{}",
                    self.session.capture_frame().all_text()
                )
            })
    }

    /// 届いている出力を読み切ってから画面を取得する。
    pub(super) fn capture(&mut self) -> Screen {
        self.session.drain_output(POLL_INTERVAL);
        Screen::new(self.session.capture_frame())
    }

    pub(super) fn write_text(&mut self, text: &str) {
        self.session
            .write_bytes(text.as_bytes())
            .unwrap_or_else(|error| panic!("failed to type {text:?}: {error}"));
    }

    pub(super) fn press_key(&mut self, key: &str) {
        self.session
            .press_key(key)
            .unwrap_or_else(|error| panic!("failed to press {key}: {error}"));
    }
}
