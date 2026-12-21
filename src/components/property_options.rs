//! 選択popupの候補と初期位置を組み立てる。現在値が候補になければ先頭を指す。

use crate::stores::Store;
use crate::vos::{
    CategoryId, EntityIdValue, IssueId, IssueStatusId, PriorityId, ProjectId, TargetVersionId,
    TrackerId, UserId,
};

fn build_select_options(
    mut entries: Vec<(u32, String)>,
    current_id: Option<u32>,
    sorted: bool,
) -> (Vec<(u32, String)>, usize) {
    if sorted {
        entries.sort_by_key(|(id, _)| *id);
    }
    let focused_index = current_id
        .and_then(|current_id| entries.iter().position(|(id, _)| *id == current_id))
        .unwrap_or(0);
    (entries, focused_index)
}

// FIXME: workflowで許可された遷移先に絞っていない。Redmineは許可されないstatus_idをエラーなしで
// 無視するため、ローカルでは変更済みに見えてしまう。
pub fn build_issue_status_options(
    store: &Store,
    current: Option<IssueStatusId>,
) -> (Vec<(u32, String)>, usize) {
    let issue_statuses = store
        .get_issue_statuses()
        .iter()
        .map(|(id, status)| (id.get(), status.name.clone()))
        .collect::<Vec<_>>();
    build_select_options(issue_statuses, current.map(|id| id.get()), false)
}

// FIXME: projectで有効なtrackerに絞っていない。Redmineは使えないtracker_idをエラーなしで
// 無視するため、ローカルでは変更済みに見えてしまう。
pub fn build_tracker_options(
    store: &Store,
    current: Option<TrackerId>,
) -> (Vec<(u32, String)>, usize) {
    let trackers = store
        .get_trackers()
        .iter()
        .map(|(id, tracker)| (id.get(), tracker.name.clone()))
        .collect::<Vec<_>>();
    build_select_options(trackers, current.map(|id| id.get()), true)
}

// FIXME: add_issues権限のあるprojectに絞っていない。Redmineは移動できないproject_idを
// エラーなしで無視するため、ローカルでは変更済みに見えてしまう。
pub fn build_project_options(store: &Store, issue_id: IssueId) -> (Vec<(u32, String)>, usize) {
    let current_project_id = store.get_issue(issue_id).0.project_id();
    let projects = store
        .get_projects()
        .iter()
        .map(|(id, project)| (id.get(), project.name.clone()))
        .collect::<Vec<_>>();
    build_select_options(projects, Some(current_project_id.get()), true)
}

pub fn build_priority_options(
    store: &Store,
    current: Option<PriorityId>,
) -> (Vec<(u32, String)>, usize) {
    let priorities = store
        .get_priorities()
        .iter()
        .map(|(id, priority)| (id.get(), priority.name.clone()))
        .collect::<Vec<_>>();
    build_select_options(priorities, current.map(|id| id.get()), true)
}

// FIXME: projectのassignableなmemberに絞っていない。Redmineはmember以外のassigned_to_idを
// 422で拒否する。
pub fn build_assigned_to_options(
    store: &Store,
    current: Option<UserId>,
) -> (Vec<(u32, String)>, usize) {
    let users = store
        .get_users()
        .iter()
        .map(|(id, user)| (id.get(), user.name.clone()))
        .collect::<Vec<_>>();
    build_select_options(users, current.map(|id| id.get()), true)
}

pub fn build_target_version_options(
    store: &Store,
    project_id: ProjectId,
    current: Option<TargetVersionId>,
) -> (Vec<(u32, String)>, usize) {
    let target_versions = store
        .get_target_versions(project_id)
        .into_iter()
        .map(|target_version| (target_version.id.get(), target_version.name.clone()))
        .collect::<Vec<_>>();
    build_select_options(target_versions, current.map(|id| id.get()), true)
}

pub fn build_done_ratio_options(current: Option<u16>) -> (Vec<(u32, String)>, usize) {
    let done_ratios = (0..=100)
        .step_by(10)
        .map(|ratio| (ratio, ratio.to_string()))
        .collect::<Vec<_>>();
    build_select_options(done_ratios, current.map(u32::from), false)
}

pub fn build_category_options(
    store: &Store,
    project_id: ProjectId,
    current: Option<CategoryId>,
) -> (Vec<(u32, String)>, usize) {
    let categories = store
        .get_categories(project_id)
        .into_iter()
        .map(|category| (category.id.get(), category.name.clone()))
        .collect::<Vec<_>>();
    build_select_options(categories, current.map(|id| id.get()), true)
}

/// id順に並べ、既定の作業分類、なければ先頭を初期位置にする。0件なら初期位置は`None`。
pub fn build_time_entity_activity_options(store: &Store) -> (Vec<(u32, String)>, Option<usize>) {
    let activities = store.get_time_entity_activities();
    let default_id = activities
        .values()
        .find(|activity| activity.is_default)
        .map(|activity| activity.id.get());
    let entries = activities
        .iter()
        .map(|(id, activity)| (id.get(), activity.name.clone()))
        .collect::<Vec<_>>();
    let (entries, focused_index) = build_select_options(entries, default_id, true);
    let focused_index = (!entries.is_empty()).then_some(focused_index);
    (entries, focused_index)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entities::{Category, TargetVersion, TimeEntityActivity};
    use crate::stores::{Action, Dispatcher};
    use crate::test_support::{dispatch_sample_masters, sample_issue_aggregate};
    use crate::vos::TimeEntityActivityId;

    fn loaded_dispatcher() -> Dispatcher {
        let mut dispatcher = Dispatcher::new();
        dispatch_sample_masters(&mut dispatcher);
        let mut issue = sample_issue_aggregate(3, "issue", 3.into(), Some(1001), None, None, 0);
        issue.tracker_id = TrackerId::new(3);
        for action in crate::test_support::fetch_issue_actions(issue) {
            dispatcher.dispatch(action);
        }
        while dispatcher.pending_action_count() > 0 {
            dispatcher.consume_action();
        }
        dispatcher
    }

    #[test]
    fn issue_status_options_are_not_sorted_and_focus_the_first_item() {
        let dispatcher = loaded_dispatcher();

        let (mut items, focused_index) = build_issue_status_options(dispatcher.store(), None);

        assert_eq!(focused_index, 0);
        items.sort_by_key(|(id, _)| *id);
        assert_eq!(
            items,
            vec![
                (1, "新規(new)".to_string()),
                (2, "割り当て(assigned)".to_string()),
                (3, "進行中(accepted)".to_string()),
                (4, "レビュー(review)".to_string()),
                (5, "完了(closed)".to_string()),
                (6, "改修確認待ち".to_string()),
            ]
        );
    }

    #[test]
    fn tracker_options_are_sorted_and_focus_the_current_tracker() {
        let dispatcher = loaded_dispatcher();

        let (items, focused_index) =
            build_tracker_options(dispatcher.store(), Some(TrackerId::new(3)));

        assert_eq!(
            items,
            vec![
                (1, "Bug".to_string()),
                (2, "Feature".to_string()),
                (3, "Support".to_string()),
            ]
        );
        assert_eq!(focused_index, 2);
    }

    #[test]
    fn tracker_options_focus_the_first_item_without_a_current_tracker() {
        let dispatcher = loaded_dispatcher();

        let (_, focused_index) = build_tracker_options(dispatcher.store(), None);

        assert_eq!(focused_index, 0);
    }

    #[test]
    fn project_options_are_sorted_and_focus_the_current_project() {
        let dispatcher = loaded_dispatcher();

        let (items, focused_index) = build_project_options(dispatcher.store(), 3.into());

        assert_eq!(
            items,
            vec![
                (1, "Sample Project".to_string()),
                (2, "Sample Project 2".to_string()),
            ]
        );
        assert_eq!(focused_index, 0);
    }

    #[test]
    fn priority_options_are_sorted_and_focus_the_current_priority() {
        let dispatcher = loaded_dispatcher();

        let (items, focused_index) =
            build_priority_options(dispatcher.store(), Some(PriorityId::new(3)));

        assert_eq!(
            items,
            vec![
                (1, "major".to_string()),
                (2, "minor".to_string()),
                (3, "critical".to_string()),
                (4, "blocker".to_string()),
            ]
        );
        assert_eq!(focused_index, 2);
    }

    #[test]
    fn assigned_to_options_are_sorted_and_focus_the_current_assignee() {
        let dispatcher = loaded_dispatcher();

        let (items, focused_index) =
            build_assigned_to_options(dispatcher.store(), Some(UserId::new(1002)));

        assert_eq!(
            items,
            vec![(1001, "user1".to_string()), (1002, "user2".to_string())]
        );
        assert_eq!(focused_index, 1);
    }

    #[test]
    fn assigned_to_options_focus_the_first_item_when_unassigned() {
        let dispatcher = loaded_dispatcher();

        let (_, focused_index) = build_assigned_to_options(dispatcher.store(), None);

        assert_eq!(focused_index, 0);
    }

    #[test]
    fn target_version_options_are_sorted_and_focus_the_current_value() {
        let mut dispatcher = loaded_dispatcher();
        dispatcher.dispatch(Action::SyncTargetVersions {
            target_versions: [(3, "v3", 1), (1, "v1", 1), (2, "other project", 2)]
                .map(|(id, name, project_id)| TargetVersion {
                    id: TargetVersionId::new(id),
                    name: name.to_string(),
                    project_id: ProjectId::new(project_id),
                })
                .into(),
        });
        dispatcher.consume_action();

        let (items, focused_index) = build_target_version_options(
            dispatcher.store(),
            ProjectId::new(1),
            Some(TargetVersionId::new(3)),
        );

        assert_eq!(items, vec![(1, "v1".to_string()), (3, "v3".to_string())]);
        assert_eq!(focused_index, 1);
    }

    #[test]
    fn done_ratio_options_are_fixed_steps_of_ten() {
        let (items, _) = build_done_ratio_options(None);

        assert_eq!(
            items,
            vec![
                (0, "0".to_string()),
                (10, "10".to_string()),
                (20, "20".to_string()),
                (30, "30".to_string()),
                (40, "40".to_string()),
                (50, "50".to_string()),
                (60, "60".to_string()),
                (70, "70".to_string()),
                (80, "80".to_string()),
                (90, "90".to_string()),
                (100, "100".to_string()),
            ]
        );
    }

    #[test]
    fn done_ratio_options_focus_the_current_value() {
        let (_, focused_index) = build_done_ratio_options(Some(30));

        assert_eq!(focused_index, 3);
    }

    #[test]
    fn category_options_are_sorted_and_focus_the_first_item_when_uncategorized() {
        let mut dispatcher = loaded_dispatcher();
        dispatch_unsorted_categories(&mut dispatcher);
        dispatcher.consume_action();

        let (items, focused_index) =
            build_category_options(dispatcher.store(), ProjectId::new(1), None);

        assert_eq!(items, vec![(1, "c1".to_string()), (3, "c3".to_string())]);
        assert_eq!(focused_index, 0);
    }

    #[test]
    fn category_options_focus_the_current_category() {
        let mut dispatcher = loaded_dispatcher();
        dispatch_unsorted_categories(&mut dispatcher);
        dispatcher.consume_action();

        let (_, focused_index) = build_category_options(
            dispatcher.store(),
            ProjectId::new(1),
            Some(CategoryId::new(3)),
        );

        assert_eq!(focused_index, 1);
    }

    fn dispatch_unsorted_categories(dispatcher: &mut Dispatcher) {
        dispatcher.dispatch(Action::SyncCategories {
            categories: [(3, "c3", 1), (1, "c1", 1), (2, "other project", 2)]
                .map(|(id, name, project_id)| Category {
                    id: CategoryId::new(id),
                    name: name.to_string(),
                    project_id: ProjectId::new(project_id),
                })
                .into(),
        });
    }

    #[test]
    fn missing_current_value_focuses_the_first_candidate() {
        let (_, focused_index) = build_done_ratio_options(Some(35));

        assert_eq!(focused_index, 0);
    }

    fn store_with_time_entity_activities(activities: &[(u32, &str, bool)]) -> Store {
        let mut store = Store::new();
        store.consume_action(Action::SyncTimeEntityActivities {
            time_entity_activities: activities
                .iter()
                .map(|&(id, name, is_default)| TimeEntityActivity {
                    id: TimeEntityActivityId::new(id),
                    name: name.to_string(),
                    is_default,
                })
                .collect(),
        });
        store
    }

    #[test]
    fn time_entity_activity_options_have_no_initial_position_without_candidates() {
        let store = store_with_time_entity_activities(&[]);

        let (items, focused_index) = build_time_entity_activity_options(&store);

        assert_eq!(items, vec![]);
        assert_eq!(focused_index, None);
    }

    #[test]
    fn single_time_entity_activity_without_default_is_the_initial_position() {
        let store = store_with_time_entity_activities(&[(5, "設計", false)]);

        let (items, focused_index) = build_time_entity_activity_options(&store);

        assert_eq!(items, vec![(5, "設計".to_string())]);
        assert_eq!(focused_index, Some(0));
    }

    #[test]
    fn time_entity_activity_options_are_sorted_and_focus_the_default() {
        let store = store_with_time_entity_activities(&[
            (3, "検証", false),
            (2, "実装", true),
            (1, "設計", false),
        ]);

        let (items, focused_index) = build_time_entity_activity_options(&store);

        assert_eq!(
            items,
            vec![
                (1, "設計".to_string()),
                (2, "実装".to_string()),
                (3, "検証".to_string()),
            ]
        );
        assert_eq!(focused_index, Some(1));
    }

    #[test]
    fn time_entity_activity_options_focus_the_first_item_without_default() {
        let store = store_with_time_entity_activities(&[
            (3, "検証", false),
            (2, "実装", false),
            (1, "設計", false),
        ]);

        let (_, focused_index) = build_time_entity_activity_options(&store);

        assert_eq!(focused_index, Some(0));
    }
}
