use reqwest::{Method, StatusCode};
use serde_json::json;

use crate::support::{
    open_issue_from_initial_popup, press_keys, property_value, redmine_api, redmine_get_json,
    reseed_redmine, spawn_app, wait_for_text,
};

// Scenario: Issueの取得に失敗すると理由を表示し、rで再試行できる
#[test]
fn issue_fetch_failure_shows_the_reason_and_r_retries() {
    // Given Issue選択popupにIssue 2が表示されている
    reseed_redmine();
    let mut session = spawn_app();
    wait_for_text(&mut session, "issue2");
    // And 一覧の取得後に、Issue 2がRedmineから削除されている
    assert_eq!(
        redmine_api(Method::DELETE, "/issues/2.json", None),
        StatusCode::NO_CONTENT
    );

    // When 一覧の2番目にあるIssue 2を開く
    // 一覧はID降順（4, 3, 2, 1）で並び、lでIssue一覧へ移ってjで3番目を選ぶ。
    press_keys(&mut session, &["l", "j", "j", "Enter"]);

    // Then 404による取得失敗が表示される
    wait_for_text(&mut session, "404");

    // When Issue 2を復元してからrを押す
    reseed_redmine();
    session.press_key("r").expect("failed to press r");

    // Then Issue 2の詳細が表示される
    let frame = wait_for_text(&mut session, "Feature");
    assert!(frame.contains("issue2"));
    assert!(!frame.contains("404"));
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
    let mut session = spawn_app();

    // When 一覧の4番目にあるIssue 1を開く
    open_issue_from_initial_popup(&mut session, 3);

    // Then カスタムフィールドの値が、定義とマスターデータで解釈して表示される
    let frame = wait_for_text(&mut session, "Reviewers");
    assert_eq!(
        property_value(&frame, "Reviewers"),
        "user1 Fixture, user2 Fixture"
    );
    assert_eq!(property_value(&frame, "Release"), "v2.0.0");
    assert_eq!(property_value(&frame, "Approved"), "Yes");
    assert_eq!(property_value(&frame, "Component"), "Backend");
    assert_eq!(property_value(&frame, "Deadline"), "2026/01/20");
    // And textのフィールドは、最初の行の末尾を`…`にして表示される
    assert_eq!(property_value(&frame, "Memo"), "first line…");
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
