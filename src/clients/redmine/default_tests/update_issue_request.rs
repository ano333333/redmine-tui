use super::super::UpdateIssueRequest;
use crate::test_support::local_date;
use crate::vos::{CustomFieldId, IssueStatusId, UserId};

use crate::clients::redmine::IssueUpdate;
use crate::entities::IssueCustomValue;

fn request_json(update: &IssueUpdate) -> serde_json::Value {
    serde_json::to_value(UpdateIssueRequest::from(update)).unwrap()
}

#[test]
fn omits_properties_that_are_not_sent() {
    let update = IssueUpdate {
        status_id: Some(IssueStatusId::new(2)),
        ..IssueUpdate::default()
    };

    assert_eq!(
        request_json(&update),
        serde_json::json!({ "issue": { "status_id": 2 } })
    );
}

#[test]
fn sends_set_values_and_clears_values_with_empty_strings() {
    let update = IssueUpdate {
        assigned_to_id: Some(Some(UserId::new(1002))),
        due_date: Some(Some(local_date(2026, 3, 31))),
        category_id: Some(None),
        estimated_hours: Some(None),
        ..IssueUpdate::default()
    };

    assert_eq!(
        request_json(&update),
        serde_json::json!({
            "issue": {
                "assigned_to_id": 1002,
                "due_date": "2026-03-31",
                "category_id": "",
                "estimated_hours": "",
            }
        })
    );
}

#[test]
fn sends_a_single_custom_field_as_a_string_and_a_multiple_one_as_an_array() {
    let update = IssueUpdate {
        custom_fields: vec![
            IssueCustomValue::single(CustomFieldId::new(5), Some("x".to_string())),
            IssueCustomValue::multiple(CustomFieldId::new(4), ["a", "b"].map(String::from)),
            IssueCustomValue::multiple(CustomFieldId::new(6), ["a".to_string()]),
        ],
        ..IssueUpdate::default()
    };

    assert_eq!(
        request_json(&update),
        serde_json::json!({
            "issue": {
                "custom_fields": [
                    { "id": 5, "value": "x" },
                    { "id": 4, "value": ["a", "b"] },
                    { "id": 6, "value": ["a"] },
                ]
            }
        })
    );
}

#[test]
fn clears_a_single_custom_field_with_an_empty_string_and_a_multiple_one_with_an_empty_array() {
    let update = IssueUpdate {
        custom_fields: vec![
            IssueCustomValue::single(CustomFieldId::new(5), None),
            IssueCustomValue::multiple(CustomFieldId::new(4), []),
        ],
        ..IssueUpdate::default()
    };

    assert_eq!(
        request_json(&update),
        serde_json::json!({
            "issue": {
                "custom_fields": [
                    { "id": 5, "value": "" },
                    { "id": 4, "value": [] },
                ]
            }
        })
    );
}
