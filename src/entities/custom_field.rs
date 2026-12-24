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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IssueCustomValue {
    pub id: CustomFieldId,
    pub value: CustomValue,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CustomValue {
    /// 値がなければ空文字列。
    Single(String),
    Multiple(Vec<String>),
}

#[cfg(test)]
mod tests {
    use super::CustomFieldFormat;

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
