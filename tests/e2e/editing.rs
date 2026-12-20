use crate::support::{
    Activate, AddCommentButton, Body, BodyLine, Edit, FakeEditor, IssueRow, Journal, Move, Ui,
    UiOperations, reseed_redmine,
};

/// `editor` が書き込む文字列を `edited_text` にして起動し、`id` のIssueの詳細を開く。
fn open_issue_with_editor(editor: &FakeEditor, edited_text: &str, id: u32) -> Ui {
    reseed_redmine();
    let mut ui = editor.spawn_app(edited_text);
    ui.open_issue_at_startup(IssueRow::id(id), Move::Down);
    ui
}

// Scenario: 本文をeditorで編集すると、詳細に編集後の本文が表示される
#[test]
fn editing_the_issue_body_shows_the_edited_body() {
    // Given Issue 3の本文にfocusしている
    let editor = FakeEditor::new("edit_body");
    let mut ui = open_issue_with_editor(&editor, "edited body marker", 3);
    ui.focus(Body, Move::Down);

    // When eでeditorを開き、本文を書き換える
    ui.perform(Edit);
    let initial_text = ui.finish_editing(&editor);

    // Then editorには元の本文が渡され、詳細に編集後の本文が表示される
    // seedのIssue 3の本文は見出しで始まり、添付ファイルの画像で終わるMarkdownである。
    assert!(initial_text.starts_with("### h3"));
    assert!(initial_text.ends_with("![](sample.png)"));
    ui.expect(BodyLine("edited body marker")).to_be_visible();
}

// Scenario: Remote Journalのnotesをeditorで編集すると、編集後のnotesが表示される
#[test]
fn editing_remote_journal_notes_shows_the_edited_notes() {
    // Given Issue 3のJournal 1（notesは空）のnotesにfocusしている
    let editor = FakeEditor::new("edit_remote_journal");
    let mut ui = open_issue_with_editor(&editor, "edited journal notes", 3);
    let first_journal = || Journal::by("user1 Fixture", "2026/02/10");
    ui.focus(first_journal().notes(), Move::Down);

    // When eでeditorを開き、notesを書き換える
    ui.perform(Edit);
    let initial_text = ui.finish_editing(&editor);

    // Then editorには空のnotesが渡され、編集後のnotesが表示される
    assert_eq!(initial_text, "");
    ui.expect(first_journal().notes())
        .to_have_value("edited journal notes");
}

// Scenario: Local Journalを作成してnotesを書き、もう一度editorで開ける
#[test]
fn creating_a_local_journal_opens_the_editor_and_keeps_the_notes() {
    // Given 子IssueもJournalもないIssue 4のLocal Journal作成ボタンにfocusしている
    let editor = FakeEditor::new("create_local_journal");
    let mut ui = open_issue_with_editor(&editor, "local journal notes", 4);
    ui.focus(AddCommentButton, Move::Down);

    // When Enterでボタンを押す
    ui.perform(Activate);
    let initial_text = ui.finish_editing(&editor);

    // Then 空のnotesでeditorが開き、書いたnotesがLocal Journalとして表示される
    assert_eq!(initial_text, "");
    ui.expect(Journal::local().notes())
        .to_have_value("local journal notes");

    // When 作成ボタンの上にある、作成したLocal Journalのnotesをeで開き直す
    ui.focus(Journal::local().notes(), Move::Up);
    ui.perform(Edit);
    let initial_text = ui.finish_editing(&editor);

    // Then editorには保存済みのnotesが渡される
    assert_eq!(initial_text, "local journal notes");
}
