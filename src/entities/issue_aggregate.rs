use std::collections::BTreeSet;

use chrono::{DateTime, Local};

use crate::entities::{Attachment, Issue, IssueCustomValue, Journal};
use crate::vos::issue_property_diff::fold_property_diffs;
use crate::vos::{
    CategoryId, CustomFieldId, IssueId, IssuePropertyDiff, PriorityId, TargetVersionId, TrackerId,
    UserId,
};

/// 詳細用のIssueエンティティ。
#[derive(Debug, Clone)]
pub struct IssueAggregate {
    /// 一覧表示に必要な情報を保持する軽量なIssueエンティティ。
    pub issue: Issue,
    pub author_id: UserId,
    pub created_on: DateTime<Local>,
    pub updated_on: DateTime<Local>,
    pub tracker_id: TrackerId,
    pub priority_id: PriorityId,
    pub assigned_to_id: Option<UserId>,
    pub target_version_id: Option<TargetVersionId>,
    pub start_date: Option<DateTime<Local>>,
    pub due_date: Option<DateTime<Local>>,
    pub done_ratio: u16,
    pub estimated_hours: Option<f64>,
    pub total_spent_hours: Option<f64>,
    pub category_id: Option<CategoryId>,
    pub parent_id: Option<IssueId>,
    /// 取得順のJournal。
    pub journals: Vec<Journal>,
    /// 取得順の添付ファイル。
    pub attachments: Vec<Attachment>,
    /// Redmineが返した順のカスタムフィールドの値。
    pub custom_values: Vec<IssueCustomValue>,
}

impl IssueAggregate {
    /// 属性ごとに集約したdiffの`after`を、このIssueの値に適用した値を返す。
    ///
    /// diffのない属性と、元の値に戻して差分がなくなった属性は、このIssueの値のまま残る。
    /// このIssueにないカスタムフィールドは、値を空として比べ、適用しても加えない。
    /// このIssueの単一の値のカスタムフィールドに複数の値を入れるdiffは、値が一致していても競合として返す。
    /// このIssueの値が集約後の`before`と`after`のどちらとも異なる属性があれば、何も適用せず、
    /// それらの集約後のdiffを`Err`で返す。
    pub fn with_property_diffs(
        &self,
        diffs: &[IssuePropertyDiff],
    ) -> Result<IssueAggregate, Vec<IssuePropertyDiff>> {
        let folded = fold_property_diffs(diffs);
        let conflicts: Vec<IssuePropertyDiff> = folded
            .iter()
            .filter(|diff| self.conflicts_with(diff))
            .cloned()
            .collect();
        if !conflicts.is_empty() {
            return Err(conflicts);
        }
        let mut applied = self.clone();
        for diff in &folded {
            applied.set_after(diff);
        }
        Ok(applied)
    }

    fn set_after(&mut self, diff: &IssuePropertyDiff) {
        match diff {
            IssuePropertyDiff::ProjectId(diff) => self.issue.project_id = diff.after,
            IssuePropertyDiff::TrackerId(diff) => self.tracker_id = diff.after,
            IssuePropertyDiff::StatusId(diff) => self.issue.status_id = diff.after,
            IssuePropertyDiff::PriorityId(diff) => self.priority_id = diff.after,
            IssuePropertyDiff::AssignedToId(diff) => self.assigned_to_id = diff.after,
            IssuePropertyDiff::TargetVersionId(diff) => self.target_version_id = diff.after,
            IssuePropertyDiff::StartDate(diff) => self.start_date = diff.after,
            IssuePropertyDiff::DueDate(diff) => self.due_date = diff.after,
            IssuePropertyDiff::DoneRatio(diff) => self.done_ratio = diff.after,
            IssuePropertyDiff::EstimatedHours(diff) => self.estimated_hours = diff.after,
            IssuePropertyDiff::CategoryId(diff) => self.category_id = diff.after,
            IssuePropertyDiff::Description(diff) => self.issue.description = diff.after.clone(),
            IssuePropertyDiff::CustomField(diff) => {
                if let Some(value) = self
                    .custom_values
                    .iter_mut()
                    .find(|value| value.id == diff.id)
                    && let Some(applied) = value.with_values(diff.after.iter().cloned())
                {
                    *value = applied;
                }
            }
        }
    }

    /// カスタムフィールドの値を返す。このIssueにないフィールドの値は空とする。
    pub fn custom_field_values(&self, id: CustomFieldId) -> BTreeSet<String> {
        self.custom_values
            .iter()
            .find(|value| value.id == id)
            .map(|value| value.values().iter().cloned().collect())
            .unwrap_or_default()
    }

    fn conflicts_with(&self, diff: &IssuePropertyDiff) -> bool {
        macro_rules! conflict {
            ($server:expr, $diff:expr) => {{
                let server = &$server;
                server != &$diff.before && server != &$diff.after
            }};
        }

        match diff {
            IssuePropertyDiff::ProjectId(diff) => conflict!(self.issue.project_id, diff),
            IssuePropertyDiff::TrackerId(diff) => conflict!(self.tracker_id, diff),
            IssuePropertyDiff::StatusId(diff) => conflict!(self.issue.status_id, diff),
            IssuePropertyDiff::PriorityId(diff) => conflict!(self.priority_id, diff),
            IssuePropertyDiff::AssignedToId(diff) => conflict!(self.assigned_to_id, diff),
            IssuePropertyDiff::TargetVersionId(diff) => conflict!(self.target_version_id, diff),
            IssuePropertyDiff::StartDate(diff) => conflict!(self.start_date, diff),
            IssuePropertyDiff::DueDate(diff) => conflict!(self.due_date, diff),
            IssuePropertyDiff::DoneRatio(diff) => conflict!(self.done_ratio, diff),
            IssuePropertyDiff::EstimatedHours(diff) => conflict!(self.estimated_hours, diff),
            IssuePropertyDiff::CategoryId(diff) => conflict!(self.category_id, diff),
            IssuePropertyDiff::Description(diff) => conflict!(self.issue.description, diff),
            IssuePropertyDiff::CustomField(diff) => {
                conflict!(self.custom_field_values(diff.id), diff)
                    || self.custom_values.iter().any(|value| {
                        value.id == diff.id
                            && value.with_values(diff.after.iter().cloned()).is_none()
                    })
            }
        }
    }

    /// diffの`before`を、このIssueの現在値に置き換えたdiffを返す。
    pub fn with_value_as_before(&self, diff: &IssuePropertyDiff) -> IssuePropertyDiff {
        let mut resolved = diff.clone();
        match &mut resolved {
            IssuePropertyDiff::ProjectId(diff) => diff.before = self.issue.project_id,
            IssuePropertyDiff::TrackerId(diff) => diff.before = self.tracker_id,
            IssuePropertyDiff::StatusId(diff) => diff.before = self.issue.status_id,
            IssuePropertyDiff::PriorityId(diff) => diff.before = self.priority_id,
            IssuePropertyDiff::AssignedToId(diff) => diff.before = self.assigned_to_id,
            IssuePropertyDiff::TargetVersionId(diff) => diff.before = self.target_version_id,
            IssuePropertyDiff::StartDate(diff) => diff.before = self.start_date,
            IssuePropertyDiff::DueDate(diff) => diff.before = self.due_date,
            IssuePropertyDiff::DoneRatio(diff) => diff.before = self.done_ratio,
            IssuePropertyDiff::EstimatedHours(diff) => diff.before = self.estimated_hours,
            IssuePropertyDiff::CategoryId(diff) => diff.before = self.category_id,
            IssuePropertyDiff::Description(diff) => diff.before = self.issue.description.clone(),
            IssuePropertyDiff::CustomField(diff) => diff.before = self.custom_field_values(diff.id),
        }
        resolved
    }

    /// diffの`after`を、このIssueの現在値に置き換えたdiffを返す。
    pub fn with_value_as_after(&self, diff: &IssuePropertyDiff) -> IssuePropertyDiff {
        let mut resolved = diff.clone();
        match &mut resolved {
            IssuePropertyDiff::ProjectId(diff) => diff.after = self.issue.project_id,
            IssuePropertyDiff::TrackerId(diff) => diff.after = self.tracker_id,
            IssuePropertyDiff::StatusId(diff) => diff.after = self.issue.status_id,
            IssuePropertyDiff::PriorityId(diff) => diff.after = self.priority_id,
            IssuePropertyDiff::AssignedToId(diff) => diff.after = self.assigned_to_id,
            IssuePropertyDiff::TargetVersionId(diff) => diff.after = self.target_version_id,
            IssuePropertyDiff::StartDate(diff) => diff.after = self.start_date,
            IssuePropertyDiff::DueDate(diff) => diff.after = self.due_date,
            IssuePropertyDiff::DoneRatio(diff) => diff.after = self.done_ratio,
            IssuePropertyDiff::EstimatedHours(diff) => diff.after = self.estimated_hours,
            IssuePropertyDiff::CategoryId(diff) => diff.after = self.category_id,
            IssuePropertyDiff::Description(diff) => diff.after = self.issue.description.clone(),
            IssuePropertyDiff::CustomField(diff) => diff.after = self.custom_field_values(diff.id),
        }
        resolved
    }
}

#[cfg(test)]
mod tests {
    use crate::entities::{IssueAggregate, IssueCustomValue};
    use crate::test_support::{local_datetime, sample_issue_aggregate};
    use crate::vos::issue_property_diff::{
        IssueCustomFieldDiff, IssueDescriptionDiff, IssueDueDateDiff, IssueStatusIdDiff,
    };
    use crate::vos::{CustomFieldId, IssuePropertyDiff, IssueStatusId};

    fn description_diff(before: &str, after: &str) -> IssuePropertyDiff {
        IssuePropertyDiff::Description(IssueDescriptionDiff {
            before: before.to_string(),
            after: after.to_string(),
        })
    }

    fn issue(subject: &str, description: &str, status: u32) -> IssueAggregate {
        let mut issue =
            sample_issue_aggregate(1, subject, IssueStatusId::new(status), None, None, None, 0);
        issue.issue.description = description.to_string();
        issue
    }

    #[test]
    fn applies_the_last_after_of_each_edited_property_over_current_values() {
        let server_issue = issue("server subject", "original", 1);
        let diffs = vec![
            description_diff("original", "middle"),
            description_diff("middle", "local edit"),
            IssuePropertyDiff::StatusId(IssueStatusIdDiff {
                before: IssueStatusId::new(1),
                after: IssueStatusId::new(2),
            }),
            IssuePropertyDiff::DueDate(IssueDueDateDiff {
                before: None,
                after: Some(local_datetime("2026-08-23T00:00:00+09:00")),
            }),
        ];

        let applied = server_issue
            .with_property_diffs(&diffs)
            .expect("server values match before");

        assert_eq!(applied.issue.subject, "server subject");
        assert_eq!(applied.issue.description, "local edit");
        assert_eq!(applied.issue.status_id, IssueStatusId::new(2));
        assert_eq!(
            applied.due_date,
            Some(local_datetime("2026-08-23T00:00:00+09:00"))
        );
    }

    #[test]
    fn a_property_edited_back_keeps_the_current_value_even_if_it_changed_on_the_server() {
        let server_issue = issue("subject", "server edit", 1);
        let diffs = vec![
            description_diff("original", "middle"),
            description_diff("middle", "original"),
        ];

        let applied = server_issue
            .with_property_diffs(&diffs)
            .expect("net-zero edits cannot conflict");

        assert_eq!(applied.issue.description, "server edit");
    }

    #[test]
    fn a_current_value_equal_to_before_or_after_is_not_a_conflict() {
        let diffs = vec![description_diff("before", "after")];

        let from_before = issue("subject", "before", 1).with_property_diffs(&diffs);
        let from_after = issue("subject", "after", 1).with_property_diffs(&diffs);

        assert_eq!(
            from_before
                .expect("before is not a conflict")
                .issue
                .description,
            "after"
        );
        assert_eq!(
            from_after
                .expect("after is not a conflict")
                .issue
                .description,
            "after"
        );
    }

    #[test]
    fn returns_only_the_folded_diffs_that_conflict_with_current_values() {
        let server_issue = issue("subject", "server edit", 2);
        let diffs = vec![
            description_diff("original", "middle"),
            IssuePropertyDiff::StatusId(IssueStatusIdDiff {
                before: IssueStatusId::new(1),
                after: IssueStatusId::new(2),
            }),
            description_diff("middle", "local edit"),
        ];

        let conflicts = server_issue
            .with_property_diffs(&diffs)
            .expect_err("description changed on the server");

        assert_eq!(conflicts, vec![description_diff("original", "local edit")]);
    }

    #[test]
    fn replaces_before_or_after_with_the_current_value() {
        let issue = issue("subject", "server", 1);
        let diff = description_diff("before", "after");

        assert_eq!(
            issue.with_value_as_before(&diff),
            description_diff("server", "after")
        );
        assert_eq!(
            issue.with_value_as_after(&diff),
            description_diff("before", "server")
        );
    }

    fn custom_field_diff(id: u32, before: &[&str], after: &[&str]) -> IssuePropertyDiff {
        IssuePropertyDiff::CustomField(IssueCustomFieldDiff {
            id: CustomFieldId::new(id),
            before: before.iter().map(ToString::to_string).collect(),
            after: after.iter().map(ToString::to_string).collect(),
        })
    }

    fn multiple(id: u32, values: &[&str]) -> IssueCustomValue {
        IssueCustomValue::multiple(
            CustomFieldId::new(id),
            values.iter().map(ToString::to_string),
        )
    }

    fn issue_with_custom_values(custom_values: Vec<IssueCustomValue>) -> IssueAggregate {
        let mut issue = issue("subject", "body", 1);
        issue.custom_values = custom_values;
        issue
    }

    #[test]
    fn applies_a_custom_field_diff_only_to_the_field_with_its_id() {
        let server_issue = issue_with_custom_values(vec![
            multiple(1, &["ui"]),
            IssueCustomValue::single(CustomFieldId::new(2), Some("Low".to_string())),
        ]);

        let applied = server_issue
            .with_property_diffs(&[custom_field_diff(2, &["Low"], &["High"])])
            .expect("server value matches before");

        assert_eq!(
            applied.custom_values,
            vec![
                multiple(1, &["ui"]),
                IssueCustomValue::single(CustomFieldId::new(2), Some("High".to_string())),
            ]
        );
    }

    #[test]
    fn custom_field_values_equal_to_before_or_after_in_any_order_are_not_a_conflict() {
        let diffs = [custom_field_diff(1, &["api", "ui"], &["api", "db"])];

        for server_values in [["ui", "api"], ["db", "api"]] {
            let applied = issue_with_custom_values(vec![multiple(1, &server_values)])
                .with_property_diffs(&diffs)
                .expect("values equal as sets are not a conflict");

            assert_eq!(applied.custom_values, vec![multiple(1, &["api", "db"])]);
        }
    }

    #[test]
    fn only_the_custom_field_changed_on_the_server_conflicts() {
        let server_issue =
            issue_with_custom_values(vec![multiple(1, &["ui"]), multiple(2, &["server"])]);

        let conflicts = server_issue
            .with_property_diffs(&[
                custom_field_diff(1, &["ui"], &["api"]),
                custom_field_diff(2, &["ui"], &["api"]),
            ])
            .expect_err("field 2 changed on the server");

        assert_eq!(conflicts, vec![custom_field_diff(2, &["ui"], &["api"])]);
    }

    #[test]
    fn two_values_for_a_single_custom_field_conflict_even_if_the_server_equals_before() {
        let server_issue = issue_with_custom_values(vec![IssueCustomValue::single(
            CustomFieldId::new(1),
            Some("ui".to_string()),
        )]);

        let conflicts = server_issue
            .with_property_diffs(&[custom_field_diff(1, &["ui"], &["ui", "api"])])
            .expect_err("a single field cannot hold two values");

        assert_eq!(
            conflicts,
            vec![custom_field_diff(1, &["ui"], &["ui", "api"])]
        );
    }

    #[test]
    fn choosing_the_server_value_resolves_two_values_for_a_single_custom_field() {
        let server_issue = issue_with_custom_values(vec![IssueCustomValue::single(
            CustomFieldId::new(1),
            Some("ui".to_string()),
        )]);
        let conflict = custom_field_diff(1, &["ui"], &["ui", "api"]);

        let applied = server_issue
            .with_property_diffs(&[server_issue.with_value_as_after(&conflict)])
            .expect("the server value fits the single field");

        assert_eq!(
            applied.custom_values,
            vec![IssueCustomValue::single(
                CustomFieldId::new(1),
                Some("ui".to_string())
            )]
        );
    }

    #[test]
    fn choosing_the_local_value_keeps_two_values_for_a_single_custom_field_in_conflict() {
        let server_issue = issue_with_custom_values(vec![IssueCustomValue::single(
            CustomFieldId::new(1),
            Some("db".to_string()),
        )]);
        let conflict = custom_field_diff(1, &["ui"], &["ui", "api"]);

        let conflicts = server_issue
            .with_property_diffs(&[server_issue.with_value_as_before(&conflict)])
            .expect_err("a single field cannot hold two values");

        assert_eq!(
            conflicts,
            vec![custom_field_diff(1, &["db"], &["ui", "api"])]
        );
    }

    #[test]
    fn a_custom_field_missing_on_the_server_conflicts_unless_before_or_after_is_empty() {
        let server_issue = issue_with_custom_values(vec![]);

        assert_eq!(
            server_issue
                .with_property_diffs(&[custom_field_diff(1, &["ui"], &["api"])])
                .expect_err("neither before nor after is empty"),
            vec![custom_field_diff(1, &["ui"], &["api"])]
        );
        for diff in [
            custom_field_diff(1, &[], &["api"]),
            custom_field_diff(1, &["ui"], &[]),
        ] {
            let applied = server_issue
                .with_property_diffs(&[diff])
                .expect("an empty side matches the missing field");

            assert_eq!(applied.custom_values, vec![]);
        }
    }

    #[test]
    fn replaces_before_or_after_of_a_custom_field_with_its_current_values() {
        let issue = issue_with_custom_values(vec![multiple(1, &["server"])]);

        assert_eq!(
            issue.with_value_as_before(&custom_field_diff(1, &["ui"], &["api"])),
            custom_field_diff(1, &["server"], &["api"])
        );
        assert_eq!(
            issue.with_value_as_after(&custom_field_diff(1, &["ui"], &["api"])),
            custom_field_diff(1, &["ui"], &["server"])
        );
    }
}
