//! カスタムフィールドの編集で決まった値を、入力の種類によらず同じ方法で検査してStoreに積む。

use crate::components::ToastRequest;
use crate::stores::{Dispatcher, IssueAction};
use crate::vos::{CustomFieldId, IssueId};

/// `values`が空なら値を消す。必須のフィールドを空にする場合は、何も積まずに通知を返す。
pub fn write_custom_field_value(
    dispatcher: &mut Dispatcher,
    issue_id: IssueId,
    id: CustomFieldId,
    values: impl IntoIterator<Item = String>,
) -> Result<(), ToastRequest> {
    let values: Vec<String> = values.into_iter().collect();
    // Redmineは、必須のフィールドでは空白だけの値も空として拒む。
    let is_blank = values.iter().all(|value| value.trim().is_empty());
    if is_blank
        && let Some(field) = dispatcher.store().get_custom_field(id)
        && field.is_required
    {
        return Err(ToastRequest::CustomFieldRequired {
            field: field.name.clone(),
        });
    }
    dispatcher.dispatch(IssueAction::UpdateCustomField {
        id: issue_id,
        custom_field_id: id,
        values: values.into_iter().collect(),
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entities::{CustomField, CustomFieldFormat, IssueCustomValue};
    use crate::stores::Action;
    use crate::test_support::{dispatch_loaded_issue, sample_open_child_issue};

    /// `sample_open_child_issue`のID。
    const ISSUE_ID: IssueId = IssueId::new(1);
    const FIELD_ID: CustomFieldId = CustomFieldId::new(10);

    fn dispatcher_with_memo(is_required: bool) -> Dispatcher {
        let mut dispatcher = Dispatcher::new();
        dispatcher.dispatch(Action::SyncCustomFields {
            custom_fields: vec![CustomField {
                id: FIELD_ID,
                name: "Memo".to_string(),
                format: CustomFieldFormat::Text,
                multiple: false,
                is_required,
                possible_values: vec![],
            }],
        });
        dispatcher.consume_action();
        let mut issue = sample_open_child_issue();
        issue.custom_values = vec![IssueCustomValue::single(
            FIELD_ID,
            Some("before".to_string()),
        )];
        dispatch_loaded_issue(&mut dispatcher, issue);
        dispatcher
    }

    #[test]
    fn required_field_rejects_blank_values_without_dispatching() {
        for value in [None, Some(""), Some(" \n")] {
            let mut dispatcher = dispatcher_with_memo(true);

            let result = write_custom_field_value(
                &mut dispatcher,
                ISSUE_ID,
                FIELD_ID,
                value.map(String::from),
            );

            assert_eq!(
                result,
                Err(ToastRequest::CustomFieldRequired {
                    field: "Memo".to_string()
                }),
                "{value:?}"
            );
            assert_eq!(dispatcher.pending_action_count(), 0);
        }
    }

    #[test]
    fn accepted_values_replace_the_current_value() {
        let cases = [
            (true, Some("after"), Some("after")),
            (false, Some(" \n"), Some(" \n")),
            (false, None, None),
        ];
        for (is_required, value, expected) in cases {
            let mut dispatcher = dispatcher_with_memo(is_required);

            let result = write_custom_field_value(
                &mut dispatcher,
                ISSUE_ID,
                FIELD_ID,
                value.map(String::from),
            );

            assert_eq!(result, Ok(()));
            dispatcher.consume_action();
            assert_eq!(
                dispatcher.store().get_issue(ISSUE_ID).0.custom_values(),
                [IssueCustomValue::single(
                    FIELD_ID,
                    expected.map(String::from)
                )]
            );
        }
    }
}
