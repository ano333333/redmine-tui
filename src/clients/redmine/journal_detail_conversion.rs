//! RedmineのJournal detail JSONで表されるIssue属性・添付ファイル・カスタムフィールドの変更をdomain型へ変換する。

use std::num::ParseIntError;
use std::str::FromStr;

use serde::Deserialize;

use crate::clients::redmine::RedmineClientError;
use crate::vos::{
    CustomFieldId, IssueStatusId, JournalDetail, JournalDetailAttachment,
    JournalDetailAttachmentChange, JournalDetailAttr, JournalDetailCustomField, PriorityId,
    ProjectId, TrackerId, UserId,
};

use super::value_conversion;

/// RedmineのJournal detailレスポンスを受け取る中間DTO。
///
/// `old_value`と`new_value`はRedmineが省略することがあるため、ドメイン型への
/// 変換時に空文字列または`None`へ正規化する。
#[derive(Deserialize)]
pub(super) struct RedmineJournalDetail {
    pub(super) property: String,
    pub(super) name: String,
    pub(super) old_value: Option<String>,
    pub(super) new_value: Option<String>,
}

/// Journal detail DTOを、対応する変更内容へ変換する。
///
/// `property`が`attr`・`attachment`・`cf`以外のdetailは、このクライアントの変換対象外として
/// 正常に読み飛ばし、`Ok(None)`を返す。
pub(super) fn try_into_domain(
    detail: RedmineJournalDetail,
) -> Result<Option<JournalDetail>, RedmineClientError> {
    match detail.property.as_str() {
        "attr" => convert_attr(detail).map(|attr| Some(JournalDetail::Attr(attr))),
        "attachment" => {
            convert_attachment(detail).map(|attachment| Some(JournalDetail::Attachment(attachment)))
        }
        "cf" => convert_custom_field(detail).map(|field| Some(JournalDetail::CustomField(field))),
        _ => Ok(None),
    }
}

/// Redmineは追加を変更後だけに、削除を変更前だけにファイル名を持つdetailで表す。
///
/// ファイル名が変更前と変更後の両方にあるかどちらにもない場合は
/// [`RedmineClientError::Client`]を返す。空文字のファイル名は値がないものとして扱う。
fn convert_attachment(
    detail: RedmineJournalDetail,
) -> Result<JournalDetailAttachment, RedmineClientError> {
    let old = detail.old_value.filter(|filename| !filename.is_empty());
    let new = detail.new_value.filter(|filename| !filename.is_empty());
    let change = match (old, new) {
        (None, Some(filename)) => JournalDetailAttachmentChange::Added { filename },
        (Some(filename), None) => JournalDetailAttachmentChange::Deleted { filename },
        (old, new) => {
            return Err(RedmineClientError::Client {
                reason: format!(
                    "unexpected Redmine attachment journal detail '{}': old {old:?}, new {new:?}",
                    detail.name
                ),
            });
        }
    };
    Ok(JournalDetailAttachment { change })
}

/// カスタムフィールドIDが数値でない場合は[`RedmineClientError::Client`]を返す。
fn convert_custom_field(
    detail: RedmineJournalDetail,
) -> Result<JournalDetailCustomField, RedmineClientError> {
    Ok(JournalDetailCustomField {
        id: CustomFieldId::new(parse_integer_value(&detail.name, &detail.name)?),
        old: detail.old_value.filter(|value| !value.is_empty()),
        new: detail.new_value.filter(|value| !value.is_empty()),
    })
}

/// 未対応の属性名、またはID属性に数値以外の値が含まれる場合は
/// [`RedmineClientError::Client`]を返す。日付形式が不正な場合、予定工数が数値でない場合、
/// ID属性が`u32`の範囲外の場合、進捗率が`u16`の範囲外の場合、非公開フラグが
/// `0` / `1` / `false` / `true`以外の場合、進捗率の値が欠落している場合も同じエラーを返す。
fn convert_attr(detail: RedmineJournalDetail) -> Result<JournalDetailAttr, RedmineClientError> {
    let old_value = detail.old_value.unwrap_or_default();
    let new_value = detail.new_value.unwrap_or_default();

    let attr = match detail.name.as_str() {
        "status_id" => JournalDetailAttr::StatusId {
            old: IssueStatusId::new(parse_integer_value(&detail.name, &old_value)?),
            new: IssueStatusId::new(parse_integer_value(&detail.name, &new_value)?),
        },
        "tracker_id" => JournalDetailAttr::TrackerId {
            old: TrackerId::new(parse_integer_value(&detail.name, &old_value)?),
            new: TrackerId::new(parse_integer_value(&detail.name, &new_value)?),
        },
        "project_id" => JournalDetailAttr::ProjectId {
            old: ProjectId::new(parse_integer_value(&detail.name, &old_value)?),
            new: ProjectId::new(parse_integer_value(&detail.name, &new_value)?),
        },
        "subject" => JournalDetailAttr::Subject {
            old: old_value,
            new: new_value,
        },
        "description" => JournalDetailAttr::Description,
        "priority_id" => JournalDetailAttr::PriorityId {
            old: PriorityId::new(parse_integer_value(&detail.name, &old_value)?),
            new: PriorityId::new(parse_integer_value(&detail.name, &new_value)?),
        },
        "author_id" => JournalDetailAttr::AuthorId {
            old: UserId::new(parse_integer_value(&detail.name, &old_value)?),
            new: UserId::new(parse_integer_value(&detail.name, &new_value)?),
        },
        // 未設定を表す欠損値と空文字列は、Optional ID属性ではどちらも`None`として扱う。
        "category_id" => JournalDetailAttr::CategoryId {
            old: parse_optional_id_value(&detail.name, Some(old_value.as_str()))?,
            new: parse_optional_id_value(&detail.name, Some(new_value.as_str()))?,
        },
        "assigned_to_id" => JournalDetailAttr::AssignedToId {
            old: parse_optional_id_value(&detail.name, Some(old_value.as_str()))?,
            new: parse_optional_id_value(&detail.name, Some(new_value.as_str()))?,
        },
        "fixed_version_id" => JournalDetailAttr::FixedVersionId {
            old: parse_optional_id_value(&detail.name, Some(old_value.as_str()))?,
            new: parse_optional_id_value(&detail.name, Some(new_value.as_str()))?,
        },
        // 日付属性は他のRedmine DTOと同じ欠損値・日付形式の契約で変換する。
        "start_date" => JournalDetailAttr::StartDate {
            old: value_conversion::parse_optional_date(Some(old_value))?,
            new: value_conversion::parse_optional_date(Some(new_value))?,
        },
        "due_date" => JournalDetailAttr::DueDate {
            old: value_conversion::parse_optional_date(Some(old_value))?,
            new: value_conversion::parse_optional_date(Some(new_value))?,
        },
        "done_ratio" => JournalDetailAttr::DoneRatio {
            // 進捗率はOptional属性ではないため、欠損値を`0`として受け入れない。
            old: parse_integer_value(&detail.name, &old_value)?,
            new: parse_integer_value(&detail.name, &new_value)?,
        },
        "estimated_hours" => JournalDetailAttr::EstimatedHours {
            old: parse_optional_hours(&detail.name, Some(old_value.as_str()))?,
            new: parse_optional_hours(&detail.name, Some(new_value.as_str()))?,
        },
        "parent_id" => JournalDetailAttr::ParentId {
            // 親Issueの解除は、他のOptional ID属性と同様に欠損値または空文字列で表される。
            old: parse_optional_id_value(&detail.name, Some(old_value.as_str()))?,
            new: parse_optional_id_value(&detail.name, Some(new_value.as_str()))?,
        },
        "child_id" => JournalDetailAttr::ChildId {
            // 子Issueの追加はoldが、解除はnewが欠損値になる。
            old: parse_optional_id_value(&detail.name, Some(old_value.as_str()))?,
            new: parse_optional_id_value(&detail.name, Some(new_value.as_str()))?,
        },
        "is_private" => JournalDetailAttr::IsPrivate {
            // Redmineが返す数値表現と真偽値表現の4種類のみを有効とする。
            old: parse_bool(&detail.name, &old_value)?,
            new: parse_bool(&detail.name, &new_value)?,
        },
        other => {
            return Err(RedmineClientError::Client {
                reason: format!("unsupported Redmine journal detail attribute '{other}'"),
            });
        }
    };

    Ok(attr)
}

fn parse_integer_value<T>(name: &str, value: &str) -> Result<T, RedmineClientError>
where
    T: FromStr<Err = ParseIntError>,
{
    value.parse::<T>().map_err(|error| RedmineClientError::Client {
        reason: format!(
            "failed to parse Redmine journal detail attribute '{name}' value '{value}' as {}: {error}",
            std::any::type_name::<T>()
        ),
    })
}

/// Optional IDを変換し、欠損値または空文字列は`None`として扱う。
///
/// 数値検証を必須IDと共通化しつつ、IDごとのdomain型へ変換する。
fn parse_optional_id_value<T>(
    name: &str,
    value: Option<&str>,
) -> Result<Option<T>, RedmineClientError>
where
    T: From<u32>,
{
    let Some(value) = value else {
        return Ok(None);
    };
    if value.is_empty() {
        return Ok(None);
    }

    parse_integer_value::<u32>(name, value)
        .map(|id| T::from(id))
        .map(Some)
}

/// Redmineの小数表現を時間として変換し、欠損値または空文字列は`None`として扱う。
fn parse_optional_hours(
    name: &str,
    value: Option<&str>,
) -> Result<Option<f64>, RedmineClientError> {
    let Some(value) = value else {
        return Ok(None);
    };
    if value.is_empty() {
        return Ok(None);
    }

    value
        .parse::<f64>()
        .map(Some)
        .map_err(|error| RedmineClientError::Client {
            reason: format!(
                "failed to parse Redmine journal detail attribute '{name}' value '{value}' as f64: {error}"
            ),
        })
}

/// Redmineの真偽値表現のうち`0` / `1` / `false` / `true`だけを受け入れる。
fn parse_bool(name: &str, value: &str) -> Result<bool, RedmineClientError> {
    match value {
        "0" | "false" => Ok(false),
        "1" | "true" => Ok(true),
        _ => Err(RedmineClientError::Client {
            reason: format!(
                "failed to parse Redmine journal detail attribute '{name}' value '{value}' as bool"
            ),
        }),
    }
}

#[cfg(any(feature = "web-demo", test))]
impl From<fixture_data::JournalDetailRecord> for JournalDetail {
    fn from(record: fixture_data::JournalDetailRecord) -> Self {
        let detail = RedmineJournalDetail {
            property: record.detail_type,
            name: record.name,
            old_value: record.old,
            new_value: record.new,
        };
        try_into_domain(detail)
            .expect("validated journal detail")
            .expect("supported fixture detail type")
    }
}
