//! Rustの`tr!`と`segments`の呼び出しが、英語のカタログにあるメッセージIDと変数を渡しているかを検査する。
//!
//! IDは呼び出しの位置に書いた文字列リテラルか、各分岐が文字列リテラルの`if`・`match`に限る。
//! 変数や関数呼び出しから受け取るIDは検査できないため、通さずに報告する。
//! `i18n::message`を直接呼ぶと引数が検査されないため、`src/i18n.rs`の外では報告する。
//! `i18n::`を付けない`message(..)`は、`i18n`から`message`か`*`を取り込んだファイルでだけ報告する。
//! 別名での`use`と、`i18n::segments`のように呼び出さずに値として使った関数も、検査できないため報告する。
//! `use`で取り込んだ名前だけで値として使うと、同名のローカル変数と区別できず検出できない。

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::str::FromStr;

use proc_macro2::{Delimiter, Span, TokenStream, TokenTree};
use syn::ext::IdentExt;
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
        message_imported: false,
        bare_message_calls: Vec::new(),
    };
    checker.walk(tokens);
    if checker.message_imported {
        for span in std::mem::take(&mut checker.bare_message_calls) {
            checker.report_message_call(span);
        }
    }
    checker.problems
}

struct Checker<'a> {
    messages: &'a Messages,
    path: &'a Path,
    problems: Vec<String>,
    /// `i18n::message`を名前か`*`で取り込んでいるか。`use`は呼び出しより後に書けるため、ファイルを読み終えてから判定する。
    message_imported: bool,
    /// `i18n::`を付けずに呼んだ`message`。取り込みがなければ別の関数として扱う。
    bare_message_calls: Vec<Span>,
}

impl Checker<'_> {
    /// `format!`などのマクロの中の呼び出しも拾うため、構文木ではなくトークン列をたどる。
    fn walk(&mut self, tokens: TokenStream) {
        let tokens: Vec<TokenTree> = tokens.into_iter().collect();
        let mut index = 0;
        while index < tokens.len() {
            let token = &tokens[index];
            let previous = index.checked_sub(1).map(|index| &tokens[index]);
            let next = tokens.get(index + 1);
            match token {
                // `impl Trait + use<'a>`の`use`は取り込みではない。
                TokenTree::Ident(ident)
                    if ident == "use"
                        && !matches!(next, Some(TokenTree::Punct(punct)) if punct.as_char() == '<') =>
                {
                    let end = tokens[index..]
                        .iter()
                        .position(|token| matches!(token, TokenTree::Punct(punct) if punct.as_char() == ';'))
                        .map_or(tokens.len(), |offset| index + offset + 1);
                    self.check_use(ident.span(), tokens[index..end].iter().cloned().collect());
                    index = end;
                    continue;
                }
                TokenTree::Group(group) => {
                    if group.delimiter() == Delimiter::Parenthesis
                        && is_call(next)
                        && let Some(ident) = parenthesized_ident(group)
                        && CHECKED_FUNCTIONS.iter().any(|name| is_named(&ident, name))
                    {
                        self.report_value(&ident);
                    }
                    self.walk(group.stream());
                }
                TokenTree::Ident(ident) if is_named(ident, "tr") => {
                    if let (Some(TokenTree::Punct(bang)), Some(TokenTree::Group(group))) =
                        (next, tokens.get(index + 2))
                        && bang.as_char() == '!'
                    {
                        self.check_tr(ident.span(), group.stream());
                    }
                }
                TokenTree::Ident(ident)
                    if is_named(ident, "segments") || is_named(ident, "message") =>
                {
                    if !is_call(next) {
                        if is_i18n_path(&tokens[..index]) {
                            self.report_value(ident);
                        }
                    } else if !is_definition(previous)
                        && let Some(TokenTree::Group(group)) = next
                    {
                        if is_named(ident, "segments") {
                            self.check_segments(ident.span(), group.stream());
                        } else if self.path != Path::new(I18N_MODULE) {
                            if is_i18n_path(&tokens[..index]) {
                                self.report_message_call(ident.span());
                            } else {
                                self.bare_message_calls.push(ident.span());
                            }
                        }
                    }
                }
                _ => {}
            }
            index += 1;
        }
    }

    /// 別名で取り込んだ`tr!`・`segments`・`message`は、名前で呼び出しを見つけられない。
    fn check_use(&mut self, span: Span, tokens: TokenStream) {
        let Ok(item) = syn::parse2::<syn::ItemUse>(tokens) else {
            self.report(span, "use: cannot parse the declaration");
            return;
        };
        let mut renames = Vec::new();
        collect_renames(&item.tree, false, false, &mut renames);
        for (name, rename) in renames {
            self.report(
                rename.ident.span(),
                &format!(
                    "{name} is imported as {}, so its calls cannot be checked; import it under its own name",
                    rename.rename
                ),
            );
        }
        self.message_imported |= imports_message(&item.tree, false);
    }

    fn report_message_call(&mut self, span: Span) {
        self.report(
            span,
            "i18n::message is called directly; call tr! or segments so the arguments are checked",
        );
    }

    /// 呼び出さずに値として渡した関数は、渡した先での引数を検査できない。
    fn report_value(&mut self, ident: &Ident) {
        self.report(
            ident.span(),
            &format!(
                "{ident} is used without calling it, so its arguments cannot be checked; call it directly"
            ),
        );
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
            Some(names) => {
                // 同じ名前を2回渡すと後の位置で上書きされ、前の位置に渡した値は描かれない。
                let mut unique = BTreeSet::new();
                for name in &names {
                    if !unique.insert(name.clone()) {
                        self.report(
                            span,
                            &format!("segments: argument name \"{name}\" is given more than once"),
                        );
                        return;
                    }
                }
                self.check_ids("segments", span, &args[0], unique);
            }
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

/// 名前で呼び出しを見つけて検査する、`i18n`の関数。
const CHECKED_FUNCTIONS: [&str; 2] = ["segments", "message"];

/// `r#tr`のような生識別子も、同じ名前として扱う。
fn is_named(ident: &Ident, name: &str) -> bool {
    ident.unraw() == name
}

/// `((segments))`のように括弧を重ねても、中の識別子を返す。
fn parenthesized_ident(group: &proc_macro2::Group) -> Option<Ident> {
    match group.stream().into_iter().collect::<Vec<_>>().as_slice() {
        [TokenTree::Ident(ident)] => Some(ident.clone()),
        [TokenTree::Group(inner)] if inner.delimiter() == Delimiter::Parenthesis => {
            parenthesized_ident(inner)
        }
        _ => None,
    }
}

fn is_call(next: Option<&TokenTree>) -> bool {
    matches!(next, Some(TokenTree::Group(group)) if group.delimiter() == Delimiter::Parenthesis)
}

/// 直前が`i18n::`か。ローカル変数などの同名の識別子と区別できるのはこの形だけ。
fn is_i18n_path(before: &[TokenTree]) -> bool {
    matches!(
        before,
        [.., TokenTree::Ident(module), TokenTree::Punct(first), TokenTree::Punct(second)]
            if is_named(module, "i18n") && first.as_char() == ':' && second.as_char() == ':'
    )
}

/// `i18n`モジュール自体と、`i18n`の下の`tr`・`segments`・`message`の別名を、元の名前とともに集める。
/// `parent_is_i18n`は、`{self as l10n}`の`self`が`i18n`を指すかの判定に使う。
fn collect_renames<'a>(
    tree: &'a syn::UseTree,
    in_i18n: bool,
    parent_is_i18n: bool,
    renames: &mut Vec<(String, &'a syn::UseRename)>,
) {
    match tree {
        syn::UseTree::Path(path) => {
            let is_i18n = is_named(&path.ident, "i18n");
            collect_renames(&path.tree, in_i18n || is_i18n, is_i18n, renames);
        }
        syn::UseTree::Rename(rename)
            if is_named(&rename.ident, "i18n") || (parent_is_i18n && rename.ident == "self") =>
        {
            renames.push(("i18n".to_string(), rename));
        }
        syn::UseTree::Rename(rename)
            if in_i18n
                && (is_named(&rename.ident, "tr")
                    || CHECKED_FUNCTIONS
                        .iter()
                        .any(|name| is_named(&rename.ident, name))) =>
        {
            renames.push((rename.ident.unraw().to_string(), rename));
        }
        syn::UseTree::Group(group) => {
            for tree in &group.items {
                collect_renames(tree, in_i18n, parent_is_i18n, renames);
            }
        }
        syn::UseTree::Rename(_) | syn::UseTree::Name(_) | syn::UseTree::Glob(_) => {}
    }
}

/// `i18n`の直下から`message`を名前か`*`で取り込むか。
fn imports_message(tree: &syn::UseTree, parent_is_i18n: bool) -> bool {
    match tree {
        syn::UseTree::Path(path) => imports_message(&path.tree, is_named(&path.ident, "i18n")),
        syn::UseTree::Name(name) => parent_is_i18n && is_named(&name.ident, "message"),
        syn::UseTree::Glob(_) => parent_is_i18n,
        syn::UseTree::Group(group) => group
            .items
            .iter()
            .any(|tree| imports_message(tree, parent_is_i18n)),
        syn::UseTree::Rename(_) => false,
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

fn unparen(mut expr: &Expr) -> &Expr {
    while let Expr::Paren(syn::ExprParen { expr: inner, .. })
    | Expr::Group(syn::ExprGroup { expr: inner, .. }) = expr
    {
        expr = inner;
    }
    expr
}

fn block_ids(block: &syn::Block) -> Option<Vec<LitStr>> {
    match block.stmts.as_slice() {
        [Stmt::Expr(expr, None)] => literal_ids(expr),
        _ => None,
    }
}

/// 渡した順に返す。重複は呼び出し側で報告する。
fn literal_names(expr: &Expr) -> Option<Vec<String>> {
    let Expr::Reference(reference) = unparen(expr) else {
        return None;
    };
    let Expr::Array(array) = unparen(&reference.expr) else {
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
    fn reports_checked_calls_imported_under_another_name() {
        assert_eq!(
            problems(
                "use crate::i18n::tr as t;\n\
                 use crate::i18n::{Segment, segments as split_message};\n\
                 use crate::i18n::message as lookup;\n\
                 use crate::i18n as text;"
            ),
            [
                "example.rs:1: tr is imported as t, so its calls cannot be checked; import it under its own name",
                "example.rs:2: segments is imported as split_message, so its calls cannot be checked; import it under its own name",
                "example.rs:3: message is imported as lookup, so its calls cannot be checked; import it under its own name",
                "example.rs:4: i18n is imported as text, so its calls cannot be checked; import it under its own name",
            ]
        );
    }

    #[test]
    fn imports_under_the_original_name_are_allowed() {
        assert_eq!(
            problems(
                "use crate::i18n::tr;\n\
                 pub(crate) use tr;\n\
                 use crate::i18n::{self, Segment, segments};\n\
                 use crate::i18n::*;"
            ),
            Vec::<String>::new()
        );
    }

    #[test]
    fn reports_checked_functions_used_as_values() {
        assert_eq!(
            problems(
                "let f = crate::i18n::segments;\n\
                 (i18n::segments)(\"journal-header-updated\", &[\"user\"]);\n\
                 (segments)(\"journal-header-updated\", &[\"user\"]);\n\
                 ids.map(i18n::message);"
            ),
            [
                "example.rs:1: segments is used without calling it, so its arguments cannot be checked; call it directly",
                "example.rs:2: segments is used without calling it, so its arguments cannot be checked; call it directly",
                "example.rs:3: segments is used without calling it, so its arguments cannot be checked; call it directly",
                "example.rs:4: message is used without calling it, so its arguments cannot be checked; call it directly",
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
    fn bare_message_calls_without_importing_i18n_message_are_skipped() {
        assert_eq!(
            problems("fn message(_: u8, _: u8) {}\nfn f() { message(1, 2) }"),
            Vec::<String>::new()
        );
    }

    #[test]
    fn reports_bare_message_calls_where_i18n_message_is_imported() {
        assert_eq!(
            problems(
                "use crate::i18n::{self, message};\n\
                 fn f() { message(\"value-yes\", None) }"
            ),
            [
                "example.rs:2: i18n::message is called directly; call tr! or segments so the arguments are checked"
            ]
        );
        assert_eq!(
            problems("fn f() { message(\"value-yes\", None) }\nuse crate::i18n::*;"),
            [
                "example.rs:1: i18n::message is called directly; call tr! or segments so the arguments are checked"
            ]
        );
    }

    #[test]
    fn precise_capturing_use_bounds_are_not_imports() {
        assert_eq!(
            problems("fn id<'a>(s: &'a str) -> impl Copy + use<'a> { s }"),
            Vec::<String>::new()
        );
    }

    #[test]
    fn reports_segments_wrapped_in_nested_parentheses() {
        assert_eq!(
            problems("((segments))(\"value-yse\", &[]);"),
            [
                "example.rs:1: segments is used without calling it, so its arguments cannot be checked; call it directly"
            ]
        );
    }

    #[test]
    fn checks_calls_written_as_raw_identifiers() {
        assert_eq!(
            problems(
                "crate::i18n::r#tr!(\"value-yse\");\n\
                 crate::i18n::r#segments(\"value-yse\", &[]);\n\
                 use crate::i18n::r#tr as t;"
            ),
            [
                "example.rs:1: value-yse: unknown message id",
                "example.rs:2: value-yse: unknown message id",
                "example.rs:3: tr is imported as t, so its calls cannot be checked; import it under its own name",
            ]
        );
    }

    #[test]
    fn reports_the_i18n_module_imported_as_self_under_another_name() {
        assert_eq!(
            problems(
                "use crate::i18n::{self as l10n};\n\
                 use crate::i18n::sub::{self as other};"
            ),
            [
                "example.rs:1: i18n is imported as l10n, so its calls cannot be checked; import it under its own name"
            ]
        );
    }

    #[test]
    fn segments_names_may_be_wrapped_in_parentheses() {
        assert_eq!(
            problems(r#"segments("journal-header-updated", (&["user", "date"]));"#),
            Vec::<String>::new()
        );
    }

    #[test]
    fn reports_segments_names_given_more_than_once() {
        assert_eq!(
            problems(r#"segments("journal-header-updated", &["user", "date", "user"]);"#),
            ["example.rs:1: segments: argument name \"user\" is given more than once"]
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
