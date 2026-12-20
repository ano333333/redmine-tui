use crate::support::{
    Activate, AddCommentButton, Body, DetailHeader, Edit, FakeEditor, IssueRow, Journal, Move,
    PropertyField, SelectOption, Toast, Ui, UiOperations, Upload, redmine_api, reseed_redmine,
    spawn_app, wait_for_redmine,
};

const ISSUE_3_WITH_JOURNALS: &str = "/issues/3.json?include=journals";
const ISSUE_4_WITH_JOURNALS: &str = "/issues/4.json?include=journals";
const JOURNAL_USER: &str = "user1 Fixture";

/// seedのIssue 3のJournal 1。
fn journal_1() -> Journal {
    Journal::by(JOURNAL_USER, "2026/02/10")
}

/// seedのIssue 3のJournal 3。Journal 2と同じ見出しなので、並んだうちの2つ目で選ぶ。
fn journal_3() -> Journal {
    Journal::by(JOURNAL_USER, "2026/02/16").nth(1)
}

/// 起動直後のIssue選択popupから`id`のIssueの詳細を開く。
fn open_issue(id: u32) -> Ui {
    reseed_redmine();
    let mut ui = Ui::new(spawn_app());
    ui.open_issue_at_startup(IssueRow::id(id), Move::Down);
    ui
}

/// `editor` が書き込む文字列を `edited_text` にして起動し、`id` のIssueの詳細を開く。
fn open_issue_with_editor(editor: &FakeEditor, edited_text: &str, id: u32) -> Ui {
    reseed_redmine();
    let mut ui = Ui::new(editor.spawn_app(edited_text));
    ui.open_issue_at_startup(IssueRow::id(id), Move::Down);
    ui
}

/// Issue 2（priority: major）の優先度を、majorの次のminorに変える。
fn change_priority_to_minor(ui: &mut Ui) {
    ui.focus(PropertyField("Priority"), Move::Down);
    ui.perform(Edit);
    ui.focus(SelectOption("minor"), Move::Down);
    ui.perform(Activate);
    ui.expect(PropertyField("Priority")).to_have_value("minor");
}

/// Issue 3のJournal 3のnotesをeditorで書き換えた後、Redmine上でJournal 3を削除する。
///
/// detailを持たないJournalはnotesを空にすると削除される。
fn edit_journal_3_deleted_on_the_server(ui: &mut Ui, editor: &FakeEditor) {
    ui.focus(journal_3().notes(), Move::Down);
    ui.perform(Edit);
    ui.finish_editing(editor);
    assert_eq!(
        redmine_api(
            reqwest::Method::PUT,
            "/journals/3.json",
            Some(serde_json::json!({ "journal": { "notes": "" } })),
        ),
        reqwest::StatusCode::NO_CONTENT
    );
}

fn journal_notes(issue: &serde_json::Value, journal_id: u64) -> Option<String> {
    issue["issue"]["journals"]
        .as_array()?
        .iter()
        .find(|journal| journal["id"] == journal_id)
        .and_then(|journal| journal["notes"].as_str())
        .map(str::to_string)
}

// Scenario: 編集したIssueをctrl+sでuploadすると、Redmineに反映される
#[test]
fn ctrl_s_uploads_the_edited_issue() {
    // Given Issue 2（priority: major）の優先度をminorに変えている
    // 子Issueを持つIssue 3の優先度は子から計算され、Redmineが更新を無視するため、Issue 2を使う。
    let mut ui = open_issue(2);
    change_priority_to_minor(&mut ui);

    // When journal一覧の外でuploadする
    ui.perform(Upload);

    // Then RedmineのIssue 2の優先度がminor（ID 2）になる
    wait_for_redmine("/issues/2.json", "uploading the priority", |issue| {
        issue["issue"]["priority"]["id"] == 2
    });
}

// Scenario: Issueのuploadに失敗すると、失敗を知らせるtoastが表示される
#[test]
fn issue_upload_failure_shows_a_toast() {
    // Given Issue 2の優先度をminorに変えている
    let mut ui = open_issue(2);
    change_priority_to_minor(&mut ui);
    // And 編集後に、Issue 2がRedmineから削除されている
    assert_eq!(
        redmine_api(reqwest::Method::DELETE, "/issues/2.json", None),
        reqwest::StatusCode::NO_CONTENT
    );

    // When journal一覧の外でuploadする
    ui.perform(Upload);

    // Then 保存前の取得が404で失敗し、Issue 2の保存に失敗したtoastが表示される
    ui.expect(Toast("Failed to save issue #2")).to_be_visible();
}

// Scenario: 編集したRemote Journalのnotesをctrl+sでuploadすると、Redmineに反映される
#[test]
fn ctrl_s_uploads_the_edited_remote_journal_notes() {
    // Given Issue 3のJournal 1のnotesを編集している
    let editor = FakeEditor::new("upload_remote_journal");
    let mut ui = open_issue_with_editor(&editor, "uploaded journal notes", 3);
    ui.focus(journal_1().notes(), Move::Down);
    ui.perform(Edit);
    ui.finish_editing(&editor);
    ui.expect(journal_1().notes())
        .to_have_value("uploaded journal notes");

    // When そのJournalでuploadする
    ui.perform(Upload);

    // Then RedmineのJournal 1のnotesが編集後の内容になる
    wait_for_redmine(ISSUE_3_WITH_JOURNALS, "uploading journal 1", |issue| {
        journal_notes(issue, 1).as_deref() == Some("uploaded journal notes")
    });
}

// Scenario: Local Journalをctrl+sでuploadすると、Redmineに新しいJournalとして作成される
#[test]
fn ctrl_s_uploads_the_local_journal_as_a_new_journal() {
    // Given 子IssueもJournalもないIssue 4にLocal Journalを作成してnotesを書いている
    let editor = FakeEditor::new("upload_local_journal");
    let mut ui = open_issue_with_editor(&editor, "uploaded local notes", 4);
    ui.focus(AddCommentButton, Move::Down);
    ui.perform(Activate);
    ui.finish_editing(&editor);
    ui.expect(Journal::local().notes())
        .to_have_value("uploaded local notes");

    // When 作成ボタンの上にあるLocal Journalのnotesでuploadする
    ui.focus(Journal::local().notes(), Move::Up);
    ui.perform(Upload);

    // Then RedmineのIssue 4に、seedのJournal 1〜4に続くJournal 5として作成される
    wait_for_redmine(
        ISSUE_4_WITH_JOURNALS,
        "uploading the local journal",
        |issue| journal_notes(issue, 5).as_deref() == Some("uploaded local notes"),
    );
}

// Scenario: サーバーから消えた編集中のJournalは退避され、ctrl+sで新しいJournalとして投稿される
#[test]
fn ctrl_s_posts_an_evacuated_journal_as_a_new_journal() {
    // Given Issue 3のJournal 3のnotesを編集した後、Redmine上でJournal 3が削除されている
    let editor = FakeEditor::new("post_evacuated_journal");
    let mut ui = open_issue_with_editor(&editor, "rescued notes", 3);
    edit_journal_3_deleted_on_the_server(&mut ui, &editor);

    // When Local Journalを投稿して取得結果を取り込み、退避された項目でuploadする
    ui.focus(AddCommentButton, Move::Down);
    ui.perform(Activate);
    ui.finish_editing(&editor);
    ui.focus(Journal::local().notes(), Move::Up);
    ui.perform(Upload);
    // Local Journalが消えると、同じ位置にある退避の項目へfocusが移る。
    ui.expect(Journal::local()).to_contain_text("(deleted #3)");
    ui.expect(Journal::local().notes()).to_be_focused();
    ui.perform(Upload);

    // Then seedのJournal 1〜4に続き、Local JournalがJournal 5、退避したnotesがJournal 6として作成される
    wait_for_redmine(
        ISSUE_3_WITH_JOURNALS,
        "posting the evacuated journal",
        |issue| {
            journal_notes(issue, 3).is_none()
                && journal_notes(issue, 6).as_deref() == Some("rescued notes")
        },
    );
}

// Scenario: 保存しようとしたJournalがサーバーで削除されていると、送信せずに退避される
#[test]
fn saving_a_journal_deleted_on_the_server_evacuates_it_without_posting() {
    // Given Issue 3のJournal 3のnotesを編集した後、Redmine上でJournal 3が削除されている
    let editor = FakeEditor::new("evacuate_saved_journal");
    let mut ui = open_issue_with_editor(&editor, "rescued notes", 3);
    edit_journal_3_deleted_on_the_server(&mut ui, &editor);

    // When そのJournalでuploadする
    // notesが短くなり見出しが画面の上に隠れるため、1つ上のJournalへ移ってから、見出しの見えた編集済みのJournal 3へ戻る。
    ui.step(Move::Up);
    ui.focus(
        Journal::by(JOURNAL_USER, "2026/02/16")
            .with_status("(edited)")
            .notes(),
        Move::Down,
    );
    ui.perform(Upload);

    // Then 編集したnotesが退避の項目として表示され、RedmineにはseedのJournal 1と2だけが残る
    ui.expect(Journal::local()).to_contain_text("(deleted #3)");
    wait_for_redmine(
        ISSUE_3_WITH_JOURNALS,
        "keeping the deleted journal unposted",
        |issue| issue["issue"]["journals"].as_array().map(Vec::len) == Some(2),
    );
}

// Scenario: 編集中のJournalがサーバーで書き換えられていても、Issueの保存は続き、Journalの編集は送られずに残る
#[test]
fn issue_upload_continues_and_keeps_an_edited_journal_changed_on_the_server() {
    // Given Issue 3のJournal 1のnotesと本文を編集した後、Redmine上でJournal 1のnotesが書き換えられている
    let editor = FakeEditor::new("issue_upload_with_journal_conflict");
    let mut ui = open_issue_with_editor(&editor, "local text", 3);
    ui.focus(journal_1().notes(), Move::Down);
    ui.perform(Edit);
    ui.finish_editing(&editor);
    ui.expect(journal_1()).to_contain_text("(edited)");
    ui.focus(Body, Move::Up);
    ui.perform(Edit);
    ui.finish_editing(&editor);
    // 本文の最終行から編集すると、短くなった本文が画面の上に隠れるため、見出しの未保存の印で確かめる。
    ui.expect(DetailHeader::issue(3))
        .to_contain_text("*Unsaved");
    assert_eq!(
        redmine_api(
            reqwest::Method::PUT,
            "/journals/1.json",
            Some(serde_json::json!({ "journal": { "notes": "server text" } })),
        ),
        reqwest::StatusCode::NO_CONTENT
    );

    // When 本文でuploadしてIssueを保存する
    ui.perform(Upload);

    // Then 本文は保存され、Journal 1はサーバーの値のまま、画面では編集中として残る
    wait_for_redmine(ISSUE_3_WITH_JOURNALS, "uploading the issue body", |issue| {
        issue["issue"]["description"] == "local text"
            && journal_notes(issue, 1).as_deref() == Some("server text")
    });
    // サーバーで書き換えたJournal 1の見出しの日付は、書き換えた日に変わる。
    ui.expect(Journal::by_user(JOURNAL_USER).with_status("(edited)"))
        .to_be_visible();
}
