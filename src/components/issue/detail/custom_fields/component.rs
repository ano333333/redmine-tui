use ratatui::layout::Position;

use crate::platform::input::InputEvent;
use crate::stores::Store;
use crate::vos::IssueId;

use super::super::custom_field_display::{custom_field_name, format_custom_value};
use super::super::field_grid::focus_state::{EventProcessResult, FieldGridFocusState, FocusEvent};
use super::super::field_grid::widget::is_two_column;
use super::widget::{CustomFieldEntry, CustomFieldsWidget};

pub struct CustomFieldsComponent {
    id: IssueId,
    focus_state: FieldGridFocusState,
}

impl CustomFieldsComponent {
    pub fn new(id: impl Into<IssueId>) -> Self {
        Self {
            id: id.into(),
            focus_state: FieldGridFocusState::new(0),
        }
    }

    pub fn process_event(&mut self, event: InputEvent) -> Option<EventProcessResult> {
        self.focus_state.process_event(event)
    }

    pub fn focus_event(&mut self, event: FocusEvent) {
        self.focus_state.focus_event(event);
    }

    pub fn update(&mut self, store: &Store, width: u16) {
        let (issue, _) = store.get_issue(self.id);
        self.focus_state
            .update(issue.custom_values().len(), is_two_column(width));
    }

    /// 最後の`update`の時点で、focusを受け取れるフィールドがあるかを返す。
    pub fn has_fields(&self) -> bool {
        self.focus_state.has_fields()
    }

    pub fn get_cursor_position(&self, width: u16) -> Position {
        self.focus_state.get_cursor_position(width)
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
        CustomFieldsWidget::new(fields, self.focus_state.focused_index())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entities::{
        CustomField, CustomFieldFormat, CustomFieldPossibleValue, CustomValue, IssueCustomValue,
    };
    use crate::platform::input::{KeyCode, KeyEvent, KeyModifiers};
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
            is_required: false,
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

    fn store_with_six_fields() -> Store {
        store_with_custom_values(vec![
            value(
                1,
                CustomValue::Multiple(vec!["1001".to_string(), "1002".to_string()]),
            ),
            value(2, single("1")),
            value(3, single("1")),
            value(4, single("2")),
            value(5, single("first line\nsecond line")),
            value(99, single("raw")),
        ])
    }

    #[test]
    fn snapshot_values_are_resolved_with_definitions_and_masters() {
        let store = store_with_six_fields();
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
    fn snapshot_focused_field_is_highlighted_with_the_cursor_on_its_value() {
        let store = store_with_six_fields();
        let mut component = CustomFieldsComponent::new(ISSUE_ID);
        component.update(&store, WIDTH);
        component.focus_event(FocusEvent::CursorEnteredFromAbove);

        for key in ['j', 'l'] {
            assert_eq!(
                component.process_event(InputEvent::Key(KeyEvent::new(
                    KeyCode::Char(key),
                    KeyModifiers::none(),
                ))),
                Some(EventProcessResult::Handled)
            );
        }

        // 幅80の本文78桁は、間の2桁を除いて38桁ずつに分かれる。
        // 右カラムの値は、縦線2 + 38 + 2 + ラベル14 = 56桁目から始まる。
        assert_eq!(component.get_cursor_position(WIDTH), Position::new(56, 1));
        render_snapshot(
            "custom_fields_component_focused_field",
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
