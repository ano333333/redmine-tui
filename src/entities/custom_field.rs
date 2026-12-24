use crate::vos::CustomFieldId;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CustomField {
    pub id: CustomFieldId,
    pub name: String,
    pub format: CustomFieldFormat,
    pub multiple: bool,
    pub is_required: bool,
    /// boolとenumerationの値を表示名に変える。他の形式では使わない。
    pub possible_values: Vec<CustomFieldPossibleValue>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CustomFieldFormat {
    String,
    Text,
    Int,
    Float,
    Date,
    Bool,
    List,
    Link,
    User,
    Version,
    Enumeration,
    Attachment,
    /// pluginが加えた形式など。
    Unknown(String),
}

impl From<&str> for CustomFieldFormat {
    /// Redmineの`field_format`の値から変換する。
    fn from(value: &str) -> Self {
        match value {
            "string" => Self::String,
            "text" => Self::Text,
            "int" => Self::Int,
            "float" => Self::Float,
            "date" => Self::Date,
            "bool" => Self::Bool,
            "list" => Self::List,
            "link" => Self::Link,
            "user" => Self::User,
            "version" => Self::Version,
            "enumeration" => Self::Enumeration,
            "attachment" => Self::Attachment,
            other => Self::Unknown(other.to_string()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CustomFieldPossibleValue {
    pub value: String,
    pub label: String,
}

/// Issueが持つ1つのカスタムフィールドの値。値がなければ空になる。
///
/// 空文字列と重複は持たない。単一の値のフィールドでは、値は1つまでになる。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IssueCustomValue {
    pub id: CustomFieldId,
    multiple: bool,
    values: Vec<String>,
}

impl IssueCustomValue {
    /// 単一の値のフィールドの値を作る。空文字列は値がないものとして扱う。
    pub fn single(id: CustomFieldId, value: Option<String>) -> Self {
        Self {
            id,
            multiple: false,
            values: normalize(value),
        }
    }

    /// 複数の値を持てるフィールドの値を作る。空文字列と、2回目以降に現れた同じ値を除き、順序は保つ。
    pub fn multiple(id: CustomFieldId, values: impl IntoIterator<Item = String>) -> Self {
        Self {
            id,
            multiple: true,
            values: normalize(values),
        }
    }

    pub fn values(&self) -> &[String] {
        &self.values
    }
}

fn normalize(values: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut kept: Vec<String> = Vec::new();
    for value in values {
        if !value.is_empty() && !kept.contains(&value) {
            kept.push(value);
        }
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::{CustomFieldFormat, IssueCustomValue};
    use crate::vos::CustomFieldId;

    #[test]
    fn multiple_drops_empty_strings_and_repeated_values_keeping_the_order() {
        let value = IssueCustomValue::multiple(
            CustomFieldId::new(1),
            ["ui", "", "api", "ui"].map(String::from),
        );

        assert_eq!(value.values(), ["ui".to_string(), "api".to_string()]);
    }

    #[test]
    fn single_treats_an_empty_string_as_no_value() {
        let cases: [(Option<&str>, &[&str]); 3] =
            [(Some("High"), &["High"]), (Some(""), &[]), (None, &[])];

        for (value, expected) in cases {
            let custom_value =
                IssueCustomValue::single(CustomFieldId::new(1), value.map(String::from));

            assert_eq!(custom_value.values(), expected, "{value:?}");
        }
    }

    #[test]
    fn converts_known_field_formats() {
        let cases = [
            ("string", CustomFieldFormat::String),
            ("text", CustomFieldFormat::Text),
            ("int", CustomFieldFormat::Int),
            ("float", CustomFieldFormat::Float),
            ("date", CustomFieldFormat::Date),
            ("bool", CustomFieldFormat::Bool),
            ("list", CustomFieldFormat::List),
            ("link", CustomFieldFormat::Link),
            ("user", CustomFieldFormat::User),
            ("version", CustomFieldFormat::Version),
            ("enumeration", CustomFieldFormat::Enumeration),
            ("attachment", CustomFieldFormat::Attachment),
        ];

        for (field_format, expected) in cases {
            assert_eq!(CustomFieldFormat::from(field_format), expected);
        }
    }

    #[test]
    fn keeps_an_unknown_field_format_as_is() {
        assert_eq!(
            CustomFieldFormat::from("progressbar"),
            CustomFieldFormat::Unknown("progressbar".to_string())
        );
    }
}
