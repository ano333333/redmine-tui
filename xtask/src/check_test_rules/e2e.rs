//! `tests/e2e/` のシナリオが、support の操作と Locator だけで画面を扱っているかを検査する。

use std::{collections::BTreeSet, path::Path};

use syn::{
    Block, Expr, Ident, UseTree,
    spanned::Spanned,
    visit::{self, Visit},
};

use super::{Findings, location};
use crate::macro_body::macro_exprs;

/// 操作の名前を集める trait を置くファイル。
pub(super) const OPERATIONS: &str = "tests/e2e/support/operations.rs";
const LOW_LEVEL_METHODS: [&str; 6] = [
    "press_key",
    "press_keys",
    "write_bytes",
    "write_text",
    "capture_frame",
    "drain_output",
];
/// 引数のクロージャを要素ごとに呼ぶ iterator のメソッド。
const ITERATING_METHODS: [&str; 2] = ["for_each", "try_for_each"];

/// `support/` を除く、`tests/e2e/` 直下のシナリオのファイル。
pub(super) fn in_scope(path: &Path) -> bool {
    path.parent() == Some(Path::new("tests/e2e")) && path.extension().is_some_and(|ext| ext == "rs")
}

/// `source` の trait にあるメソッドの名前。
pub(super) fn operations(source: &str) -> Result<BTreeSet<String>, String> {
    let file = syn::parse_file(source).map_err(|err| format!("{OPERATIONS}: {err}"))?;
    let names: BTreeSet<String> = file
        .items
        .iter()
        .filter_map(|item| match item {
            syn::Item::Trait(item) => Some(&item.items),
            _ => None,
        })
        .flatten()
        .filter_map(|item| match item {
            syn::TraitItem::Fn(item) => Some(item.sig.ident.to_string()),
            _ => None,
        })
        .collect();
    if names.is_empty() {
        return Err(format!(
            "{OPERATIONS}: no trait method to treat as an operation"
        ));
    }
    Ok(names)
}

pub(super) fn inspect(
    path: &Path,
    source: &str,
    operations: &BTreeSet<String>,
) -> Result<Findings, String> {
    let file = syn::parse_file(source).map_err(|err| format!("{}: {err}", path.display()))?;
    let mut checker = Checker {
        path,
        operations,
        loop_depth: 0,
        findings: Findings::default(),
    };
    checker.visit_file(&file);
    Ok(checker.findings)
}

struct Checker<'a> {
    path: &'a Path,
    operations: &'a BTreeSet<String>,
    loop_depth: usize,
    findings: Findings,
}

impl Checker<'_> {
    fn visit_body(&mut self, block: &Block) {
        let loop_depth = std::mem::take(&mut self.loop_depth);
        self.visit_block(block);
        self.loop_depth = loop_depth;
    }

    fn in_loop(&mut self, visit: impl FnOnce(&mut Self)) {
        self.loop_depth += 1;
        visit(self);
        self.loop_depth -= 1;
    }

    fn check_call(&mut self, name: &Ident) {
        let span = name.span();
        let name = name.to_string();
        if LOW_LEVEL_METHODS.contains(&name.as_str()) {
            self.findings.errors.push(format!(
                "{}: error: `{name}` is a low-level PTY call; use the operations and Locators in tests/e2e/support",
                location(self.path, span)
            ));
        }
        if self.loop_depth > 0 && self.operations.contains(&name) {
            self.findings.errors.push(format!(
                "{}: error: `{name}` is called in a loop; focus the target instead of repeating operations",
                location(self.path, span)
            ));
        }
    }

    fn report_testty(&mut self, span: proc_macro2::Span) {
        self.findings.errors.push(format!(
            "{}: error: testty is used only in tests/e2e/support",
            location(self.path, span)
        ));
    }
}

fn names_testty(tree: &UseTree) -> bool {
    match tree {
        UseTree::Path(tree) => tree.ident == "testty",
        UseTree::Name(tree) => tree.ident == "testty",
        UseTree::Rename(tree) => tree.ident == "testty",
        UseTree::Glob(_) => false,
        UseTree::Group(group) => group.items.iter().any(names_testty),
    }
}

impl Visit<'_> for Checker<'_> {
    fn visit_item_fn(&mut self, item: &syn::ItemFn) {
        self.visit_signature(&item.sig);
        self.visit_body(&item.block);
    }

    fn visit_impl_item_fn(&mut self, item: &syn::ImplItemFn) {
        self.visit_signature(&item.sig);
        self.visit_body(&item.block);
    }

    fn visit_trait_item_fn(&mut self, item: &syn::TraitItemFn) {
        self.visit_signature(&item.sig);
        if let Some(block) = &item.default {
            self.visit_body(block);
        }
    }

    fn visit_item_use(&mut self, item: &syn::ItemUse) {
        if names_testty(&item.tree) {
            self.report_testty(item.tree.span());
        }
    }

    fn visit_item_extern_crate(&mut self, item: &syn::ItemExternCrate) {
        if item.ident == "testty" {
            self.report_testty(item.ident.span());
        }
    }

    fn visit_path(&mut self, path: &syn::Path) {
        if path
            .segments
            .first()
            .is_some_and(|segment| segment.ident == "testty")
        {
            self.report_testty(path.segments[0].ident.span());
        }
        visit::visit_path(self, path);
    }

    fn visit_macro(&mut self, mac: &syn::Macro) {
        visit::visit_macro(self, mac);
        if let Ok(exprs) = mac.parse_body_with(macro_exprs) {
            for expr in &exprs {
                self.visit_expr(expr);
            }
        }
    }

    /// `ITERATING_METHODS` の呼び出しは、引数をループの中とする。
    fn visit_expr_method_call(&mut self, call: &syn::ExprMethodCall) {
        self.check_call(&call.method);
        if ITERATING_METHODS.iter().any(|name| call.method == name) {
            self.visit_expr(&call.receiver);
            self.in_loop(|checker| {
                for arg in &call.args {
                    checker.visit_expr(arg);
                }
            });
        } else {
            visit::visit_expr_method_call(self, call);
        }
    }

    /// `UiOperations::step(&mut ui, ..)` のように、型や trait を前に付けた呼び出し。`Iterator::for_each(iter, ..)` のような `ITERATING_METHODS` の呼び出しは、先頭の引数の iterator を除いてループの中とする。
    fn visit_expr_call(&mut self, call: &syn::ExprCall) {
        let Expr::Path(func) = &*call.func else {
            visit::visit_expr_call(self, call);
            return;
        };
        let segments = &func.path.segments;
        if segments.len() <= 1 {
            visit::visit_expr_call(self, call);
            return;
        }
        let name = &segments.last().unwrap().ident;
        self.check_call(name);
        if ITERATING_METHODS.iter().any(|method| name == method) {
            self.visit_expr(&call.func);
            let mut args = call.args.iter();
            if let Some(iterator) = args.next() {
                self.visit_expr(iterator);
            }
            self.in_loop(|checker| {
                for arg in args {
                    checker.visit_expr(arg);
                }
            });
        } else {
            visit::visit_expr_call(self, call);
        }
    }

    /// 反復の対象は一度だけ評価されるので、本体だけをループの中とする。
    fn visit_expr_for_loop(&mut self, expr: &syn::ExprForLoop) {
        self.visit_pat(&expr.pat);
        self.visit_expr(&expr.expr);
        self.in_loop(|checker| checker.visit_block(&expr.body));
    }

    fn visit_expr_while(&mut self, expr: &syn::ExprWhile) {
        self.in_loop(|checker| visit::visit_expr_while(checker, expr));
    }

    fn visit_expr_loop(&mut self, expr: &syn::ExprLoop) {
        self.in_loop(|checker| visit::visit_expr_loop(checker, expr));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OPERATIONS_SOURCE: &str = r#"
pub trait Operation { const KEY: &'static str; }
pub trait UiOperations {
    fn step(&mut self, direction: Move);
    fn focus<L: Locator>(&mut self, target: L, direction: Move);
    fn perform<O: Operation>(&mut self, operation: O);
}
impl UiOperations for Ui {
    fn step(&mut self, direction: Move) {}
    fn expect_more(&mut self) {}
}
impl Ui { pub fn wait_for_exit(&mut self) -> bool { true } }
"#;

    fn check(source: &str) -> Findings {
        let operations = operations(OPERATIONS_SOURCE).unwrap();
        inspect(Path::new("tests/e2e/startup.rs"), source, &operations).unwrap()
    }

    #[test]
    fn checks_only_scenario_files_directly_under_tests_e2e() {
        assert!(in_scope(Path::new("tests/e2e/main.rs")));
        assert!(in_scope(Path::new("tests/e2e/startup.rs")));
        assert!(!in_scope(Path::new("tests/e2e/support/ui.rs")));
        assert!(!in_scope(Path::new("tests/e2e/AGENTS.md")));
        assert!(!in_scope(Path::new("tests/startup.rs")));
    }

    #[test]
    fn collects_only_trait_method_names_as_operations() {
        assert_eq!(
            operations(OPERATIONS_SOURCE).unwrap(),
            BTreeSet::from(["focus".into(), "perform".into(), "step".into()])
        );
        assert!(operations("impl Ui { fn step(&mut self) {} }").is_err());
    }

    #[test]
    fn rejects_testty_imports_paths_and_low_level_calls() {
        let findings = check(
            r#"use testty::session::PtySession as Session;
use {std::fmt, testty::frame};
fn spawn() -> ::testty::session::PtySession { todo!() }
fn run(ui: &mut Ui) {
    ui.press_key("q");
    assert!(ui.capture_frame().is_empty());
    Ui::write_text(ui, "a");
}
"#,
        );
        assert_eq!(findings.errors.len(), 6);
        assert!(findings.errors[0].starts_with("tests/e2e/startup.rs:1:5: error:"));
        assert!(findings.errors[1].starts_with("tests/e2e/startup.rs:2:5: error:"));
        assert!(findings.errors[2].starts_with("tests/e2e/startup.rs:3:17: error:"));
        assert!(findings.errors[3].starts_with("tests/e2e/startup.rs:5:8: error:"));
        assert!(findings.errors[4].starts_with("tests/e2e/startup.rs:6:16: error:"));
        assert!(findings.errors[5].starts_with("tests/e2e/startup.rs:7:9: error:"));
    }

    #[test]
    fn permits_support_imports_and_observations() {
        let findings = check(
            r#"use crate::support::{Close, UiOperations};
fn run(ui: &mut Ui) {
    // When
    ui.perform(Close);
    // Then
    ui.expect(IssueRow::id(2)).to_be_visible();
    assert!(ui.wait_for_exit());
}
"#,
        );
        assert!(findings.errors.is_empty());
        assert!(findings.warnings.is_empty());
    }

    #[test]
    fn rejects_operations_in_loop_bodies_and_closures() {
        let findings = check(
            r#"fn run(ui: &mut Ui) {
    for _ in 0..3 { ui.step(Move::Down); }
    while ready() { if true { ui.perform(Close); } }
    loop { [1].iter().for_each(|_| UiOperations::step(ui, Move::Up)); break; }
}
"#,
        );
        assert_eq!(findings.errors.len(), 3);
        assert!(findings.errors[0].starts_with("tests/e2e/startup.rs:2:24: error:"));
        assert!(findings.errors[1].starts_with("tests/e2e/startup.rs:3:34: error:"));
        assert!(findings.errors[2].starts_with("tests/e2e/startup.rs:4:50: error:"));
    }

    #[test]
    fn rejects_operations_in_iterating_closures_without_an_outer_loop() {
        let findings = check(
            r#"fn run(ui: &mut Ui) {
    (0..3).for_each(|_| ui.step(Move::Down));
    (0..3).try_for_each(|_| { ui.perform(Close); Some(()) });
    Iterator::for_each(0..3, |_| ui.step(Move::Down));
    Iterator::try_for_each(&mut steps(ui.step(Move::Up)), |_| { ui.perform(Close); Some(()) });
}
"#,
        );
        assert_eq!(findings.errors.len(), 4);
        assert!(findings.errors[0].starts_with("tests/e2e/startup.rs:2:28: error:"));
        assert!(findings.errors[1].starts_with("tests/e2e/startup.rs:3:34: error:"));
        assert!(findings.errors[2].starts_with("tests/e2e/startup.rs:4:37: error:"));
        assert!(findings.errors[3].starts_with("tests/e2e/startup.rs:5:68: error:"));
    }

    #[test]
    fn permits_loops_that_only_build_data_and_operations_after_them() {
        let findings = check(
            r#"fn run(ui: &mut Ui) {
    let mut body = String::new();
    for line in 0..3 { body.push_str(&line.to_string()); }
    ui.focus(IssueRow::id(3), Move::Down);
    fn helper(ui: &mut Ui) { ui.step(Move::Down); }
}
fn outer(ui: &mut Ui) { loop { fn inner(ui: &mut Ui) { ui.step(Move::Down); } break; } }
"#,
        );
        assert!(findings.errors.is_empty());
    }
}
