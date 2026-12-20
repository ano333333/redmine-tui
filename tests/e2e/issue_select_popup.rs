use reqwest::{Method, StatusCode};
use serde_json::json;

use crate::support::{
    Activate, Close, DetailHeader, IssueRow, IssueSelectPopup, Move, OpenIssueSelect, Preview,
    PropertyField, Ui, UiOperations, redmine_api, reseed_redmine, spawn_app,
};

/// Issue 3のtracker名。Issue 2とは違う。
const ISSUE_3_TRACKER: &str = "Support";
/// Issue 2のtracker名。Issue 3とは違う。
const ISSUE_2_TRACKER: &str = "Feature";

/// popupを開き、Issue一覧を読み込み終えるまで待つ。読み込み前のキー入力は一覧に届かない。
fn open_popup(ui: &mut Ui) {
    ui.perform(OpenIssueSelect);
    ui.expect(IssueSelectPopup).to_be_visible();
    ui.expect(IssueRow::id(2)).to_be_visible();
}

/// 起動直後のpopupでIssue列へ移り、Issue 3を開いて詳細が表示されるまで待つ。
fn open_issue_3(ui: &mut Ui) {
    ui.expect(IssueRow::id(2)).to_be_visible();
    ui.step(Move::Right);
    ui.open_issue(IssueRow::id(3), Move::Down);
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
    // And Issue一覧でIssue 3を選び、そのdescriptionがプレビューされている
    let mut ui = spawn_app();
    ui.expect(IssueRow::id(2)).to_be_visible();
    ui.step(Move::Right);
    ui.focus(IssueRow::id(3), Move::Down);
    ui.expect(Preview).to_contain_text("normal text");

    // When 1つ下のIssueを選ぶ
    ui.step(Move::Down);

    // Then Issue 2が選ばれ、そのdescriptionがプレビューされる
    ui.expect(IssueRow::id(2)).to_be_focused();
    ui.expect(Preview).to_contain_text("second preview marker");
    ui.expect(Preview).not_to_contain_text("normal text");
}

// Scenario: Issueを選んでEnterを押すと詳細が開く
#[test]
fn enter_on_the_issue_list_opens_the_issue_detail() {
    // Given Issue選択popupのIssue列でIssue 3を選んでいる
    reseed_redmine();
    let mut ui = spawn_app();
    ui.expect(IssueRow::id(2)).to_be_visible();
    ui.step(Move::Right);
    ui.focus(IssueRow::id(3), Move::Down);

    // When 選んだIssueを開く
    ui.perform(Activate);

    // Then popupが閉じ、Issue 3の詳細が表示される
    ui.expect(IssueSelectPopup).to_be_hidden();
    ui.expect(DetailHeader::issue(3)).to_be_visible();
    ui.expect(PropertyField("Tracker"))
        .to_have_value(ISSUE_3_TRACKER);
}

// Scenario: 詳細画面からpopupを開き、qで同じ詳細へ戻る
#[test]
fn y_opens_the_popup_and_q_returns_to_the_same_detail() {
    // Given Issue 3の詳細を表示している
    reseed_redmine();
    let mut ui = spawn_app();
    open_issue_3(&mut ui);

    // When yでpopupを開く
    // Then Issue選択popupにIssue一覧が表示される
    open_popup(&mut ui);

    // When qでpopupを閉じる
    ui.perform(Close);

    // Then popupが閉じ、Issue 3の詳細に戻る
    ui.expect(IssueSelectPopup).to_be_hidden();
    ui.expect(DetailHeader::issue(3)).to_be_visible();
    ui.expect(PropertyField("Tracker"))
        .to_have_value(ISSUE_3_TRACKER);
}

// Scenario: popupで別のIssueを選ぶと詳細が切り替わり、同じIssueを選ぶと詳細が保たれる
#[test]
fn selecting_an_issue_in_the_popup_switches_the_detail() {
    // Given Issue 3の詳細を表示している
    reseed_redmine();
    let mut ui = spawn_app();
    open_issue_3(&mut ui);

    // When popupで表示中のIssue 3の次にあるIssue 2を選ぶ
    open_popup(&mut ui);
    ui.step(Move::Down);
    ui.perform(Activate);

    // Then popupが閉じ、Issue 2の詳細に切り替わる
    ui.expect(IssueSelectPopup).to_be_hidden();
    ui.expect(DetailHeader::issue(2)).to_be_visible();
    ui.expect(PropertyField("Tracker"))
        .to_have_value(ISSUE_2_TRACKER);

    // When popupで最初にフォーカスされている表示中のIssue 2を選び直す
    open_popup(&mut ui);
    ui.expect(IssueRow::id(2)).to_be_focused();
    ui.perform(Activate);

    // Then popupが閉じ、Issue 2の詳細が表示されたままになる
    ui.expect(IssueSelectPopup).to_be_hidden();
    ui.expect(DetailHeader::issue(2)).to_be_visible();
    ui.expect(PropertyField("Tracker"))
        .to_have_value(ISSUE_2_TRACKER);
}

// Scenario: 起動直後のpopupをqで閉じると、Issueを表示していない画面になる
#[test]
fn q_on_the_initial_popup_shows_an_empty_main_screen() {
    // Given 起動直後のIssue選択popupを表示している
    reseed_redmine();
    let mut ui = spawn_app();
    ui.expect(IssueRow::id(2)).to_be_visible();

    // When qでpopupを閉じる
    ui.perform(Close);

    // Then popupが閉じ、Issueの詳細を表示していない画面になる
    ui.expect(IssueSelectPopup).to_be_hidden();
    ui.expect(DetailHeader::any()).to_be_hidden();
}
