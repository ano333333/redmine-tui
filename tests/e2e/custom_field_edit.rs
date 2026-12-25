use crate::support::{
    Activate, Button, DetailHeader, Edit, FakeEditor, IssueRow, Move, Popup, PropertyField,
    SelectOption, Toast, Ui, UiOperations, Upload, custom_field_value, redmine_get_json,
    reseed_redmine, spawn_app, wait_for_redmine,
};

const ISSUE_1: &str = "/issues/1.json";
const ISSUE_3: &str = "/issues/3.json";
const SEVERITY: u64 = 3;
const DEADLINE: u64 = 5;
const STORY_POINTS: u64 = 8;
const MEMO: u64 = 9;
const PLATFORM: u64 = 12;

/// カスタムフィールドのすべてに値を持つIssue 1の詳細を開く。
fn open_issue_1() -> Ui {
    reseed_redmine();
    let mut ui = spawn_app();
    ui.open_issue_at_startup(IssueRow::id(1), Move::Down);
    ui
}

/// uploadが終わり、詳細に未保存の印がなくなるのを待つ。
fn expect_saved(ui: &mut Ui, id: u32) {
    ui.expect(DetailHeader::issue(id))
        .not_to_contain_text("*Unsaved");
}

// Scenario: listのカスタムフィールドを選択popupで変え、保存できる
#[test]
fn select_popup_changes_a_list_custom_field() {
    // Given Issue 1のSeverity（High）の選択popupを開いている
    let mut ui = open_issue_1();
    ui.focus(PropertyField("Severity"), Move::Down);
    ui.perform(Edit);
    ui.expect(Popup("Severity")).to_be_visible();

    // When Highの1つ上にあるMediumを選ぶ
    ui.focus(SelectOption("Medium"), Move::Up);
    ui.perform(Activate);

    // Then popupが閉じ、SeverityがMediumになる
    ui.expect(Popup("Severity")).to_be_hidden();
    ui.expect(PropertyField("Severity")).to_have_value("Medium");

    // When uploadする
    ui.perform(Upload);

    // Then RedmineのSeverityもMediumになり、保存後の詳細にも表示される
    wait_for_redmine(ISSUE_1, "uploading the severity", |issue| {
        custom_field_value(issue, SEVERITY) == "Medium"
    });
    expect_saved(&mut ui, 1);
    ui.expect(PropertyField("Severity")).to_have_value("Medium");
}

// Scenario: intのカスタムフィールドを数値popupで変え、保存できる
#[test]
fn number_popup_changes_an_int_custom_field() {
    // Given Issue 1のStory points（5）の数値popupを開いている
    // Story pointsは右列で、左列のSeverityと同じ段にある。
    let mut ui = open_issue_1();
    ui.focus(PropertyField("Severity"), Move::Down);
    ui.focus(PropertyField("Story points"), Move::Right);
    ui.perform(Edit);
    ui.expect(Popup("Story points")).to_be_visible();

    // When 今の値の後ろに3を入力して確定する
    ui.type_text("3");
    ui.perform(Activate);

    // Then popupが閉じ、Story pointsが53になる
    ui.expect(Popup("Story points")).to_be_hidden();
    ui.expect(PropertyField("Story points")).to_have_value("53");

    // When uploadする
    ui.perform(Upload);

    // Then RedmineのStory pointsも53になり、保存後の詳細にも表示される
    wait_for_redmine(ISSUE_1, "uploading the story points", |issue| {
        custom_field_value(issue, STORY_POINTS) == "53"
    });
    expect_saved(&mut ui, 1);
    ui.expect(PropertyField("Story points")).to_have_value("53");
}

// Scenario: dateのカスタムフィールドを日付選択popupのクリアで空にし、保存できる
#[test]
fn date_picker_clear_empties_a_date_custom_field() {
    // Given Issue 1のDeadline（2026/01/20）の日付選択popupを開き、クリアにfocusしている
    let mut ui = open_issue_1();
    ui.focus(PropertyField("Deadline"), Move::Down);
    ui.perform(Edit);
    ui.expect(Popup("Select date")).to_be_visible();
    ui.focus(Button("Clear"), Move::Down);

    // When クリアを押す
    ui.perform(Activate);

    // Then popupが閉じ、Deadlineが空になる
    ui.expect(Popup("Select date")).to_be_hidden();
    ui.expect(PropertyField("Deadline")).to_have_value("-");

    // When uploadする
    ui.perform(Upload);

    // Then RedmineのDeadlineも空になり、保存後の詳細にも空で表示される
    wait_for_redmine(ISSUE_1, "uploading the cleared deadline", |issue| {
        custom_field_value(issue, DEADLINE) == ""
    });
    expect_saved(&mut ui, 1);
    ui.expect(PropertyField("Deadline")).to_have_value("-");
}

// Scenario: textのカスタムフィールドをeditorで書き換え、保存できる
#[test]
fn editor_changes_a_text_custom_field() {
    // Given Issue 1のMemoにfocusしている
    // Memoは右列で、左列のLabelsと同じ段にある。
    reseed_redmine();
    let editor = FakeEditor::new("edit_text_custom_field");
    let mut ui = editor.spawn_app("edited line\nnext line\n");
    ui.open_issue_at_startup(IssueRow::id(1), Move::Down);
    ui.focus(PropertyField("Labels"), Move::Down);
    ui.focus(PropertyField("Memo"), Move::Right);

    // When eでeditorを開き、末尾が改行で終わる2行に書き換える
    ui.perform(Edit);
    let initial_text = ui.finish_editing(&editor);

    // Then editorには元の値が渡され、詳細には編集後の値の最初の行が表示される
    assert_eq!(initial_text, "first line\nsecond line");
    ui.expect(PropertyField("Memo"))
        .to_have_value("edited line…");

    // When uploadする
    ui.perform(Upload);

    // Then RedmineのMemoは末尾の改行を除いた2行になり、保存後の詳細にも表示される
    wait_for_redmine(ISSUE_1, "uploading the memo", |issue| {
        custom_field_value(issue, MEMO) == "edited line\nnext line"
    });
    expect_saved(&mut ui, 1);
    ui.expect(PropertyField("Memo"))
        .to_have_value("edited line…");
}

// Scenario: 必須のカスタムフィールドを空にしようとすると、必須であることを知らせて元の値を保つ
#[test]
fn clearing_a_required_custom_field_shows_a_notice_and_keeps_the_value() {
    // Given Issue 3の必須のPlatform（linux）にfocusしている
    // Platformは右列の最下段で、左列のDeadlineと同じ段にある。
    reseed_redmine();
    let editor = FakeEditor::new("clear_required_custom_field");
    let mut ui = editor.spawn_app("");
    ui.open_issue_at_startup(IssueRow::id(3), Move::Down);
    ui.focus(PropertyField("Deadline"), Move::Down);
    ui.focus(PropertyField("Platform"), Move::Right);

    // When eでeditorを開き、値を空にする
    ui.perform(Edit);
    assert_eq!(ui.finish_editing(&editor), "linux");

    // Then 必須であることが通知され、Platformは元の値のままで、未保存の変更も残らない
    ui.expect(Toast("Platform is required and cannot be empty"))
        .to_be_visible();
    ui.expect(PropertyField("Platform")).to_have_value("linux");
    expect_saved(&mut ui, 3);
    // And RedmineのPlatformも元の値のまま
    assert_eq!(
        custom_field_value(&redmine_get_json(ISSUE_3), PLATFORM),
        "linux"
    );
}
