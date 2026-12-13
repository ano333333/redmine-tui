//! Rustの`tr!`と`segments`の呼び出しが、英語のカタログにあるメッセージIDと変数を渡しているかを検査する。
//!
//! IDは呼び出しの位置に書いた文字列リテラルか、各分岐が文字列リテラルの`if`・`match`に限る。
//! 変数や関数呼び出しから受け取るIDは検査できないため、通さずに報告する。
//! `i18n::message`を直接呼ぶと引数が検査されないため、`src/i18n.rs`の外では報告する。

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::str::FromStr;

use proc_macro2::{Delimiter, Span, TokenStream, TokenTree};
use syn::parse::{ParseStream, Parser};
use syn::punctuated::Punctuated;
use syn::{Expr, Ident, Lit, LitStr, Stmt, Token};

/// `tr!`と`segments`を実装していて、`i18n::message`を直接呼んでよいファイル。
const I18N_MODULE: &str = "src/i18n.rs";

/// `tr!`から引けるメッセージIDごとの変数名。
pub(super) type Messages = BTreeMap<String, BTreeSet<String>>;

/// カタログのうち、属性（`id.attr`）とTerm（`-id`）は`i18n::message`で引けないため除く。
pub(super) fn messages(catalog: &super::Catalog) -> Messages {
    catalog
        .iter()
        .filter(|(id, _)| !id.contains('.') && !id.starts_with('-'))
        .cloned()
        .collect()
}

pub(super) fn check_source(messages: &Messages, path: &Path, source: &str) -> Vec<String> {
    let tokens = match TokenStream::from_str(source) {
        Ok(tokens) => tokens,
        Err(error) => return vec![format!("{}: {error}", path.display())],
    };
    let mut checker = Checker {
        messages,
        path,
        problems: Vec::new(),
    };
    checker.walk(tokens);
    checker.problems
}

struct Checker<'a> {
    messages: &'a Messages,
    path: &'a Path,
    problems: Vec<String>,
}

impl Checker<'_> {
    /// `format!`などのマクロの中の呼び出しも拾うため、構文木ではなくトークン列をたどる。
    fn walk(&mut self, tokens: TokenStream) {
        let tokens: Vec<TokenTree> = tokens.into_iter().collect();
        for (index, token) in tokens.iter().enumerate() {
            let previous = index.checked_sub(1).map(|index| &tokens[index]);
            match token {
                TokenTree::Group(group) => self.walk(group.stream()),
                TokenTree::Ident(ident) if ident == "tr" => {
                    if let (Some(TokenTree::Punct(bang)), Some(TokenTree::Group(group))) =
                        (tokens.get(index + 1), tokens.get(index + 2))
                        && bang.as_char() == '!'
                    {
                        self.check_tr(ident.span(), group.stream());
                    }
                }
                TokenTree::Ident(ident) if ident == "segments" || ident == "message" => {
                    let Some(TokenTree::Group(group)) = tokens.get(index + 1) else {
                        continue;
                    };
                    if group.delimiter() != Delimiter::Parenthesis || is_definition(previous) {
                        continue;
                    }
                    if ident == "segments" {
                        self.check_segments(ident.span(), group.stream());
                    } else if self.path != Path::new(I18N_MODULE)
                        && call_arguments(group.stream()).is_ok_and(|args| args.len() == 2)
                    {
                        self.report(
                            ident.span(),
                            "i18n::message is called directly; call tr! or segments so the arguments are checked",
                        );
                    }
                }
                _ => {}
            }
        }
    }

    fn check_tr(&mut self, span: Span, tokens: TokenStream) {
        let parsed = (|input: ParseStream| {
            let id: Expr = input.parse()?;
            let mut names = Vec::new();
            while !input.is_empty() {
                input.parse::<Token![,]>()?;
                if input.is_empty() {
                    break;
                }
                let name: Ident = input.parse()?;
                input.parse::<Token![=]>()?;
                input.parse::<Expr>()?;
                names.push(name.to_string());
            }
            Ok((id, names))
        })
        .parse2(tokens);
        match parsed {
            Ok((id, names)) => self.check_ids("tr!", span, &id, names.into_iter().collect()),
            Err(error) => self.report(span, &format!("tr!: cannot parse the call: {error}")),
        }
    }

    fn check_segments(&mut self, span: Span, tokens: TokenStream) {
        let args = match call_arguments(tokens) {
            Ok(args) if args.len() == 2 => args,
            _ => {
                self.report(span, "segments: expected a message id and argument names");
                return;
            }
        };
        match literal_names(&args[1]) {
            Some(names) => self.check_ids("segments", span, &args[0], names),
            None => self.report(
                span,
                "segments: argument names must be an array of string literals, such as &[\"user\", \"date\"]",
            ),
        }
    }

    fn check_ids(&mut self, call: &str, span: Span, id: &Expr, supplied: BTreeSet<String>) {
        let Some(ids) = literal_ids(id) else {
            self.report(
                span,
                &format!(
                    "{call}: message id must be a string literal, or an if/match whose branches are string literals"
                ),
            );
            return;
        };
        for id in ids {
            let value = id.value();
            let Some(required) = self.messages.get(&value) else {
                self.report(id.span(), &format!("{value}: unknown message id"));
                continue;
            };
            // 余分な引数はFluentでは無視されるが、名前の誤りの表れなので不足と同じく失敗させる。
            let problems: Vec<String> = required
                .difference(&supplied)
                .map(|name| format!("missing argument \"{name}\""))
                .chain(
                    supplied
                        .difference(required)
                        .map(|name| format!("unknown argument \"{name}\"")),
                )
                .collect();
            if !problems.is_empty() {
                self.report(id.span(), &format!("{value}: {}", problems.join("; ")));
            }
        }
    }

    fn report(&mut self, span: Span, message: &str) {
        self.problems.push(format!(
            "{}:{}: {message}",
            self.path.display(),
            span.start().line
        ));
    }
}

/// `fn segments(`の定義と、`.message(`のようなメソッド呼び出しを除く。
fn is_definition(previous: Option<&TokenTree>) -> bool {
    match previous {
        Some(TokenTree::Ident(ident)) => ident == "fn",
        Some(TokenTree::Punct(punct)) => punct.as_char() == '.',
        _ => false,
    }
}

fn call_arguments(tokens: TokenStream) -> syn::Result<Vec<Expr>> {
    Punctuated::<Expr, Token![,]>::parse_terminated
        .parse2(tokens)
        .map(|args| args.into_iter().collect())
}

/// 実行時に選ばれうるIDをすべて返す。分岐のどれかがリテラルでなければ`None`。
fn literal_ids(expr: &Expr) -> Option<Vec<LitStr>> {
    match expr {
        Expr::Lit(lit) => match &lit.lit {
            Lit::Str(id) => Some(vec![id.clone()]),
            _ => None,
        },
        Expr::Paren(expr) => literal_ids(&expr.expr),
        Expr::Group(expr) => literal_ids(&expr.expr),
        Expr::Block(expr) => block_ids(&expr.block),
        Expr::If(expr) => {
            let (_, otherwise) = expr.else_branch.as_ref()?;
            let mut ids = block_ids(&expr.then_branch)?;
            ids.extend(literal_ids(otherwise)?);
            Some(ids)
        }
        Expr::Match(expr) => expr.arms.iter().try_fold(Vec::new(), |mut ids, arm| {
            ids.extend(literal_ids(&arm.body)?);
            Some(ids)
        }),
        _ => None,
    }
}

fn block_ids(block: &syn::Block) -> Option<Vec<LitStr>> {
    match block.stmts.as_slice() {
        [Stmt::Expr(expr, None)] => literal_ids(expr),
        _ => None,
    }
}

fn literal_names(expr: &Expr) -> Option<BTreeSet<String>> {
    let Expr::Reference(reference) = expr else {
        return None;
    };
    let Expr::Array(array) = reference.expr.as_ref() else {
        return None;
    };
    array
        .elems
        .iter()
        .map(|name| match name {
            Expr::Lit(lit) => match &lit.lit {
                Lit::Str(name) => Some(name.value()),
                _ => None,
            },
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const CATALOG: &str = "\
toast-issue-upload-failed = Failed to save issue #{ $id }: { $reason }
journal-header-updated = { $user } updated on { $date }
value-yes = Yes
value-no = No
value-none = None
    .title = Nothing
journal-header-quoted = \"{ journal-header-updated }\"
";

    fn problems(source: &str) -> Vec<String> {
        let messages = messages(&crate::check_locales::parse_catalog(CATALOG).unwrap());
        check_source(&messages, Path::new("example.rs"), source)
    }

    #[test]
    fn matching_tr_calls_have_no_problems() {
        assert_eq!(
            problems(
                r#"fn f() {
                    tr!("value-yes");
                    tr!("toast-issue-upload-failed", id = 12, reason = "timeout",);
                }"#
            ),
            Vec::<String>::new()
        );
    }

    #[test]
    fn reports_missing_and_unknown_arguments_at_the_id() {
        assert_eq!(
            problems(r#"tr!("toast-issue-upload-failed", id = 12, cause = "timeout");"#),
            [
                "example.rs:1: toast-issue-upload-failed: missing argument \"reason\"; unknown argument \"cause\""
            ]
        );
    }

    #[test]
    fn reports_arguments_passed_to_a_message_without_variables() {
        assert_eq!(
            problems(r#"tr!("value-yes", reason = "timeout");"#),
            ["example.rs:1: value-yes: unknown argument \"reason\""]
        );
    }

    #[test]
    fn reports_unknown_message_ids() {
        assert_eq!(
            problems("fn f() {\n    tr!(\"value-yse\");\n}"),
            ["example.rs:2: value-yse: unknown message id"]
        );
    }

    #[test]
    fn attributes_cannot_be_looked_up_as_messages() {
        assert_eq!(
            problems(r#"tr!("value-none.title");"#),
            ["example.rs:1: value-none.title: unknown message id"]
        );
    }

    #[test]
    fn checks_tr_calls_inside_other_macros_and_tr_arguments() {
        assert_eq!(
            problems(
                r#"format!("{}", tr!("toast-issue-upload-failed", id = 1, reason = tr!("value-on")));"#
            ),
            ["example.rs:1: value-on: unknown message id"]
        );
    }

    #[test]
    fn checks_every_branch_of_an_if_or_match_id() {
        assert_eq!(
            problems(
                "tr!(if b { \"value-yes\" } else { \"value-no\" });\n\
                 tr!(match v {\n    V::A => \"value-yes\",\n    V::B => { \"value-nope\" }\n});"
            ),
            ["example.rs:4: value-nope: unknown message id"]
        );
    }

    #[test]
    fn reports_ids_that_are_not_literals() {
        assert_eq!(
            problems(
                "tr!(id);\n\
                 tr!(if b { \"value-yes\" } else { other });\n\
                 tr!(label(field), reason = \"timeout\");"
            ),
            [
                "example.rs:1: tr!: message id must be a string literal, or an if/match whose branches are string literals",
                "example.rs:2: tr!: message id must be a string literal, or an if/match whose branches are string literals",
                "example.rs:3: tr!: message id must be a string literal, or an if/match whose branches are string literals",
            ]
        );
    }

    #[test]
    fn arguments_of_referenced_messages_are_required() {
        assert_eq!(
            problems(
                "tr!(\"journal-header-quoted\", user = \"Alice\", date = \"today\");\n\
                 tr!(\"journal-header-quoted\");"
            ),
            [
                "example.rs:2: journal-header-quoted: missing argument \"date\"; missing argument \"user\""
            ]
        );
    }

    #[test]
    fn matching_segments_calls_have_no_problems() {
        assert_eq!(
            problems(r#"segments("journal-header-updated", &["user", "date"]);"#),
            Vec::<String>::new()
        );
    }

    #[test]
    fn reports_misnamed_segments_arguments() {
        assert_eq!(
            problems(r#"segments("journal-header-updated", &["user", "day"]);"#),
            [
                "example.rs:1: journal-header-updated: missing argument \"date\"; unknown argument \"day\""
            ]
        );
    }

    #[test]
    fn reports_segments_whose_ids_or_names_are_not_literals() {
        assert_eq!(
            problems(
                "segments(id, &[\"user\", \"date\"]);\nsegments(\"journal-header-updated\", &names);"
            ),
            [
                "example.rs:1: segments: message id must be a string literal, or an if/match whose branches are string literals",
                "example.rs:2: segments: argument names must be an array of string literals, such as &[\"user\", \"date\"]",
            ]
        );
    }

    #[test]
    fn definitions_and_methods_named_like_the_checked_calls_are_skipped() {
        assert_eq!(
            problems(
                "fn segments(id: &str, names: &[&str]) {}\n\
                 fn message() -> String { error.message(a, b) }"
            ),
            Vec::<String>::new()
        );
    }

    #[test]
    fn reports_direct_message_calls_outside_the_i18n_module() {
        assert_eq!(
            problems("crate::i18n::message(\"value-yes\", None);"),
            [
                "example.rs:1: i18n::message is called directly; call tr! or segments so the arguments are checked"
            ]
        );
    }

    #[test]
    fn the_i18n_module_may_call_message_directly() {
        let messages = messages(&crate::check_locales::parse_catalog(CATALOG).unwrap());

        assert_eq!(
            check_source(
                &messages,
                Path::new(I18N_MODULE),
                "fn segments(id: &str) { message(id, Some(&args)) }"
            ),
            Vec::<String>::new()
        );
    }
}
