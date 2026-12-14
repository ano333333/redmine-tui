//! 各言語のメッセージカタログが英語のカタログと同じメッセージと変数を同じ順序で持つか、Rustからの呼び出しが英語のカタログと合うかを検査する。

mod calls;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use fluent_syntax::ast::{Entry, Expression, InlineExpression, Pattern, PatternElement};
use fluent_syntax::parser;

const LOCALES_DIR: &str = "locales";
const REFERENCE_LANGUAGE: &str = "en";
/// `src/i18n.rs`が読み込むカタログ。
const APP_CATALOG: &str = "main.ftl";
const SOURCE_DIR: &str = "src";

/// メッセージと属性（`id.attr`）ごとの、呼び出し側から渡す変数名を、カタログに書かれた順に持つ。
/// 変数名には、参照先のメッセージが使う変数も含む。
type Catalog = Vec<(String, BTreeSet<String>)>;

pub(crate) fn check_locales(args: Vec<String>) -> Result<(), String> {
    if let Some(arg) = args.first() {
        if arg == "--help" || arg == "-h" {
            println!("{}", crate::usage());
            return Ok(());
        }
        return Err(format!(
            "unknown check-locales option: {arg}\n\n{}",
            crate::usage()
        ));
    }

    let locales = Path::new(LOCALES_DIR);
    let reference_dir = locales.join(REFERENCE_LANGUAGE);
    let mut problems = Vec::new();
    for language in list_dir(locales)? {
        if language == REFERENCE_LANGUAGE {
            continue;
        }
        let target_dir = locales.join(&language);
        let reference_files = list_dir(&reference_dir)?;
        let target_files = list_dir(&target_dir)?;
        for file in reference_files.union(&target_files) {
            let label = format!("{language}/{file}");
            if !target_files.contains(file) {
                problems.push(format!("{label}: missing file"));
                continue;
            }
            if !reference_files.contains(file) {
                problems.push(format!(
                    "{label}: no {REFERENCE_LANGUAGE}/{file} to compare with"
                ));
                continue;
            }
            let reference = read_catalog(&reference_dir.join(file))?;
            let target = read_catalog(&target_dir.join(file))?;
            problems.extend(
                compare(&reference, &target)
                    .into_iter()
                    .map(|problem| format!("{label}: {problem}")),
            );
        }
    }

    let messages = calls::messages(&read_catalog(&reference_dir.join(APP_CATALOG))?);
    problems.extend(check_sources(&messages, Path::new(SOURCE_DIR))?);

    if problems.is_empty() {
        Ok(())
    } else {
        Err(problems.join("\n"))
    }
}

fn check_sources(messages: &calls::Messages, dir: &Path) -> Result<Vec<String>, String> {
    let mut problems = Vec::new();
    for entry in walkdir::WalkDir::new(dir).sort_by_file_name() {
        let entry = entry.map_err(|error| error.to_string())?;
        let path = entry.path();
        if !entry.file_type().is_file()
            || path.extension().is_none_or(|extension| extension != "rs")
        {
            continue;
        }
        let source = fs::read_to_string(path)
            .map_err(|error| format!("failed to read {}: {error}", path.display()))?;
        problems.extend(calls::check_source(messages, path, &source));
    }
    Ok(problems)
}

fn list_dir(dir: &Path) -> Result<BTreeSet<String>, String> {
    let entries =
        fs::read_dir(dir).map_err(|error| format!("failed to read {}: {error}", dir.display()))?;
    entries
        .map(|entry| {
            entry
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .map_err(|error| format!("failed to read {}: {error}", dir.display()))
        })
        .collect()
}

fn read_catalog(path: &Path) -> Result<Catalog, String> {
    let source = fs::read_to_string(path)
        .map_err(|error| format!("failed to read {}: {error}", path.display()))?;
    parse_catalog(&source).map_err(|reason| format!("{}: {reason}", path.display()))
}

fn parse_catalog(source: &str) -> Result<Catalog, String> {
    let resource = parser::parse(source).map_err(|(_, errors)| format!("{errors:?}"))?;
    let mut entries = Vec::new();
    // fluent-bundleは同じIDの再定義を読み込みエラーにするため、上書きせずに報告する。
    // 値を持たず属性だけのメッセージも、IDを定義したものとして数える。
    let mut defined = BTreeSet::new();
    let mut define = |key: String| {
        if defined.insert(key.clone()) {
            Ok(key)
        } else {
            Err(format!("`{key}` is defined more than once"))
        }
    };
    for entry in resource.body {
        let (id, value, attributes) = match entry {
            Entry::Message(message) => (
                message.id.name.to_string(),
                message.value,
                message.attributes,
            ),
            Entry::Term(term) => (
                format!("-{}", term.id.name),
                Some(term.value),
                term.attributes,
            ),
            _ => continue,
        };
        let id = define(id)?;
        if let Some(value) = value {
            entries.push((id.clone(), placeables(&value)));
        }
        for attribute in attributes {
            let key = define(format!("{id}.{}", attribute.id.name))?;
            entries.push((key, placeables(&attribute.value)));
        }
    }

    let direct: BTreeMap<&str, &Placeables> = entries
        .iter()
        .map(|(key, placeables)| (key.as_str(), placeables))
        .collect();
    let mut resolved = BTreeMap::new();
    entries
        .iter()
        .map(|(key, _)| {
            let variables = resolve(key, &direct, &defined, &mut resolved, &mut Vec::new())?;
            Ok((key.clone(), variables))
        })
        .collect()
}

/// パターンに直接書かれた変数と、参照するメッセージ（`id`または`id.attr`）。
#[derive(Default)]
struct Placeables {
    variables: BTreeSet<String>,
    references: BTreeSet<String>,
}

/// 参照先のメッセージの変数も、呼び出し側から渡す変数なので推移的に含める。
fn resolve(
    key: &str,
    direct: &BTreeMap<&str, &Placeables>,
    defined: &BTreeSet<String>,
    resolved: &mut BTreeMap<String, BTreeSet<String>>,
    path: &mut Vec<String>,
) -> Result<BTreeSet<String>, String> {
    if let Some(variables) = resolved.get(key) {
        return Ok(variables.clone());
    }
    // fluent-bundleは循環する参照を整形時のエラーにする。
    if let Some(start) = path.iter().position(|visited| visited == key) {
        let through = &path[start + 1..];
        return Err(if through.is_empty() {
            format!("`{key}` refers to itself")
        } else {
            format!(
                "`{key}` refers to itself through `{}`",
                through.join("`, `")
            )
        });
    }
    let placeables = direct[key];
    let mut variables = placeables.variables.clone();
    path.push(key.to_string());
    for reference in &placeables.references {
        if !direct.contains_key(reference.as_str()) {
            return Err(if defined.contains(reference) {
                format!("`{key}` refers to `{reference}`, which has no value")
            } else {
                format!("`{key}` refers to undefined `{reference}`")
            });
        }
        variables.extend(resolve(reference, direct, defined, resolved, path)?);
    }
    path.pop();
    resolved.insert(key.to_string(), variables.clone());
    Ok(variables)
}

fn placeables(pattern: &Pattern<&str>) -> Placeables {
    let mut found = Placeables::default();
    collect_pattern(pattern, &mut found);
    found
}

fn collect_pattern(pattern: &Pattern<&str>, found: &mut Placeables) {
    for element in &pattern.elements {
        if let PatternElement::Placeable { expression } = element {
            collect_expression(expression, found);
        }
    }
}

fn collect_expression(expression: &Expression<&str>, found: &mut Placeables) {
    match expression {
        Expression::Select { selector, variants } => {
            collect_inline(selector, found);
            for variant in variants {
                collect_pattern(&variant.value, found);
            }
        }
        Expression::Inline(inline) => collect_inline(inline, found),
    }
}

fn collect_inline(expression: &InlineExpression<&str>, found: &mut Placeables) {
    match expression {
        InlineExpression::VariableReference { id } => {
            found.variables.insert(id.name.to_string());
        }
        InlineExpression::MessageReference { id, attribute } => {
            found.references.insert(match attribute {
                Some(attribute) => format!("{}.{}", id.name, attribute.name),
                None => id.name.to_string(),
            });
        }
        InlineExpression::FunctionReference { arguments, .. } => {
            for argument in &arguments.positional {
                collect_inline(argument, found);
            }
            for argument in &arguments.named {
                collect_inline(&argument.value, found);
            }
        }
        InlineExpression::Placeable { expression } => collect_expression(expression, found),
        // 名前付き引数はリテラルに限られTerm内だけの変数になるが、位置引数は呼び出し側で評価される。
        InlineExpression::TermReference { arguments, .. } => {
            for argument in arguments.iter().flat_map(|arguments| &arguments.positional) {
                collect_inline(argument, found);
            }
        }
        InlineExpression::StringLiteral { .. } | InlineExpression::NumberLiteral { .. } => {}
    }
}

fn compare(reference: &Catalog, target: &Catalog) -> Vec<String> {
    let reference_variables: BTreeMap<&str, &BTreeSet<String>> = reference
        .iter()
        .map(|(id, variables)| (id.as_str(), variables))
        .collect();
    let target_variables: BTreeMap<&str, &BTreeSet<String>> = target
        .iter()
        .map(|(id, variables)| (id.as_str(), variables))
        .collect();
    let mut problems = Vec::new();
    for (id, expected) in reference {
        match target_variables.get(id.as_str()) {
            None => problems.push(format!("missing `{id}`")),
            Some(found) if *found != expected => {
                problems.push(format!(
                    "`{id}` uses variables {found:?}, expected {expected:?}"
                ));
            }
            Some(_) => {}
        }
    }
    for (id, _) in target {
        if !reference_variables.contains_key(id.as_str()) {
            problems.push(format!("unexpected `{id}`"));
        }
    }
    // 同じメッセージを持つときだけ順序を比べる。欠けや余りがあると、以降の位置がすべてずれて見えるため。
    if problems.is_empty()
        && let Some(((expected, _), (found, _))) = reference
            .iter()
            .zip(target)
            .find(|((expected, _), (found, _))| expected != found)
    {
        problems.push(format!("`{found}` is out of order, expected `{expected}`"));
    }
    problems
}

#[cfg(test)]
mod tests {
    use super::*;

    fn problems(reference: &str, target: &str) -> Vec<String> {
        compare(
            &parse_catalog(reference).unwrap(),
            &parse_catalog(target).unwrap(),
        )
    }

    #[test]
    fn matching_catalogs_have_no_problems() {
        assert!(problems("a = A { $x }\n", "a = エー { $x }\n").is_empty());
    }

    #[test]
    fn reports_missing_and_unexpected_messages() {
        assert_eq!(
            problems("a = A\nb = B\n", "a = エー\nc = シー\n"),
            ["missing `b`", "unexpected `c`"]
        );
    }

    #[test]
    fn reports_missing_attributes() {
        assert_eq!(
            problems("a = A\n    .title = T\n", "a = エー\n"),
            ["missing `a.title`"]
        );
    }

    #[test]
    fn reports_variables_that_differ_including_those_in_select_variants() {
        assert_eq!(
            problems(
                "a = { $n -> \n    [one] one { $item }\n   *[other] many\n}\n",
                "a = { $n -> \n    [one] 1つ\n   *[other] { $items }\n}\n"
            ),
            ["`a` uses variables {\"items\", \"n\"}, expected {\"item\", \"n\"}"]
        );
    }

    #[test]
    fn message_references_carry_the_variables_of_the_referenced_message() {
        assert!(
            problems(
                "a = { b } and { c.title }\nb = B { $x }\nc = C\n    .title = { $y }\n",
                "a = { $x } と { $y }\nb = ビー { $x }\nc = シー\n    .title = { $y }\n"
            )
            .is_empty()
        );
    }

    #[test]
    fn message_references_are_followed_transitively() {
        assert_eq!(
            problems(
                "a = { b }\nb = { c }\nc = { $x }\n",
                "a = エー\nb = { c }\nc = { $x }\n"
            ),
            ["`a` uses variables {}, expected {\"x\"}"]
        );
    }

    #[test]
    fn positional_term_arguments_are_variables_of_the_caller() {
        assert_eq!(
            problems("-t = T\na = { -t($x) }\n", "-t = T\na = { -t() }\n"),
            ["`a` uses variables {}, expected {\"x\"}"]
        );
    }

    #[test]
    fn directories_named_like_rust_files_are_walked_into() {
        let dir = std::env::temp_dir().join(format!("check-locales-{}", std::process::id()));
        fs::create_dir_all(dir.join("example.rs")).unwrap();
        fs::write(dir.join("example.rs/mod.rs"), "tr!(\"value-yse\");").unwrap();
        let messages = calls::messages(&parse_catalog("value-yes = Yes\n").unwrap());

        let problems = check_sources(&messages, &dir);

        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(problems.map(|problems| problems.len()), Ok(1));
    }

    #[test]
    fn references_to_undefined_messages_are_reported() {
        assert_eq!(
            parse_catalog("a = { b }\n"),
            Err("`a` refers to undefined `b`".to_string())
        );
    }

    #[test]
    fn cyclic_message_references_are_reported() {
        assert_eq!(
            parse_catalog("a = { b }\nb = { $x } { a }\n"),
            Err("`a` refers to itself through `b`".to_string())
        );
    }

    #[test]
    fn reports_the_first_message_out_of_order() {
        assert_eq!(
            problems("a = A\nb = B\nc = C\n", "a = エー\nc = シー\nb = ビー\n"),
            ["`c` is out of order, expected `b`"]
        );
    }

    #[test]
    fn reports_attributes_out_of_order() {
        assert_eq!(
            problems(
                "a = A\n    .x = X\n    .y = Y\n",
                "a = エー\n    .y = ワイ\n    .x = エックス\n"
            ),
            ["`a.y` is out of order, expected `a.x`"]
        );
    }

    #[test]
    fn duplicate_messages_without_value_are_reported() {
        assert_eq!(
            parse_catalog("a = A\na =\n    .label = B\n"),
            Err("`a` is defined more than once".to_string())
        );
    }

    #[test]
    fn duplicate_messages_are_reported() {
        assert_eq!(
            parse_catalog("a = A\na = B\n"),
            Err("`a` is defined more than once".to_string())
        );
    }

    #[test]
    fn syntax_errors_are_reported() {
        assert!(parse_catalog("a = { $x\n").is_err());
    }
}
