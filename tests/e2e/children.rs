use crate::support::{
    Activate, ChildRow, DetailHeader, IssueRow, Move, ParentRow, Ui, UiOperations, reseed_redmine,
    spawn_app,
};

// Scenario: 子一覧は直下の子を表示し、孫以下の件数を添え、詳細を開いていない子は未取得と表示する
#[test]
fn the_children_list_shows_direct_children_with_their_descendant_counts() {
    // Given seedでは、Issue 3の子であるIssue 1の下に孫のIssue 4がある
    reseed_redmine();
    let mut ui = Ui::new(spawn_app());

    // When Issue 3を開き、子一覧の先頭のIssue 1まで移る
    ui.open_issue_at_startup(IssueRow::id(3), Move::Down);
    ui.focus(ChildRow::id(1), Move::Down);

    // Then Issue 1の行に孫の件数と未取得の表示が添えられ、孫自身の行はない
    ui.expect(ChildRow::id(1)).to_contain_text("issue1 (+1)");
    ui.expect(ChildRow::id(1)).to_contain_text("No data");
    ui.expect(ChildRow::id(4)).to_be_hidden();
}

// Scenario: 子一覧でフォーカス中の子をEnterで開く
#[test]
fn enter_on_a_child_opens_that_child_issue() {
    // Given seedでは、Issue 3の子であるIssue 1の下に孫のIssue 4がある
    reseed_redmine();
    let mut ui = Ui::new(spawn_app());

    // When Issue 3を開き、子一覧のIssue 1でEnterを押す
    ui.open_issue_at_startup(IssueRow::id(3), Move::Down);
    ui.focus(ChildRow::id(1), Move::Down);
    ui.perform(Activate);

    // Then Issue 1の詳細が開き、その子一覧にIssue 4が出る
    ui.expect(DetailHeader::issue(1)).to_be_visible();
    ui.expect(ChildRow::id(4)).to_be_visible();
}

// Scenario: 親Issueを読み込んでいなくても題名の下に親Issueの題名を表示し、Enterで親Issueを開く
#[test]
fn the_header_shows_the_parent_issue_by_fetching_it_and_enter_opens_it() {
    // Given seedでは、Issue 1の親がIssue 3である
    reseed_redmine();
    let mut ui = Ui::new(spawn_app());

    // When Issue 3を開かずに、Issue 1を開く
    ui.open_issue_at_startup(IssueRow::id(1), Move::Down);

    // Then 題名の下に、取得したIssue 3の題名が出る。seedのIssue 3の題名は「issue1(長…)」で始まる
    ui.expect(ParentRow).to_contain_text("Parent #3 issue1(長");

    // When 親の行へ移り、Enterを押す
    ui.focus(ParentRow, Move::Down);
    ui.perform(Activate);

    // Then 先頭のIDバッジがIssue 3になり、Issue 3の詳細が開く
    ui.expect(DetailHeader::issue(3))
        .to_contain_text("issue1(長");
}
