use std::path::PathBuf;

use crate::support::{
    Activate, AddRow, AttachmentRow, BodyLine, IssueRow, Move, Popup, Section, TextField, Toast,
    Ui, UiOperations, redmine_get_json, reseed_redmine, spawn_app, wait_for_redmine,
};

/// Issue 3の詳細を開き、添付ファイルの追加行へ移る。
fn focus_add_attachment_row_of_issue_3() -> Ui {
    reseed_redmine();
    let mut ui = Ui::new(spawn_app());
    ui.open_issue_at_startup(IssueRow::id(3), Move::Down);
    ui.focus(AddRow("Attachments"), Move::Down);
    ui
}

/// 追加行のEnterで開いたpopupに、送る名前と読み込むパスを入力して確定する。
fn attach(ui: &mut Ui, filename: &str, path: &str) {
    ui.perform(Activate);
    ui.expect(Popup("Attach file")).to_be_visible();
    ui.expect(TextField("File name")).to_be_focused();
    ui.type_text(filename);
    ui.focus(TextField("File path"), Move::NextField);
    ui.type_text(path);
    ui.perform(Activate);
}

// Scenario: 添付ファイルの追加行でファイル名とパスを入力すると、Redmineに添付され一覧に表示される
#[test]
fn adding_a_local_file_attaches_it_to_the_issue() {
    // Given 添付するローカルファイルがあり、Issue 3の添付ファイルの追加行にfocusしている
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("add_attachment");
    std::fs::create_dir_all(&dir).expect("failed to create the attachment directory");
    let source = dir.join("source.txt");
    std::fs::write(&source, "attached by e2e").expect("failed to write the attachment");
    let mut ui = focus_add_attachment_row_of_issue_3();
    // 本文の最後でseedの添付画像を参照している。画像表示を有効にしていないため、代わりの文字で表示される。
    ui.expect(BodyLine("[img] sample.png")).to_be_visible();

    // When Enterで開いたpopupに、送る名前と読み込むパスを入力して確定する
    attach(&mut ui, "e2e-note.txt", &source.display().to_string());

    // Then RedmineのIssue 3に入力した名前で添付され、確認の取得後に一覧へ表示される
    wait_for_redmine(
        "/issues/3.json?include=attachments",
        "attaching the local file",
        |issue| {
            issue["issue"]["attachments"]
                .as_array()
                .is_some_and(|attachments| {
                    attachments.iter().any(|attachment| {
                        attachment["filename"] == "e2e-note.txt" && attachment["filesize"] == 15
                    })
                })
        },
    );
    // seedのIssue 3は添付ファイル1件を持つため、追加後は2件になる。
    ui.expect(AttachmentRow("e2e-note.txt")).to_be_visible();
    ui.expect(Section("Attachments"))
        .to_have_value("Attachments 2");
}

// Scenario: Redmineの既定の上限（5120 KB）を超えるファイルは、読み込まずに追加を中止する
#[test]
fn adding_a_file_over_the_upload_limit_is_rejected_before_sending() {
    // Given 上限を1バイト超えるローカルファイルがあり、Issue 3の添付ファイルの追加行にfocusしている
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("add_large_attachment");
    std::fs::create_dir_all(&dir).expect("failed to create the attachment directory");
    let source = dir.join("large.bin");
    std::fs::write(&source, vec![0_u8; 5120 * 1024 + 1]).expect("failed to write the attachment");
    let mut ui = focus_add_attachment_row_of_issue_3();

    // When popupにファイル名とパスを入力して確定する
    attach(&mut ui, "large.bin", &source.display().to_string());

    // Then 読み込めなかったことが通知され、RedmineのIssue 3にはseedの添付ファイルしかない
    ui.expect(Toast("Could not read the file to attach to issue #3"))
        .to_be_visible();
    let issue = redmine_get_json("/issues/3.json?include=attachments");
    let filenames: Vec<_> = issue["issue"]["attachments"]
        .as_array()
        .expect("attachments should be an array")
        .iter()
        .map(|attachment| attachment["filename"].clone())
        .collect();
    assert_eq!(filenames, vec![serde_json::json!("sample.png")]);
}
