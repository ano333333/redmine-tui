use std::path::{Path, PathBuf};

use crate::support::{
    Close, DetailHeader, IssueRow, IssueSelectPopup, ProjectRow, Text, Toast, Ui, UiOperations,
    reseed_redmine, spawn_app, spawn_app_with_api_key, spawn_app_with_config,
    spawn_app_with_temp_root,
};

// Scenario: 起動するとIssue選択popupにprojectとIssueが表示される
#[test]
fn startup_shows_issue_select_popup_with_seeded_issues() {
    // Given seedのproject 1にIssue 1〜3がある
    reseed_redmine();

    // When 初期Issueを指定せずに起動する
    let mut ui = Ui::new(spawn_app());

    // Then Issue選択popupにproject名とIssueのsubjectが表示される
    ui.expect(ProjectRow("Sample Project")).to_be_visible();
    ui.expect(IssueRow::id(2)).to_contain_text("issue2");
    ui.expect(IssueRow::id(1)).to_contain_text("issue1");
}

// Scenario: API keyを設定せずに起動すると、理由を表示して終了する
#[test]
fn startup_without_api_key_reports_the_missing_variable_and_exits() {
    // Given REDMINE_API_KEYが設定されていない
    reseed_redmine();

    // When 起動する
    let mut ui = Ui::new(spawn_app_with_api_key(None));

    // Then 不足している環境変数名を表示して、失敗として終了する
    ui.expect(Text("REDMINE_API_KEY is not set"))
        .to_be_visible();
    assert!(!ui.wait_for_exit());
}

// Scenario: 誤ったAPI keyで起動すると、初期データの取得失敗を表示して終了する
#[test]
fn startup_with_invalid_api_key_reports_the_initial_load_failure_and_exits() {
    // Given Redmineに存在しないAPI keyを使う
    reseed_redmine();

    // When 起動する
    let mut ui = Ui::new(spawn_app_with_api_key(Some("invalid-api-key")));

    // Then 初期データの取得に失敗したことを表示して、失敗として終了する
    ui.expect(Text("failed to load initial entities from Redmine"))
        .to_contain_text("401");
    assert!(!ui.wait_for_exit());
}

// Scenario: popupを閉じた画面でqを押すとアプリが終了する
#[test]
fn q_on_the_main_screen_exits_the_application() {
    // Given 起動直後のIssue選択popupを閉じ、Issueを表示していない画面にいる
    reseed_redmine();
    let mut ui = Ui::new(spawn_app());
    ui.expect(IssueRow::id(2)).to_be_visible();
    ui.perform(Close);
    ui.expect(IssueSelectPopup).to_be_hidden();

    // When もう一度qを押す
    ui.perform(Close);

    // Then アプリが正常終了する
    assert!(ui.wait_for_exit());
}

// Scenario: 画像表示を有効にしても、terminalがピクセル単位の大きさを返さなければ、通知して画像を表示しない
#[test]
fn image_display_without_the_terminal_pixel_size_shows_a_notice() {
    // Given 設定ファイルで画像表示を有効にしている。testtyの仮想端末はピクセル単位の大きさを返さない
    reseed_redmine();

    // When 起動する
    let mut ui = Ui::new(spawn_app_with_config(
        "image_display_without_pixel_size",
        "[image]\nenable = true\n",
    ));

    // Then 画像を表示しないことが通知され、Issue選択popupにIssueが表示される
    ui.expect(Toast(
        "Images are not shown because the terminal size in pixels is unavailable",
    ))
    .to_be_visible();
    ui.expect(IssueRow::id(2)).to_be_visible();

    // When qでpopupを閉じる
    ui.perform(Close);

    // Then そのまま操作を続けられ、popupが閉じてIssueを表示していない画面になる
    ui.expect(IssueSelectPopup).to_be_hidden();
    ui.expect(DetailHeader::any()).to_be_hidden();
}

// Scenario: 取得した画像を置く一時ディレクトリは、起動中だけ作られ、終了すると削除される
#[test]
fn the_temporary_directory_exists_only_while_the_app_runs() {
    // Given 一時ディレクトリの置き場所として、空のディレクトリを使う
    reseed_redmine();
    let temp_root =
        PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("temporary_directory_lifecycle");
    let _ = std::fs::remove_dir_all(&temp_root);
    std::fs::create_dir_all(&temp_root).expect("failed to create the temporary root");

    // When 起動する
    let mut ui = Ui::new(spawn_app_with_temp_root(&temp_root));
    ui.expect(IssueRow::id(2)).to_be_visible();

    // Then 起動中は、プロセスごとの一時ディレクトリが1つある
    let entries = directory_names(&temp_root);
    assert_eq!(entries.len(), 1, "{entries:?}");
    assert!(entries[0].starts_with("redmine-tui-"), "{entries:?}");

    // When popupを閉じ、もう一度qを押して終了する
    ui.perform(Close);
    ui.expect(IssueSelectPopup).to_be_hidden();
    ui.perform(Close);

    // Then アプリが正常終了し、一時ディレクトリは削除されている
    assert!(ui.wait_for_exit());
    assert_eq!(directory_names(&temp_root), Vec::<String>::new());
}

fn directory_names(path: &Path) -> Vec<String> {
    std::fs::read_dir(path)
        .expect("failed to read the temporary root")
        .map(|entry| {
            entry
                .expect("failed to read a directory entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect()
}
