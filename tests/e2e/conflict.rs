use reqwest::{Method, StatusCode};
use serde_json::json;

use crate::support::{
    Activate, Button, Close, ConflictChoice, ConflictRow, DetailHeader, Dismiss, Edit, FakeEditor,
    IssueRow, Journal, Move, Popup, PropertyField, SelectOption, Side, TextField, Ui, UiOperations,
    Upload, custom_field_value, redmine_api, redmine_get_json, reseed_redmine, spawn_app,
    wait_for_redmine,
};

const ISSUE_3_WITH_JOURNALS: &str = "/issues/3.json?include=journals";
const PROPERTY_CONFLICT: &str = "Property conflict";
const JOURNAL_CONFLICT: &str = "Journal conflict";

/// seedのIssue 3のJournal 1。
fn journal_1() -> Journal {
    Journal::by("user1 Fixture", "2026/02/10")
}

fn server_priority_id() -> serde_json::Value {
    redmine_get_json("/issues/2.json")["issue"]["priority"]["id"].clone()
}

fn journal_1_notes(issue: &serde_json::Value) -> Option<String> {
    issue["issue"]["journals"]
        .as_array()?
        .iter()
        .find(|journal| journal["id"] == 1)
        .and_then(|journal| journal["notes"].as_str())
        .map(str::to_string)
}

/// Issue 2（priority: major）の優先度をローカルでminorに変え、サーバー側をcriticalに変える。
fn change_priority_locally_and_on_the_server() -> Ui {
    reseed_redmine();
    let mut ui = spawn_app();
    ui.open_issue_at_startup(IssueRow::id(2), Move::Down);
    ui.focus(PropertyField("Priority"), Move::Down);
    ui.perform(Edit);
    ui.focus(SelectOption("minor"), Move::Down);
    ui.perform(Activate);
    ui.expect(PropertyField("Priority")).to_have_value("minor");
    assert_eq!(
        redmine_api(
            Method::PUT,
            "/issues/2.json",
            Some(json!({"issue": {"priority_id": 3}})),
        ),
        StatusCode::NO_CONTENT
    );
    ui
}

/// Issue競合popupに、優先度の編集前・編集後・サーバーの値が並び、編集後の値が選ばれていることを確かめる。
fn expect_priority_conflict(ui: &mut Ui) {
    ui.expect(Popup(PROPERTY_CONFLICT))
        .to_contain_text("Your edits conflict with the server. Choose which to keep.");
    ui.expect(ConflictRow("Priority"))
        .to_have_value("Priority | major | minor | critical");
    ui.expect(ConflictRow("Priority").choice(Side::Local).selected())
        .to_be_visible();
    ui.expect(Button("Cancel")).to_be_visible();
    ui.expect(Button("Continue")).to_be_visible();
}

/// Issue 3のJournal 1のnotesをローカルで編集し、サーバー側のnotesを変える。
fn change_journal_1_locally_and_on_the_server(editor: &FakeEditor) -> Ui {
    reseed_redmine();
    let mut ui = editor.spawn_app("local notes");
    ui.open_issue_at_startup(IssueRow::id(3), Move::Down);
    ui.focus(journal_1().notes(), Move::Down);
    ui.perform(Edit);
    ui.finish_editing(editor);
    ui.expect(journal_1().notes()).to_have_value("local notes");
    assert_eq!(
        redmine_api(
            Method::PUT,
            "/journals/1.json",
            Some(json!({"journal": {"notes": "server notes"}})),
        ),
        StatusCode::NO_CONTENT
    );
    ui
}

/// Journal競合popupに、ローカルとサーバーのnotesが左右に並び、ローカルのnotesが選ばれていることを確かめる。
fn expect_journal_conflict(ui: &mut Ui) {
    ui.expect(Popup(JOURNAL_CONFLICT))
        .to_contain_text("The journal notes conflict with the server. Choose which to keep.");
    ui.expect(ConflictChoice::journal_notes(Side::Local))
        .to_have_value("local notes");
    ui.expect(ConflictChoice::journal_notes(Side::Remote))
        .to_have_value("server notes");
    ui.expect(ConflictChoice::journal_notes(Side::Local).selected())
        .to_be_visible();
    ui.expect(Button("Continue")).to_be_visible();
    ui.expect(Button("Cancel")).to_be_visible();
}

/// popupが閉じ、ローカルで編集したnotesが詳細に残ることを確かめる。
fn expect_journal_conflict_closed_with_the_local_edit(ui: &mut Ui) {
    ui.expect(Popup(JOURNAL_CONFLICT)).to_be_hidden();
    ui.expect(journal_1().notes()).to_have_value("local notes");
}

// Scenario: Issueの競合で続行すると、ローカルの値がRedmineに反映される
#[test]
fn continuing_an_issue_conflict_uploads_the_local_value() {
    // Given Issue 2の優先度をローカルでminorに、サーバーでcriticalに変えている
    let mut ui = change_priority_locally_and_on_the_server();

    // When uploadする
    ui.perform(Upload);

    // Then Issue競合popupが開く
    expect_priority_conflict(&mut ui);

    // When 編集後の値を選んだまま、表の下の続行ボタンを押す
    ui.focus(Button("Continue"), Move::Down);
    ui.perform(Activate);

    // Then Redmineの優先度がminor（ID 2）になる
    wait_for_redmine("/issues/2.json", "uploading the local priority", |issue| {
        issue["issue"]["priority"]["id"] == 2
    });
}

// Scenario: Issueの競合でキャンセルすると、Redmineは変わらずローカルの編集が残る
#[test]
fn cancelling_an_issue_conflict_keeps_the_local_edit() {
    // Given Issue 2の優先度をローカルでminorに、サーバーでcriticalに変えている
    let mut ui = change_priority_locally_and_on_the_server();

    // When uploadする
    ui.perform(Upload);

    // Then Issue競合popupが開く
    expect_priority_conflict(&mut ui);

    // When 続行ボタンの左にあるキャンセルボタンを押す
    ui.focus(Button("Continue"), Move::Down);
    ui.focus(Button("Cancel"), Move::Left);
    ui.perform(Activate);

    // Then popupが閉じ、ローカルの優先度はminorのまま残る
    ui.expect(Popup(PROPERTY_CONFLICT)).to_be_hidden();
    ui.expect(PropertyField("Priority")).to_have_value("minor");
    // And Redmineの優先度はcritical（ID 3）のまま
    assert_eq!(server_priority_id(), 3);
}

// Scenario: Issueの競合popupはqでもキャンセルできる
#[test]
fn q_cancels_an_issue_conflict() {
    // Given Issue 2の優先度をローカルでminorに、サーバーでcriticalに変えている
    let mut ui = change_priority_locally_and_on_the_server();

    // When uploadする
    ui.perform(Upload);

    // Then Issue競合popupが開く
    expect_priority_conflict(&mut ui);

    // When qでpopupを閉じる
    ui.perform(Close);

    // Then popupが閉じ、ローカルの優先度はminorのまま残る
    ui.expect(Popup(PROPERTY_CONFLICT)).to_be_hidden();
    ui.expect(PropertyField("Priority")).to_have_value("minor");
    // And Redmineの優先度はcritical（ID 3）のまま
    assert_eq!(server_priority_id(), 3);
}

// Scenario: カスタムフィールドの競合は名前と表示用の値で示され、続行するとローカルの値がRedmineに反映される
#[test]
fn continuing_a_custom_field_conflict_uploads_the_local_value() {
    // Given Issue 1のDeadline（2026-01-20）を、ローカルで翌日に、サーバーで2026-02-01に変えている
    reseed_redmine();
    let mut ui = spawn_app();
    ui.open_issue_at_startup(IssueRow::id(1), Move::Down);
    ui.focus(PropertyField("Deadline"), Move::Down);
    ui.perform(Edit);
    ui.focus(TextField("Calendar"), Move::Down);
    ui.perform(Activate);
    ui.step(Move::Right);
    ui.perform(Activate);
    ui.expect(PropertyField("Deadline"))
        .to_have_value("2026/01/21");
    assert_eq!(
        redmine_api(
            Method::PUT,
            "/issues/1.json",
            Some(json!({"issue": {"custom_fields": [{"id": 5, "value": "2026-02-01"}]}})),
        ),
        StatusCode::NO_CONTENT
    );

    // When uploadする
    ui.perform(Upload);

    // Then Issue競合popupに、フィールドの名前と、編集前・編集後・サーバーの日付が並ぶ
    ui.expect(ConflictRow("Deadline"))
        .to_have_value("Deadline | 2026/01/20 | 2026/01/21 | 2026/02/01");
    ui.expect(ConflictRow("Deadline").choice(Side::Local).selected())
        .to_be_visible();

    // When 編集後の値を選んだまま、表の下の続行ボタンを押す
    ui.focus(Button("Continue"), Move::Down);
    ui.perform(Activate);

    // Then RedmineのDeadlineがローカルの値になる
    wait_for_redmine("/issues/1.json", "uploading the local deadline", |issue| {
        custom_field_value(issue, 5) == "2026-01-21"
    });
    // And popupが閉じ、詳細にも保存済みのローカルの値が表示される
    ui.expect(Popup(PROPERTY_CONFLICT)).to_be_hidden();
    ui.expect(DetailHeader::issue(1))
        .not_to_contain_text("*Unsaved");
    ui.expect(PropertyField("Deadline"))
        .to_have_value("2026/01/21");
}

// Scenario: Journalの競合で続行すると、ローカルのnotesがRedmineに反映される
#[test]
fn continuing_a_journal_conflict_uploads_the_local_notes() {
    // Given Issue 3のJournal 1のnotesを、ローカルとサーバーで別々に変えている
    let editor = FakeEditor::new("continue_journal_conflict");
    let mut ui = change_journal_1_locally_and_on_the_server(&editor);

    // When そのJournalでuploadする
    ui.perform(Upload);

    // Then Journal競合popupが開く
    expect_journal_conflict(&mut ui);

    // When ローカルのnotesを選んだまま、notesの下の続行ボタンを押す
    ui.focus(Button("Continue"), Move::Down);
    ui.perform(Activate);

    // Then RedmineのJournal 1のnotesがローカルの内容になる
    wait_for_redmine(
        ISSUE_3_WITH_JOURNALS,
        "uploading the local notes",
        |issue| journal_1_notes(issue).as_deref() == Some("local notes"),
    );
}

// Scenario: Journalの競合popupはqでキャンセルでき、Redmineは変わらない
#[test]
fn q_cancels_a_journal_conflict() {
    // Given Issue 3のJournal 1のnotesを、ローカルとサーバーで別々に変えている
    let editor = FakeEditor::new("q_journal_conflict");
    let mut ui = change_journal_1_locally_and_on_the_server(&editor);

    // When そのJournalでuploadする
    ui.perform(Upload);

    // Then Journal競合popupが開く
    expect_journal_conflict(&mut ui);

    // When qでpopupを閉じる
    ui.perform(Close);

    // Then popupが閉じてローカルの編集が残り、RedmineのJournal 1はサーバーのnotesのまま
    expect_journal_conflict_closed_with_the_local_edit(&mut ui);
    assert_eq!(
        journal_1_notes(&redmine_get_json(ISSUE_3_WITH_JOURNALS)).as_deref(),
        Some("server notes")
    );
}

// Scenario: Journalの競合popupはEscでキャンセルでき、Redmineは変わらない
#[test]
fn esc_cancels_a_journal_conflict() {
    // Given Issue 3のJournal 1のnotesを、ローカルとサーバーで別々に変えている
    let editor = FakeEditor::new("esc_journal_conflict");
    let mut ui = change_journal_1_locally_and_on_the_server(&editor);

    // When そのJournalでuploadする
    ui.perform(Upload);

    // Then Journal競合popupが開く
    expect_journal_conflict(&mut ui);

    // When Escでpopupを閉じる
    ui.perform(Dismiss);

    // Then popupが閉じてローカルの編集が残り、RedmineのJournal 1はサーバーのnotesのまま
    expect_journal_conflict_closed_with_the_local_edit(&mut ui);
    assert_eq!(
        journal_1_notes(&redmine_get_json(ISSUE_3_WITH_JOURNALS)).as_deref(),
        Some("server notes")
    );
}

// Scenario: 続行する前にサーバーのnotesが再び変わると、新しいnotesで競合popupが開き直す
#[test]
fn a_second_server_change_reopens_the_journal_conflict_with_the_new_notes() {
    // Given Issue 3のJournal 1のnotesをローカルとサーバーで別々に変え、uploadしてJournal競合popupを開いている
    let editor = FakeEditor::new("re_journal_conflict");
    let mut ui = change_journal_1_locally_and_on_the_server(&editor);
    ui.perform(Upload);
    expect_journal_conflict(&mut ui);
    // And 競合popupを表示している間に、サーバーのnotesがさらに変わる
    assert_eq!(
        redmine_api(
            Method::PUT,
            "/journals/1.json",
            Some(json!({"journal": {"notes": "newer remote notes"}})),
        ),
        StatusCode::NO_CONTENT
    );

    // When ローカルのnotesを選んだまま続行する
    ui.focus(Button("Continue"), Move::Down);
    ui.perform(Activate);

    // Then 新しいサーバーのnotesで競合popupが開き直す
    ui.expect(ConflictChoice::journal_notes(Side::Remote))
        .to_have_value("newer remote notes");

    // When ローカルのnotesの右にあるサーバーのnotesを選んで続行する
    ui.focus(ConflictChoice::journal_notes(Side::Remote), Move::Right);
    ui.perform(Activate);
    ui.focus(Button("Continue"), Move::Down);
    ui.perform(Activate);

    // Then popupが閉じ、RedmineのJournal 1は新しいサーバーのnotesのまま
    ui.expect(Popup(JOURNAL_CONFLICT)).to_be_hidden();
    assert_eq!(
        journal_1_notes(&redmine_get_json(ISSUE_3_WITH_JOURNALS)).as_deref(),
        Some("newer remote notes")
    );
}
