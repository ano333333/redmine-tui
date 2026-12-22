use reqwest::{Method, StatusCode};
use serde_json::json;

use crate::support::{
    Activate, AddCommentButton, Button, Delete, FakeEditor, IssueRow, Journal, Move, Popup, Text,
    Toast, Ui, UiOperations, redmine_api, redmine_get_json, reseed_redmine, spawn_app,
    wait_for_redmine,
};

const ISSUE_3_WITH_JOURNALS: &str = "/issues/3.json?include=journals";
const ISSUE_4_WITH_JOURNALS: &str = "/issues/4.json?include=journals";
const JOURNAL_USER: &str = "user1 Fixture";
const DELETE_COMMENT: &str = "Delete comment";
const DISCARD_DRAFT: &str = "Discard draft";

/// seedのIssue 3のJournal 2と3に共通する見出し。
fn journals_2_and_3() -> Journal {
    Journal::by(JOURNAL_USER, "2026/02/16")
}

/// 変更履歴を持たない、seedのIssue 3のJournal 3。
fn journal_3() -> Journal {
    journals_2_and_3().nth(1)
}

fn open_issue_3() -> Ui {
    let mut ui = spawn_app();
    ui.open_issue_at_startup(IssueRow::id(3), Move::Down);
    ui
}

fn put_journal_notes(journal_id: u32, notes: &str) {
    assert_eq!(
        redmine_api(
            Method::PUT,
            &format!("/journals/{journal_id}.json"),
            Some(json!({ "journal": { "notes": notes } })),
        ),
        StatusCode::NO_CONTENT
    );
}

fn find_journal(issue: &serde_json::Value, journal_id: u64) -> Option<&serde_json::Value> {
    issue["issue"]["journals"]
        .as_array()?
        .iter()
        .find(|journal| journal["id"] == journal_id)
}

// Scenario: 変更履歴のないJournalを削除すると、一覧とRedmineから消える
#[test]
fn deleting_a_journal_without_changes_removes_it() {
    // Given Issue 3のJournal 3で削除の確認popupを開いている
    reseed_redmine();
    let mut ui = open_issue_3();
    ui.focus(journal_3().notes(), Move::Down);
    ui.perform(Delete);
    ui.expect(Popup(DELETE_COMMENT))
        .to_contain_text("Delete this comment?");

    // When 削除を確定する
    ui.focus(Button("Delete"), Move::Right);
    ui.perform(Activate);

    // Then RedmineからJournal 3が消え、同じ見出しのJournalは2だけになる
    wait_for_redmine(ISSUE_3_WITH_JOURNALS, "deleting journal 3", |issue| {
        find_journal(issue, 2).is_some() && find_journal(issue, 3).is_none()
    });
    ui.expect(Popup(DELETE_COMMENT)).to_be_hidden();
    ui.expect(journal_3()).to_be_hidden();
    ui.expect(journals_2_and_3()).to_be_visible();
}

// Scenario: 確認popupをそのまま確定すると取り消しになり、Journalは残る
#[test]
fn cancelling_the_deletion_keeps_the_journal() {
    // Given Issue 3のJournal 3で削除の確認popupを開いている
    reseed_redmine();
    let mut ui = open_issue_3();
    ui.focus(journal_3().notes(), Move::Down);
    ui.perform(Delete);
    ui.expect(Button("Cancel")).to_be_focused();

    // When ボタンを移らずに確定する
    ui.perform(Activate);

    // Then popupが閉じ、Journal 3は画面にもRedmineにも残る
    ui.expect(Popup(DELETE_COMMENT)).to_be_hidden();
    ui.expect(journal_3().notes()).to_be_focused();
    assert!(find_journal(&redmine_get_json(ISSUE_3_WITH_JOURNALS), 3).is_some());
}

// Scenario: 変更履歴つきのJournalを削除すると、notesだけが消えて変更履歴は残る
#[test]
fn deleting_a_journal_with_changes_clears_only_its_notes() {
    // Given ステータスの変更を持つJournal 1にnotesを足し、削除の確認popupを開いている
    reseed_redmine();
    put_journal_notes(1, "comment to delete");
    let mut ui = open_issue_3();
    // notesを書き換えたJournalの日付は、書き換えた日に変わる。
    let journal_1 = || Journal::by_user(JOURNAL_USER).nth(0);
    ui.focus(journal_1().notes(), Move::Down);
    ui.expect(journal_1().notes())
        .to_have_value("comment to delete");
    ui.perform(Delete);
    ui.expect(Popup(DELETE_COMMENT))
        .to_contain_text("Delete only the comment? The change history will remain.");

    // When 削除を確定する
    ui.focus(Button("Delete"), Move::Right);
    ui.perform(Activate);

    // Then RedmineのJournal 1はnotesだけが空になり、画面にも変更履歴だけが残る
    wait_for_redmine(ISSUE_3_WITH_JOURNALS, "clearing journal 1", |issue| {
        find_journal(issue, 1).is_some_and(|journal| {
            journal["notes"] == "" && journal["details"][0]["name"] == "status_id"
        })
    });
    ui.expect(Text("comment to delete")).to_be_hidden();
    ui.expect(journal_1().changes()).to_contain_text("Status");
}

// Scenario: サーバーでnotesが変わっていたJournalは削除されず、変更後のnotesが表示される
#[test]
fn deletion_is_aborted_when_the_notes_changed_on_the_server() {
    // Given Issue 3を開いた後、Redmine上でJournal 3のnotesが書き換えられている
    reseed_redmine();
    let mut ui = open_issue_3();
    ui.focus(journal_3().notes(), Move::Down);
    put_journal_notes(3, "server text");

    // When Journal 3を削除する
    ui.perform(Delete);
    ui.focus(Button("Delete"), Move::Right);
    ui.perform(Activate);

    // Then 削除しなかったことが通知され、書き換えられたnotesが画面にもRedmineにも残る
    ui.expect(Toast(
        "Journal #3 was changed on the server, so it was not deleted",
    ))
    .to_be_visible();
    ui.expect(Text("server text")).to_be_visible();
    let issue = redmine_get_json(ISSUE_3_WITH_JOURNALS);
    assert_eq!(
        find_journal(&issue, 3).map(|journal| &journal["notes"]),
        Some(&json!("server text"))
    );
}

// Scenario: 未投稿の下書きを破棄すると、投稿されずに一覧から消える
#[test]
fn discarding_the_draft_removes_it_without_posting() {
    // Given JournalのないIssue 4に下書きを作り、破棄の確認popupを開いている
    reseed_redmine();
    let editor = FakeEditor::new("discard_draft");
    let mut ui = editor.spawn_app("draft to discard");
    ui.open_issue_at_startup(IssueRow::id(4), Move::Down);
    ui.focus(AddCommentButton, Move::Down);
    ui.perform(Activate);
    ui.finish_editing(&editor);
    ui.focus(Journal::local().notes(), Move::Up);
    ui.perform(Delete);
    ui.expect(Popup(DISCARD_DRAFT))
        .to_contain_text("Discard this draft?");

    // When 破棄を確定する
    ui.focus(Button("Discard"), Move::Right);
    ui.perform(Activate);

    // Then 下書きが消えて作成ボタンへfocusが移り、RedmineのIssue 4にはJournalがない
    ui.expect(Journal::local()).to_be_hidden();
    ui.expect(AddCommentButton).to_be_focused();
    assert_eq!(
        redmine_get_json(ISSUE_4_WITH_JOURNALS)["issue"]["journals"],
        json!([])
    );
}
