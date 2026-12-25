use super::super::RedmineCustomField;
use crate::entities::{CustomField, CustomFieldFormat, CustomFieldPossibleValue};
use crate::vos::CustomFieldId;

#[test]
fn redmine_custom_field_is_converted() {
    let field: RedmineCustomField = serde_json::from_str(
        r#"{
            "id": 3,
            "name": "Severity",
            "customized_type": "issue",
            "field_format": "list",
            "is_required": true,
            "multiple": false,
            "possible_values": [{"value": "low", "label": "Low"}]
        }"#,
    )
    .unwrap();

    assert_eq!(
        CustomField::from(field),
        CustomField {
            id: CustomFieldId::new(3),
            name: "Severity".to_string(),
            format: CustomFieldFormat::List,
            multiple: false,
            is_required: true,
            possible_values: vec![CustomFieldPossibleValue {
                value: "low".to_string(),
                label: "Low".to_string(),
            }],
        }
    );
}
