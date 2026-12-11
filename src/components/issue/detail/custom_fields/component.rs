use crate::stores::Store;
use crate::vos::IssueId;

use super::super::custom_field_display::{custom_field_name, format_custom_value};
use super::widget::{CustomFieldEntry, CustomFieldsWidget};

pub struct CustomFieldsComponent {
    id: IssueId,
}

impl CustomFieldsComponent {
    pub fn new(id: impl Into<IssueId>) -> Self {
        Self { id: id.into() }
    }

    pub fn line_count(&self, store: &Store, width: u16) -> u16 {
        self.create_widget(store).line_count(width) as u16
    }

    pub fn create_widget(&self, store: &Store) -> CustomFieldsWidget {
        let (issue, _) = store.get_issue(self.id);
        let fields = issue
            .custom_values()
            .iter()
            .map(|custom_value| CustomFieldEntry {
                name: custom_field_name(store, custom_value.id),
                value: format_custom_value(store, custom_value.id, &custom_value.value),
            })
            .collect();
        CustomFieldsWidget::new(fields)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entities::{
        CustomField, CustomFieldFormat, CustomFieldPossibleValue, CustomValue, IssueCustomValue,
    };
    use crate::stores::Action;
    use crate::test_support::{
        load_issue, render_snapshot, sample_open_child_issue, sync_sample_masters,
    };
    use crate::vos::CustomFieldId;

    const ISSUE_ID: u32 = 1;
    /// 2カラムに畳む幅。
    const WIDTH: u16 = 80;

    fn field(
        id: u32,
        name: &str,
        format: CustomFieldFormat,
        possible_values: &[(&str, &str)],
    ) -> CustomField {
        CustomField {
            id: CustomFieldId::new(id),
            name: name.to_string(),
            format,
            multiple: false,
            possible_values: possible_values
                .iter()
                .map(|(value, label)| CustomFieldPossibleValue {
                    value: value.to_string(),
                    label: label.to_string(),
                })
                .collect(),
        }
    }

    fn value(id: u32, value: CustomValue) -> IssueCustomValue {
        IssueCustomValue {
            id: CustomFieldId::new(id),
            value,
        }
    }

    fn single(raw: &str) -> CustomValue {
        CustomValue::Single(raw.to_string())
    }

    fn store_with_custom_values(custom_values: Vec<IssueCustomValue>) -> Store {
        let mut store = Store::new();
        sync_sample_masters(&mut store);
        store.consume_action(Action::SyncCustomFields {
            custom_fields: vec![
                field(1, "Reviewers", CustomFieldFormat::User, &[]),
                field(2, "Release", CustomFieldFormat::Version, &[]),
                field(
                    3,
                    "Approved",
                    CustomFieldFormat::Bool,
                    &[("1", "Yes"), ("0", "No")],
                ),
                field(
                    4,
                    "Component",
                    CustomFieldFormat::Enumeration,
                    &[("1", "Frontend"), ("2", "Backend")],
                ),
                field(5, "Memo", CustomFieldFormat::Text, &[]),
            ],
        });
        let mut issue = sample_open_child_issue();
        issue.custom_values = custom_values;
        load_issue(&mut store, issue);
        store
    }

    #[test]
    fn snapshot_values_are_resolved_with_definitions_and_masters() {
        let store = store_with_custom_values(vec![
            value(
                1,
                CustomValue::Multiple(vec!["1001".to_string(), "1002".to_string()]),
            ),
            value(2, single("1")),
            value(3, single("1")),
            value(4, single("2")),
            value(5, single("first line\nsecond line")),
            value(99, single("raw")),
        ]);
        let component = CustomFieldsComponent::new(ISSUE_ID);

        // 6フィールドを3行に畳み、余白1行。
        assert_eq!(component.line_count(&store, WIDTH), 4);
        render_snapshot(
            "custom_fields_component_resolved_values",
            WIDTH,
            4,
            component.create_widget(&store),
        );
    }

    #[test]
    fn issue_without_custom_values_has_no_block() {
        let store = store_with_custom_values(vec![]);
        let component = CustomFieldsComponent::new(ISSUE_ID);

        assert_eq!(component.line_count(&store, WIDTH), 0);
    }
}
