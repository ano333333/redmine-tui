use crate::components::custom_field_value::write_custom_field_value;
use crate::components::{DraftSelection, IssueSelection, SelectionTarget, ToastRequest};
use crate::i18n::tr;
use crate::stores::{Dispatcher, IssueAction};
use crate::vos::{
    CategoryId, CustomFieldId, IssueId, IssueStatusId, PriorityId, ProjectId, TargetVersionId,
    TrackerId, UserId,
};

/// 選択肢popupの枠に出す、選ぶ値の属性名。
pub(super) fn selection_title(target: &SelectionTarget) -> String {
    match target {
        SelectionTarget::Issue { field, .. } => tr!(match field {
            IssueSelection::IssueStatus => "property-status",
            IssueSelection::Tracker => "property-tracker",
            IssueSelection::Priority => "property-priority",
            IssueSelection::Project => "property-project",
            IssueSelection::AssignedTo => "property-assignee",
            IssueSelection::TargetVersion => "property-target-version",
            IssueSelection::DoneRatio => "property-done-ratio",
            IssueSelection::Category => "property-category",
        }),
        SelectionTarget::CustomField { name, .. } => name.clone(),
        SelectionTarget::Draft(field) => tr!(match field {
            DraftSelection::Status => "property-status",
            DraftSelection::Tracker => "property-tracker",
            DraftSelection::Priority => "property-priority",
            DraftSelection::AssignedTo => "property-assignee",
            DraftSelection::TargetVersion => "property-target-version",
            DraftSelection::DoneRatio => "property-done-ratio",
            DraftSelection::Category => "property-category",
        }),
        SelectionTarget::Activity => tr!("spent-time-activity-title"),
    }
}

pub(super) fn apply_issue_selection(
    dispatcher: &mut Dispatcher,
    id: IssueId,
    field: IssueSelection,
    value: Option<u32>,
) {
    let action = match (field, value) {
        (IssueSelection::IssueStatus, Some(value)) => IssueAction::UpdateStatus {
            id,
            status_id: IssueStatusId::new(value),
        },
        // FIXME: tracker変更時、Redmineは新trackerで使えないステータスを既定ステータスへ戻すことがある。
        // upload後に再取得しないため、ローカルのステータスとずれる。
        (IssueSelection::Tracker, Some(value)) => IssueAction::UpdateTracker {
            id,
            tracker_id: TrackerId::new(value),
        },
        (IssueSelection::Priority, Some(value)) => IssueAction::UpdatePriority {
            id,
            priority_id: PriorityId::new(value),
        },
        // FIXME: project移動時、Redmineは移動先で無効なtrackerを先頭のtrackerへ変え、別rootのprojectへ
        // 移すと親チケットを外す。upload後に再取得しないため、ローカルの値とずれる。
        // また、移動したIssueはProjectIssuesStoreに移動前のprojectの一覧として残る。
        (IssueSelection::Project, Some(value)) => {
            let project_id = ProjectId::new(value);
            // 同じプロジェクトでもUpdateProjectは対象バージョンとカテゴリを消す。
            if project_id == dispatcher.store().get_issue(id).0.project_id() {
                return;
            }
            IssueAction::UpdateProject { id, project_id }
        }
        (IssueSelection::DoneRatio, Some(value)) => IssueAction::UpdateDoneRatio {
            id,
            done_ratio: u16::try_from(value).expect("done ratio options are limited to 0..=100"),
        },
        (IssueSelection::AssignedTo, value) => IssueAction::UpdateAssignedTo {
            id,
            assigned_to_id: value.map(UserId::new),
        },
        (IssueSelection::TargetVersion, value) => IssueAction::UpdateTargetVersion {
            id,
            target_version_id: value.map(TargetVersionId::new),
        },
        (IssueSelection::Category, value) => IssueAction::UpdateCategory {
            id,
            category_id: value.map(CategoryId::new),
        },
        (_, None) => return,
    };
    dispatcher.dispatch(action);
}

/// `selected`は選んだ値の`candidates`での位置。`None`なら値を消す。
pub(super) fn apply_custom_field_selection(
    dispatcher: &mut Dispatcher,
    id: IssueId,
    custom_field_id: CustomFieldId,
    candidates: &[String],
    selected: Option<u32>,
) -> Result<(), ToastRequest> {
    write_custom_field_value(
        dispatcher,
        id,
        custom_field_id,
        selected.map(|index| candidates[index as usize].clone()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entities::IssueCustomValue;
    use crate::test_support::{dispatch_loaded_issue, sample_issue_aggregate};

    fn loaded_dispatcher() -> Dispatcher {
        let mut dispatcher = Dispatcher::new();
        let mut issue = sample_issue_aggregate(3, "issue", 3.into(), Some(1001), None, None, 0);
        issue.tracker_id = TrackerId::new(3);
        dispatch_loaded_issue(&mut dispatcher, issue);
        dispatcher
    }

    #[test]
    fn selection_title_names_the_issue_property_being_selected() {
        let target = SelectionTarget::Issue {
            id: 3.into(),
            field: IssueSelection::AssignedTo,
        };

        assert_eq!(selection_title(&target), "Assignee");
    }

    #[test]
    fn selection_title_is_the_name_of_the_custom_field_being_selected() {
        let target = SelectionTarget::CustomField {
            issue_id: 3.into(),
            id: CustomFieldId::new(10),
            name: "Severity".to_string(),
            candidates: vec![],
        };

        assert_eq!(selection_title(&target), "Severity");
    }

    #[test]
    fn selection_title_names_the_draft_property_being_selected() {
        let target = SelectionTarget::Draft(DraftSelection::DoneRatio);

        assert_eq!(selection_title(&target), "% Done");
    }

    #[test]
    fn selection_title_names_the_activity_for_spent_time() {
        assert_eq!(selection_title(&SelectionTarget::Activity), "Activity");
    }

    #[test]
    fn issue_status_selection_dispatches_update_status_when_selected() {
        let mut dispatcher = loaded_dispatcher();

        apply_issue_selection(
            &mut dispatcher,
            3.into(),
            IssueSelection::IssueStatus,
            Some(2),
        );

        assert_eq!(dispatcher.pending_action_count(), 1);
        dispatcher.consume_action();
        assert_eq!(
            dispatcher.store().get_issue(3).0.status_id(),
            IssueStatusId::new(2)
        );
    }

    #[test]
    fn issue_status_selection_ignores_none() {
        let mut dispatcher = loaded_dispatcher();

        apply_issue_selection(&mut dispatcher, 3.into(), IssueSelection::IssueStatus, None);

        assert_eq!(dispatcher.pending_action_count(), 0);
    }

    #[test]
    fn tracker_selection_dispatches_update_tracker_when_selected() {
        let mut dispatcher = loaded_dispatcher();

        apply_issue_selection(&mut dispatcher, 3.into(), IssueSelection::Tracker, Some(1));

        assert_eq!(dispatcher.pending_action_count(), 1);
        dispatcher.consume_action();
        assert_eq!(
            dispatcher.store().get_issue(3).0.tracker_id(),
            TrackerId::new(1)
        );
    }

    #[test]
    fn tracker_selection_ignores_none() {
        let mut dispatcher = loaded_dispatcher();

        apply_issue_selection(&mut dispatcher, 3.into(), IssueSelection::Tracker, None);

        assert_eq!(dispatcher.pending_action_count(), 0);
    }

    #[test]
    fn project_selection_dispatches_update_project_when_another_project_is_selected() {
        let mut dispatcher = loaded_dispatcher();

        apply_issue_selection(&mut dispatcher, 3.into(), IssueSelection::Project, Some(2));

        assert_eq!(dispatcher.pending_action_count(), 1);
        dispatcher.consume_action();
        assert_eq!(
            dispatcher.store().get_issue(3).0.project_id(),
            ProjectId::new(2)
        );
    }

    #[test]
    fn project_selection_ignores_none_and_the_current_project() {
        let mut dispatcher = loaded_dispatcher();

        apply_issue_selection(&mut dispatcher, 3.into(), IssueSelection::Project, None);
        apply_issue_selection(&mut dispatcher, 3.into(), IssueSelection::Project, Some(1));

        assert_eq!(dispatcher.pending_action_count(), 0);
    }

    #[test]
    fn priority_selection_dispatches_update_priority_when_selected() {
        let mut dispatcher = loaded_dispatcher();

        apply_issue_selection(&mut dispatcher, 3.into(), IssueSelection::Priority, Some(2));

        assert_eq!(dispatcher.pending_action_count(), 1);
        dispatcher.consume_action();
        assert_eq!(
            dispatcher.store().get_issue(3).0.priority_id(),
            PriorityId::new(2)
        );
    }

    #[test]
    fn priority_selection_ignores_none() {
        let mut dispatcher = loaded_dispatcher();

        apply_issue_selection(&mut dispatcher, 3.into(), IssueSelection::Priority, None);

        assert_eq!(dispatcher.pending_action_count(), 0);
    }

    #[test]
    fn assigned_to_selection_dispatches_update_assigned_to_even_when_cleared() {
        let mut dispatcher = loaded_dispatcher();

        apply_issue_selection(&mut dispatcher, 3.into(), IssueSelection::AssignedTo, None);

        assert_eq!(dispatcher.pending_action_count(), 1);
        dispatcher.consume_action();
        assert_eq!(dispatcher.store().get_issue(3).0.assigned_to_id(), None);
    }

    #[test]
    fn target_version_selection_dispatches_update_target_version_even_when_cleared() {
        let mut dispatcher = loaded_dispatcher();

        apply_issue_selection(
            &mut dispatcher,
            3.into(),
            IssueSelection::TargetVersion,
            None,
        );

        assert_eq!(dispatcher.pending_action_count(), 1);
        dispatcher.consume_action();
        assert_eq!(dispatcher.store().get_issue(3).0.target_version_id(), None);
    }

    #[test]
    fn done_ratio_selection_ignores_none() {
        let mut dispatcher = loaded_dispatcher();

        apply_issue_selection(&mut dispatcher, 3.into(), IssueSelection::DoneRatio, None);

        assert_eq!(dispatcher.pending_action_count(), 0);
    }

    #[test]
    fn done_ratio_selection_dispatches_update_done_ratio_when_selected() {
        let mut dispatcher = loaded_dispatcher();

        apply_issue_selection(
            &mut dispatcher,
            3.into(),
            IssueSelection::DoneRatio,
            Some(40),
        );

        assert_eq!(dispatcher.pending_action_count(), 1);
        dispatcher.consume_action();
        assert_eq!(dispatcher.store().get_issue(3).0.done_ratio(), 40);
    }

    #[test]
    fn category_selection_dispatches_update_category_even_when_cleared() {
        let mut dispatcher = loaded_dispatcher();

        apply_issue_selection(&mut dispatcher, 3.into(), IssueSelection::Category, None);

        assert_eq!(dispatcher.pending_action_count(), 1);
        dispatcher.consume_action();
        assert_eq!(dispatcher.store().get_issue(3).0.category_id(), None);
    }

    #[test]
    fn custom_field_selection_writes_the_chosen_candidate_or_clears_the_value() {
        const SEVERITY: CustomFieldId = CustomFieldId::new(10);
        for (selected, expected) in [(Some(1), Some("High")), (None, None)] {
            let mut dispatcher = Dispatcher::new();
            let mut issue = sample_issue_aggregate(3, "issue", 3.into(), None, None, None, 0);
            issue.custom_values = vec![IssueCustomValue::single(SEVERITY, Some("Low".to_string()))];
            dispatch_loaded_issue(&mut dispatcher, issue);

            let result = apply_custom_field_selection(
                &mut dispatcher,
                3.into(),
                SEVERITY,
                &["Low".to_string(), "High".to_string()],
                selected,
            );

            assert_eq!(result, Ok(()));
            assert_eq!(dispatcher.pending_action_count(), 1);
            dispatcher.consume_action();
            assert_eq!(
                dispatcher.store().get_issue(3).0.custom_values(),
                [IssueCustomValue::single(
                    SEVERITY,
                    expected.map(String::from)
                )]
            );
        }
    }
}
