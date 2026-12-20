use reqwest::{Method, StatusCode};
use serde_json::json;

use crate::support::{
    open_issue_from_initial_popup, press_keys, redmine_api, redmine_get_json, reseed_redmine,
    spawn_app, wait_for_text, wait_until,
};

/// Issue 4の詳細の先頭から、最後の行（Local Journalの作成ボタン）までのcursor移動の回数より多い回数。
const J_PRESSES_TO_LAST_JOURNAL: usize = 40;

/// `text`を含む行を返す。
fn line_containing<'a>(frame: &'a str, text: &str) -> &'a str {
    frame
        .lines()
        .find(|line| line.contains(text))
        .unwrap_or_else(|| panic!("{text:?} is not displayed\nterminal frame:\n{frame}"))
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
    let mut session = spawn_app();

    // When 一覧の1番目にあるIssue 4を開く
    open_issue_from_initial_popup(&mut session, 0);

    // Then 本文の改行の前後は、別の行に表示される
    let frame = wait_for_text(&mut session, "body second line");
    assert!(!line_containing(&frame, "body first line").contains("body second line"));

    // When 末尾のJournalまでcursorを下げる
    press_keys(&mut session, &["j"; J_PRESSES_TO_LAST_JOURNAL]);

    // Then notesの改行の前後も、別の行に表示される
    let frame = wait_for_text(&mut session, "note second line");
    assert!(!line_containing(&frame, "note first line").contains("note second line"));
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

// Issue 4の詳細で本文の先頭の行へ移るjの回数。画面の文字列からはcursorの行を判別できないため、
// editing.rsと同じく数えた回数を使う。Issue 4は親Issueを持つため、親の行とpropertyの左列8行を越えた
// 10回目で本文の先頭に入る。
const J_PRESSES_TO_ISSUE_4_BODY: usize = 10;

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
    let mut session = spawn_app();

    // When 一覧の1番目にあるIssue 4を開く
    open_issue_from_initial_popup(&mut session, 0);

    // Then {{collapse}}は見出しだけ、<details open>は見出しと中身が表示される
    let frame = wait_for_text(&mut session, "▶ More details");
    assert!(!frame.contains("hidden body text"));
    assert!(frame.contains("▼ Open part"));
    assert!(frame.contains("shown text"));

    // When {{collapse}}の見出しの行へcursorを移し、Enterを押す
    press_keys(&mut session, &["j"; J_PRESSES_TO_ISSUE_4_BODY]);
    press_keys(&mut session, &["Enter"]);

    // Then {{collapse}}が開き、中身が表示される
    let frame = wait_for_text(&mut session, "▼ More details");
    assert!(frame.contains("hidden body text"));

    // When もう一度Enterを押す
    press_keys(&mut session, &["Enter"]);

    // Then {{collapse}}が閉じ、中身が隠れる
    wait_until(&mut session, "closing the collapse in the body", |frame| {
        frame.contains("▶ More details") && !frame.contains("hidden body text")
    });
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
    let mut session = spawn_app();

    // When Issue 4を開き、notesの{{collapse}}の見出しの行へcursorを移してEnterを押す
    // cursorは末尾のLocal Journal作成ボタンで止まり、その1つ上がnotesの最後の行になる。
    // 閉じた{{collapse}}は見出しの1行だけなので、その行が見出しの行である。
    open_issue_from_initial_popup(&mut session, 0);
    let frame = wait_for_text(&mut session, "▶ Note details");
    assert!(!frame.contains("hidden note text"));
    press_keys(&mut session, &["j"; J_PRESSES_TO_LAST_JOURNAL]);
    press_keys(&mut session, &["k", "Enter"]);

    // Then notesの{{collapse}}が開き、中身が表示される
    let frame = wait_for_text(&mut session, "▼ Note details");
    assert!(frame.contains("hidden note text"));

    // When もう一度Enterを押す
    press_keys(&mut session, &["Enter"]);

    // Then notesの{{collapse}}が閉じ、中身が隠れる
    wait_until(&mut session, "closing the collapse in notes", |frame| {
        frame.contains("▶ Note details") && !frame.contains("hidden note text")
    });
    // And RedmineのJournalのnotesは、追加した記法のままである
    let issue = redmine_get_json("/issues/4.json?include=journals");
    assert_eq!(
        issue["issue"]["journals"][0]["notes"],
        json!("{{collapse(Note details)\nhidden note text\n}}")
    );
}
