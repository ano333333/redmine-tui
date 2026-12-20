use reqwest::{Method, StatusCode};
use serde_json::json;

use crate::support::{
    open_issue_from_initial_popup, press_keys, redmine_api, redmine_get_json, reseed_redmine,
    spawn_app, wait_for_text,
};

/// Issue 4の詳細の先頭から、最後の行（追加したJournalのnotes）までのcursor移動の回数より多い回数。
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
