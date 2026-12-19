use testty::session::PtySession;

use crate::support::{
    Activate, Edit, IssueRow, Move, Popup, PropertyField, SelectOption, Toast, Ui, UiOperations,
    open_issue_from_initial_popup, press_keys, property_value, reseed_redmine, spawn_app,
    wait_until,
};

/// 選択なしの選択肢。正は `locales/en/main.ftl` の `select-box-none-choice`。
const NONE_CHOICE: &str = "No selection (None)";

/// 起動直後のIssue選択popupから`id`のIssueの詳細を開く。
///
/// 子Issueを持つIssue 3は優先度・開始日・期日・進捗率が子から計算されて編集できないため、それらはIssue 3を親に持つIssue 2で確かめる。
fn open_issue(id: u32) -> Ui {
    reseed_redmine();
    let mut ui = Ui::new(spawn_app());
    ui.expect(IssueRow::id(2)).to_be_visible();
    ui.step(Move::Right);
    ui.open_issue(IssueRow::id(id), Move::Down);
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

// 以下は日付選択のテストだけが使う。日付選択のLocatorを入れるときに移す。

/// 詳細画面のproperty行。左列が0〜7行、右列が8〜14行で、右列へは同じ段の左列からlで移る。
const RIGHT_COLUMN_FIRST_LINE: usize = 8;
const START_DATE_LINE: usize = 9;

/// 初期popupの`position`番目のIssueの詳細を開き、`line`のpropertyでeを押す。
///
/// 最初のjでheaderからpropertyへ移り、以降のjで1行ずつ下がる。親Issueを持つIssueでは、
/// 最初のjでheaderの親の行へ移るため、1回多く押す。
fn press_e_on_property(position: usize, has_parent: bool, line: usize) -> PtySession {
    reseed_redmine();
    let mut session = spawn_app();
    open_issue_from_initial_popup(&mut session, position);
    let (row, move_right) = if line < RIGHT_COLUMN_FIRST_LINE {
        (line, false)
    } else {
        (line - RIGHT_COLUMN_FIRST_LINE, true)
    };
    let presses = row + 1 + usize::from(has_parent);
    for _ in 0..presses {
        session.press_key("j").expect("failed to press j");
    }
    if move_right {
        session.press_key("l").expect("failed to press l");
    }
    session.press_key("e").expect("failed to press e");
    session
}

/// 子Issueを持たず、Issue 3を親に持つIssue 2で`line`のpropertyの編集popupを開く。
///
/// 子Issueを持つIssueの優先度・開始日・期日・進捗率は子から計算され、編集できないため、Issue 2を使う。
fn open_property_popup_of_issue_2(line: usize) -> PtySession {
    press_e_on_property(2, true, line)
}

fn wait_for_property(session: &mut PtySession, label: &str, expected: &str) {
    wait_until(session, &format!("{label} becoming {expected}"), |frame| {
        frame.lines().any(|line| line.contains(label)) && property_value(frame, label) == expected
    });
}

// Scenario: 開始日と期日を日付選択popupで変更できる
#[test]
fn date_picker_changes_the_start_date_and_the_due_date() {
    // Given Issue 2（開始日: 2025/12/09）の開始日popupを開いている
    let mut session = open_property_popup_of_issue_2(START_DATE_LINE);

    // When カレンダーで翌日を選び、入力欄で確定する
    // Tabで年・月・日の欄を越えてカレンダーボタンへ移り、Enterでカレンダーを開く。
    // lで1日進めてEnterで入力欄へ反映し、kで年の欄へ戻ってEnterで確定する。
    let pick_next_day = ["Tab", "Tab", "Tab", "Enter", "l", "Enter", "k", "Enter"];
    press_keys(&mut session, &pick_next_day);

    // Then 開始日が翌日になる
    wait_for_property(&mut session, "Start date", "2025/12/10");

    // When 期日（2025/12/19）のpopupを開き、翌日を選ぶ
    press_keys(&mut session, &["j", "e"]);
    press_keys(&mut session, &pick_next_day);

    // Then 期日が翌日になる
    wait_for_property(&mut session, "Due date", "2025/12/20");
}
