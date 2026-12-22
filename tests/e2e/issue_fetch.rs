use reqwest::{Method, StatusCode};
use serde_json::json;

use crate::support::{
    Activate, DetailHeader, IssueRow, Journal, Move, PropertyField, Retry, Text, UiOperations,
    redmine_api, redmine_get_json, reseed_redmine, spawn_app,
};

fn journal_details(issue: &serde_json::Value, journal_id: u64) -> serde_json::Value {
    issue["issue"]["journals"]
        .as_array()
        .and_then(|journals| journals.iter().find(|journal| journal["id"] == journal_id))
        .map(|journal| journal["details"].clone())
        .unwrap_or_else(|| panic!("journal {journal_id} is missing\n{issue:#}"))
}

// Scenario: Issueの取得に失敗すると理由を表示し、rで再試行できる
#[test]
fn issue_fetch_failure_shows_the_reason_and_r_retries() {
    // Given Issue選択popupにIssue 2が表示されている
    reseed_redmine();
    let mut ui = spawn_app();
    ui.expect(IssueRow::id(2)).to_be_visible();
    // And 一覧の取得後に、Issue 2がRedmineから削除されている
    assert_eq!(
        redmine_api(Method::DELETE, "/issues/2.json", None),
        StatusCode::NO_CONTENT
    );

    // When Issue一覧へ移り、一覧でIssue 3の次にあるIssue 2を開く
    ui.step(Move::Right);
    ui.focus(IssueRow::id(2), Move::Down);
    ui.perform(Activate);

    // Then 404による取得失敗が表示される
    ui.expect(Text("returned 404")).to_be_visible();

    // When Issue 2を復元してから再試行する
    reseed_redmine();
    ui.perform(Retry);

    // Then Issue 2の詳細が表示される
    ui.expect(DetailHeader::issue(2)).to_contain_text("issue2");
    ui.expect(PropertyField("Tracker")).to_have_value("Feature");
    ui.expect(Text("returned 404")).to_be_hidden();
}

fn custom_field_value(issue: &serde_json::Value, custom_field_id: u64) -> serde_json::Value {
    issue["issue"]["custom_fields"]
        .as_array()
        .and_then(|fields| fields.iter().find(|field| field["id"] == custom_field_id))
        .map(|field| field["value"].clone())
        .unwrap_or_else(|| panic!("custom field {custom_field_id} is missing\n{issue:#}"))
}

// Scenario: Issueを開くと、カスタムフィールドの名前と値を表示する
#[test]
fn issue_detail_shows_custom_fields() {
    // Given 起動直後のIssue選択popupが表示されている
    reseed_redmine();
    let mut ui = spawn_app();

    // When Issue 1を開く
    ui.open_issue_at_startup(IssueRow::id(1), Move::Down);

    // Then カスタムフィールドの値が、定義とマスターデータで解釈して表示される
    ui.expect(PropertyField("Reviewers"))
        .to_have_value("user1 Fixture, user2 Fixture");
    ui.expect(PropertyField("Release")).to_have_value("v2.0.0");
    ui.expect(PropertyField("Approved")).to_have_value("Yes");
    ui.expect(PropertyField("Component"))
        .to_have_value("Backend");
    ui.expect(PropertyField("Deadline"))
        .to_have_value("2026/01/20");
    // And textのフィールドは、最初の行の末尾を`…`にして表示される
    ui.expect(PropertyField("Memo"))
        .to_have_value("first line…");
    // And RedmineのIssue 1は、画面で確かめたフィールドに同じ値を持っている
    let issue = redmine_get_json("/issues/1.json");
    assert_eq!(custom_field_value(&issue, 1), json!(["1001", "1002"]));
    assert_eq!(custom_field_value(&issue, 2), json!("2"));
    assert_eq!(custom_field_value(&issue, 6), json!("1"));
    assert_eq!(custom_field_value(&issue, 7), json!("2"));
    assert_eq!(custom_field_value(&issue, 5), json!("2026-01-20"));
    assert_eq!(
        custom_field_value(&issue, 9),
        json!("first line\nsecond line")
    );
}

// Scenario: Propertyの下端から下へ進むと、カスタムフィールドを1件ずつフォーカスできる
#[test]
fn custom_fields_are_focused_one_at_a_time_below_the_properties() {
    // Given Issue 1の詳細で、Propertyの左列の最下行がフォーカスされている
    reseed_redmine();
    let mut ui = spawn_app();
    ui.open_issue_at_startup(IssueRow::id(1), Move::Down);
    ui.focus(PropertyField("Assignee"), Move::Down);

    // When 下へ1歩ずつ進む
    // Then カスタムフィールドの左列が、上から1件ずつフォーカスされる
    ui.step(Move::Down);
    ui.expect(PropertyField("Reviewers")).to_be_focused();
    ui.step(Move::Down);
    ui.expect(PropertyField("Release")).to_be_focused();
    ui.step(Move::Down);
    ui.expect(PropertyField("Severity")).to_be_focused();
    ui.step(Move::Down);
    ui.expect(PropertyField("Labels")).to_be_focused();
    ui.step(Move::Down);
    ui.expect(PropertyField("Deadline")).to_be_focused();

    // When 右へ1歩進み、上へ1歩ずつ戻る
    // Then 右列が、下から1件ずつフォーカスされる
    ui.step(Move::Right);
    ui.expect(PropertyField("Build")).to_be_focused();
    ui.step(Move::Up);
    ui.expect(PropertyField("Memo")).to_be_focused();
    ui.step(Move::Up);
    ui.expect(PropertyField("Story points")).to_be_focused();
    ui.step(Move::Up);
    ui.expect(PropertyField("Component")).to_be_focused();
    ui.step(Move::Up);
    ui.expect(PropertyField("Approved")).to_be_focused();
    // And RedmineのIssue 1は、カスタムフィールドを画面の左列、右列の順に持っている
    let issue = redmine_get_json("/issues/1.json");
    let names: Vec<_> = issue["issue"]["custom_fields"]
        .as_array()
        .expect("Issue 1 has custom fields")
        .iter()
        .map(|field| field["name"].clone())
        .collect();
    assert_eq!(
        json!(names),
        json!([
            "Reviewers",
            "Release",
            "Severity",
            "Labels",
            "Deadline",
            "Approved",
            "Component",
            "Story points",
            "Memo",
            "Build",
        ])
    );
}

// Scenario: Issueを開くと、履歴にカスタムフィールドの変更を表示する
#[test]
fn issue_history_shows_custom_field_changes() {
    // Given 起動直後のIssue選択popupが表示されている
    reseed_redmine();
    let mut ui = spawn_app();
    let journal_4 = || Journal::by("user1 Fixture", "2026/01/03");

    // When Issue 1を開き、末尾の履歴であるJournal 4のnotesまでcursorを下げる
    ui.open_issue_at_startup(IssueRow::id(1), Move::Down);
    ui.focus(journal_4().notes(), Move::Down);

    // Then 単一値のフィールドの変更は、属性の変更と同じ文言で表示される
    ui.expect(journal_4().changes())
        .to_contain_text("Severity changed from Medium to High");
    // And multipleのフィールドは、値ごとの追加と削除として表示される
    ui.expect(journal_4().changes())
        .to_contain_text("Labels api added");
    ui.expect(journal_4().changes())
        .to_contain_text("Labels docs deleted");
    // And RedmineのJournal 4は、画面に表示した変更をカスタムフィールドの変更として持っている
    let issue = redmine_get_json("/issues/1.json?include=journals");
    assert_eq!(
        journal_details(&issue, 4),
        json!([
            { "property": "cf", "name": "3", "old_value": "Medium", "new_value": "High" },
            { "property": "cf", "name": "4", "old_value": null, "new_value": "api" },
            { "property": "cf", "name": "4", "old_value": "docs", "new_value": null },
        ])
    );
}
