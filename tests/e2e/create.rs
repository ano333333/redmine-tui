use crate::support::{
    Activate, AddRow, DetailHeader, Edit, FakeEditor, IssueRow, Move, NewIssue, ProjectRow, Toast,
    Ui, UiOperations, Upload, redmine_get_json, reseed_redmine, spawn_app, wait_for_redmine,
};

// Scenario: Issue選択popupからIssueを新規作成すると、作成したIssueの詳細が開く
#[test]
fn creating_an_issue_from_the_issue_select_popup_opens_the_created_issue() {
    // Given Issue選択popupでSample Projectにフォーカスしている
    reseed_redmine();
    let editor = FakeEditor::new("create_issue");
    let mut ui = Ui::new(editor.spawn_app("e2e created issue"));
    ui.expect(IssueRow::id(2)).to_be_visible();
    ui.expect(ProjectRow("Sample Project")).to_be_focused();

    // When 新規作成を開き、題名の行でeditorを開いて入力し、作成する
    ui.perform(NewIssue);
    ui.expect(DetailHeader::draft()).to_be_visible();
    ui.perform(Edit);
    assert_eq!(ui.finish_editing(&editor), "");
    ui.perform(Upload);

    // Then 新規作成画面が閉じて作成したIssueの詳細が開き、RedmineにIssueが作られている
    ui.expect(DetailHeader::draft()).to_be_hidden();
    ui.expect(DetailHeader::any())
        .to_contain_text("e2e created issue");
    let issues = redmine_get_json("/issues.json?project_id=1&status_id=*");
    assert!(
        issues["issues"]
            .as_array()
            .expect("issues should be an array")
            .iter()
            .any(|issue| issue["subject"] == "e2e created issue"),
        "the created issue is not in Redmine: {issues:#}"
    );
}

// Scenario: 子一覧の追加行から子Issueを新規作成すると、親Issueの子として作られる
#[test]
fn creating_a_child_from_the_children_list_creates_it_under_the_parent() {
    // Given Issue 4の詳細で子Issueの追加行にフォーカスしている
    reseed_redmine();
    let editor = FakeEditor::new("create_child_issue");
    let mut ui = Ui::new(editor.spawn_app("e2e created child"));
    ui.open_issue_at_startup(IssueRow::id(4), Move::Down);
    ui.focus(AddRow("Subtasks"), Move::Down);

    // When 追加行で子の新規作成を開き、題名の行でeditorを開いて入力し、作成する
    ui.perform(Activate);
    ui.expect(DetailHeader::draft()).to_be_visible();
    ui.perform(Edit);
    ui.finish_editing(&editor);
    ui.perform(Upload);

    // Then 作成した子の詳細が開き、RedmineではIssue 4の子になっている
    ui.expect(DetailHeader::draft()).to_be_hidden();
    ui.expect(DetailHeader::any())
        .to_contain_text("e2e created child");
    wait_for_redmine(
        "/issues/4.json?include=children",
        "creating the child under issue 4",
        |issue| {
            issue["issue"]["children"]
                .as_array()
                .is_some_and(|children| {
                    children
                        .iter()
                        .any(|child| child["subject"] == "e2e created child")
                })
        },
    );
}

// Scenario: 題名のない下書きは作成せず、題名が必要なことを知らせる
#[test]
fn creating_a_draft_without_subject_tells_that_the_subject_is_required() {
    // Given Issue選択popupから新規作成を開いている
    reseed_redmine();
    let mut ui = Ui::new(spawn_app());
    ui.expect(IssueRow::id(2)).to_be_visible();
    ui.perform(NewIssue);
    ui.expect(DetailHeader::draft()).to_be_visible();

    // When 題名を入力せずに作成する
    ui.perform(Upload);

    // Then 題名が必要なことが通知され、新規作成画面のままである
    ui.expect(Toast("Enter a subject before creating the issue"))
        .to_be_visible();
    ui.expect(DetailHeader::draft()).to_be_visible();
}
