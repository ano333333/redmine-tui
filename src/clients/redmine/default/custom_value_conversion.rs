//! Issueレスポンスに埋め込まれたカスタムフィールドの値をドメイン型へ変換する。

use serde::Deserialize;

use crate::clients::redmine::RedmineClientError;
use crate::entities::IssueCustomValue;
use crate::vos::CustomFieldId;

#[derive(Deserialize)]
pub(super) struct RedmineIssueCustomField {
    pub(super) id: u32,
    #[serde(default)]
    pub(super) value: Option<RedmineCustomValue>,
    // Redmineは複数値のフィールドにだけ`multiple: true`を付け、それ以外ではキーを省く。
    #[serde(default)]
    pub(super) multiple: bool,
}

#[derive(Deserialize)]
#[serde(untagged)]
pub(super) enum RedmineCustomValue {
    Single(String),
    Multiple(Vec<String>),
}

/// `multiple`と値の形が食い違う場合は[`RedmineClientError::Client`]を返す。
pub(super) fn convert_custom_value(
    field: RedmineIssueCustomField,
) -> Result<IssueCustomValue, RedmineClientError> {
    let id = CustomFieldId::new(field.id);
    Ok(match (field.multiple, field.value) {
        (false, None) => IssueCustomValue::single(id, None),
        (false, Some(RedmineCustomValue::Single(value))) => {
            IssueCustomValue::single(id, Some(value))
        }
        (true, None) => IssueCustomValue::multiple(id, []),
        (true, Some(RedmineCustomValue::Multiple(values))) => {
            IssueCustomValue::multiple(id, values)
        }
        (multiple, Some(_)) => {
            return Err(RedmineClientError::Client {
                reason: format!(
                    "Redmine custom field {} value does not match multiple: {multiple}",
                    field.id
                ),
            });
        }
    })
}
