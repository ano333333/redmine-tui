//! fixtureの参照元と、単体テストのassertの期待値と、E2Eのシナリオの書き方を検査する。

mod e2e;

use std::{fs, path::Path};

use proc_macro2::{Span, TokenStream, TokenTree};
use syn::{
    Attribute, Expr, Lit, LitStr, Token,
    punctuated::Punctuated,
    spanned::Spanned,
    visit::{self, Visit},
};
use walkdir::WalkDir;

fn in_scope(path: &Path) -> bool {
    !path.starts_with("src/clients/redmine/default_tests/container")
        && ["src", "xtask/src", "crates/fixture-data/src"]
            .iter()
            .any(|root| path.starts_with(root) || Path::new(root).starts_with(path))
}

pub(crate) fn check_test_rules(args: Vec<String>) -> Result<(), String> {
    if let Some(arg) = args.first() {
        if arg == "--help" || arg == "-h" {
            println!("{}", crate::usage());
            return Ok(());
        }
        return Err(format!(
            "unknown check-test-rules option: {arg}\n\n{}",
            crate::usage()
        ));
    }

    if !Path::new("xtask/src").is_dir() {
        return Err("run check-test-rules from the workspace root".into());
    }
    let mut errors = Vec::new();
    for entry in WalkDir::new(".")
        .sort_by_file_name()
        .into_iter()
        .filter_entry(|entry| in_scope(entry.path().strip_prefix(".").unwrap()))
    {
        let entry = entry.map_err(|err| err.to_string())?;
        let path = entry.path().strip_prefix(".").unwrap();
        if path.extension().is_none_or(|ext| ext != "rs") {
            continue;
        }
        report(inspect(path, &read(path)?)?, &mut errors);
    }
    let operations = e2e::operations(&read(Path::new(e2e::OPERATIONS))?)?;
    for entry in WalkDir::new("tests/e2e").max_depth(1).sort_by_file_name() {
        let entry = entry.map_err(|err| err.to_string())?;
        let path = entry.path();
        if e2e::in_scope(path) {
            report(e2e::inspect(path, &read(path)?, &operations)?, &mut errors);
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("\n"))
    }
}

fn read(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|err| format!("{}: {err}", path.display()))
}

fn report(findings: Findings, errors: &mut Vec<String>) {
    for warning in findings.warnings {
        eprintln!("{warning}");
    }
    errors.extend(findings.errors);
}

#[derive(Default)]
struct Findings {
    warnings: Vec<String>,
    errors: Vec<String>,
}

struct Checker<'a> {
    path: &'a Path,
    in_test: bool,
    findings: Findings,
}

fn inspect(path: &Path, source: &str) -> Result<Findings, String> {
    let file = syn::parse_file(source).map_err(|err| format!("{}: {err}", path.display()))?;
    let mut checker = Checker {
        path,
        in_test: cfg_test(&file.attrs)
            || path.with_extension("").iter().any(|part| {
                let name = part.to_string_lossy();
                name == "tests" || name.ends_with("_tests") || name.ends_with("test_support")
            }),
        findings: Findings::default(),
    };
    checker.visit_file(&file);
    Ok(checker.findings)
}

fn cfg_test(attrs: &[Attribute]) -> bool {
    attrs.iter().any(|attr| {
        attr.path().is_ident("cfg")
            && attr
                .parse_args::<syn::Ident>()
                .is_ok_and(|ident| ident == "test")
    })
}

fn fixture_check(attr: &Attribute) -> bool {
    if attr.path().is_ident("ignore")
        && let syn::Meta::NameValue(value) = &attr.meta
        && let Expr::Lit(lit) = &value.value
        && let Lit::Str(reason) = &lit.lit
    {
        return reason.value() == "fixture consistency";
    }
    false
}

impl Visit<'_> for Checker<'_> {
    fn visit_item(&mut self, item: &syn::Item) {
        let attrs = match item {
            syn::Item::Mod(item) => &item.attrs,
            syn::Item::Const(item) => &item.attrs,
            syn::Item::Static(item) => &item.attrs,
            syn::Item::Impl(item) => &item.attrs,
            syn::Item::Fn(item) => {
                if item.attrs.iter().any(fixture_check) {
                    return;
                }
                &item.attrs
            }
            _ => return visit::visit_item(self, item),
        };
        let previous = self.in_test;
        self.in_test |= cfg_test(attrs)
            || attrs.iter().any(|attr| {
                attr.path()
                    .segments
                    .last()
                    .is_some_and(|part| part.ident == "test")
            });
        visit::visit_item(self, item);
        self.in_test = previous;
    }

    fn visit_expr_lit(&mut self, expr: &syn::ExprLit) {
        if let Lit::Str(literal) = &expr.lit {
            self.check_literal(literal);
        }
    }

    fn visit_macro(&mut self, mac: &syn::Macro) {
        self.check_tokens(mac.tokens.clone());
        if self.in_test
            && mac
                .path
                .segments
                .last()
                .is_some_and(|name| name.ident == "assert_eq" || name.ident == "assert_ne")
            && let Ok(args) = mac.parse_body_with(Punctuated::<Expr, Token![,]>::parse_terminated)
            && let Some(expected) = args.get(1)
            && runtime_value(expected)
        {
            self.findings.warnings.push(format!(
                "{}: warning: expected value may depend on runtime data",
                location(self.path, expected.span())
            ));
        }
    }
}

fn location(path: &Path, span: Span) -> String {
    let start = span.start();
    format!("{}:{}:{}", path.display(), start.line, start.column + 1)
}

impl Checker<'_> {
    fn check_literal(&mut self, literal: &LitStr) {
        const READERS: [&str; 2] = [
            "src/clients/local_file/demo.rs",
            "xtask/src/seed_redmine.rs",
        ];
        if !self.in_test && READERS.iter().any(|path| self.path == Path::new(path)) {
            return;
        }
        let value = literal.value();
        if !value.contains(['\n', '"'])
            && value
                .split(['/', '\\'])
                .any(|part| part == crate::seed_redmine::FIXTURE_DIR)
        {
            self.findings.errors.push(format!(
                "{}: error: unexpected reference to datas/ ({value})",
                location(self.path, literal.span())
            ));
        }
    }

    fn check_tokens(&mut self, tokens: TokenStream) {
        for token in tokens {
            match token {
                TokenTree::Group(group) => self.check_tokens(group.stream()),
                TokenTree::Literal(_) => {
                    if let Ok(literal) = syn::parse2::<LitStr>(token.into()) {
                        self.check_literal(&literal);
                    }
                }
                _ => {}
            }
        }
    }
}

fn runtime_value(expr: &Expr) -> bool {
    match expr {
        Expr::Path(path) => path
            .path
            .get_ident()
            .is_some_and(|id| id.to_string().starts_with(char::is_lowercase)),
        Expr::Field(field) => runtime_value(&field.base),
        Expr::Index(index) => runtime_value(&index.expr),
        Expr::MethodCall(call) => runtime_value(&call.receiver),
        Expr::Paren(paren) => runtime_value(&paren.expr),
        Expr::Reference(reference) => runtime_value(&reference.expr),
        Expr::Cast(cast) => runtime_value(&cast.expr),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn includes_workspace_sources_but_excludes_container_tests_and_e2e() {
        assert!(in_scope(Path::new("src/lib.rs")));
        assert!(in_scope(Path::new("xtask/src/tasks.rs")));
        assert!(in_scope(Path::new("crates/fixture-data/src/lib.rs")));
        assert!(!in_scope(Path::new(
            "src/clients/redmine/default_tests/container/get_issue.rs"
        )));
        assert!(!in_scope(Path::new("tests/e2e/main.rs")));
    }

    #[test]
    fn reports_fixture_paths_in_nested_macros_and_helpers() {
        let findings = inspect(
            Path::new("src/lib.rs"),
            r#"#[cfg(test)]
mod tests {
    const ISSUE: &str = include_str!(concat!(env!("ROOT"), "/datas/issues/1.yml"));
    fn helper() { std::fs::read_to_string("datas/a.yml"); }
}
#[tokio::test]
async fn standalone() { include_bytes!(r"../datas/a.png"); }
"#,
        )
        .unwrap();
        assert_eq!(findings.errors.len(), 3);
        assert!(findings.errors[0].starts_with("src/lib.rs:3:"));
        assert!(findings.errors[1].starts_with("src/lib.rs:4:"));
        assert!(findings.errors[2].starts_with("src/lib.rs:7:"));
    }

    #[test]
    fn checks_helpers_even_without_a_test_attribute_or_test_filename() {
        for path in [
            "src/samples.rs",
            "src/test_support.rs",
            "src/runner/tests.rs",
            "src/stores/store_tests.rs",
            "src/default_tests/test.rs",
        ] {
            let findings =
                inspect(Path::new(path), r#"fn helper() { path.join("datas"); }"#).unwrap();
            assert_eq!(findings.errors.len(), 1);
        }
    }

    #[test]
    fn limits_exemption_to_dedicated_fixture_checks() {
        let findings = inspect(
            Path::new("src/lib.rs"),
            r#"
#[test] #[ignore = "fixture consistency"]
fn check_files() { std::fs::read_dir("datas/issues"); }
#[test] #[ignore]
fn another_test() { include_str!("datas/issues/2.yml"); }
fn production() { include_str!("datas/issues/3.yml"); }
"#,
        )
        .unwrap();
        assert_eq!(findings.errors.len(), 2);
        assert!(findings.errors[0].starts_with("src/lib.rs:5:"));
        assert!(findings.errors[1].starts_with("src/lib.rs:6:"));
    }

    #[test]
    fn permits_only_the_fixture_readers_outside_tests() {
        for (path, source) in [
            (
                "src/clients/local_file/demo.rs",
                r#"const IMAGE: &[u8] = include_bytes!("/datas/attachment_files/sample_web.png");"#,
            ),
            ("xtask/src/seed_redmine.rs", r#"const DIR: &str = "datas";"#),
        ] {
            assert!(inspect(Path::new(path), source).unwrap().errors.is_empty());
            assert_eq!(
                inspect(Path::new("src/other.rs"), source)
                    .unwrap()
                    .errors
                    .len(),
                1
            );
            let tests = format!("#[cfg(test)] mod tests {{ {source} }}");
            assert_eq!(inspect(Path::new(path), &tests).unwrap().errors.len(), 1);
        }
    }

    #[test]
    fn checks_data_paths_but_not_assertions_in_production() {
        let findings = inspect(
            Path::new("src/samples.rs"),
            r#"fn helper() {
            std::fs::read_dir("datas/issues").unwrap();
            assert_eq!(actual, values.len());
        }"#,
        )
        .unwrap();
        assert_eq!(findings.errors.len(), 1);
        assert!(findings.errors[0].starts_with("src/samples.rs:2:"));
        assert!(findings.warnings.is_empty());
    }

    #[test]
    fn warns_on_runtime_expected_values_without_failing() {
        let findings = inspect(
            Path::new("src/tests.rs"),
            r#"fn check() {
    assert_eq!(actual, input.len(), "length");
    assert_eq!(actual, &parsed.subject);
    assert_ne!(actual, store.get(id).id());
    let expected = input.len();
    assert_eq!(actual, expected);
}"#,
        )
        .unwrap();
        assert!(findings.errors.is_empty());
        assert_eq!(findings.warnings.len(), 4);
        assert!(findings.warnings[0].starts_with("src/tests.rs:2:24: warning:"));
    }

    #[test]
    fn permits_literals_constants_and_unrelated_paths() {
        let findings = inspect(
            Path::new("src/lib.rs"),
            r#"
#[test]
fn check() {
    // include_str!("datas/comments.yml")
    assert_eq!(input.len(), 3);
    assert_eq!(input[0], EXPECTED);
    assert_eq!(input[1], Some(2));
    assert_eq!(path, "metadata/datasheet");
}
"#,
        )
        .unwrap();
        assert!(findings.errors.is_empty());
        assert!(findings.warnings.is_empty());
    }
}
