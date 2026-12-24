//! カスタムフィールドの編集対象と、今の値や定義から作った選択肢を、popupやeditorの要求にまとめる。

use std::cell::RefCell;
use std::rc::Rc;

use chrono::{DateTime, Local, NaiveDate, TimeZone};

use crate::components::custom_field_value::write_custom_field_value;
use crate::components::property_options::{
    build_assigned_to_options, build_target_version_options,
};
use crate::components::{
    ComponentRequest, EditorIntent, EditorTarget, NumberTextKind, PopupRequest, SelectionTarget,
    ToastRequest,
};
use crate::entities::{CustomField, CustomFieldFormat};
use crate::stores::{Dispatcher, Store};
use crate::vos::{CustomFieldId, IssueId, ProjectId};

use super::super::custom_field_display::{custom_field_name, format_custom_value_item};

const DATE_FORMAT: &str = "%Y-%m-%d";

/// `index`は`IssueView::custom_values`の並びでの位置。編集できないフィールドでは通知を要求する。
/// その位置にフィールドがなければ`None`を返す。
pub fn edit_request(
    index: usize,
    issue_id: IssueId,
    dispatcher: &Rc<RefCell<Dispatcher>>,
) -> Option<ComponentRequest> {
    let dispatcher_ref = dispatcher.borrow();
    let store = dispatcher_ref.store();
    let (issue, _) = store.get_issue(issue_id);
    let custom_values = issue.custom_values();
    let custom_value = custom_values.get(index)?;
    let not_editable = || {
        ComponentRequest::Toast(ToastRequest::CustomFieldNotEditable {
            field: custom_field_name(store, custom_value.id),
        })
    };
    let Some(field) = store.get_custom_field(custom_value.id) else {
        return Some(not_editable());
    };
    // TODO: 複数の値をまとめて選ぶpopupを作り、このフィールドも編集できるようにする。
    if custom_value.is_multiple() {
        return Some(not_editable());
    }

    let current = custom_value.values().first().map(String::as_str);
    let number_input = |kind, is_valid: fn(&str) -> bool| PopupRequest::NumberTextInput {
        title: field.name.clone(),
        kind,
        initial_text: current
            .filter(|text| is_valid(text))
            .unwrap_or_default()
            .to_string(),
        observer: Box::new(value_writer(dispatcher.clone(), issue_id, field.id)),
    };
    let editor = |is_single_line| {
        ComponentRequest::Editor(EditorIntent::Edit {
            target: EditorTarget::CustomField {
                issue_id,
                id: field.id,
                is_single_line,
            },
            initial_text: current.unwrap_or_default().to_string(),
        })
    };
    let popup = match field.format {
        CustomFieldFormat::String | CustomFieldFormat::Link => return Some(editor(true)),
        CustomFieldFormat::Text => return Some(editor(false)),
        CustomFieldFormat::Date => {
            let mut write = value_writer(dispatcher.clone(), issue_id, field.id);
            PopupRequest::DatePicker {
                selected_date: current.and_then(parse_date),
                observer: Box::new(move |date| {
                    write(date.map(|date| date.format(DATE_FORMAT).to_string()))
                }),
            }
        }
        CustomFieldFormat::Int => number_input(NumberTextKind::Integer, is_integer),
        CustomFieldFormat::Float => number_input(NumberTextKind::Decimal, is_decimal),
        _ => match select_box(store, field, issue_id, issue.project_id(), current) {
            Some(select_box) => select_box,
            None => return Some(not_editable()),
        },
    };
    Some(ComponentRequest::Popup(popup))
}

fn value_writer(
    dispatcher: Rc<RefCell<Dispatcher>>,
    issue_id: IssueId,
    id: CustomFieldId,
) -> impl FnMut(Option<String>) -> Result<(), ToastRequest> {
    move |value| write_custom_field_value(&mut dispatcher.borrow_mut(), issue_id, id, value)
}

fn parse_date(text: &str) -> Option<DateTime<Local>> {
    let date = NaiveDate::parse_from_str(text, DATE_FORMAT).ok()?;
    Local
        .from_local_datetime(&date.and_hms_opt(0, 0, 0)?)
        .single()
}

/// 桁数によらず判定するため、数値には変換しない。
fn is_integer(text: &str) -> bool {
    let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
    !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit())
}

fn is_decimal(text: &str) -> bool {
    text.parse::<f64>().is_ok_and(f64::is_finite)
}

/// 選択で編集しない形式には`None`を返す。
fn select_box(
    store: &Store,
    field: &CustomField,
    issue_id: IssueId,
    project_id: ProjectId,
    current: Option<&str>,
) -> Option<PopupRequest> {
    let mut candidates = selection_candidates(store, field, project_id)?;
    if let Some(current) = current
        && !candidates.iter().any(|value| value == current)
    {
        candidates.push(current.to_string());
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
    use crate::test_support::{
        dispatch_loaded_issue, dispatch_sample_masters, local_date, sample_open_child_issue,
    };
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

    fn dispatcher_with(
        custom_fields: Vec<CustomField>,
        custom_value: IssueCustomValue,
    ) -> Rc<RefCell<Dispatcher>> {
        let mut dispatcher = Dispatcher::new();
        dispatch_sample_masters(&mut dispatcher);
        dispatcher.dispatch(Action::SyncTargetVersions {
            target_versions: [(3, "v3", 1), (1, "v1", 1), (2, "other project", 2)]
                .map(|(id, name, project_id)| TargetVersion {
                    id: TargetVersionId::new(id),
                    name: name.to_string(),
                    project_id: ProjectId::new(project_id),
                })
                .into(),
        });
        dispatcher.dispatch(Action::SyncCustomFields { custom_fields });
        while dispatcher.pending_action_count() > 0 {
            dispatcher.consume_action();
        }
        let mut issue = sample_open_child_issue();
        issue.custom_values = vec![custom_value];
        dispatch_loaded_issue(&mut dispatcher, issue);
        Rc::new(RefCell::new(dispatcher))
    }

    fn request(
        custom_fields: Vec<CustomField>,
        custom_value: IssueCustomValue,
    ) -> Option<ComponentRequest> {
        edit_request(0, ISSUE_ID, &dispatcher_with(custom_fields, custom_value))
    }

    /// 1件だけ積まれたActionを反映した後の、フィールドの値を確かめる。
    fn assert_written(dispatcher: &Rc<RefCell<Dispatcher>>, expected: Option<&str>) {
        let mut dispatcher = dispatcher.borrow_mut();
        assert_eq!(dispatcher.pending_action_count(), 1);
        dispatcher.consume_action();
        assert_eq!(
            dispatcher.store().get_issue(ISSUE_ID).0.custom_values(),
            [single(expected)]
        );
    }

    fn assert_not_editable(request: Option<ComponentRequest>, name: &str) {
        assert!(
            matches!(
                &request,
                Some(ComponentRequest::Toast(ToastRequest::CustomFieldNotEditable { field }))
                    if field == name
            ),
            "{request:?}"
        );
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
        let Some(ComponentRequest::Popup(PopupRequest::SelectBox {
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
        })) = request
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
    fn formats_that_cannot_be_edited_request_a_toast() {
        for format in [
            CustomFieldFormat::Attachment,
            CustomFieldFormat::Unknown("progressbar".to_string()),
        ] {
            let result = request(vec![field(format, &[])], single(Some("1")));

            assert_not_editable(result, "Field");
        }
    }

    #[test]
    fn field_without_a_definition_requests_a_toast_with_its_id() {
        let result = request(vec![], single(Some("Low")));

        assert_not_editable(result, "#10");
    }

    #[test]
    fn multiple_field_requests_a_toast() {
        let result = request(
            vec![CustomField {
                multiple: true,
                ..severity()
            }],
            IssueCustomValue::multiple(FIELD_ID, ["Low".to_string()]),
        );

        assert_not_editable(result, "Field");
    }

    #[test]
    fn date_opens_on_the_current_date_or_without_one() {
        for (value, expected) in [
            (Some("2026-02-17"), Some(local_date(2026, 2, 17))),
            (Some("someday"), None),
            (None, None),
        ] {
            let result = request(vec![field(CustomFieldFormat::Date, &[])], single(value));

            let Some(ComponentRequest::Popup(PopupRequest::DatePicker { selected_date, .. })) =
                result
            else {
                panic!("expected a date picker, got {result:?}");
            };
            assert_eq!(selected_date, expected, "{value:?}");
        }
    }

    #[test]
    fn date_writes_the_chosen_date_or_clears_the_value() {
        for (date, expected) in [
            (Some(local_date(2026, 3, 5)), Some("2026-03-05")),
            (None, None),
        ] {
            let dispatcher = dispatcher_with(
                vec![field(CustomFieldFormat::Date, &[])],
                single(Some("2026-02-17")),
            );
            let Some(ComponentRequest::Popup(PopupRequest::DatePicker { mut observer, .. })) =
                edit_request(0, ISSUE_ID, &dispatcher)
            else {
                panic!("expected a date picker");
            };

            assert_eq!(observer(date), Ok(()));

            assert_written(&dispatcher, expected);
        }
    }

    #[test]
    fn numbers_open_with_the_current_text_only_when_it_is_a_number_of_the_format() {
        let cases = [
            (CustomFieldFormat::Int, Some("+007"), "+007"),
            (CustomFieldFormat::Int, Some("-3"), "-3"),
            (CustomFieldFormat::Int, Some("1.5"), ""),
            (CustomFieldFormat::Int, Some("-"), ""),
            (CustomFieldFormat::Int, None, ""),
            (CustomFieldFormat::Float, Some("-1.50"), "-1.50"),
            (CustomFieldFormat::Float, Some("inf"), ""),
            (CustomFieldFormat::Float, Some("abc"), ""),
        ];
        for (format, value, expected) in cases {
            let result = request(vec![field(format.clone(), &[])], single(value));

            let Some(ComponentRequest::Popup(PopupRequest::NumberTextInput {
                title,
                initial_text,
                ..
            })) = result
            else {
                panic!("expected a number input, got {result:?}");
            };
            assert_eq!(title, "Field");
            assert_eq!(initial_text, expected, "{format:?}: {value:?}");
        }
    }

    #[test]
    fn only_float_accepts_decimals() {
        for (format, expected) in [
            (CustomFieldFormat::Int, NumberTextKind::Integer),
            (CustomFieldFormat::Float, NumberTextKind::Decimal),
        ] {
            let result = request(vec![field(format, &[])], single(None));

            let Some(ComponentRequest::Popup(PopupRequest::NumberTextInput { kind, .. })) = result
            else {
                panic!("expected a number input, got {result:?}");
            };
            assert_eq!(kind, expected);
        }
    }

    #[test]
    fn number_writes_the_entered_text_or_clears_the_value() {
        for (entered, expected) in [(Some("-1.50"), Some("-1.50")), (None, None)] {
            let dispatcher = dispatcher_with(
                vec![field(CustomFieldFormat::Float, &[])],
                single(Some("2")),
            );
            let Some(ComponentRequest::Popup(PopupRequest::NumberTextInput {
                mut observer, ..
            })) = edit_request(0, ISSUE_ID, &dispatcher)
            else {
                panic!("expected a number input");
            };

            assert_eq!(observer(entered.map(String::from)), Ok(()));

            assert_written(&dispatcher, expected);
        }
    }

    #[test]
    fn texts_open_the_editor_with_the_current_value() {
        let cases = [
            (CustomFieldFormat::String, Some("memo"), "memo", true),
            (CustomFieldFormat::String, None, "", true),
            (
                CustomFieldFormat::Link,
                Some("https://example.com"),
                "https://example.com",
                true,
            ),
            (
                CustomFieldFormat::Text,
                Some("line 1\nline 2\n"),
                "line 1\nline 2\n",
                false,
            ),
        ];
        for (format, value, expected_text, expected_single_line) in cases {
            let result = request(vec![field(format, &[])], single(value));

            let Some(ComponentRequest::Editor(intent)) = result else {
                panic!("expected an editor request, got {result:?}");
            };
            assert_eq!(
                intent,
                EditorIntent::Edit {
                    target: EditorTarget::CustomField {
                        issue_id: ISSUE_ID,
                        id: FIELD_ID,
                        is_single_line: expected_single_line,
                    },
                    initial_text: expected_text.to_string(),
                }
            );
        }
    }

    #[test]
    fn clearing_a_required_field_in_a_popup_is_rejected() {
        for format in [
            CustomFieldFormat::Date,
            CustomFieldFormat::Int,
            CustomFieldFormat::Float,
        ] {
            let required = CustomField {
                is_required: true,
                ..field(format.clone(), &[])
            };
            let dispatcher = dispatcher_with(vec![required], single(None));

            let result = match edit_request(0, ISSUE_ID, &dispatcher) {
                Some(ComponentRequest::Popup(PopupRequest::DatePicker {
                    mut observer, ..
                })) => observer(None),
                Some(ComponentRequest::Popup(PopupRequest::NumberTextInput {
                    mut observer,
                    ..
                })) => observer(None),
                request => panic!("expected an input popup, got {request:?}"),
            };

            assert_eq!(
                result,
                Err(ToastRequest::CustomFieldRequired {
                    field: "Field".to_string()
                }),
                "{format:?}"
            );
            assert_eq!(dispatcher.borrow().pending_action_count(), 0);
        }
    }
}
