//! カスタムフィールドの名前と値を、定義とマスターデータで表示用の文字列にする。

use chrono::NaiveDate;

use crate::entities::{CustomField, CustomFieldFormat, CustomValue};
use crate::stores::Store;
use crate::vos::{CustomFieldId, EntityIdValue, TargetVersionId, UserId};

pub fn custom_field_name(store: &Store, id: CustomFieldId) -> String {
    store
        .get_custom_field(id)
        .map_or_else(|| format!("#{}", id.get()), |field| field.name.clone())
}

/// 値が空なら`None`を返す。未設定の表示は呼び出し側で決める。
pub fn format_custom_value_item(store: &Store, id: CustomFieldId, raw: &str) -> Option<String> {
    if raw.is_empty() {
        return None;
    }
    Some(format_item(store, store.get_custom_field(id), raw))
}

/// `Multiple`は空の要素を飛ばし、すべて空なら`None`を返す。
pub fn format_custom_value(
    store: &Store,
    id: CustomFieldId,
    value: &CustomValue,
) -> Option<String> {
    match value {
        CustomValue::Single(raw) => format_custom_value_item(store, id, raw),
        CustomValue::Multiple(raws) => {
            let field = store.get_custom_field(id);
            let items: Vec<String> = raws
                .iter()
                .filter(|raw| !raw.is_empty())
                .map(|raw| format_item(store, field, raw))
                .collect();
            (!items.is_empty()).then(|| items.join(", "))
        }
    }
}

fn format_item(store: &Store, field: Option<&CustomField>, raw: &str) -> String {
    let Some(field) = field else {
        return raw.to_string();
    };
    match &field.format {
        CustomFieldFormat::String
        | CustomFieldFormat::Int
        | CustomFieldFormat::Float
        | CustomFieldFormat::List
        | CustomFieldFormat::Link
        | CustomFieldFormat::Unknown(_) => raw.to_string(),
        CustomFieldFormat::Text => first_line(raw),
        CustomFieldFormat::Date => NaiveDate::parse_from_str(raw, "%Y-%m-%d").map_or_else(
            |_| raw.to_string(),
            |date| date.format("%Y/%m/%d").to_string(),
        ),
        CustomFieldFormat::Bool => {
            possible_value_label(field, raw).unwrap_or_else(|| raw.to_string())
        }
        CustomFieldFormat::Enumeration => {
            possible_value_label(field, raw).unwrap_or_else(|| id_display(raw))
        }
        CustomFieldFormat::User => parse_id(raw)
            .and_then(|id| store.get_user(UserId::new(id)))
            .map_or_else(|| id_display(raw), |user| user.name.clone()),
        CustomFieldFormat::Version => parse_id(raw)
            .and_then(|id| store.get_target_version(TargetVersionId::new(id)))
            .map_or_else(|| id_display(raw), |version| version.name.clone()),
        // FIXME: ファイル名を表示する。値の添付ファイルはIssueの`attachments`に入らないため、別に取得する必要がある。
        CustomFieldFormat::Attachment => id_display(raw),
    }
}

/// 2行目以降があれば末尾を`…`にする。行末だけの改行は行に数えない。
fn first_line(raw: &str) -> String {
    let mut lines = raw.lines();
    let first = lines.next().unwrap_or_default();
    if lines.next().is_some() {
        format!("{first}…")
    } else {
        first.to_string()
    }
}

fn possible_value_label(field: &CustomField, raw: &str) -> Option<String> {
    field
        .possible_values
        .iter()
        .find(|possible_value| possible_value.value == raw)
        .map(|possible_value| possible_value.label.clone())
}

fn parse_id(raw: &str) -> Option<u32> {
    raw.parse().ok()
}

fn id_display(raw: &str) -> String {
    format!("#{raw}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entities::{CustomFieldPossibleValue, TargetVersion, User};
    use crate::stores::Action;
    use crate::vos::ProjectId;

    const UNDEFINED_ID: CustomFieldId = CustomFieldId::new(99);

    fn field(id: u32, format: CustomFieldFormat) -> CustomField {
        CustomField {
            id: CustomFieldId::new(id),
            name: format!("field {id}"),
            format,
            multiple: false,
            is_required: false,
            possible_values: vec![],
        }
    }

    fn field_with_possible_values(
        id: u32,
        format: CustomFieldFormat,
        possible_values: &[(&str, &str)],
    ) -> CustomField {
        CustomField {
            possible_values: possible_values
                .iter()
                .map(|(value, label)| CustomFieldPossibleValue {
                    value: value.to_string(),
                    label: label.to_string(),
                })
                .collect(),
            ..field(id, format)
        }
    }

    fn store_with(custom_fields: Vec<CustomField>) -> Store {
        let mut store = Store::new();
        store.consume_action(Action::SyncCustomFields { custom_fields });
        store.consume_action(Action::SyncUsers {
            users: vec![User {
                id: UserId::new(5),
                name: "Alice".to_string(),
            }],
        });
        store.consume_action(Action::SyncTargetVersions {
            target_versions: vec![TargetVersion {
                id: TargetVersionId::new(7),
                name: "v1.0".to_string(),
                project_id: ProjectId::new(1),
            }],
        });
        store
    }

    fn item(store: &Store, id: u32, raw: &str) -> Option<String> {
        format_custom_value_item(store, CustomFieldId::new(id), raw)
    }

    #[test]
    fn name_is_the_definition_name() {
        let store = store_with(vec![field(1, CustomFieldFormat::String)]);

        assert_eq!(custom_field_name(&store, CustomFieldId::new(1)), "field 1");
    }

    #[test]
    fn name_without_definition_is_the_id() {
        let store = store_with(vec![]);

        assert_eq!(custom_field_name(&store, UNDEFINED_ID), "#99");
    }

    #[test]
    fn value_without_definition_is_kept_as_is() {
        let store = store_with(vec![]);

        assert_eq!(
            format_custom_value_item(&store, UNDEFINED_ID, "42"),
            Some("42".to_string())
        );
    }

    #[test]
    fn plain_formats_keep_the_value() {
        let formats = [
            CustomFieldFormat::String,
            CustomFieldFormat::Int,
            CustomFieldFormat::Float,
            CustomFieldFormat::List,
            CustomFieldFormat::Link,
            CustomFieldFormat::Unknown("progressbar".to_string()),
        ];
        for format in formats {
            let store = store_with(vec![field(1, format.clone())]);

            assert_eq!(
                item(&store, 1, "12.5"),
                Some("12.5".to_string()),
                "{format:?}"
            );
        }
    }

    #[test]
    fn single_line_text_is_kept_as_is() {
        let store = store_with(vec![field(1, CustomFieldFormat::Text)]);

        assert_eq!(item(&store, 1, "line 1"), Some("line 1".to_string()));
    }

    #[test]
    fn multiline_text_is_the_first_line_with_ellipsis() {
        let store = store_with(vec![field(1, CustomFieldFormat::Text)]);

        assert_eq!(
            item(&store, 1, "line 1\nline 2\nline 3"),
            Some("line 1…".to_string())
        );
    }

    #[test]
    fn text_treats_crlf_as_a_line_break() {
        let store = store_with(vec![field(1, CustomFieldFormat::Text)]);

        assert_eq!(
            item(&store, 1, "line 1\r\nline 2"),
            Some("line 1…".to_string())
        );
    }

    #[test]
    fn text_with_only_a_trailing_line_break_has_no_ellipsis() {
        let store = store_with(vec![field(1, CustomFieldFormat::Text)]);

        assert_eq!(item(&store, 1, "line 1\n"), Some("line 1".to_string()));
    }

    #[test]
    fn text_with_an_empty_first_line_is_only_the_ellipsis() {
        let store = store_with(vec![field(1, CustomFieldFormat::Text)]);

        assert_eq!(item(&store, 1, "\nline 2"), Some("…".to_string()));
    }

    #[test]
    fn date_uses_the_same_format_as_other_dates() {
        let store = store_with(vec![field(1, CustomFieldFormat::Date)]);

        assert_eq!(
            item(&store, 1, "2026-12-10"),
            Some("2026/12/10".to_string())
        );
    }

    #[test]
    fn unparsable_date_is_kept_as_is() {
        let store = store_with(vec![field(1, CustomFieldFormat::Date)]);

        assert_eq!(
            item(&store, 1, "2026-13-01"),
            Some("2026-13-01".to_string())
        );
    }

    #[test]
    fn bool_shows_the_possible_value_label() {
        let store = store_with(vec![field_with_possible_values(
            1,
            CustomFieldFormat::Bool,
            &[("1", "Yes"), ("0", "No")],
        )]);

        assert_eq!(item(&store, 1, "0"), Some("No".to_string()));
    }

    #[test]
    fn bool_without_matching_label_is_kept_as_is() {
        let store = store_with(vec![field_with_possible_values(
            1,
            CustomFieldFormat::Bool,
            &[("1", "Yes"), ("0", "No")],
        )]);

        assert_eq!(item(&store, 1, "true"), Some("true".to_string()));
    }

    #[test]
    fn enumeration_shows_the_possible_value_label() {
        let store = store_with(vec![field_with_possible_values(
            1,
            CustomFieldFormat::Enumeration,
            &[("3", "High")],
        )]);

        assert_eq!(item(&store, 1, "3"), Some("High".to_string()));
    }

    #[test]
    fn enumeration_without_matching_label_is_the_id() {
        let store = store_with(vec![field_with_possible_values(
            1,
            CustomFieldFormat::Enumeration,
            &[("3", "High")],
        )]);

        assert_eq!(item(&store, 1, "4"), Some("#4".to_string()));
    }

    #[test]
    fn user_shows_the_user_name() {
        let store = store_with(vec![field(1, CustomFieldFormat::User)]);

        assert_eq!(item(&store, 1, "5"), Some("Alice".to_string()));
    }

    #[test]
    fn unknown_user_is_the_id() {
        let store = store_with(vec![field(1, CustomFieldFormat::User)]);

        assert_eq!(item(&store, 1, "6"), Some("#6".to_string()));
    }

    #[test]
    fn non_numeric_user_is_the_value_with_hash() {
        let store = store_with(vec![field(1, CustomFieldFormat::User)]);

        assert_eq!(item(&store, 1, "me"), Some("#me".to_string()));
    }

    #[test]
    fn version_shows_the_target_version_name() {
        let store = store_with(vec![field(1, CustomFieldFormat::Version)]);

        assert_eq!(item(&store, 1, "7"), Some("v1.0".to_string()));
    }

    #[test]
    fn unknown_version_is_the_id() {
        let store = store_with(vec![field(1, CustomFieldFormat::Version)]);

        assert_eq!(item(&store, 1, "8"), Some("#8".to_string()));
    }

    #[test]
    fn attachment_is_the_id() {
        let store = store_with(vec![field(1, CustomFieldFormat::Attachment)]);

        assert_eq!(item(&store, 1, "12"), Some("#12".to_string()));
    }

    #[test]
    fn empty_item_is_none() {
        let store = store_with(vec![field(1, CustomFieldFormat::Enumeration)]);

        assert_eq!(item(&store, 1, ""), None);
    }

    #[test]
    fn single_value_follows_the_item_rule() {
        let store = store_with(vec![field(1, CustomFieldFormat::User)]);

        assert_eq!(
            format_custom_value(
                &store,
                CustomFieldId::new(1),
                &CustomValue::Single("5".to_string())
            ),
            Some("Alice".to_string())
        );
    }

    #[test]
    fn empty_single_value_is_none() {
        let store = store_with(vec![field(1, CustomFieldFormat::String)]);

        assert_eq!(
            format_custom_value(
                &store,
                CustomFieldId::new(1),
                &CustomValue::Single(String::new())
            ),
            None
        );
    }

    #[test]
    fn multiple_values_are_joined_with_comma() {
        let store = store_with(vec![field(1, CustomFieldFormat::User)]);

        assert_eq!(
            format_custom_value(
                &store,
                CustomFieldId::new(1),
                &CustomValue::Multiple(vec!["5".to_string(), "6".to_string()])
            ),
            Some("Alice, #6".to_string())
        );
    }

    #[test]
    fn empty_multiple_value_is_none() {
        let store = store_with(vec![field(1, CustomFieldFormat::User)]);

        assert_eq!(
            format_custom_value(
                &store,
                CustomFieldId::new(1),
                &CustomValue::Multiple(vec![])
            ),
            None
        );
    }

    #[test]
    fn multiple_value_skips_empty_items() {
        let store = store_with(vec![field(1, CustomFieldFormat::String)]);

        assert_eq!(
            format_custom_value(
                &store,
                CustomFieldId::new(1),
                &CustomValue::Multiple(vec![String::new(), "a".to_string()])
            ),
            Some("a".to_string())
        );
    }
}
