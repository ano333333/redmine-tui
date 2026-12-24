//! 検証済みのfixtureをWebデモのdomain型へ変換する。

use std::collections::BTreeMap;

use chrono::{DateTime, Local, NaiveDate, TimeZone};
use fixture_data::{
    AttachmentRecord, CustomFieldRecord, CustomizedType, IssueRecord, JournalRecord, Value,
};

use crate::entities::{
    Attachment, CustomField, CustomFieldFormat, CustomFieldPossibleValue, CustomValue, Issue,
    IssueAggregate, IssueCustomValue, Journal,
};
use crate::vos::{
    AttachmentId, CategoryId, CustomFieldId, IssueId, IssueStatusId, JournalId, PriorityId,
    ProjectId, TargetVersionId, TrackerId, UserId,
};

fn local_midnight(date: NaiveDate) -> DateTime<Local> {
    Local
        .from_local_datetime(&date.and_hms_opt(0, 0, 0).unwrap())
        .single()
        .unwrap()
}

impl From<JournalRecord> for Journal {
    fn from(record: JournalRecord) -> Self {
        Self {
            id: JournalId::new(record.id),
            issue_id: IssueId::new(record.issue_id),
            user: record.user,
            updated_on: Some(local_midnight(record.updated_on)),
            details: record.details.into_iter().map(Into::into).collect(),
            notes: record.notes.unwrap_or_default(),
        }
    }
}

pub fn attachment(record: AttachmentRecord, filesize: u64) -> Attachment {
    Attachment {
        id: AttachmentId::new(record.id),
        filesize,
        content_type: record.content_type,
        description: record.description.unwrap_or_default(),
        content_url: format!("/attachments/download/{}/{}", record.id, record.filename),
        thumbnailable: false,
        author: record.author,
        created_on: local_midnight(record.created_on),
        filename: record.filename,
    }
}

impl From<IssueRecord> for IssueAggregate {
    fn from(record: IssueRecord) -> Self {
        Self {
            issue: Issue {
                id: IssueId::new(record.id),
                project_id: ProjectId::new(record.project_id),
                subject: record.subject,
                description: record.description,
                status_id: IssueStatusId::new(record.status_id),
            },
            author_id: UserId::new(record.author_id),
            created_on: local_midnight(record.created_on),
            updated_on: local_midnight(record.updated_on),
            tracker_id: TrackerId::new(record.tracker_id),
            priority_id: PriorityId::new(record.priority_id),
            assigned_to_id: record.assigned_to_id.map(UserId::new),
            target_version_id: record.target_version_id.map(TargetVersionId::new),
            start_date: record.start_date.map(local_midnight),
            due_date: record.due_date.map(local_midnight),
            done_ratio: record.done_ratio,
            estimated_hours: record.estimated_hours,
            total_spent_hours: record.total_spent_hours,
            category_id: record.category_id.map(CategoryId::new),
            parent_id: record.parent_id.map(IssueId::new),
            journals: vec![],
            attachments: vec![],
            custom_values: record
                .custom_values
                .into_iter()
                .map(|field| IssueCustomValue {
                    id: CustomFieldId::new(field.custom_field_id),
                    value: match field.value {
                        Value::Single(value) => CustomValue::Single(value),
                        Value::Multiple(values) => CustomValue::Multiple(values),
                    },
                })
                .collect(),
        }
    }
}

pub fn issue_custom_fields(
    records: Vec<CustomFieldRecord>,
) -> (Vec<CustomField>, BTreeMap<CustomFieldId, Vec<TrackerId>>) {
    let mut fields = Vec::new();
    let mut trackers = BTreeMap::new();
    for record in records {
        if record.customized_type != CustomizedType::Issue {
            continue;
        }
        let id = CustomFieldId::new(record.id);
        let format = CustomFieldFormat::from(record.field_format.as_str());
        let possible_value =
            |value: String, label: String| CustomFieldPossibleValue { value, label };
        let possible_values = match format {
            // seedしたRedmineが返す英語の表示名に揃える。
            CustomFieldFormat::Bool => vec![
                possible_value("1".to_string(), "Yes".to_string()),
                possible_value("0".to_string(), "No".to_string()),
            ],
            CustomFieldFormat::Enumeration => record
                .enumerations
                .into_iter()
                .map(|entry| possible_value(entry.id.to_string(), entry.name))
                .collect(),
            _ => record
                .possible_values
                .into_iter()
                .map(|value| possible_value(value.clone(), value))
                .collect(),
        };
        fields.push(CustomField {
            id,
            name: record.name,
            format,
            multiple: record.multiple,
            is_required: record.is_required,
            possible_values,
        });
        trackers.insert(
            id,
            record
                .tracker_ids
                .unwrap_or_default()
                .into_iter()
                .map(TrackerId::new)
                .collect(),
        );
    }
    (fields, trackers)
}

#[cfg(test)]
mod tests {
    use super::issue_custom_fields;
    use crate::entities::{
        CustomField, CustomFieldFormat, CustomFieldPossibleValue, CustomValue, IssueCustomValue,
    };
    use crate::entities::{IssueAggregate, Journal};
    use crate::vos::TrackerId;
    use crate::vos::{
        CustomFieldId, IssueId, IssueStatusId, JournalDetail, JournalDetailAttachmentChange,
        JournalDetailAttr, JournalDetailCustomField, JournalId,
    };
    use std::collections::BTreeMap;

    #[test]
    fn parse_issue_custom_fields_builds_possible_values_like_redmine() {
        let yaml = r#"
custom_fields:
  - id: 1
    name: Reviewers
    field_format: user
    tracker_ids: [1]
    multiple: true
  - id: 3
    name: Severity
    field_format: list
    tracker_ids: [1]
    is_required: true
    possible_values: [Low, High]
  - id: 6
    name: Approved
    field_format: bool
    tracker_ids: [1]
  - id: 7
    name: Component
    field_format: enumeration
    tracker_ids: [1]
    enumerations:
      - id: 2
        name: Backend
"#;

        assert_eq!(
            issue_custom_fields(fixture_data::parse_custom_fields(yaml).unwrap()).0,
            vec![
                CustomField {
                    id: CustomFieldId::new(1),
                    name: "Reviewers".to_string(),
                    format: CustomFieldFormat::User,
                    multiple: true,
                    is_required: false,
                    possible_values: vec![],
                },
                CustomField {
                    id: CustomFieldId::new(3),
                    name: "Severity".to_string(),
                    format: CustomFieldFormat::List,
                    multiple: false,
                    is_required: true,
                    possible_values: vec![
                        possible_value("Low", "Low"),
                        possible_value("High", "High")
                    ],
                },
                CustomField {
                    id: CustomFieldId::new(6),
                    name: "Approved".to_string(),
                    format: CustomFieldFormat::Bool,
                    multiple: false,
                    is_required: false,
                    possible_values: vec![possible_value("1", "Yes"), possible_value("0", "No")],
                },
                CustomField {
                    id: CustomFieldId::new(7),
                    name: "Component".to_string(),
                    format: CustomFieldFormat::Enumeration,
                    multiple: false,
                    is_required: false,
                    possible_values: vec![possible_value("2", "Backend")],
                },
            ]
        );
    }

    #[test]
    fn parse_issue_custom_fields_skips_fields_of_other_customized_types() {
        let yaml = r#"
custom_fields:
  - id: 10
    name: Build
    field_format: string
    customized_type: issue
    tracker_ids: [1]
  - id: 11
    name: Department
    field_format: string
    customized_type: user
"#;

        let ids = issue_custom_fields(fixture_data::parse_custom_fields(yaml).unwrap())
            .0
            .into_iter()
            .map(|field| field.id)
            .collect::<Vec<_>>();
        assert_eq!(ids, vec![CustomFieldId::new(10)]);
    }

    #[test]
    fn parse_issue_custom_field_trackers_reads_tracker_ids_of_issue_fields() {
        let yaml = r#"
custom_fields:
  - id: 10
    name: Build
    field_format: string
    tracker_ids: [1, 3]
  - id: 11
    name: Department
    field_format: string
    customized_type: user
"#;

        assert_eq!(
            issue_custom_fields(fixture_data::parse_custom_fields(yaml).unwrap()).1,
            BTreeMap::from([(
                CustomFieldId::new(10),
                vec![TrackerId::new(1), TrackerId::new(3)]
            )])
        );
    }

    fn possible_value(value: &str, label: &str) -> CustomFieldPossibleValue {
        CustomFieldPossibleValue {
            value: value.to_string(),
            label: label.to_string(),
        }
    }

    #[test]
    fn parse_issue_reads_fields_from_yaml_string() {
        let aggregate = IssueAggregate::from(
            fixture_data::parse_issue(ISSUE_YAML_WITHOUT_CUSTOM_FIELDS).unwrap(),
        );
        assert_eq!(aggregate.issue.id, IssueId::new(1));
        assert_eq!(aggregate.issue.subject, "issue1");
        assert_eq!(aggregate.author_id, crate::vos::UserId::new(1001));
        assert_eq!(aggregate.issue.project_id, crate::vos::ProjectId::new(1));
        assert_eq!(aggregate.issue.status_id, IssueStatusId::new(3));
        assert_eq!(aggregate.done_ratio, 100);
        assert_eq!(aggregate.parent_id, Some(IssueId::new(3)));
    }

    #[test]
    fn parse_issue_reads_custom_values_by_value_shape() {
        let yaml = format!(
            "{ISSUE_YAML_WITHOUT_CUSTOM_FIELDS}custom_fields:\n  - id: 4\n    value: [ui, api]\n  - id: 3\n    value: High\n"
        );

        let aggregate = IssueAggregate::from(fixture_data::parse_issue(&yaml).unwrap());

        assert_eq!(
            aggregate.custom_values,
            vec![
                IssueCustomValue {
                    id: CustomFieldId::new(4),
                    value: CustomValue::Multiple(vec!["ui".to_string(), "api".to_string()]),
                },
                IssueCustomValue {
                    id: CustomFieldId::new(3),
                    value: CustomValue::Single("High".to_string()),
                },
            ]
        );
    }

    #[test]
    fn parse_issue_without_custom_fields_has_no_custom_values() {
        let aggregate = IssueAggregate::from(
            fixture_data::parse_issue(ISSUE_YAML_WITHOUT_CUSTOM_FIELDS).unwrap(),
        );

        assert_eq!(aggregate.custom_values, vec![]);
    }

    const ISSUE_YAML_WITHOUT_CUSTOM_FIELDS: &str = "\
id: 1
subject: issue1
author_id: 1001
created_on: 2026-01-01
updated_on: 2026-01-04
project_id: 1
tracker_id: 1
status_id: 3
priority_id: 1
done_ratio: 100
parent_id: 3
description: \"\"
";

    fn journal(detail: &str) -> Journal {
        let source = format!(
            "id: 1\nissue_id: 3\nuser: user1\nupdated_on: 2026-02-10\nnotes:\ndetails: [{{{detail}}}]"
        );
        Journal::from(fixture_data::parse_journal(&source).unwrap())
    }

    #[test]
    fn parse_journal_detail_reads_added_attachment() {
        let mut journal = journal("type: attachment, name: 1, new: sample.png");

        let JournalDetail::Attachment(attachment) = journal.details.remove(0) else {
            panic!("attachment detail was not parsed");
        };
        assert_eq!(
            attachment.change,
            JournalDetailAttachmentChange::Added {
                filename: "sample.png".to_string()
            }
        );
    }

    #[test]
    fn parse_journal_detail_treats_an_empty_filename_as_no_value() {
        let mut journal = journal("type: attachment, name: 1, old: sample.png, new: ''");

        let JournalDetail::Attachment(attachment) = journal.details.remove(0) else {
            panic!("attachment detail was not parsed");
        };
        assert_eq!(
            attachment.change,
            JournalDetailAttachmentChange::Deleted {
                filename: "sample.png".to_string()
            }
        );
    }

    #[test]
    fn parse_journal_detail_reads_custom_field_change() {
        let mut journal = journal("type: cf, name: '4', old: docs, new: ''");

        let JournalDetail::CustomField(field) = journal.details.remove(0) else {
            panic!("custom field detail was not parsed");
        };
        assert_eq!(
            field,
            JournalDetailCustomField {
                id: CustomFieldId::new(4),
                old: Some("docs".to_string()),
                new: None,
            }
        );
    }

    #[test]
    fn journal_preserves_ids_and_numeric_status_changes() {
        let journal = journal("type: attr, name: status_id, old: 1, new: 2");
        assert_eq!(journal.id, JournalId::new(1));
        assert_eq!(journal.issue_id, IssueId::new(3));
        assert_eq!(journal.user, "user1");
        assert_eq!(
            journal
                .updated_on
                .expect("updated_on should be set")
                .format("%Y-%m-%d")
                .to_string(),
            "2026-02-10"
        );
        assert_eq!(journal.notes, "");
        assert_eq!(journal.details.len(), 1);
        match &journal.details[0] {
            JournalDetail::Attr(JournalDetailAttr::StatusId { old, new }) => {
                assert_eq!(*old, IssueStatusId::new(1));
                assert_eq!(*new, IssueStatusId::new(2));
            }
            _ => panic!("journal should have a status_id detail"),
        }
    }

    #[test]
    fn journal_preserves_changed_dates() {
        let journal = journal("type: attr, name: due_date, old: 2026-02-16, new: 2026-02-17");
        match &journal.details[0] {
            JournalDetail::Attr(JournalDetailAttr::DueDate { old, new }) => {
                let old = old.as_ref().expect("due_date.old should be set");
                let new = new.as_ref().expect("due_date.new should be set");
                assert_eq!(old.format("%Y-%m-%d").to_string(), "2026-02-16");
                assert_eq!(new.format("%Y-%m-%d").to_string(), "2026-02-17");
            }
            _ => panic!("journal should have a due_date detail"),
        }
    }

    #[test]
    fn journal_preserves_multiline_notes() {
        let journal = Journal::from(fixture_data::parse_journal(
            "id: 3\nissue_id: 3\nuser: user1\nupdated_on: 2026-02-16\nnotes: |-\n  first\n  second\ndetails: []",
        ).unwrap());
        assert_eq!(journal.notes, "first\nsecond");
        assert!(journal.details.is_empty());
    }
}
