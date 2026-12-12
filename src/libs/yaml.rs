//! fixtureのYAMLを読み込み、Redmineのdomain dataへ変換する。

use std::collections::BTreeMap;

use chrono::{DateTime, Local, NaiveDate, TimeZone};
use yaml_rust::{Yaml, YamlLoader};

use crate::entities::{Attachment, Issue, IssueAggregate, Journal};
use crate::entities::{
    Category, CustomField, CustomFieldFormat, CustomFieldPossibleValue, CustomValue,
    IssueCustomValue, IssueStatus, Priority, Project, TargetVersion, TimeEntityActivity, Tracker,
    User,
};
use crate::vos::{
    AttachmentId, CategoryId, CustomFieldId, EntityIdValue, IssueId, IssueStatusId, JournalDetail,
    JournalDetailAttachment, JournalDetailAttachmentChange, JournalDetailAttr,
    JournalDetailCustomField, JournalId, PriorityId, ProjectId, TargetVersionId,
    TimeEntityActivityId, TrackerId, UserId,
};

fn parse_yaml(yaml: &str) -> Yaml {
    let yaml_all = YamlLoader::load_from_str(yaml).expect("");
    yaml_all.first().unwrap().clone()
}

fn as_integer<T>(yaml: &Yaml, key: &str) -> T
where
    T: TryFrom<i64>,
    T::Error: std::fmt::Debug,
{
    yaml[key]
        .as_i64()
        .unwrap_or_else(|| panic!("no {}", key))
        .try_into()
        .unwrap()
}

fn as_string(yaml: &Yaml, key: &str) -> String {
    yaml[key]
        .as_str()
        .unwrap_or_else(|| panic!("no {}", key))
        .to_string()
}

fn as_bool(yaml: &Yaml, key: &str) -> bool {
    yaml[key].as_bool().unwrap_or_else(|| panic!("no {}", key))
}

fn as_local_datetime(yaml: &Yaml, key: &str) -> DateTime<Local> {
    let str = yaml[key].as_str().unwrap_or_else(|| panic!("no {}", key));
    let naive_date = NaiveDate::parse_from_str(str, "%Y-%m-%d").unwrap_or_else(|error| {
        panic!("failed to parse {key} as naive datetime: {str}: {error:?}")
    });
    let naive_datetime = naive_date.and_hms_opt(0, 0, 0).unwrap();
    Local.from_local_datetime(&naive_datetime).single().unwrap()
}

fn as_u32_option(yaml: &Yaml, key: &str) -> Option<u32> {
    yaml[key].as_i64().map(|i| i.try_into().unwrap())
}

fn as_f64_option(yaml: &Yaml, key: &str) -> Option<f64> {
    yaml[key]
        .as_f64()
        .or_else(|| yaml[key].as_i64().map(|value| value as f64))
}

fn as_local_datetime_option(yaml: &Yaml, key: &str) -> Option<DateTime<Local>> {
    yaml[key].as_str().map(|s| {
        let naive_date = NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap_or_else(|error| {
            panic!("failed to parse {key} as naive datetime: {s}: {error:?}")
        });
        let naive_datetime = naive_date.and_hms_opt(0, 0, 0).unwrap();
        Local.from_local_datetime(&naive_datetime).single().unwrap()
    })
}

/// fixture内のIDまたは所属Issueが要求と異なる場合は、fixtureの不整合としてpanicする。
pub fn parse_journal(id: JournalId, issue_id: IssueId, yaml: &str) -> Journal {
    let yaml = parse_yaml(yaml);
    parse_journal_yaml_value(id, issue_id, &yaml)
}

fn parse_journal_yaml_value(id: JournalId, issue_id: IssueId, yaml: &Yaml) -> Journal {
    let parsed_id = as_integer::<u32>(yaml, "id");
    assert_eq!(
        parsed_id,
        id.get(),
        "journal id mismatch: {} != {}",
        parsed_id,
        id
    );
    let parsed_issue_id = as_integer::<u32>(yaml, "issue_id");
    assert_eq!(
        parsed_issue_id,
        issue_id.get(),
        "journal owner mismatch: {} != {}",
        parsed_issue_id,
        issue_id
    );
    let user = as_string(yaml, "user");
    let updated_on = Some(as_local_datetime(yaml, "updated_on"));
    let notes = yaml["notes"].as_str().unwrap_or_default().to_string();
    let details = yaml["details"]
        .as_vec()
        .expect("no details")
        .iter()
        .map(parse_journal_detail_yaml)
        .collect();

    Journal {
        id,
        issue_id,
        user,
        updated_on,
        details,
        notes,
    }
}

/// fixture内のIDまたは所属Issueが要求と異なる場合は、fixtureの不整合としてpanicする。
///
/// fixtureはファイル本体を持たないため、サイズは呼び出し側が渡す。ダウンロード先は、
/// Redmineと同じ形のパスを作る。
pub fn parse_attachment(
    id: AttachmentId,
    issue_id: IssueId,
    yaml: &str,
    filesize: u64,
    thumbnailable: bool,
) -> Attachment {
    let yaml = parse_yaml(yaml);
    let parsed_id = as_integer::<u32>(&yaml, "id");
    assert_eq!(
        parsed_id,
        id.get(),
        "attachment id mismatch: {} != {}",
        parsed_id,
        id
    );
    let parsed_issue_id = as_integer::<u32>(&yaml, "issue_id");
    assert_eq!(
        parsed_issue_id,
        issue_id.get(),
        "attachment owner mismatch: {} != {}",
        parsed_issue_id,
        issue_id
    );
    let filename = as_string(&yaml, "filename");
    Attachment {
        id,
        filesize,
        content_type: yaml["content_type"].as_str().map(str::to_string),
        description: yaml["description"].as_str().unwrap_or_default().to_string(),
        content_url: format!("/attachments/download/{}/{}", id, filename),
        thumbnailable,
        author: as_string(&yaml, "author"),
        created_on: as_local_datetime(&yaml, "created_on"),
        filename,
    }
}

pub fn parse_journal_detail_yaml(yaml: &yaml_rust::Yaml) -> JournalDetail {
    match as_string(yaml, "type").as_str() {
        "attr" => JournalDetail::Attr(parse_journal_detail_attr_yaml(yaml)),
        "attachment" => JournalDetail::Attachment(JournalDetailAttachment {
            id: AttachmentId::new(as_integer::<u32>(yaml, "name")),
            // Redmineの変換と同じく、空文字のファイル名は値がないものとして扱う。
            change: match (
                yaml["old"].as_str().filter(|filename| !filename.is_empty()),
                yaml["new"].as_str().filter(|filename| !filename.is_empty()),
            ) {
                (None, Some(filename)) => JournalDetailAttachmentChange::Added {
                    filename: filename.to_string(),
                },
                (Some(filename), None) => JournalDetailAttachmentChange::Deleted {
                    filename: filename.to_string(),
                },
                _ => panic!("attachment detail must have exactly one of old or new"),
            },
        }),
        // seederがnameを文字列で読むため、IDも文字列で書く。
        "cf" => JournalDetail::CustomField(JournalDetailCustomField {
            id: CustomFieldId::new(
                as_string(yaml, "name")
                    .parse()
                    .expect("custom field detail name must be an id"),
            ),
            old: yaml["old"]
                .as_str()
                .filter(|value| !value.is_empty())
                .map(str::to_string),
            new: yaml["new"]
                .as_str()
                .filter(|value| !value.is_empty())
                .map(str::to_string),
        }),
        detail_type => panic!("unsupported journal detail type: {}", detail_type),
    }
}

pub fn parse_journal_detail_attr_yaml(yaml: &yaml_rust::Yaml) -> JournalDetailAttr {
    match as_string(yaml, "name").as_str() {
        "status_id" => JournalDetailAttr::StatusId {
            old: IssueStatusId::new(as_integer::<u32>(yaml, "old")),
            new: IssueStatusId::new(as_integer::<u32>(yaml, "new")),
        },
        "tracker_id" => JournalDetailAttr::TrackerId {
            old: TrackerId::new(as_integer::<u32>(yaml, "old")),
            new: TrackerId::new(as_integer::<u32>(yaml, "new")),
        },
        "project_id" => JournalDetailAttr::ProjectId {
            old: ProjectId::new(as_integer::<u32>(yaml, "old")),
            new: ProjectId::new(as_integer::<u32>(yaml, "new")),
        },
        "subject" => JournalDetailAttr::Subject {
            old: as_string(yaml, "old"),
            new: as_string(yaml, "new"),
        },
        "description" => JournalDetailAttr::Description {
            old: as_string(yaml, "old"),
            new: as_string(yaml, "new"),
        },
        "category_id" => JournalDetailAttr::CategoryId {
            old: as_u32_option(yaml, "old").map(CategoryId::new),
            new: as_u32_option(yaml, "new").map(CategoryId::new),
        },
        "assigned_to_id" => JournalDetailAttr::AssignedToId {
            old: as_u32_option(yaml, "old").map(UserId::new),
            new: as_u32_option(yaml, "new").map(UserId::new),
        },
        "priority_id" => JournalDetailAttr::PriorityId {
            old: PriorityId::new(as_integer::<u32>(yaml, "old")),
            new: PriorityId::new(as_integer::<u32>(yaml, "new")),
        },
        "fixed_version_id" => JournalDetailAttr::FixedVersionId {
            old: as_u32_option(yaml, "old").map(TargetVersionId::new),
            new: as_u32_option(yaml, "new").map(TargetVersionId::new),
        },
        "author_id" => JournalDetailAttr::AuthorId {
            old: UserId::new(as_integer::<u32>(yaml, "old")),
            new: UserId::new(as_integer::<u32>(yaml, "new")),
        },
        "start_date" => JournalDetailAttr::StartDate {
            old: as_local_datetime_option(yaml, "old"),
            new: as_local_datetime_option(yaml, "new"),
        },
        "due_date" => JournalDetailAttr::DueDate {
            old: as_local_datetime_option(yaml, "old"),
            new: as_local_datetime_option(yaml, "new"),
        },
        "done_ratio" => JournalDetailAttr::DoneRatio {
            old: as_integer::<u16>(yaml, "old"),
            new: as_integer::<u16>(yaml, "new"),
        },
        "estimated_hours" => JournalDetailAttr::EstimatedHours {
            old: as_f64_option(yaml, "old"),
            new: as_f64_option(yaml, "new"),
        },
        "parent_id" => JournalDetailAttr::ParentId {
            old: as_u32_option(yaml, "old").map(IssueId::new),
            new: as_u32_option(yaml, "new").map(IssueId::new),
        },
        "is_private" => JournalDetailAttr::IsPrivate {
            old: as_bool(yaml, "old"),
            new: as_bool(yaml, "new"),
        },
        attr_name => panic!("unsupported journal detail attr: {}", attr_name),
    }
}

/// fixture内のIDが要求IDと異なる場合は、fixtureの不整合としてpanicする。
pub fn parse_issue(id: IssueId, yaml: &str) -> IssueAggregate {
    let yaml = parse_yaml(yaml);
    let parsed_id = as_integer::<u32>(&yaml, "id");
    assert_eq!(
        parsed_id,
        id.get(),
        "issue id mismatch: {} != {}",
        parsed_id,
        id
    );
    let subject = as_string(&yaml, "subject");
    let author_id = UserId::new(as_integer::<u32>(&yaml, "author_id"));
    let created_on = as_local_datetime(&yaml, "created_on");
    let updated_on = as_local_datetime(&yaml, "updated_on");
    let project_id = ProjectId::new(as_integer::<u32>(&yaml, "project_id"));
    let tracker_id = TrackerId::new(as_integer::<u32>(&yaml, "tracker_id"));
    let status_id = IssueStatusId::new(as_integer::<u32>(&yaml, "status_id"));
    let priority_id = PriorityId::new(as_integer::<u32>(&yaml, "priority_id"));
    let assigned_to_id = as_u32_option(&yaml, "assigned_to_id").map(UserId::new);
    let target_version_id = as_u32_option(&yaml, "target_version_id").map(TargetVersionId::new);
    let start_date = as_local_datetime_option(&yaml, "start_date");
    let due_date = as_local_datetime_option(&yaml, "due_date");
    let done_ratio = as_integer::<u16>(&yaml, "done_ratio");
    let estimated_hours = as_f64_option(&yaml, "estimated_hours");
    let total_spent_hours = as_f64_option(&yaml, "total_spent_hours");
    let category_id = as_u32_option(&yaml, "category_id").map(CategoryId::new);
    let description = as_string(&yaml, "description");
    let parent_id = as_u32_option(&yaml, "parent_id").map(IssueId::new);
    IssueAggregate {
        issue: Issue {
            id,
            project_id,
            subject: subject.clone(),
            description: description.clone(),
            status_id,
        },
        author_id,
        created_on,
        updated_on,
        tracker_id,
        priority_id,
        assigned_to_id,
        target_version_id,
        start_date,
        due_date,
        done_ratio,
        estimated_hours,
        total_spent_hours,
        category_id,
        parent_id,
        // Journalは別のfixtureファイルで管理しており、Issueのfixtureには含めない。
        journals: vec![],
        attachments: vec![],
        custom_values: parse_issue_custom_values(&yaml),
    }
}

fn parse_issue_custom_values(yaml: &Yaml) -> Vec<IssueCustomValue> {
    yaml["custom_fields"]
        .as_vec()
        .into_iter()
        .flatten()
        .map(|entry| {
            let value = match &entry["value"] {
                Yaml::Array(values) => CustomValue::Multiple(
                    values
                        .iter()
                        .map(|value| {
                            value
                                .as_str()
                                .expect("custom field values must be strings")
                                .to_string()
                        })
                        .collect(),
                ),
                _ => CustomValue::Single(as_string(entry, "value")),
            };
            IssueCustomValue {
                id: CustomFieldId::new(as_integer::<u32>(entry, "id")),
                value,
            }
        })
        .collect()
}

fn parse_master_entries<T>(yaml: &Yaml, key: &str, parse: impl Fn(&Yaml) -> T) -> Vec<T> {
    yaml[key]
        .as_vec()
        .unwrap_or_else(|| panic!("no {}", key))
        .iter()
        .map(parse)
        .collect()
}

pub fn parse_users(yaml: &str) -> Vec<User> {
    let yaml = parse_yaml(yaml);
    parse_master_entries(&yaml, "users", |entry| User {
        id: UserId::new(as_integer::<u32>(entry, "id")),
        name: as_string(entry, "name"),
    })
}

pub fn parse_issue_statuses(yaml: &str) -> Vec<IssueStatus> {
    let yaml = parse_yaml(yaml);
    parse_master_entries(&yaml, "issue_statuses", |entry| IssueStatus {
        id: IssueStatusId::new(as_integer::<u32>(entry, "id")),
        name: as_string(entry, "name"),
        is_closed: as_bool(entry, "is_closed"),
    })
}

pub fn parse_priorities(yaml: &str) -> Vec<Priority> {
    let yaml = parse_yaml(yaml);
    parse_master_entries(&yaml, "priorities", |entry| Priority {
        id: PriorityId::new(as_integer::<u32>(entry, "id")),
        name: as_string(entry, "name"),
    })
}

pub fn parse_projects(yaml: &str) -> Vec<Project> {
    let yaml = parse_yaml(yaml);
    parse_master_entries(&yaml, "projects", |entry| Project {
        id: ProjectId::new(as_integer::<u32>(entry, "id")),
        name: as_string(entry, "name"),
    })
}

pub fn parse_trackers(yaml: &str) -> Vec<Tracker> {
    let yaml = parse_yaml(yaml);
    parse_master_entries(&yaml, "trackers", |entry| Tracker {
        id: TrackerId::new(as_integer::<u32>(entry, "id")),
        name: as_string(entry, "name"),
    })
}

pub fn parse_target_versions(yaml: &str) -> Vec<TargetVersion> {
    let yaml = parse_yaml(yaml);
    parse_master_entries(&yaml, "target_versions", |entry| TargetVersion {
        id: TargetVersionId::new(as_integer::<u32>(entry, "id")),
        name: as_string(entry, "name"),
        project_id: ProjectId::new(as_integer::<u32>(entry, "project_id")),
    })
}

pub fn parse_categories(yaml: &str) -> Vec<Category> {
    let yaml = parse_yaml(yaml);
    parse_master_entries(&yaml, "categories", |entry| Category {
        id: CategoryId::new(as_integer::<u32>(entry, "id")),
        name: as_string(entry, "name"),
        project_id: ProjectId::new(as_integer::<u32>(entry, "project_id")),
    })
}

pub fn parse_time_entity_activities(yaml: &str) -> Vec<TimeEntityActivity> {
    let yaml = parse_yaml(yaml);
    parse_master_entries(&yaml, "time_entity_activities", |entry| {
        TimeEntityActivity {
            id: TimeEntityActivityId::new(as_integer::<u32>(entry, "id")),
            name: as_string(entry, "name"),
            is_default: as_bool(entry, "is_default"),
        }
    })
}

/// `customized_type`がないエントリはIssue用として扱う。
fn issue_custom_field_entries(yaml: &Yaml) -> impl Iterator<Item = &Yaml> {
    yaml["custom_fields"]
        .as_vec()
        .expect("no custom_fields")
        .iter()
        .filter(|entry| entry["customized_type"].as_str().unwrap_or("issue") == "issue")
}

pub fn parse_issue_custom_fields(yaml: &str) -> Vec<CustomField> {
    let yaml = parse_yaml(yaml);
    issue_custom_field_entries(&yaml)
        .map(|entry| {
            let format = CustomFieldFormat::from(as_string(entry, "field_format").as_str());
            let possible_values = custom_field_possible_values(entry, &format);
            CustomField {
                id: CustomFieldId::new(as_integer::<u32>(entry, "id")),
                name: as_string(entry, "name"),
                format,
                multiple: entry["multiple"].as_bool().unwrap_or(false),
                possible_values,
            }
        })
        .collect()
}

/// Issue用の定義ごとに、有効なトラッカーを返す。
pub fn parse_issue_custom_field_trackers(yaml: &str) -> BTreeMap<CustomFieldId, Vec<TrackerId>> {
    let yaml = parse_yaml(yaml);
    issue_custom_field_entries(&yaml)
        .map(|entry| {
            let tracker_ids = entry["tracker_ids"]
                .as_vec()
                .into_iter()
                .flatten()
                .map(|id| {
                    TrackerId::new(
                        id.as_i64()
                            .and_then(|id| u32::try_from(id).ok())
                            .expect("tracker_ids must be ids"),
                    )
                })
                .collect();
            (
                CustomFieldId::new(as_integer::<u32>(entry, "id")),
                tracker_ids,
            )
        })
        .collect()
}

/// fixtureの定義をseedしたRedmineが、`GET /custom_fields.json`で返す選択肢を組み立てる。
fn custom_field_possible_values(
    entry: &Yaml,
    format: &CustomFieldFormat,
) -> Vec<CustomFieldPossibleValue> {
    let possible_value = |value: String, label: String| CustomFieldPossibleValue { value, label };
    match format {
        // Redmineはboolの選択肢を保存せず、`1`と`0`に表示名を付けて返す。seedしたRedmineの英語の表示名に揃える。
        CustomFieldFormat::Bool => vec![
            possible_value("1".to_string(), "Yes".to_string()),
            possible_value("0".to_string(), "No".to_string()),
        ],
        CustomFieldFormat::Enumeration => entry["enumerations"]
            .as_vec()
            .into_iter()
            .flatten()
            .map(|enumeration| {
                possible_value(
                    as_integer::<u32>(enumeration, "id").to_string(),
                    as_string(enumeration, "name"),
                )
            })
            .collect(),
        _ => entry["possible_values"]
            .as_vec()
            .into_iter()
            .flatten()
            .map(|value| {
                let value = value.as_str().expect("possible_values must be strings");
                possible_value(value.to_string(), value.to_string())
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        parse_categories, parse_issue, parse_issue_custom_field_trackers,
        parse_issue_custom_fields, parse_issue_statuses, parse_journal, parse_journal_detail_yaml,
        parse_priorities, parse_projects, parse_target_versions, parse_time_entity_activities,
        parse_trackers, parse_users, parse_yaml,
    };
    use crate::entities::{
        CustomField, CustomFieldFormat, CustomFieldPossibleValue, CustomValue, IssueCustomValue,
    };
    use crate::vos::TrackerId;
    use crate::vos::{
        AttachmentId, CustomFieldId, IssueId, IssueStatusId, JournalDetail,
        JournalDetailAttachmentChange, JournalDetailAttr, JournalDetailCustomField, JournalId,
    };
    use std::collections::BTreeMap;

    #[test]
    fn parse_master_fixtures_preserves_order_and_values() {
        let users = parse_users(include_str!("../../datas/users.yml"));
        assert_eq!(users.len(), 2);
        assert_eq!(users[0].name, "user1");

        let statuses = parse_issue_statuses(include_str!("../../datas/issue_statuses.yml"));
        assert_eq!(statuses.len(), 6);
        assert_eq!(statuses[4].name, "完了(closed)");
        assert!(statuses[4].is_closed);

        let priorities = parse_priorities(include_str!("../../datas/priorities.yml"));
        assert_eq!(priorities.len(), 4);
        assert_eq!(priorities[0].name, "major");

        let projects = parse_projects(include_str!("../../datas/projects.yml"));
        assert_eq!(projects.len(), 2);
        assert_eq!(projects[0].name, "Sample Project");

        let trackers = parse_trackers(include_str!("../../datas/trackers.yml"));
        assert_eq!(trackers.len(), 3);
        assert_eq!(trackers[1].name, "Feature");

        let versions = parse_target_versions(include_str!("../../datas/target_versions.yml"));
        assert_eq!(versions.len(), 3);
        assert_eq!(versions[0].name, "v1.2.3");
        assert_eq!(versions[2].project_id, crate::vos::ProjectId::new(2));

        let categories = parse_categories(include_str!("../../datas/categories.yml"));
        assert_eq!(categories.len(), 3);
        assert_eq!(categories[0].name, "category1");
        assert_eq!(categories[2].project_id, crate::vos::ProjectId::new(2));

        let activities =
            parse_time_entity_activities(include_str!("../../datas/time_entity_activities.yml"));
        assert_eq!(activities.len(), 3);
        assert_eq!(activities[0].name, "設計");
        assert!(activities[0].is_default);
    }

    #[test]
    fn parse_issue_custom_fields_builds_possible_values_like_redmine() {
        let yaml = r#"
custom_fields:
  - id: 1
    name: Reviewers
    field_format: user
    multiple: true
  - id: 3
    name: Severity
    field_format: list
    possible_values: [Low, High]
  - id: 6
    name: Approved
    field_format: bool
  - id: 7
    name: Component
    field_format: enumeration
    enumerations:
      - id: 2
        name: Backend
"#;

        assert_eq!(
            parse_issue_custom_fields(yaml),
            vec![
                CustomField {
                    id: CustomFieldId::new(1),
                    name: "Reviewers".to_string(),
                    format: CustomFieldFormat::User,
                    multiple: true,
                    possible_values: vec![],
                },
                CustomField {
                    id: CustomFieldId::new(3),
                    name: "Severity".to_string(),
                    format: CustomFieldFormat::List,
                    multiple: false,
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
                    possible_values: vec![possible_value("1", "Yes"), possible_value("0", "No")],
                },
                CustomField {
                    id: CustomFieldId::new(7),
                    name: "Component".to_string(),
                    format: CustomFieldFormat::Enumeration,
                    multiple: false,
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
  - id: 11
    name: Department
    field_format: string
    customized_type: user
"#;

        let ids = parse_issue_custom_fields(yaml)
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
            parse_issue_custom_field_trackers(yaml),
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
        let aggregate = parse_issue(IssueId::new(1), include_str!("../../datas/issues/1.yml"));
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

        let aggregate = parse_issue(IssueId::new(1), &yaml);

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
        let aggregate = parse_issue(IssueId::new(1), ISSUE_YAML_WITHOUT_CUSTOM_FIELDS);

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
done_ratio: 0
description: \"\"
";

    #[test]
    #[should_panic(expected = "issue id mismatch: 1 != 2")]
    fn parse_issue_panics_when_id_does_not_match_yaml() {
        parse_issue(IssueId::new(2), include_str!("../../datas/issues/1.yml"));
    }

    #[test]
    fn parse_journal_reads_notes_and_details_from_yaml_string() {
        let journal = parse_journal(
            JournalId::new(1),
            IssueId::new(3),
            include_str!("../../datas/journals/1.yml"),
        );
        assert_eq!(journal.details.len(), 1);
        assert!(journal.notes.is_empty());

        let journal = parse_journal(
            JournalId::new(3),
            IssueId::new(3),
            include_str!("../../datas/journals/3.yml"),
        );
        assert!(journal.notes.starts_with("### h3"));
        assert!(journal.details.is_empty());
    }

    #[test]
    #[should_panic(expected = "journal id mismatch: 1 != 2")]
    fn parse_journal_panics_when_id_does_not_match_yaml() {
        parse_journal(
            JournalId::new(2),
            IssueId::new(3),
            include_str!("../../datas/journals/1.yml"),
        );
    }

    #[test]
    #[should_panic(expected = "journal owner mismatch: 3 != 4")]
    fn parse_journal_panics_when_owner_does_not_match_yaml() {
        parse_journal(
            JournalId::new(1),
            IssueId::new(4),
            include_str!("../../datas/journals/1.yml"),
        );
    }

    #[test]
    fn parse_journal_detail_reads_added_attachment() {
        let yaml = parse_yaml("type: attachment\nname: 1\nnew: sample.png");

        let JournalDetail::Attachment(attachment) = parse_journal_detail_yaml(&yaml) else {
            panic!("attachment detail was not parsed");
        };
        assert_eq!(attachment.id, AttachmentId::new(1));
        assert_eq!(
            attachment.change,
            JournalDetailAttachmentChange::Added {
                filename: "sample.png".to_string()
            }
        );
    }

    #[test]
    fn parse_journal_detail_treats_an_empty_filename_as_no_value() {
        let yaml = parse_yaml("type: attachment\nname: 1\nold: sample.png\nnew: ''");

        let JournalDetail::Attachment(attachment) = parse_journal_detail_yaml(&yaml) else {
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
        let yaml = parse_yaml("type: cf\nname: '4'\nold: docs\nnew: ''");

        let JournalDetail::CustomField(field) = parse_journal_detail_yaml(&yaml) else {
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
    fn parse_journal_reads_all_fields_from_demo_fixture() {
        assert_journal_1();
        assert_journal_2();
        assert_journal_3();
    }

    fn assert_journal_1() {
        let journal = parse_journal(
            JournalId::new(1),
            IssueId::new(3),
            include_str!("../../datas/journals/1.yml"),
        );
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
            _ => panic!("journal 1 should have a status_id detail"),
        }
    }

    fn assert_journal_2() {
        let journal = parse_journal(
            JournalId::new(2),
            IssueId::new(3),
            include_str!("../../datas/journals/2.yml"),
        );
        assert_eq!(journal.id, JournalId::new(2));
        assert_eq!(journal.issue_id, IssueId::new(3));
        assert_eq!(journal.user, "user1");
        assert_eq!(
            journal
                .updated_on
                .expect("updated_on should be set")
                .format("%Y-%m-%d")
                .to_string(),
            "2026-02-16"
        );
        assert_eq!(journal.notes, "");
        assert_eq!(journal.details.len(), 1);
        match &journal.details[0] {
            JournalDetail::Attr(JournalDetailAttr::DueDate { old, new }) => {
                let old = old.as_ref().expect("due_date.old should be set");
                let new = new.as_ref().expect("due_date.new should be set");
                assert_eq!(old.format("%Y-%m-%d").to_string(), "2026-02-16");
                assert_eq!(new.format("%Y-%m-%d").to_string(), "2026-02-17");
            }
            _ => panic!("journal 2 should have a due_date detail"),
        }
    }

    fn assert_journal_3() {
        let journal = parse_journal(
            JournalId::new(3),
            IssueId::new(3),
            include_str!("../../datas/journals/3.yml"),
        );
        assert_eq!(journal.id, JournalId::new(3));
        assert_eq!(journal.issue_id, IssueId::new(3));
        assert_eq!(journal.user, "user1");
        assert_eq!(
            journal
                .updated_on
                .expect("updated_on should be set")
                .format("%Y-%m-%d")
                .to_string(),
            "2026-02-16"
        );
        assert_eq!(journal.notes, crate::test_support::SAMPLE_MARKDOWN);
        assert!(journal.details.is_empty());
    }
}
