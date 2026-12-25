use super::integration_support::{
    authenticated_client, expect_not_found, expect_unauthorized, not_found_client, run_contract,
    test_error, unauthorized_client,
};
use crate::clients::redmine::RedmineClient;
use crate::entities::{CustomField, CustomFieldFormat, CustomFieldPossibleValue};
use crate::vos::CustomFieldId;

#[test]
fn get_custom_fields_contract_against_redmine_container() {
    run_contract(|base_url| async move {
        assert_get_custom_fields_200(&base_url).await?;
        assert_get_custom_fields_401(&base_url).await?;
        assert_get_custom_fields_404(&base_url).await?;
        Ok(())
    });
}

async fn assert_get_custom_fields_200(base_url: &str) -> Result<(), Box<dyn std::error::Error>> {
    let values = authenticated_client(base_url)
        .get_custom_fields()
        .await
        .map_err(|error| test_error(format!("get_custom_fields returned {error:?}")))?;

    // seedしたuser用の`Department`(ID 11)は含まない。
    assert_eq!(
        values,
        vec![
            field(1, "Reviewers", CustomFieldFormat::User, true, vec![]),
            field(2, "Release", CustomFieldFormat::Version, false, vec![]),
            field(
                3,
                "Severity",
                CustomFieldFormat::List,
                false,
                vec![
                    possible_value("Low", "Low"),
                    possible_value("Medium", "Medium"),
                    possible_value("High", "High"),
                ],
            ),
            field(
                4,
                "Labels",
                CustomFieldFormat::List,
                true,
                vec![
                    possible_value("ui", "ui"),
                    possible_value("api", "api"),
                    possible_value("docs", "docs"),
                ],
            ),
            field(5, "Deadline", CustomFieldFormat::Date, false, vec![]),
            field(
                6,
                "Approved",
                CustomFieldFormat::Bool,
                false,
                vec![possible_value("1", "Yes"), possible_value("0", "No")],
            ),
            field(
                7,
                "Component",
                CustomFieldFormat::Enumeration,
                false,
                vec![
                    possible_value("1", "Frontend"),
                    possible_value("2", "Backend"),
                ],
            ),
            field(8, "Story points", CustomFieldFormat::Int, false, vec![]),
            field(9, "Memo", CustomFieldFormat::Text, false, vec![]),
            field(10, "Build", CustomFieldFormat::String, false, vec![]),
            CustomField {
                is_required: true,
                ..field(12, "Platform", CustomFieldFormat::String, false, vec![])
            },
        ]
    );

    Ok(())
}

async fn assert_get_custom_fields_401(base_url: &str) -> Result<(), Box<dyn std::error::Error>> {
    let client = unauthorized_client(base_url);
    expect_unauthorized(client.get_custom_fields().await).await
}

async fn assert_get_custom_fields_404(base_url: &str) -> Result<(), Box<dyn std::error::Error>> {
    let client = not_found_client(base_url);
    expect_not_found(client.get_custom_fields().await).await
}

fn field(
    id: u32,
    name: &str,
    format: CustomFieldFormat,
    multiple: bool,
    possible_values: Vec<CustomFieldPossibleValue>,
) -> CustomField {
    CustomField {
        id: CustomFieldId::new(id),
        name: name.to_string(),
        format,
        multiple,
        is_required: false,
        possible_values,
    }
}

fn possible_value(value: &str, label: &str) -> CustomFieldPossibleValue {
    CustomFieldPossibleValue {
        value: value.to_string(),
        label: label.to_string(),
    }
}
