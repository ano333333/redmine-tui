use super::*;

const ISSUE: &str = "id: 7
subject: Example
description: ''
project_id: 1
author_id: 1001
tracker_id: 2
status_id: 3
priority_id: 4
created_on: 2024-02-29
updated_on: 2024-03-01
done_ratio: 100
";

const JOURNAL: &str = "id: 8
issue_id: 7
user: Ann
updated_on: 2024-03-01
details: [{type: attr, name: status_id, old: 3, new: 4}]
";

fn sample(path: &str) -> &'static str {
    match path {
        "projects.yml" => "projects: [{id: 1, name: A}, {id: 2, name: B}]",
        "users.yml" => "users: [{id: 1001, name: Ann}]",
        "trackers.yml" => "trackers: [{id: 2, name: Task}]",
        "issue_statuses.yml" => {
            "issue_statuses: [{id: 3, name: Open, is_closed: false}, {id: 4, name: Done, is_closed: true}]"
        }
        "priorities.yml" => "priorities: [{id: 4, name: Normal}]",
        "categories.yml" => "categories: [{id: 1, project_id: 2, name: UI}]",
        "target_versions.yml" => "target_versions: []",
        "time_entity_activities.yml" => "time_entity_activities: []",
        "custom_fields.yml" => {
            "custom_fields:
  - {id: 1, name: Owner, field_format: user, tracker_ids: [2]}
  - {id: 2, name: Tags, field_format: list, multiple: true, tracker_ids: [2], possible_values: [ui, api]}
  - {id: 3, name: Area, field_format: enumeration, tracker_ids: [2], enumerations: [{id: 1, name: UI}]}"
        }
        "issues/7.yml" => ISSUE,
        "journals/8.yml" => JOURNAL,
        "attachments/9.yml" => {
            "id: 9\nissue_id: 7\nfile: a.png\nfilename: a.png\nauthor: Ann\ncreated_on: 2024-03-01"
        }
        _ => panic!("unexpected path {path}"),
    }
}

fn load(path: &str, source: &str) -> Result<Fixtures, String> {
    Fixtures::parse(
        |name| Ok(if name == path { source } else { sample(name) }.to_owned()),
        &[7],
        &[8],
        &[9],
    )
}

#[test]
fn accepts_valid_dates_and_boundary_values() {
    let issue = parse_issue(&format!(
        "{ISSUE}estimated_hours: 0\nassigned_to_id: 4294967295"
    ))
    .unwrap();
    assert_eq!(issue.id, 7);
    assert_eq!(issue.subject, "Example");
    assert_eq!(issue.done_ratio, 100);
    assert_eq!(issue.estimated_hours, Some(0.0));
    assert_eq!(issue.assigned_to_id, Some(4294967295));
    assert_eq!(issue.created_on.to_string(), "2024-02-29");
}

#[test]
fn parse_issue_rejects_out_of_range_ids() {
    for id in ["-1", "4294967296"] {
        let source = ISSUE.replace("id: 7", &format!("id: {id}"));
        let error = parse_issue(&source).unwrap_err();
        assert!(error.contains("id"), "{error}");
    }
}

#[test]
fn reports_bad_fields_before_checking_references() {
    for (field, value, key) in [
        ("subject: Example", "", "subject"),
        ("subject: Example", "subject: null", "subject"),
        ("subject: Example", "subject: 14", "subject"),
        ("done_ratio: 100", "done_ratio: 101", "done_ratio"),
        (
            "created_on: 2024-02-29",
            "created_on: 2023-02-29",
            "created_on",
        ),
    ] {
        let err = load("issues/7.yml", &ISSUE.replace(field, value)).unwrap_err();
        assert!(err.contains("issues/7.yml"), "{err}");
        assert!(err.contains(key), "{err}");
    }
    for bad in [
        "estimated_hours: -1",
        "estimated_hours: .nan",
        "assigned_to_id: -1",
        "due_date: 2026/12/31",
    ] {
        assert!(parse_issue(&format!("{ISSUE}{bad}")).is_err());
    }
}

#[test]
fn preserves_integer_journal_changes_and_missing_values() {
    let journal = parse_journal(JOURNAL).unwrap();
    assert_eq!(journal.details[0].old.as_deref(), Some("3"));
    assert_eq!(journal.details[0].new.as_deref(), Some("4"));
    assert_eq!(journal.notes, None);
    assert!(parse_journal(&JOURNAL.replace("new: 4", "new: -1")).is_err());
}

#[test]
fn resolves_references_only_after_loading_all_records() {
    let data = load(
        "issues/7.yml",
        &format!("{ISSUE}custom_fields: [{{id: 1, value: '1001'}}]"),
    )
    .unwrap();
    assert_eq!(data.attachments[0].issue_id, 7);
    assert_eq!(data.journals[0].issue_id, 7);
    for (extra, key) in [
        ("assigned_to_id: 1002", "assigned_to_id"),
        ("parent_id: 7", "parent_id"),
        ("parent_id: 8", "parent_id"),
        ("category_id: 1", "category_id"),
        ("target_version_id: 1", "target_version_id"),
        ("custom_fields: [{id: 5, value: X}]", "custom_fields"),
        ("custom_fields: [{id: 1, value: '999'}]", "custom_fields"),
    ] {
        let source = format!("{ISSUE}{extra}");
        assert!(parse_issue(&source).is_ok());
        let err = load("issues/7.yml", &source).unwrap_err();
        assert!(err.contains("issues/7.yml"), "{err}");
        assert!(err.contains(key), "{err}");
    }
}

#[test]
fn reports_source_and_field_for_inconsistent_records() {
    for (path, from, to, key) in [
        ("issues/7.yml", "id: 7", "id: 6", "id mismatch"),
        (
            "issues/7.yml",
            "tracker_id: 2",
            "tracker_id: 5",
            "tracker_id",
        ),
        ("journals/8.yml", "issue_id: 7", "issue_id: 1", "issue_id"),
        ("journals/8.yml", "new: 4", "new: -1", "status_id"),
        ("journals/8.yml", "user: Ann", "user: Bob", "user"),
        (
            "attachments/9.yml",
            "issue_id: 7",
            "issue_id: 8",
            "issue_id",
        ),
        ("attachments/9.yml", "author: Ann", "author: Bob", "author"),
        ("users.yml", "id: 1001", "id: -1", "id"),
        ("users.yml", "id: 1001", "id: 999", "id"),
        (
            "categories.yml",
            "project_id: 2",
            "project_id: 5",
            "project_id",
        ),
        ("projects.yml", "id: 2", "id: 1", "duplicate id"),
        ("custom_fields.yml", "[2]", "[5]", "tracker_ids"),
    ] {
        let err = load(path, &sample(path).replace(from, to)).unwrap_err();
        assert!(err.contains(path) && err.contains(key), "{err}");
    }
}

#[test]
fn rejects_activity_id_overflow_and_priority_collisions() {
    for id in [4294967295u32, 1] {
        let source = format!("time_entity_activities: [{{id: {id}, name: QA, is_default: true}}]");
        let err = Fixtures::parse(
            |path| {
                Ok(match path {
                    "time_entity_activities.yml" => source.clone(),
                    "priorities.yml" => "priorities: [{id: 10001, name: Low}]".into(),
                    _ => sample(path).into(),
                })
            },
            &[],
            &[],
            &[],
        )
        .unwrap_err();
        assert!(err.contains("time_entity_activities.yml: id"));
    }
}

#[test]
fn journal_dates_must_match_the_demo_date_format() {
    for value in ["2026-02-16 ", "2026 -02-16", "2026-02-30"] {
        let source = JOURNAL.replace(
            "status_id, old: 3, new: 4",
            &format!("due_date, old: '{value}', new: 2026-02-17"),
        );
        let error = load("journals/8.yml", &source).unwrap_err();
        assert!(
            error.contains("journals/8.yml: details[0].due_date: invalid old"),
            "{error}"
        );
    }
}

#[test]
fn validates_issue_custom_values_by_field_format() {
    for (format, good, bad) in [
        ("date", "2024-02-29", "2026-02-30"),
        ("int", "-5", "five"),
        ("float", "1.5", "NaN"),
        ("bool", "0", "2"),
    ] {
        let fixtures = |value: &str| {
            Fixtures::parse(
                |path| {
                    Ok(match path {
                        "custom_fields.yml" => sample(path)
                            .replace("field_format: user", &format!("field_format: {format}")),
                        "issues/7.yml" => {
                            format!("{ISSUE}custom_fields: [{{id: 1, value: '{value}'}}]")
                        }
                        _ => sample(path).to_owned(),
                    })
                },
                &[7],
                &[],
                &[],
            )
        };
        fixtures(good).unwrap();
        fixtures("").unwrap();
        let error = fixtures(bad).unwrap_err();
        assert!(
            error.contains("issues/7.yml: custom_fields id 1: invalid value"),
            "{error}"
        );
    }
}

#[test]
fn an_issue_field_can_be_disabled_but_must_specify_tracker_ids() {
    let fields = sample("custom_fields.yml");
    let disabled = fields.replace("[2]", "[]");
    load("custom_fields.yml", &disabled).unwrap();
    let missing = fields.replace(", tracker_ids: [2]", "");
    let error = load("custom_fields.yml", &missing).unwrap_err();
    assert!(error.contains("tracker_ids"), "{error}");
}

#[test]
fn journal_keeps_historical_ids_even_if_the_master_was_deleted() {
    let source = JOURNAL.replace(
        "status_id, old: 3, new: 4",
        "fixed_version_id, old: 9, new: 2",
    );
    let data = load("journals/8.yml", &source).unwrap();
    let detail = &data.journals[0].details[0];
    assert_eq!(detail.old.as_deref(), Some("9"));
    assert_eq!(detail.new.as_deref(), Some("2"));
}

#[test]
fn only_optional_journal_ids_can_be_cleared_with_an_empty_string() {
    let source = JOURNAL.replace(
        "status_id, old: 3, new: 4",
        "assigned_to_id, old: 1001, new: ''",
    );
    load("journals/8.yml", &source).unwrap();
    assert!(parse_journal(&source.replace("new: ''", "new: abc")).is_err());
    assert!(parse_journal(&JOURNAL.replace("new: 4", "new: ''")).is_err());
}

#[test]
fn duplicate_issue_fields_are_rejected_even_when_the_values_are_valid() {
    for entry in ["{id: 1, value: '1001'}", "{id: 2, value: [ui]}"] {
        let source = format!("{ISSUE}custom_fields: [{entry}, {entry}]");
        let error = load("issues/7.yml", &source).unwrap_err();
        assert!(
            error.contains("issues/7.yml: duplicate custom_fields.id"),
            "{error}"
        );
    }
    load(
        "issues/7.yml",
        &format!("{ISSUE}custom_fields: [{{id: 2, value: [ui, api]}}]"),
    )
    .unwrap();
}

#[test]
fn enumeration_value_must_match_the_decimal_option_key() {
    let source = format!("{ISSUE}custom_fields: [{{id: 3, value: '1'}}]");
    load("issues/7.yml", &source).unwrap();
    for value in ["'01'", "'+1'", "'2'"] {
        let error = load("issues/7.yml", &source.replace("'1'", value)).unwrap_err();
        assert!(
            error.contains("issues/7.yml: custom_fields id 3: invalid value"),
            "{error}"
        );
    }
}
