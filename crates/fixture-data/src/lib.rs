//! WebデモとRedmine seederで共有するYAML fixtureの読み取りと検証。

use chrono::NaiveDate;
use serde::{Deserialize, de::DeserializeOwned};

#[derive(Debug, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum CustomizedType {
    #[default]
    Issue,
    User,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub enum Value {
    Single(String),
    Multiple(Vec<String>),
}

#[derive(Debug, Deserialize)]
pub struct NamedRecord {
    pub id: u32,
    #[serde(deserialize_with = "text")]
    pub name: String,
}

#[derive(Debug, Deserialize)]
pub struct ProjectScopedRecord {
    pub id: u32,
    #[serde(deserialize_with = "text")]
    pub name: String,
    pub project_id: u32,
}

#[derive(Debug, Deserialize)]
pub struct IssueStatusRecord {
    pub id: u32,
    #[serde(deserialize_with = "text")]
    pub name: String,
    pub is_closed: bool,
}

#[derive(Debug, Deserialize)]
pub struct ActivityRecord {
    pub id: u32,
    #[serde(deserialize_with = "text")]
    pub name: String,
    pub is_default: bool,
}

impl ActivityRecord {
    // Redmineでは優先度と作業分類が同じenumerationsテーブルを使う。
    pub fn enumeration_id(&self) -> Option<u32> {
        self.id.checked_add(10_000)
    }
}

#[derive(Debug, Deserialize)]
pub struct CustomFieldRecord {
    pub id: u32,
    #[serde(default)]
    pub customized_type: CustomizedType,
    #[serde(deserialize_with = "text")]
    pub name: String,
    #[serde(deserialize_with = "text")]
    pub field_format: String,
    #[serde(default)]
    pub multiple: bool,
    #[serde(default)]
    pub is_required: bool,
    #[serde(default)]
    pub possible_values: Vec<String>,
    #[serde(default)]
    pub enumerations: Vec<NamedRecord>,
    pub tracker_ids: Option<Vec<u32>>,
}

impl CustomFieldRecord {
    pub fn tracker_ids(&self) -> &[u32] {
        self.tracker_ids.as_deref().unwrap_or_default()
    }
}

#[derive(Debug, Deserialize)]
pub struct CustomValueRecord {
    #[serde(rename = "id")]
    pub custom_field_id: u32,
    pub value: Value,
}

#[derive(Debug, Deserialize)]
pub struct IssueRecord {
    pub id: u32,
    #[serde(deserialize_with = "text")]
    pub subject: String,
    pub author_id: u32,
    pub created_on: NaiveDate,
    pub updated_on: NaiveDate,
    pub project_id: u32,
    pub tracker_id: u32,
    pub status_id: u32,
    pub priority_id: u32,
    pub assigned_to_id: Option<u32>,
    pub target_version_id: Option<u32>,
    pub start_date: Option<NaiveDate>,
    pub due_date: Option<NaiveDate>,
    pub done_ratio: u16,
    pub estimated_hours: Option<f64>,
    pub category_id: Option<u32>,
    #[serde(deserialize_with = "text")]
    pub description: String,
    pub parent_id: Option<u32>,
    pub total_spent_hours: Option<f64>,
    #[serde(default, rename = "custom_fields")]
    pub custom_values: Vec<CustomValueRecord>,
}

#[derive(Debug, Deserialize)]
pub struct JournalRecord {
    pub id: u32,
    pub issue_id: u32,
    #[serde(deserialize_with = "text")]
    pub user: String,
    pub updated_on: NaiveDate,
    pub notes: Option<String>,
    pub details: Vec<JournalDetailRecord>,
}

#[derive(Debug, Deserialize)]
pub struct JournalDetailRecord {
    #[serde(rename = "type")]
    pub detail_type: String,
    pub name: String,
    pub old: Option<String>,
    pub new: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct AttachmentRecord {
    pub id: u32,
    pub issue_id: u32,
    #[serde(deserialize_with = "text")]
    pub filename: String,
    pub content_type: Option<String>,
    pub description: Option<String>,
    #[serde(deserialize_with = "text")]
    pub author: String,
    pub created_on: NaiveDate,
    #[serde(deserialize_with = "text")]
    pub file: String,
}

#[derive(Debug)]
pub struct Fixtures {
    pub projects: Vec<NamedRecord>,
    pub users: Vec<NamedRecord>,
    pub trackers: Vec<NamedRecord>,
    pub statuses: Vec<IssueStatusRecord>,
    pub priorities: Vec<NamedRecord>,
    pub versions: Vec<ProjectScopedRecord>,
    pub categories: Vec<ProjectScopedRecord>,
    pub activities: Vec<ActivityRecord>,
    pub custom_fields: Vec<CustomFieldRecord>,
    pub issues: Vec<IssueRecord>,
    pub journals: Vec<JournalRecord>,
    pub attachments: Vec<AttachmentRecord>,
}

mod references;
#[cfg(test)]
mod tests;

// YAMLの数値やnullが必須の文字列に暗黙変換されるのを防ぐ。
fn text<'de, D: serde::Deserializer<'de>>(input: D) -> Result<String, D::Error> {
    struct Text;
    impl serde::de::Visitor<'_> for Text {
        type Value = String;
        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("a string")
        }
        fn visit_str<E: serde::de::Error>(self, value: &str) -> Result<String, E> {
            Ok(value.to_owned())
        }
    }
    input.deserialize_any(Text)
}

fn decode<T: DeserializeOwned>(source: &str) -> Result<T, String> {
    serde_yaml_ng::from_str(source).map_err(|err| err.to_string())
}

fn entries<T: DeserializeOwned>(source: &str, key: &str) -> Result<Vec<T>, String> {
    let mut map: std::collections::BTreeMap<String, Vec<T>> = decode(source)?;
    map.remove(key)
        .ok_or_else(|| format!("missing array {key}"))
}

pub fn parse_custom_fields(source: &str) -> Result<Vec<CustomFieldRecord>, String> {
    let fields: Vec<CustomFieldRecord> = entries(source, "custom_fields")?;
    for field in &fields {
        let valid = match field.customized_type {
            CustomizedType::Issue => field.tracker_ids.is_some(),
            CustomizedType::User => field.tracker_ids().is_empty(),
        };
        if !valid {
            return Err(format!(
                "custom_fields id {}: invalid tracker_ids",
                field.id
            ));
        }
    }
    Ok(fields)
}

fn valid_date(value: &str) -> bool {
    NaiveDate::parse_from_str(value, "%Y-%m-%d").is_ok()
}

fn valid_hours(value: f64) -> bool {
    value.is_finite() && value >= 0.0
}

pub fn parse_issue(source: &str) -> Result<IssueRecord, String> {
    let issue: IssueRecord = decode(source)?;
    if issue.subject.trim().is_empty() {
        return Err("subject must not be empty".into());
    }
    if issue.done_ratio > 100 {
        return Err("done_ratio must be in 0..=100".into());
    }
    for (name, hours) in [
        ("estimated_hours", issue.estimated_hours),
        ("total_spent_hours", issue.total_spent_hours),
    ] {
        if hours.is_some_and(|v| !valid_hours(v)) {
            return Err(format!("{name} must be finite and non-negative"));
        }
    }
    Ok(issue)
}

pub fn parse_journal(source: &str) -> Result<JournalRecord, String> {
    let journal: JournalRecord = decode(source)?;
    for (index, detail) in journal.details.iter().enumerate() {
        detail
            .validate()
            .map_err(|err| format!("details[{index}].{}: {err}", detail.name))?;
    }
    Ok(journal)
}

impl JournalDetailRecord {
    fn validate(&self) -> Result<(), String> {
        match self.detail_type.as_str() {
            "cf" => {
                return self
                    .name
                    .parse::<u32>()
                    .map(|_| ())
                    .map_err(|_| "invalid custom field name".into());
            }
            "attachment" => {
                if self.old.as_deref().unwrap_or_default().is_empty()
                    == self.new.as_deref().unwrap_or_default().is_empty()
                {
                    return Err("expected exactly one filename in old or new".into());
                }
                return Ok(());
            }
            "attr" => {}
            other => return Err(format!("unsupported type {other}")),
        }
        for (key, value) in [("old", self.old.as_deref()), ("new", self.new.as_deref())] {
            let valid = match self.name.as_str() {
                "project_id" | "status_id" | "tracker_id" | "priority_id" | "author_id" => {
                    value.is_some_and(|s| s.parse::<u32>().is_ok())
                }
                "assigned_to_id" | "category_id" | "fixed_version_id" | "parent_id" => {
                    value.is_none_or(|s| s.is_empty() || s.parse::<u32>().is_ok())
                }
                "done_ratio" => value.is_some_and(|s| s.parse::<u16>().is_ok_and(|v| v <= 100)),
                "estimated_hours" => value.is_none_or(|s| s.parse::<f64>().is_ok_and(valid_hours)),
                "start_date" | "due_date" => value.is_none_or(valid_date),
                "is_private" => value.is_some_and(|s| s.parse::<bool>().is_ok()),
                "subject" => value.is_some(),
                "description" => true,
                _ => return Err("unsupported attribute name".into()),
            };
            if !valid {
                return Err(format!("invalid {key}"));
            }
        }
        Ok(())
    }
}

fn master<T: DeserializeOwned>(
    read: &mut impl FnMut(&str) -> Result<String, String>,
    key: &str,
) -> Result<Vec<T>, String> {
    let path = format!("{key}.yml");
    read(&path)
        .and_then(|source| entries(&source, key))
        .map_err(|err| format!("{path}: {err}"))
}

impl Fixtures {
    pub fn parse(
        mut read: impl FnMut(&str) -> Result<String, String>,
        issues: &[u32],
        journals: &[u32],
        attachments: &[u32],
    ) -> Result<Self, String> {
        let data = Self {
            projects: master(&mut read, "projects")?,
            users: master(&mut read, "users")?,
            trackers: master(&mut read, "trackers")?,
            priorities: master(&mut read, "priorities")?,
            statuses: master(&mut read, "issue_statuses")?,
            versions: master(&mut read, "target_versions")?,
            categories: master(&mut read, "categories")?,
            activities: master(&mut read, "time_entity_activities")?,
            custom_fields: read("custom_fields.yml")
                .and_then(|source| parse_custom_fields(&source))
                .map_err(|err| format!("custom_fields.yml: {err}"))?,
            issues: numbered(&mut read, "issues", issues, parse_issue, |v| v.id)?,
            journals: numbered(&mut read, "journals", journals, parse_journal, |v| v.id)?,
            attachments: numbered(
                &mut read,
                "attachments",
                attachments,
                decode,
                |v: &AttachmentRecord| v.id,
            )?,
        };
        data.validate_references()?;
        Ok(data)
    }
}

fn numbered<T>(
    read: &mut impl FnMut(&str) -> Result<String, String>,
    dir: &str,
    ids: &[u32],
    parse: fn(&str) -> Result<T, String>,
    id_of: fn(&T) -> u32,
) -> Result<Vec<T>, String> {
    ids.iter()
        .map(|&id| {
            let path = format!("{dir}/{id}.yml");
            let record = read(&path)
                .and_then(|s| parse(&s))
                .map_err(|err| format!("{path}: {err}"))?;
            if id_of(&record) != id {
                return Err(format!("{path}: id mismatch, found {}", id_of(&record)));
            }
            Ok(record)
        })
        .collect()
}
