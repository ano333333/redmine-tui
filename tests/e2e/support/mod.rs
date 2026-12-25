use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use testty::session::PtySessionBuilder;

mod conflict;
mod detail;
mod expect;
mod issue_select;
mod locator;
mod operations;
mod popup;
mod text;
mod toast;
mod ui;

pub use conflict::{ConflictChoice, ConflictRow, Side};
pub use detail::{
    AddCommentButton, AddRow, AttachmentRow, Body, BodyLine, ChildRow, DetailHeader, Journal,
    ParentRow, PropertyField, Section,
};
pub use issue_select::{IssueRow, IssueSelectPopup, Preview, ProjectRow};
pub use operations::{
    Activate, Close, Delete, Dismiss, Edit, Move, NewIssue, OpenIssueSelect, Retry, UiOperations,
    Upload,
};
pub use popup::{Button, Popup, SelectOption, TextField};
pub use text::Text;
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

pub fn spawn_app() -> Ui {
    spawn_app_with_api_key(Some(API_KEY))
}

/// `config`を設定ファイル（`config.toml`）として起動する。`name`は設定を置くディレクトリの名前にする。
pub fn spawn_app_with_config(name: &str, config: &str) -> Ui {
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
        .map(Ui::new)
        .expect("failed to start redmine-tui in a PTY")
}

/// 一時ディレクトリを`temp_root`の下に作るよう、`TMPDIR`を指定して起動する。
pub fn spawn_app_with_temp_root(temp_root: &Path) -> Ui {
    PtySessionBuilder::new(env!("CARGO_BIN_EXE_redmine-tui-draft"))
        .size(TERMINAL_WIDTH, TERMINAL_HEIGHT)
        .env("REDMINE_URL", required_env(BASE_URL_ENV))
        .env("REDMINE_API_KEY", API_KEY)
        .env("XDG_CONFIG_HOME", empty_config_home())
        .env("TMPDIR", temp_root.display().to_string())
        .workdir(repo_root())
        .spawn()
        .map(Ui::new)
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

    pub fn spawn_app(&self, edited_text: &str) -> Ui {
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
            .map(Ui::new)
            .expect("failed to start redmine-tui in a PTY")
    }
}

/// `None`では親プロセスの`REDMINE_API_KEY`も引き継がないよう、`env -u`で外して起動する。
pub fn spawn_app_with_api_key(api_key: Option<&str>) -> Ui {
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
        .map(Ui::new)
        .expect("failed to start redmine-tui in a PTY")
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

/// `/issues/:id.json`の応答から、カスタムフィールドの値を取り出す。
pub fn custom_field_value(issue: &serde_json::Value, custom_field_id: u64) -> serde_json::Value {
    issue["issue"]["custom_fields"]
        .as_array()
        .and_then(|fields| fields.iter().find(|field| field["id"] == custom_field_id))
        .map(|field| field["value"].clone())
        .unwrap_or_else(|| panic!("custom field {custom_field_id} is missing\n{issue:#}"))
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
