//! カスタムフィールドの編集対象と、定義やマスターデータから作った選択肢をpopupの要求にまとめる。

use crate::components::property_options::{
    build_assigned_to_options, build_target_version_options,
};
use crate::components::{PopupRequest, SelectionTarget};
use crate::entities::{CustomField, CustomFieldFormat};
use crate::stores::Store;
use crate::vos::{IssueId, ProjectId};

use super::super::custom_field_display::format_custom_value_item;

/// `index`は`IssueView::custom_values`の並びでの位置。編集できないフィールドには`None`を返す。
pub fn popup_request(index: usize, issue_id: IssueId, store: &Store) -> Option<PopupRequest> {
    let (issue, _) = store.get_issue(issue_id);
    let custom_values = issue.custom_values();
    let custom_value = custom_values.get(index)?;
    let field = store.get_custom_field(custom_value.id)?;
    if custom_value.is_multiple() {
        return None;
    }

    let mut candidates = selection_candidates(store, field, issue.project_id())?;
    let current = custom_value.values().first();
    if let Some(current) = current
        && !candidates.contains(current)
    {
        candidates.push(current.clone());
    }
    let focused_index =
        current.and_then(|current| candidates.iter().position(|value| value == current));
    let items = (0..)
        .zip(&candidates)
        .map(|(key, value)| {
            let label = format_custom_value_item(store, field.id, value).unwrap_or_default();
            (key, label)
        })
        .collect();
    Some(PopupRequest::SelectBox {
        items,
        focused_index,
        include_none: !field.is_required,
        target: SelectionTarget::CustomField {
            issue_id,
            id: field.id,
            name: field.name.clone(),
            candidates,
        },
    })
}

/// 選択で編集しない形式には`None`を返す。
fn selection_candidates(
    store: &Store,
    field: &CustomField,
    project_id: ProjectId,
) -> Option<Vec<String>> {
    let ids = |(items, _): (Vec<(u32, String)>, usize)| {
        items.into_iter().map(|(id, _)| id.to_string()).collect()
    };
    match field.format {
        CustomFieldFormat::List | CustomFieldFormat::Bool | CustomFieldFormat::Enumeration => Some(
            field
                .possible_values
                .iter()
                .map(|possible_value| possible_value.value.clone())
                .collect(),
        ),
        CustomFieldFormat::User => Some(ids(build_assigned_to_options(store, None))),
        CustomFieldFormat::Version => {
            Some(ids(build_target_version_options(store, project_id, None)))
        }
        CustomFieldFormat::String
        | CustomFieldFormat::Text
        | CustomFieldFormat::Int
        | CustomFieldFormat::Float
        | CustomFieldFormat::Date
        | CustomFieldFormat::Link
        | CustomFieldFormat::Attachment
        | CustomFieldFormat::Unknown(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entities::{CustomFieldPossibleValue, IssueCustomValue, TargetVersion};
    use crate::stores::Action;
    use crate::test_support::{load_issue, sample_open_child_issue, sync_sample_masters};
    use crate::vos::{CustomFieldId, TargetVersionId};

    /// プロジェクト1のIssue。
    const ISSUE_ID: IssueId = IssueId::new(1);
    const FIELD_ID: CustomFieldId = CustomFieldId::new(10);

    fn field(format: CustomFieldFormat, possible_values: &[(&str, &str)]) -> CustomField {
        CustomField {
            id: FIELD_ID,
            name: "Field".to_string(),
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

    fn severity() -> CustomField {
        field(
            CustomFieldFormat::List,
            &[("Low", "Low"), ("Middle", "Middle"), ("High", "High")],
        )
    }

    fn single(value: Option<&str>) -> IssueCustomValue {
        IssueCustomValue::single(FIELD_ID, value.map(String::from))
    }

    fn request(
        custom_fields: Vec<CustomField>,
        custom_value: IssueCustomValue,
    ) -> Option<PopupRequest> {
        let mut store = Store::new();
        sync_sample_masters(&mut store);
        store.consume_action(Action::SyncTargetVersions {
            target_versions: [(3, "v3", 1), (1, "v1", 1), (2, "other project", 2)]
                .map(|(id, name, project_id)| TargetVersion {
                    id: TargetVersionId::new(id),
                    name: name.to_string(),
                    project_id: ProjectId::new(project_id),
                })
                .into(),
        });
        store.consume_action(Action::SyncCustomFields { custom_fields });
        let mut issue = sample_open_child_issue();
        issue.custom_values = vec![custom_value];
        load_issue(&mut store, issue);
        popup_request(0, ISSUE_ID, &store)
    }

    /// 選択popupの内容。選択肢は(保存する値, 表示)で表す。
    #[derive(Debug, PartialEq)]
    struct Opened {
        choices: Vec<(String, String)>,
        focused_index: Option<usize>,
        include_none: bool,
    }

    fn opened(
        choices: &[(&str, &str)],
        focused_index: Option<usize>,
        include_none: bool,
    ) -> Opened {
        Opened {
            choices: choices
                .iter()
                .map(|(value, label)| (value.to_string(), label.to_string()))
                .collect(),
            focused_index,
            include_none,
        }
    }

    fn open(custom_field: CustomField, value: Option<&str>) -> Opened {
        let request = request(vec![custom_field], single(value));
        let Some(PopupRequest::SelectBox {
            items,
            focused_index,
            include_none,
            target:
                SelectionTarget::CustomField {
                    issue_id,
                    id,
                    name,
                    candidates,
                },
        }) = request
        else {
            panic!("expected a select box for the custom field, got {request:?}");
        };
        assert_eq!((issue_id, id), (ISSUE_ID, FIELD_ID));
        assert_eq!(name, "Field");
        Opened {
            choices: items
                .into_iter()
                .map(|(key, label)| (candidates[key as usize].clone(), label))
                .collect(),
            focused_index,
            include_none,
        }
    }

    #[test]
    fn list_offers_the_possible_values_in_the_defined_order() {
        assert_eq!(
            open(severity(), Some("Middle")),
            opened(
                &[("Low", "Low"), ("Middle", "Middle"), ("High", "High")],
                Some(1),
                true
            )
        );
    }

    #[test]
    fn bool_offers_yes_and_no() {
        let approved = field(CustomFieldFormat::Bool, &[("1", "Yes"), ("0", "No")]);

        assert_eq!(
            open(approved, Some("0")),
            opened(&[("1", "Yes"), ("0", "No")], Some(1), true)
        );
    }

    #[test]
    fn enumeration_offers_the_labels_and_keeps_the_ids() {
        let component = field(
            CustomFieldFormat::Enumeration,
            &[("7", "Frontend"), ("4", "Backend")],
        );

        assert_eq!(
            open(component, Some("4")),
            opened(&[("7", "Frontend"), ("4", "Backend")], Some(1), true)
        );
    }

    #[test]
    fn user_offers_the_users_and_keeps_the_ids() {
        assert_eq!(
            open(field(CustomFieldFormat::User, &[]), Some("1002")),
            opened(&[("1001", "user1"), ("1002", "user2")], Some(1), true)
        );
    }

    #[test]
    fn version_offers_the_versions_of_the_issue_project_and_keeps_the_ids() {
        assert_eq!(
            open(field(CustomFieldFormat::Version, &[]), Some("3")),
            opened(&[("1", "v1"), ("3", "v3")], Some(1), true)
        );
    }

    #[test]
    fn current_value_missing_from_the_candidates_is_appended_and_focused() {
        assert_eq!(
            open(severity(), Some("Removed")),
            opened(
                &[
                    ("Low", "Low"),
                    ("Middle", "Middle"),
                    ("High", "High"),
                    ("Removed", "Removed"),
                ],
                Some(3),
                true
            )
        );
        // 名前を引けない利用者は、一覧と同じくIDで表示する。
        assert_eq!(
            open(field(CustomFieldFormat::User, &[]), Some("9")),
            opened(
                &[("1001", "user1"), ("1002", "user2"), ("9", "#9")],
                Some(2),
                true
            )
        );
    }

    #[test]
    fn field_without_a_value_focuses_no_candidate() {
        assert_eq!(
            open(field(CustomFieldFormat::User, &[]), None),
            opened(&[("1001", "user1"), ("1002", "user2")], None, true)
        );
    }

    #[test]
    fn required_field_does_not_offer_none() {
        let required = CustomField {
            is_required: true,
            ..severity()
        };

        assert_eq!(
            open(required, Some("Low")),
            opened(
                &[("Low", "Low"), ("Middle", "Middle"), ("High", "High")],
                Some(0),
                false
            )
        );
    }

    #[test]
    fn formats_not_edited_by_selection_request_nothing() {
        for format in [
            CustomFieldFormat::String,
            CustomFieldFormat::Text,
            CustomFieldFormat::Int,
            CustomFieldFormat::Float,
            CustomFieldFormat::Date,
            CustomFieldFormat::Link,
            CustomFieldFormat::Attachment,
            CustomFieldFormat::Unknown("progressbar".to_string()),
        ] {
            let result = request(vec![field(format.clone(), &[])], single(Some("1")));

            assert!(result.is_none(), "{format:?}: {result:?}");
        }
    }

    #[test]
    fn field_without_a_definition_requests_nothing() {
        let result = request(vec![], single(Some("Low")));

        assert!(result.is_none(), "{result:?}");
    }

    #[test]
    fn multiple_field_requests_nothing() {
        let result = request(
            vec![CustomField {
                multiple: true,
                ..severity()
            }],
            IssueCustomValue::multiple(FIELD_ID, ["Low".to_string()]),
        );

        assert!(result.is_none(), "{result:?}");
    }
}
