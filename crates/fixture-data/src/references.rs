//! 全ファイルの読み取り後に、マスターとIssueへの参照を検証する。

use super::{CustomizedType, Fixtures, Value};
use std::collections::{BTreeMap, BTreeSet};

fn ids(name: &str, values: impl Iterator<Item = u32>) -> Result<BTreeSet<u32>, String> {
    let mut seen = BTreeSet::new();
    for id in values {
        if !seen.insert(id) {
            return Err(format!("{name}: duplicate id {id}"));
        }
    }
    Ok(seen)
}

fn require(path: &str, key: &str, id: u32, valid: bool) -> Result<(), String> {
    if valid {
        Ok(())
    } else {
        Err(format!("{path}: invalid {key} {id}"))
    }
}

impl Fixtures {
    pub fn validate_references(&self) -> Result<(), String> {
        let projects = ids("projects.yml", self.projects.iter().map(|v| v.id))?;
        let users = ids("users.yml", self.users.iter().map(|v| v.id))?;
        let trackers = ids("trackers.yml", self.trackers.iter().map(|v| v.id))?;
        let statuses = ids("issue_statuses.yml", self.statuses.iter().map(|v| v.id))?;
        let priorities = ids("priorities.yml", self.priorities.iter().map(|v| v.id))?;
        let versions = ids("target_versions.yml", self.versions.iter().map(|v| v.id))?;
        let categories = ids("categories.yml", self.categories.iter().map(|v| v.id))?;
        ids(
            "time_entity_activities.yml",
            self.activities.iter().map(|v| v.id),
        )?;
        for activity in &self.activities {
            if activity
                .enumeration_id()
                .is_none_or(|id| priorities.contains(&id))
            {
                return Err(format!(
                    "time_entity_activities.yml: id {} cannot be mapped to an enumeration",
                    activity.id
                ));
            }
        }
        ids("custom_fields.yml", self.custom_fields.iter().map(|v| v.id))?;
        ids(
            "custom_fields.yml enumerations",
            self.custom_fields
                .iter()
                .flat_map(|f| f.enumerations.iter().map(|v| v.id)),
        )?;
        let issues = ids("issues", self.issues.iter().map(|v| v.id))?;
        ids("journals", self.journals.iter().map(|v| v.id))?;
        ids("attachments", self.attachments.iter().map(|v| v.id))?;
        let mut names = BTreeSet::new();
        for user in &self.users {
            // fresh_test_data.sqlはIDが1000以上のテストユーザーだけを初期化する。
            if user.id < 1000 {
                return Err(format!("users.yml: id {} must be >= 1000", user.id));
            }
            if !names.insert(&user.name) {
                return Err(format!("users.yml: duplicate name {}", user.name));
            }
        }
        for (path, records) in [
            ("target_versions.yml", &self.versions),
            ("categories.yml", &self.categories),
        ] {
            for record in records {
                require(
                    path,
                    "project_id",
                    record.project_id,
                    projects.contains(&record.project_id),
                )?;
            }
        }
        for field in &self.custom_fields {
            for id in field.tracker_ids() {
                require(
                    "custom_fields.yml",
                    "tracker_ids",
                    *id,
                    trackers.contains(id),
                )?;
            }
        }
        let fields: BTreeMap<_, _> = self
            .custom_fields
            .iter()
            .filter(|f| f.customized_type == CustomizedType::Issue)
            .map(|f| (f.id, f))
            .collect();
        let parents: BTreeMap<_, _> = self
            .issues
            .iter()
            .filter_map(|i| Some((i.id, i.parent_id?)))
            .collect();
        for issue in &self.issues {
            let path = format!("issues/{}.yml", issue.id);
            for (key, id, set) in [
                ("project_id", Some(issue.project_id), &projects),
                ("tracker_id", Some(issue.tracker_id), &trackers),
                ("status_id", Some(issue.status_id), &statuses),
                ("priority_id", Some(issue.priority_id), &priorities),
                ("author_id", Some(issue.author_id), &users),
                ("assigned_to_id", issue.assigned_to_id, &users),
                ("parent_id", issue.parent_id, &issues),
            ] {
                if let Some(id) = id {
                    require(&path, key, id, set.contains(&id))?;
                }
            }
            for (key, id, records) in [
                ("target_version_id", issue.target_version_id, &self.versions),
                ("category_id", issue.category_id, &self.categories),
            ] {
                if let Some(id) = id {
                    require(
                        &path,
                        key,
                        id,
                        records
                            .iter()
                            .any(|v| v.id == id && v.project_id == issue.project_id),
                    )?;
                }
            }
            let mut ancestors = BTreeSet::new();
            let mut current = issue.id;
            while let Some(&parent) = parents.get(&current) {
                if !ancestors.insert(current) {
                    return Err(format!("{path}: parent_id cycle at {current}"));
                }
                current = parent;
            }
            for custom in &issue.custom_values {
                let id = custom.custom_field_id;
                let field = fields
                    .get(&id)
                    .filter(|f| f.tracker_ids().contains(&issue.tracker_id))
                    .ok_or_else(|| format!("{path}: invalid custom_fields.id {id}"))?;
                let values = match &custom.value {
                    Value::Single(v) if !field.multiple => std::slice::from_ref(v),
                    Value::Multiple(v) if field.multiple => v.as_slice(),
                    _ => {
                        return Err(format!(
                            "{path}: custom_fields id {id}: value does not match multiple"
                        ));
                    }
                };
                for value in values.iter().filter(|v| !v.is_empty()) {
                    let valid = match field.field_format.as_str() {
                        "user" => value.parse::<u32>().is_ok_and(|v| users.contains(&v)),
                        "version" => value.parse::<u32>().is_ok_and(|v| {
                            self.versions.iter().any(|version| {
                                version.id == v && version.project_id == issue.project_id
                            })
                        }),
                        "enumeration" => value
                            .parse::<u32>()
                            .is_ok_and(|v| field.enumerations.iter().any(|e| e.id == v)),
                        "list" => field.possible_values.contains(value),
                        "date" => super::valid_date(value),
                        "int" => value.parse::<i64>().is_ok(),
                        "float" => value.parse::<f64>().is_ok_and(f64::is_finite),
                        "bool" => matches!(value.as_str(), "0" | "1"),
                        _ => true,
                    };
                    if !valid {
                        return Err(format!(
                            "{path}: custom_fields id {id}: invalid value {value}"
                        ));
                    }
                }
            }
        }
        for journal in &self.journals {
            let path = format!("journals/{}.yml", journal.id);
            require(
                &path,
                "issue_id",
                journal.issue_id,
                issues.contains(&journal.issue_id),
            )?;
            if !names.contains(&journal.user) {
                return Err(format!("{path}: unknown user {}", journal.user));
            }
            for (index, detail) in journal.details.iter().enumerate() {
                if detail.detail_type == "cf"
                    && !detail
                        .name
                        .parse::<u32>()
                        .is_ok_and(|id| fields.contains_key(&id))
                {
                    return Err(format!(
                        "{path}: details[{index}].name: unknown custom field {}",
                        detail.name
                    ));
                }
                if detail.detail_type != "attr" {
                    continue;
                }
                let set = match detail.name.as_str() {
                    "project_id" => &projects,
                    "tracker_id" => &trackers,
                    "status_id" => &statuses,
                    "priority_id" => &priorities,
                    "author_id" | "assigned_to_id" => &users,
                    "parent_id" => &issues,
                    "fixed_version_id" => &versions,
                    "category_id" => &categories,
                    _ => continue,
                };
                for (key, value) in [("old", &detail.old), ("new", &detail.new)] {
                    if let Some(value) = value
                        && !value.parse::<u32>().is_ok_and(|id| set.contains(&id))
                    {
                        return Err(format!(
                            "{path}: details[{index}].{}: invalid {key} {value}",
                            detail.name
                        ));
                    }
                }
            }
        }
        for attachment in &self.attachments {
            let path = format!("attachments/{}.yml", attachment.id);
            require(
                &path,
                "issue_id",
                attachment.issue_id,
                issues.contains(&attachment.issue_id),
            )?;
            if !names.contains(&attachment.author) {
                return Err(format!("{path}: unknown author {}", attachment.author));
            }
        }
        Ok(())
    }
}
