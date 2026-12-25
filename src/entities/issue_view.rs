use chrono::{DateTime, Local};

use crate::entities::{Attachment, IssueAggregate, IssueCustomValue};
use crate::vos::{
    CategoryId, IssueId, IssuePropertyDiff, IssueStatusId, PriorityId, ProjectId, TargetVersionId,
    TrackerId, UserId,
};

/// サーバーから取得した基準値に、未保存の編集を反映して見せる表示用の参照。
///
/// 各属性は、その属性の最後のdiffの`after`、diffがなければ基準値を返す。保存時に送る値を
/// 求める`IssueAggregate::with_property_diffs`と同じ規則であり、Issue全体を複製せずに
/// 属性ごとの値を返すために別に実装している。
#[derive(Clone, Copy, Debug)]
pub struct IssueView<'a> {
    base: &'a IssueAggregate,
    diffs: &'a [IssuePropertyDiff],
}

macro_rules! last_after {
    ($self:ident, $variant:ident, $base:expr) => {
        $self
            .diffs
            .iter()
            .rev()
            .find_map(|diff| match diff {
                IssuePropertyDiff::$variant(diff) => Some(&diff.after),
                _ => None,
            })
            .unwrap_or(&$base)
    };
}

impl<'a> IssueView<'a> {
    /// `diffs`は編集した順に並んでいる前提で、後のdiffを優先する。
    pub fn new(base: &'a IssueAggregate, diffs: &'a [IssuePropertyDiff]) -> Self {
        Self { base, diffs }
    }

    pub fn subject(&self) -> &'a str {
        &self.base.issue.subject
    }

    pub fn description(&self) -> &'a str {
        let base = self.base;
        last_after!(self, Description, base.issue.description)
    }

    pub fn project_id(&self) -> ProjectId {
        *last_after!(self, ProjectId, self.base.issue.project_id)
    }

    pub fn status_id(&self) -> IssueStatusId {
        *last_after!(self, StatusId, self.base.issue.status_id)
    }

    pub fn author_id(&self) -> UserId {
        self.base.author_id
    }

    pub fn created_on(&self) -> DateTime<Local> {
        self.base.created_on
    }

    pub fn updated_on(&self) -> DateTime<Local> {
        self.base.updated_on
    }

    pub fn tracker_id(&self) -> TrackerId {
        *last_after!(self, TrackerId, self.base.tracker_id)
    }

    pub fn priority_id(&self) -> PriorityId {
        *last_after!(self, PriorityId, self.base.priority_id)
    }

    pub fn assigned_to_id(&self) -> Option<UserId> {
        *last_after!(self, AssignedToId, self.base.assigned_to_id)
    }

    pub fn target_version_id(&self) -> Option<TargetVersionId> {
        *last_after!(self, TargetVersionId, self.base.target_version_id)
    }

    pub fn start_date(&self) -> Option<DateTime<Local>> {
        *last_after!(self, StartDate, self.base.start_date)
    }

    pub fn due_date(&self) -> Option<DateTime<Local>> {
        *last_after!(self, DueDate, self.base.due_date)
    }

    pub fn done_ratio(&self) -> u16 {
        *last_after!(self, DoneRatio, self.base.done_ratio)
    }

    pub fn estimated_hours(&self) -> Option<f64> {
        *last_after!(self, EstimatedHours, self.base.estimated_hours)
    }

    pub fn total_spent_hours(&self) -> Option<f64> {
        self.base.total_spent_hours
    }

    pub fn category_id(&self) -> Option<CategoryId> {
        *last_after!(self, CategoryId, self.base.category_id)
    }

    pub fn parent_id(&self) -> Option<IssueId> {
        self.base.parent_id
    }

    pub fn attachments(&self) -> &'a [Attachment] {
        &self.base.attachments
    }

    /// 並びは基準値のまま変えない。編集したフィールドの値は文字列の順に並ぶ。
    /// 単一の値のフィールドに複数の値を入れるdiffは反映しない。
    pub fn custom_values(&self) -> Vec<IssueCustomValue> {
        self.base
            .custom_values
            .iter()
            .map(|value| {
                self.diffs
                    .iter()
                    .rev()
                    .find_map(|diff| match diff {
                        IssuePropertyDiff::CustomField(diff) if diff.id == value.id => Some(diff),
                        _ => None,
                    })
                    .and_then(|diff| value.with_values(diff.after.iter().cloned()))
                    .unwrap_or_else(|| value.clone())
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::IssueView;
    use crate::entities::IssueCustomValue;
    use crate::test_support::sample_issue_aggregate;
    use crate::vos::issue_property_diff::{
        IssueAssignedToIdDiff, IssueCustomFieldDiff, IssueDescriptionDiff, IssueStatusIdDiff,
    };
    use crate::vos::{CustomFieldId, IssuePropertyDiff, IssueStatusId, UserId};

    fn description_diff(before: &str, after: &str) -> IssuePropertyDiff {
        IssuePropertyDiff::Description(IssueDescriptionDiff {
            before: before.to_string(),
            after: after.to_string(),
        })
    }

    #[test]
    fn returns_the_last_after_of_each_edited_property() {
        let mut base = sample_issue_aggregate(1, "subject", 1.into(), Some(7), None, None, 0);
        base.issue.description = "fetched".to_string();
        let diffs = vec![
            description_diff("fetched", "first"),
            IssuePropertyDiff::StatusId(IssueStatusIdDiff {
                before: IssueStatusId::new(1),
                after: IssueStatusId::new(2),
            }),
            description_diff("first", "second"),
            IssuePropertyDiff::AssignedToId(IssueAssignedToIdDiff {
                before: Some(UserId::new(7)),
                after: None,
            }),
        ];

        let view = IssueView::new(&base, &diffs);

        assert_eq!(view.description(), "second");
        assert_eq!(view.status_id(), IssueStatusId::new(2));
        assert_eq!(view.assigned_to_id(), None);
    }

    #[test]
    fn returns_fetched_values_for_unedited_properties() {
        let base = sample_issue_aggregate(1, "subject", 1.into(), Some(7), None, None, 30);
        let diffs = vec![description_diff("body", "edited")];

        let view = IssueView::new(&base, &diffs);

        assert_eq!(view.subject(), "subject");
        assert_eq!(view.status_id(), IssueStatusId::new(1));
        assert_eq!(view.assigned_to_id(), Some(UserId::new(7)));
        assert_eq!(view.done_ratio(), 30);
    }

    fn custom_field_diff(id: u32, before: &[&str], after: &[&str]) -> IssuePropertyDiff {
        IssuePropertyDiff::CustomField(IssueCustomFieldDiff {
            id: CustomFieldId::new(id),
            before: before.iter().map(ToString::to_string).collect(),
            after: after.iter().map(ToString::to_string).collect(),
        })
    }

    #[test]
    fn custom_values_keep_the_base_value_of_a_single_field_edited_to_two_values() {
        let mut base = sample_issue_aggregate(1, "subject", 1.into(), None, None, None, 0);
        base.custom_values = vec![IssueCustomValue::single(
            CustomFieldId::new(1),
            Some("ui".to_string()),
        )];
        let diffs = vec![custom_field_diff(1, &["ui"], &["ui", "api"])];

        let view = IssueView::new(&base, &diffs);

        assert_eq!(
            view.custom_values(),
            vec![IssueCustomValue::single(
                CustomFieldId::new(1),
                Some("ui".to_string())
            )]
        );
    }

    #[test]
    fn custom_values_reflect_the_last_after_of_each_edited_field_in_the_fetched_order() {
        let mut base = sample_issue_aggregate(1, "subject", 1.into(), None, None, None, 0);
        base.custom_values = vec![
            IssueCustomValue::multiple(CustomFieldId::new(3), ["ui".to_string()]),
            IssueCustomValue::single(CustomFieldId::new(1), Some("Low".to_string())),
            IssueCustomValue::multiple(CustomFieldId::new(2), ["ui", "api"].map(String::from)),
        ];
        let diffs = vec![
            custom_field_diff(1, &["Low"], &["High"]),
            custom_field_diff(3, &["ui"], &["ui", "db", "api"]),
            custom_field_diff(1, &["High"], &["Urgent"]),
        ];

        let view = IssueView::new(&base, &diffs);

        assert_eq!(
            view.custom_values(),
            vec![
                IssueCustomValue::multiple(
                    CustomFieldId::new(3),
                    ["api", "db", "ui"].map(String::from)
                ),
                IssueCustomValue::single(CustomFieldId::new(1), Some("Urgent".to_string())),
                IssueCustomValue::multiple(CustomFieldId::new(2), ["ui", "api"].map(String::from)),
            ]
        );
    }

    #[test]
    fn a_cleared_custom_field_stays_with_no_value() {
        let mut base = sample_issue_aggregate(1, "subject", 1.into(), None, None, None, 0);
        base.custom_values = vec![IssueCustomValue::single(
            CustomFieldId::new(1),
            Some("Low".to_string()),
        )];
        let diffs = vec![custom_field_diff(1, &["Low"], &[])];

        assert_eq!(
            IssueView::new(&base, &diffs).custom_values(),
            vec![IssueCustomValue::single(CustomFieldId::new(1), None)]
        );
    }
}
