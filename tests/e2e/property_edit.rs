use crate::support::{
    Activate, Button, Edit, IssueRow, Move, Popup, PropertyField, SelectOption, TextField, Toast,
    Ui, UiOperations, Upload, reseed_redmine, spawn_app, wait_for_redmine,
};

/// 選択なしの選択肢。正は `locales/en/main.ftl` の `select-box-none-choice`。
const NONE_CHOICE: &str = "No selection (None)";

/// 起動直後のIssue選択popupから`id`のIssueの詳細を開く。
///
/// 子Issueを持つIssue 3は優先度・開始日・期日・進捗率が子から計算されて編集できないため、それらはIssue 3を親に持つIssue 2で確かめる。
fn open_issue(id: u32) -> Ui {
    reseed_redmine();
    let mut ui = spawn_app();
    ui.open_issue_at_startup(IssueRow::id(id), Move::Down);
    ui
}

// Scenario: trackerのpopupは選択なしを含まず、選んだtrackerに変わる
#[test]
fn tracker_popup_excludes_none_and_changes_the_tracker() {
    // Given Issue 3（tracker: Support）のtracker popupを開いている
    let mut ui = open_issue(3);
    ui.focus(PropertyField("Tracker"), Move::Down);
    ui.perform(Edit);

    // Then popupにtrackerが並び、選択なしは含まれない
    ui.expect(SelectOption("Bug")).to_be_visible();
    ui.expect(SelectOption(NONE_CHOICE)).to_be_hidden();

    // When Supportの1つ上にあるFeatureを選ぶ
    ui.focus(SelectOption("Feature"), Move::Up);
    ui.perform(Activate);

    // Then trackerがFeatureになる
    ui.expect(PropertyField("Tracker")).to_have_value("Feature");
}

// Scenario: priorityのpopupは選択なしを含まず、選んだpriorityに変わる
#[test]
fn priority_popup_excludes_none_and_changes_the_priority() {
    // Given Issue 2（priority: major）のpriority popupを開いている
    let mut ui = open_issue(2);
    ui.focus(PropertyField("Priority"), Move::Down);
    ui.perform(Edit);

    // Then popupにpriorityが並び、選択なしは含まれない
    ui.expect(SelectOption("blocker")).to_be_visible();
    ui.expect(SelectOption(NONE_CHOICE)).to_be_hidden();

    // When majorの次のminorを選ぶ
    ui.focus(SelectOption("minor"), Move::Down);
    ui.perform(Activate);

    // Then priorityがminorになる
    ui.expect(PropertyField("Priority")).to_have_value("minor");
}

// Scenario: 子Issueを持つIssueの優先度は、popupを開かずに編集できない理由を表示する
#[test]
fn priority_of_issue_with_children_shows_notice_without_popup() {
    // Given 子Issueを持つIssue 3（priority: major）の優先度を選んでいる
    let mut ui = open_issue(3);
    ui.focus(PropertyField("Priority"), Move::Down);

    // When 優先度を編集しようとする
    ui.perform(Edit);

    // Then 編集できない理由が表示され、priority popupは開かない
    ui.expect(Toast(
        "Issue #3: Priority is calculated from its subtasks and cannot be edited",
    ))
    .to_be_visible();
    ui.expect(Popup("Priority")).to_be_hidden();
}

// Scenario: projectを移すと、project固有のcategoryが外れる
#[test]
fn project_popup_moves_the_issue_and_clears_the_category() {
    // Given Issue 3（project: Sample Project、category: category1）のproject popupを開いている
    let mut ui = open_issue(3);
    ui.focus(PropertyField("Project"), Move::Down);
    ui.perform(Edit);

    // When Sample Project 2を選ぶ
    ui.focus(SelectOption("Sample Project 2"), Move::Down);
    ui.perform(Activate);

    // Then projectが変わり、categoryが外れる
    ui.expect(PropertyField("Project"))
        .to_have_value("Sample Project 2");
    ui.expect(PropertyField("Category")).to_have_value("-");
}

// Scenario: 予定工数を数値で入力できる
#[test]
fn estimated_hours_popup_changes_the_estimated_hours() {
    // Given Issue 3（予定工数: なし）の予定工数popupを開いている
    // 予定工数は右列で、左列のtrackerと同じ段にある。
    let mut ui = open_issue(3);
    ui.focus(PropertyField("Tracker"), Move::Down);
    ui.focus(PropertyField("Estimate"), Move::Right);
    ui.perform(Edit);

    // When 2.5を入力して確定する
    ui.type_text("2.5");
    ui.perform(Activate);

    // Then 予定工数が2.5 hになる
    ui.expect(PropertyField("Estimate")).to_have_value("2.5 h");
}

// Scenario: categoryのpopupは選択なしを含み、選ぶとcategoryが外れる
#[test]
fn category_popup_includes_none_and_clears_the_category() {
    // Given Issue 3（category: category1）のcategory popupを開いている
    // categoryは右列で、左列のprojectと同じ段にある。
    let mut ui = open_issue(3);
    ui.focus(PropertyField("Project"), Move::Down);
    ui.focus(PropertyField("Category"), Move::Right);
    ui.perform(Edit);

    // Then popupに選択なしとproject 1のcategoryが並ぶ
    ui.expect(SelectOption(NONE_CHOICE)).to_be_visible();
    ui.expect(SelectOption("category2")).to_be_visible();
    ui.expect(SelectOption("p2-category1")).to_be_hidden();

    // When category1の上にある選択なしを選ぶ
    ui.focus(SelectOption(NONE_CHOICE), Move::Up);
    ui.perform(Activate);

    // Then categoryが外れる
    ui.expect(PropertyField("Category")).to_have_value("-");
}

// Scenario: 開始日と期日を日付選択popupのカレンダーで変更できる
#[test]
fn date_picker_changes_the_start_date_and_the_due_date() {
    // Given Issue 2（開始日: 2025/12/09）の開始日popupを開き、カレンダーにfocusしている
    // 開始日は右列で、左列のcreatedと同じ段にある。
    let mut ui = open_issue(2);
    ui.focus(PropertyField("Created"), Move::Down);
    ui.focus(PropertyField("Start date"), Move::Right);
    ui.perform(Edit);
    ui.expect(Popup("Select date")).to_be_visible();
    ui.focus(TextField("Calendar"), Move::Down);

    // When カレンダーの日付選択に入り、翌日へ動いて確定する
    ui.perform(Activate);
    ui.step(Move::Right);
    ui.perform(Activate);

    // Then popupが閉じ、開始日が翌日になる
    ui.expect(Popup("Select date")).to_be_hidden();
    ui.expect(PropertyField("Start date"))
        .to_have_value("2025/12/10");

    // When 期日（2025/12/19）のpopupを開き、カレンダーで翌日を選んで確定する
    ui.focus(PropertyField("Due date"), Move::Down);
    ui.perform(Edit);
    ui.expect(Popup("Select date")).to_be_visible();
    ui.focus(TextField("Calendar"), Move::Down);
    ui.perform(Activate);
    ui.step(Move::Right);
    ui.perform(Activate);

    // Then 期日が翌日になる
    ui.expect(Popup("Select date")).to_be_hidden();
    ui.expect(PropertyField("Due date"))
        .to_have_value("2025/12/20");

    // When uploadする
    ui.perform(Upload);

    // Then Redmineの開始日と期日も翌日になる
    wait_for_redmine(
        "/issues/2.json",
        "uploading the start date and the due date",
        |issue| {
            issue["issue"]["start_date"] == "2025-12-10"
                && issue["issue"]["due_date"] == "2025-12-20"
        },
    );
}

// Scenario: 日付選択popupのクリアで開始日を空にできる
#[test]
fn date_picker_clear_empties_the_start_date() {
    // Given Issue 2（開始日: 2025/12/09）の開始日popupを開き、クリアにfocusしている
    // 開始日は右列で、左列のcreatedと同じ段にある。
    let mut ui = open_issue(2);
    ui.focus(PropertyField("Created"), Move::Down);
    ui.focus(PropertyField("Start date"), Move::Right);
    ui.perform(Edit);
    ui.expect(Popup("Select date")).to_be_visible();
    ui.focus(Button("Clear"), Move::Down);

    // When クリアを押す
    ui.perform(Activate);

    // Then popupが閉じ、開始日が空になる
    ui.expect(Popup("Select date")).to_be_hidden();
    ui.expect(PropertyField("Start date")).to_have_value("-");

    // When uploadする
    ui.perform(Upload);

    // Then Redmineの開始日も空になる
    wait_for_redmine(
        "/issues/2.json",
        "uploading the cleared start date",
        |issue| issue["issue"]["start_date"].is_null(),
    );
}
