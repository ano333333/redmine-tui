use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use testty::session::{PtySession, PtySessionBuilder};

mod conflict;
mod detail;
mod expect;
mod issue_select;
mod locator;
mod operations;
mod popup;
mod toast;
mod ui;

pub use conflict::{ConflictChoice, ConflictRow, Side};
pub use detail::{
    AddCommentButton, AddRow, AttachmentRow, Body, BodyLine, ChildRow, DetailHeader, Journal,
    ParentRow, PropertyField, Section,
};
pub use issue_select::{IssueRow, IssueSelectPopup, Preview};
pub use operations::{Activate, Close, Dismiss, Edit, Move, OpenIssueSelect, UiOperations, Upload};
pub use popup::{Button, Popup, SelectOption, TextField};
pub use toast::Toast;
pub use ui::Ui;

const BASE_URL_ENV: &str = "REDMINE_TUI_TEST_BASE_URL";
const PROJECT_NAME_ENV: &str = "REDMINE_TUI_TEST_PROJECT_NAME";
const COMPOSE_FILE_ENV: &str = "REDMINE_TUI_COMPOSE_FILE";
const API_KEY: &str = "0123456789abcdef0123456789abcdef01234567";
const WAIT_TIMEOUT: Duration = Duration::from_secs(10);
const POLL_INTERVAL: Duration = Duration::from_millis(50);
const TERMINAL_WIDTH: u16 = 120;
const TERMINAL_HEIGHT: u16 = 40;

/// シナリオ間で状態を共有しないよう、開始前にseedを入れ直す。
pub fn reseed_redmine() {
    let status = Command::new("cargo")
        .arg("xtask")
        .arg("seed-redmine")
        .arg("--compose-file")
        .arg(required_env(COMPOSE_FILE_ENV))
        .arg("--project-name")
        .arg(required_env(PROJECT_NAME_ENV))
        .current_dir(repo_root())
        .status()
        .expect("failed to start cargo xtask seed-redmine");
    assert!(
        status.success(),
        "cargo xtask seed-redmine failed: {status}"
    );
}

pub fn spawn_app() -> PtySession {
    spawn_app_with_api_key(Some(API_KEY))
}

/// `config`を設定ファイル（`config.toml`）として起動する。`name`は設定を置くディレクトリの名前にする。
pub fn spawn_app_with_config(name: &str, config: &str) -> PtySession {
    let config_home = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let config_dir = config_home.join("redmine-tui");
    std::fs::create_dir_all(&config_dir).expect("failed to create the config directory");
    std::fs::write(config_dir.join("config.toml"), config).expect("failed to write the config");
    PtySessionBuilder::new(env!("CARGO_BIN_EXE_redmine-tui-draft"))
        .size(TERMINAL_WIDTH, TERMINAL_HEIGHT)
        .env("REDMINE_URL", required_env(BASE_URL_ENV))
        .env("REDMINE_API_KEY", API_KEY)
        .env("XDG_CONFIG_HOME", config_home.display().to_string())
        .workdir(repo_root())
        .spawn()
        .expect("failed to start redmine-tui in a PTY")
}

/// 一時ディレクトリを`temp_root`の下に作るよう、`TMPDIR`を指定して起動する。
pub fn spawn_app_with_temp_root(temp_root: &Path) -> PtySession {
    PtySessionBuilder::new(env!("CARGO_BIN_EXE_redmine-tui-draft"))
        .size(TERMINAL_WIDTH, TERMINAL_HEIGHT)
        .env("REDMINE_URL", required_env(BASE_URL_ENV))
        .env("REDMINE_API_KEY", API_KEY)
        .env("XDG_CONFIG_HOME", empty_config_home())
        .env("TMPDIR", temp_root.display().to_string())
        .workdir(repo_root())
        .spawn()
        .expect("failed to start redmine-tui in a PTY")
}

/// editorとして起動されると、渡されたファイルの元の内容を記録し、指定の文字列で置き換えて終了する。
pub struct FakeEditor {
    script: PathBuf,
    capture: PathBuf,
}

impl FakeEditor {
    pub fn new(name: &str) -> Self {
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
        std::fs::create_dir_all(&dir).expect("failed to create the fake editor directory");
        let script = dir.join("editor.sh");
        std::fs::write(
            &script,
            "#!/bin/sh\ncat \"$1\" > \"$E2E_EDITOR_CAPTURE\"\nprintf '%s' \"$E2E_EDITOR_TEXT\" > \"$1\"\n",
        )
        .expect("failed to write the fake editor");
        let mut permissions = std::fs::metadata(&script)
            .expect("failed to read the fake editor permissions")
            .permissions();
        std::os::unix::fs::PermissionsExt::set_mode(&mut permissions, 0o755);
        std::fs::set_permissions(&script, permissions)
            .expect("failed to make the fake editor executable");
        let capture = dir.join("captured.txt");
        let _ = std::fs::remove_file(&capture);
        Self { script, capture }
    }

    /// editorの終了を待ち、アプリがterminalを戻すときのcursor位置の問い合わせに答える。
    ///
    /// testtyの仮想端末はcursor位置の問い合わせ（DSR）に応答しないため、ratatuiの
    /// `Terminal::clear`がtimeoutしてeditor編集の失敗になる。crosstermは先に届いた応答も
    /// 保持するため、editorの終了直後に応答を書き込めば問い合わせに間に合う。
    ///
    /// editorに渡された編集前の内容を返す。
    pub fn finish_editing(&self, session: &mut PtySession) -> String {
        let initial_text = self.take_initial_text();
        session
            .write_bytes(b"\x1b[1;1R")
            .expect("failed to answer the cursor position query");
        initial_text
    }

    /// editorが起動して編集前の内容を記録するのを待ち、その内容を返して記録を消す。
    fn take_initial_text(&self) -> String {
        let deadline = Instant::now() + WAIT_TIMEOUT;
        while !self.capture.exists() {
            assert!(Instant::now() < deadline, "the fake editor was not started");
            std::thread::sleep(POLL_INTERVAL);
        }
        let initial_text =
            std::fs::read_to_string(&self.capture).expect("failed to read the captured text");
        let _ = std::fs::remove_file(&self.capture);
        initial_text
    }

    pub fn spawn_app(&self, edited_text: &str) -> PtySession {
        PtySessionBuilder::new(env!("CARGO_BIN_EXE_redmine-tui-draft"))
            .size(TERMINAL_WIDTH, TERMINAL_HEIGHT)
            .env("REDMINE_URL", required_env(BASE_URL_ENV))
            .env("REDMINE_API_KEY", API_KEY)
            .env("XDG_CONFIG_HOME", empty_config_home())
            .env("VISUAL", self.script.display().to_string())
            .env("E2E_EDITOR_CAPTURE", self.capture.display().to_string())
            .env("E2E_EDITOR_TEXT", edited_text)
            .workdir(repo_root())
            .spawn()
            .expect("failed to start redmine-tui in a PTY")
    }
}

/// `None`では親プロセスの`REDMINE_API_KEY`も引き継がないよう、`env -u`で外して起動する。
pub fn spawn_app_with_api_key(api_key: Option<&str>) -> PtySession {
    let app = env!("CARGO_BIN_EXE_redmine-tui-draft");
    let args = match api_key {
        Some(_) => vec![app],
        None => vec!["-u", "REDMINE_API_KEY", app],
    };
    let builder = PtySessionBuilder::new("env")
        .args(args)
        .size(TERMINAL_WIDTH, TERMINAL_HEIGHT)
        .env("REDMINE_URL", required_env(BASE_URL_ENV))
        .env("XDG_CONFIG_HOME", empty_config_home())
        .workdir(repo_root());
    let builder = match api_key {
        Some(api_key) => builder.env("REDMINE_API_KEY", api_key),
        None => builder,
    };
    builder
        .spawn()
        .expect("failed to start redmine-tui in a PTY")
}

/// 文字列の出現では判定できない状態（表示が消えたことなど）を、画面を取り直しながら待つ。
pub fn wait_until(
    session: &mut PtySession,
    description: &str,
    predicate: impl Fn(&str) -> bool,
) -> String {
    let deadline = Instant::now() + WAIT_TIMEOUT;
    loop {
        session.drain_output(POLL_INTERVAL);
        let frame = session.capture_frame().all_text();
        if predicate(&frame) {
            return frame;
        }
        if Instant::now() >= deadline {
            panic!("{description} did not happen\nterminal frame:\n{frame}");
        }
    }
}

pub fn press_keys(session: &mut PtySession, keys: &[&str]) {
    for key in keys {
        session
            .press_key(key)
            .unwrap_or_else(|error| panic!("failed to press {key}: {error}"));
    }
}

/// 終了コードの成否を返す。
pub fn wait_for_exit(session: &mut PtySession) -> bool {
    session.wait_for_exit(WAIT_TIMEOUT).unwrap_or_else(|error| {
        panic!(
            "redmine-tui did not exit: {error}\nterminal frame:\n{}",
            session.capture_frame().all_text()
        )
    })
}

/// Given・Thenで使うRedmine APIを、テスト用のAPI keyで呼ぶ。
pub fn redmine_api(
    method: reqwest::Method,
    path: &str,
    body: Option<serde_json::Value>,
) -> reqwest::StatusCode {
    let url = format!("{}{path}", required_env(BASE_URL_ENV));
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("failed to build tokio runtime")
        .block_on(async {
            let request = reqwest::Client::new()
                .request(method, url)
                .header("X-Redmine-API-Key", API_KEY);
            let request = match body {
                Some(body) => request.json(&body),
                None => request,
            };
            request
                .send()
                .await
                .expect("failed to send Redmine API request")
                .status()
        })
}

/// 失敗時に画面全体を出力し、どの画面で止まったかを確認できるようにする。
pub fn wait_for_text(session: &mut PtySession, text: &str) -> String {
    match session.wait_for_text(text, WAIT_TIMEOUT) {
        Ok(frame) => frame.all_text(),
        Err(error) => panic!(
            "{text:?} did not appear: {error}\nterminal frame:\n{}",
            session.capture_frame().all_text()
        ),
    }
}

/// 実行する人の設定ファイルを読まないよう、設定ファイルのない空のディレクトリを設定の置き場所にする。
///
/// 設定によって画像表示の有無が変わると、画面の行数と表示が実行する人ごとに変わる。
fn empty_config_home() -> String {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("e2e-config-home");
    std::fs::create_dir_all(&dir).expect("failed to create the empty config directory");
    dir.display().to_string()
}

fn required_env(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| {
        panic!("{name} is not set; run E2E scenarios through `cargo xtask test-e2e`")
    })
}

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// Issue選択popupの見出し。popupが閉じたことは、これが画面から消えたことで判定する。
pub const POPUP_HEADER: &str = "PROJECTS";

pub fn wait_for_popup_to_close(session: &mut PtySession) -> String {
    wait_until(session, "closing the issue select popup", |frame| {
        !frame.contains(POPUP_HEADER)
    })
}

/// 起動直後のIssue選択popupから、一覧の`position`番目（0始まり）のIssueを開く。
///
/// seedの一覧はID降順（4, 3, 2, 1）で並ぶ。
pub fn open_issue_from_initial_popup(session: &mut PtySession, position: usize) -> String {
    wait_for_text(session, "issue2");
    session.press_key("l").expect("failed to press l");
    for _ in 0..position {
        session.press_key("j").expect("failed to press j");
    }
    session.press_key("Enter").expect("failed to press Enter");
    wait_for_popup_to_close(session)
}

/// 詳細画面で`label`の直後に表示されている値を返す。
///
/// propertyは2列で表示されるため、同じ行の次の項目との区切り（2つ以上の空白）までを値とする。
pub fn property_value(frame: &str, label: &str) -> String {
    let line = frame
        .lines()
        .find(|line| line.contains(label))
        .unwrap_or_else(|| panic!("{label} is not displayed\nterminal frame:\n{frame}"));
    let rest = line[line.find(label).unwrap() + label.len()..].trim_start();
    rest.split("  ")
        .next()
        .unwrap_or_default()
        .trim()
        .to_string()
}

pub fn redmine_get_json(path: &str) -> serde_json::Value {
    let url = format!("{}{path}", required_env(BASE_URL_ENV));
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("failed to build tokio runtime")
        .block_on(async {
            reqwest::Client::new()
                .get(url)
                .header("X-Redmine-API-Key", API_KEY)
                .send()
                .await
                .expect("failed to send Redmine API request")
                .json()
                .await
                .expect("failed to parse Redmine API response")
        })
}

/// uploadは非同期に完了するため、Redmine APIの取得結果が条件を満たすまで待つ。
pub fn wait_for_redmine(
    path: &str,
    description: &str,
    predicate: impl Fn(&serde_json::Value) -> bool,
) -> serde_json::Value {
    let deadline = Instant::now() + WAIT_TIMEOUT;
    loop {
        let value = redmine_get_json(path);
        if predicate(&value) {
            return value;
        }
        if Instant::now() >= deadline {
            panic!("{description} did not happen\nlast response from {path}:\n{value:#}");
        }
        std::thread::sleep(POLL_INTERVAL);
    }
}
