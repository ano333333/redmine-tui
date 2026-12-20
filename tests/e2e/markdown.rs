use reqwest::{Method, StatusCode};
use serde_json::json;

use crate::support::{
    Activate, AddCommentButton, Body, BodyLine, IssueRow, Journal, Move, Ui, UiOperations,
    redmine_api, redmine_get_json, reseed_redmine, spawn_app,
};

/// Givenで追加したJournalの見出しの行。追加したIssue 4のJournalはこの1件だけである。
fn added_journal() -> Journal {
    Journal::by_user("Redmine Admin")
}

// Scenario: 本文とnotesの段落の中の1つだけの改行は、Redmineと同じく改行として表示される
#[test]
fn a_single_newline_inside_a_paragraph_is_shown_as_a_line_break() {
    // Given Issue 4の本文と、追加したJournalのnotesが、段落の中に1つだけの改行を持つ
    reseed_redmine();
    assert_eq!(
        redmine_api(
            Method::PUT,
            "/issues/4.json",
            Some(json!({
                "issue": {
                    "description": "body first line\nbody second line",
                    "notes": "note first line\nnote second line",
                }
            })),
        ),
        StatusCode::NO_CONTENT
    );
    let mut ui = Ui::new(spawn_app());

    // When Issue 4を開く
    ui.open_issue_at_startup(IssueRow::id(4), Move::Down);

    // Then 本文の改行の前後は、別の行に表示される
    ui.expect(BodyLine("body second line")).to_be_visible();
    ui.expect(BodyLine("body first line"))
        .not_to_contain_text("body second line");

    // When 画面の下に隠れたnotesが見えるよう、末尾のLocal Journal作成ボタンまでcursorを下げる
    ui.focus(AddCommentButton, Move::Down);

    // Then notesの改行の前後も、別の行に表示される
    ui.expect(added_journal().notes())
        .to_have_value("note first line\nnote second line");
    // And RedmineのIssue 4は、本文とnotesに1つだけの改行を持っている
    // Redmineは本文の改行を保存時に`\r\n`へそろえ、notesの改行はそのまま保存する。
    let issue = redmine_get_json("/issues/4.json?include=journals");
    assert_eq!(
        issue["issue"]["description"],
        json!("body first line\r\nbody second line")
    );
    assert_eq!(
        issue["issue"]["journals"][0]["notes"],
        json!("note first line\nnote second line")
    );
}

const COLLAPSE_BODY: &str = "{{collapse(More details)\nhidden body text\n}}\n\n<details open><summary>Open part</summary>\n\nshown text\n\n</details>";

// Scenario: 本文の折りたたみは、見出しの行でEnterを押すと開閉する
#[test]
fn enter_on_a_collapse_summary_in_the_body_toggles_the_collapse() {
    // Given Issue 4の本文が、閉じた{{collapse}}と開いた<details>を持つ
    reseed_redmine();
    assert_eq!(
        redmine_api(
            Method::PUT,
            "/issues/4.json",
            Some(json!({ "issue": { "description": COLLAPSE_BODY } })),
        ),
        StatusCode::NO_CONTENT
    );
    let mut ui = Ui::new(spawn_app());

    // When Issue 4を開く
    ui.open_issue_at_startup(IssueRow::id(4), Move::Down);

    // Then {{collapse}}は見出しだけ、<details open>は見出しと中身が表示される
    ui.expect(BodyLine("▶ More details")).to_be_visible();
    ui.expect(Body).not_to_contain_text("hidden body text");
    ui.expect(BodyLine("▼ Open part")).to_be_visible();
    ui.expect(BodyLine("shown text")).to_be_visible();

    // When {{collapse}}の見出しの行へcursorを移し、Enterを押す
    ui.focus(BodyLine("▶ More details"), Move::Down);
    ui.perform(Activate);

    // Then {{collapse}}が開き、中身が表示される
    ui.expect(BodyLine("▼ More details")).to_be_visible();
    ui.expect(BodyLine("hidden body text")).to_be_visible();

    // When もう一度Enterを押す
    ui.perform(Activate);

    // Then {{collapse}}が閉じ、中身が隠れる
    ui.expect(BodyLine("▶ More details")).to_be_visible();
    ui.expect(Body).not_to_contain_text("hidden body text");
    // And RedmineのIssue 4の本文は、改行が`\r\n`にそろった同じ記法のままである
    let issue = redmine_get_json("/issues/4.json");
    assert_eq!(
        issue["issue"]["description"],
        json!(
            "{{collapse(More details)\r\nhidden body text\r\n}}\r\n\r\n<details open><summary>Open part</summary>\r\n\r\nshown text\r\n\r\n</details>"
        )
    );
}

// Scenario: notesの折りたたみは、見出しの行でEnterを押すと開閉する
#[test]
fn enter_on_a_collapse_summary_in_notes_toggles_the_collapse() {
    // Given Issue 4に、閉じた{{collapse}}をnotesに持つJournalを追加する
    reseed_redmine();
    assert_eq!(
        redmine_api(
            Method::PUT,
            "/issues/4.json",
            Some(json!({
                "issue": { "notes": "{{collapse(Note details)\nhidden note text\n}}" }
            })),
        ),
        StatusCode::NO_CONTENT
    );
    let mut ui = Ui::new(spawn_app());

    // When Issue 4を開く
    ui.open_issue_at_startup(IssueRow::id(4), Move::Down);

    // Then notesの{{collapse}}は見出しの行だけが表示される
    ui.expect(added_journal().notes())
        .to_have_value("▶ Note details");

    // When notesの{{collapse}}の見出しの行へcursorを移し、Enterを押す
    // 閉じた{{collapse}}は見出しの1行だけなので、notesの行はその見出しの行である。
    ui.focus(added_journal().notes(), Move::Down);
    ui.perform(Activate);

    // Then notesの{{collapse}}が開き、中身が表示される
    ui.expect(added_journal().notes())
        .to_contain_text("▼ Note details");
    ui.expect(added_journal().notes())
        .to_contain_text("hidden note text");

    // When もう一度Enterを押す
    ui.perform(Activate);

    // Then notesの{{collapse}}が閉じ、中身が隠れる
    ui.expect(added_journal().notes())
        .to_have_value("▶ Note details");
    // And RedmineのJournalのnotesは、追加した記法のままである
    let issue = redmine_get_json("/issues/4.json?include=journals");
    assert_eq!(
        issue["issue"]["journals"][0]["notes"],
        json!("{{collapse(Note details)\nhidden note text\n}}")
    );
}
