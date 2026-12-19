use reqwest::{Method, StatusCode};
use serde_json::json;

use crate::support::{
    DetailHeader, IssueRow, IssueSelectPopup, Preview, expect, press_keys, redmine_api,
    reseed_redmine, spawn_app,
};

/// popupを開き、Issue一覧を読み込み終えるまで待つ。読み込み前のキー入力は一覧に届かない。
fn open_popup(session: &mut testty::session::PtySession) {
    session.press_key("y").expect("failed to press y");
    expect(session, IssueSelectPopup).to_be_visible();
    expect(session, IssueRow::id(2)).to_be_visible();
}

/// 起動直後のpopupで一覧の2番目のIssue 3を開き、詳細が表示されるまで待つ。
fn open_issue_3(session: &mut testty::session::PtySession) {
    expect(session, IssueRow::id(2)).to_be_visible();
    press_keys(session, &["l", "j", "Enter"]);
    expect(session, IssueSelectPopup).to_be_hidden();
    expect(session, DetailHeader::issue(3)).to_be_visible();
}

// Scenario: Issue一覧で選択を動かすとプレビューが切り替わる
#[test]
fn moving_the_selection_updates_the_preview() {
    // Given Issue 2のdescriptionにプレビュー確認用の文字列がある
    reseed_redmine();
    assert_eq!(
        redmine_api(
            Method::PUT,
            "/issues/2.json",
            Some(json!({"issue": {"description": "second preview marker"}})),
        ),
        StatusCode::NO_CONTENT
    );
    // And Issue一覧で2番目のIssue 3を選び、そのdescriptionがプレビューされている
    let mut session = spawn_app();
    expect(&mut session, IssueRow::id(2)).to_be_visible();
    press_keys(&mut session, &["l", "j"]);
    expect(&mut session, IssueRow::id(3)).to_be_focused();
    expect(&mut session, Preview).to_contain_text("normal text");

    // When 次のIssueを選ぶ
    session.press_key("j").expect("failed to press j");

    // Then Issue 2が選ばれ、そのdescriptionがプレビューされる
    expect(&mut session, IssueRow::id(2)).to_be_focused();
    expect(&mut session, Preview).to_contain_text("second preview marker");
    expect(&mut session, Preview).not_to_contain_text("normal text");
}

// Scenario: Issueを選んでEnterを押すと詳細が開く
#[test]
fn enter_on_the_issue_list_opens_the_issue_detail() {
    // Given Issue選択popupを表示している
    reseed_redmine();
    let mut session = spawn_app();
    expect(&mut session, IssueRow::id(2)).to_be_visible();

    // When 一覧の2番目のIssue 3を開く
    press_keys(&mut session, &["l", "j", "Enter"]);

    // Then popupが閉じ、Issue 3の詳細が表示される
    expect(&mut session, IssueSelectPopup).to_be_hidden();
    expect(&mut session, DetailHeader::issue(3)).to_be_visible();
}

// Scenario: 詳細画面からpopupを開き、qで同じ詳細へ戻る
#[test]
fn y_opens_the_popup_and_q_returns_to_the_same_detail() {
    // Given Issue 3の詳細を表示している
    reseed_redmine();
    let mut session = spawn_app();
    open_issue_3(&mut session);

    // When yでpopupを開く
    // Then Issue選択popupにIssue一覧が表示される
    open_popup(&mut session);

    // When qでpopupを閉じる
    session.press_key("q").expect("failed to press q");

    // Then popupが閉じ、Issue 3の詳細に戻る
    expect(&mut session, IssueSelectPopup).to_be_hidden();
    expect(&mut session, DetailHeader::issue(3)).to_be_visible();
}

// Scenario: popupで別のIssueを選ぶと詳細が切り替わり、同じIssueを選ぶと詳細が保たれる
#[test]
fn selecting_an_issue_in_the_popup_switches_the_detail() {
    // Given Issue 3の詳細を表示している
    reseed_redmine();
    let mut session = spawn_app();
    open_issue_3(&mut session);

    // When popupで表示中のIssue 3の次にあるIssue 2を選ぶ
    open_popup(&mut session);
    press_keys(&mut session, &["j", "Enter"]);

    // Then popupが閉じ、Issue 2の詳細に切り替わる
    expect(&mut session, IssueSelectPopup).to_be_hidden();
    expect(&mut session, DetailHeader::issue(2)).to_be_visible();

    // When popupで最初にフォーカスされている表示中のIssue 2を選び直す
    open_popup(&mut session);
    expect(&mut session, IssueRow::id(2)).to_be_focused();
    press_keys(&mut session, &["Enter"]);

    // Then popupが閉じ、Issue 2の詳細が表示されたままになる
    expect(&mut session, IssueSelectPopup).to_be_hidden();
    expect(&mut session, DetailHeader::issue(2)).to_be_visible();
}

// Scenario: 起動直後のpopupをqで閉じると、Issueを表示していない画面になる
#[test]
fn q_on_the_initial_popup_shows_an_empty_main_screen() {
    // Given 起動直後のIssue選択popupを表示している
    reseed_redmine();
    let mut session = spawn_app();
    expect(&mut session, IssueRow::id(2)).to_be_visible();

    // When qでpopupを閉じる
    session.press_key("q").expect("failed to press q");

    // Then popupが閉じ、Issueの詳細を表示していない画面になる
    expect(&mut session, IssueSelectPopup).to_be_hidden();
    expect(&mut session, DetailHeader::any()).to_be_hidden();
}
