//! Rustの`tr!`と`segments`の呼び出しが、英語のカタログにあるメッセージIDと変数を渡しているかを検査する。
//!
//! IDは呼び出しの位置に書いた文字列リテラルか、各分岐が文字列リテラルの`if`・`match`に限る。
//! 変数や関数呼び出しから受け取るIDは検査できないため、通さずに報告する。
//! `i18n::message`を直接呼ぶと引数が検査されないため、`src/i18n.rs`の外では報告する。
//! `i18n::`を付けない`message(..)`は、`i18n`から`message`か`*`を取り込んだファイルでだけ報告する。
//! 別名での`use`と、`i18n::segments`のように呼び出さずに値として使った関数も、検査できないため報告する。
//! `use`で取り込んだ名前だけで値として使うと、同名のローカル変数と区別できず検出できない。
//! マクロの本体は、式の並び・文の並び・`matches!`の構文のどれかとして読めればマクロの外と同じく検査する。
//! 読めなければ括弧ごとに読み直し、それでも読めない部分では`tr!(..)`・`segments(..)`・`i18n::message`・`use`の形をトークンから見つけて同じく検査する。

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use proc_macro2::{Delimiter, Span, TokenStream, TokenTree};
use syn::ext::IdentExt;
use syn::parse::{ParseStream, Parser};
use syn::punctuated::Punctuated;
use syn::visit::{self, Visit};
use syn::{Expr, Ident, Lit, LitStr, Stmt, Token};

use crate::macro_body::macro_exprs;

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
    let file = match syn::parse_file(source) {
        Ok(file) => file,
        Err(error) => return vec![format!("{}: {error}", path.display())],
    };
    let mut checker = Checker {
        messages,
        path,
        problems: Vec::new(),
        message_imported: false,
        bare_message_calls: Vec::new(),
    };
    checker.visit_file(&file);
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

impl Visit<'_> for Checker<'_> {
    fn visit_item_use(&mut self, item: &syn::ItemUse) {
        self.check_use(item);
    }

    fn visit_macro(&mut self, mac: &syn::Macro) {
        let Some(name) = mac.path.segments.last().map(|segment| &segment.ident) else {
            return;
        };
        if is_named(name, "tr") {
            self.check_tr(name.span(), mac.tokens.clone());
            return;
        }
        // パターンとして読むと`segments(..)`の呼び出しも検査されないため、`matches!`の仲間に限る。
        if name.unraw().to_string().ends_with("matches")
            && let Ok((expr, pat, guard)) = matches_body.parse2(mac.tokens.clone())
        {
            self.visit_expr(&expr);
            self.visit_pat(&pat);
            if let Some(guard) = guard {
                self.visit_expr(&guard);
            }
            return;
        }
        self.check_tokens(mac.tokens.clone());
    }

    fn visit_expr_call(&mut self, call: &syn::ExprCall) {
        match &*call.func {
            Expr::Path(func)
                if func.qself.is_none()
                    && let Some(name) = checked_function(&func.path) =>
            {
                self.check_call(name, &func.path, &call.args);
                for arg in &call.args {
                    self.visit_expr(arg);
                }
            }
            // `(segments)(..)`は、呼び出しに見えても関数を値として取り出している。
            Expr::Paren(_) | Expr::Group(_)
                if let Expr::Path(func) = unparen(&call.func)
                    && let Some(name) = checked_function(&func.path) =>
            {
                self.report_value(name);
                for arg in &call.args {
                    self.visit_expr(arg);
                }
            }
            _ => visit::visit_expr_call(self, call),
        }
    }

    fn visit_expr_path(&mut self, expr: &syn::ExprPath) {
        if let Some(name) = checked_function(&expr.path)
            && is_i18n_path(&expr.path)
        {
            self.report_value(name);
        }
        visit::visit_expr_path(self, expr);
    }
}

impl Checker<'_> {
    /// 別名で取り込んだ`tr!`・`segments`・`message`は、名前で呼び出しを見つけられない。
    fn check_use(&mut self, item: &syn::ItemUse) {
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

    fn check_call(&mut self, name: &Ident, path: &syn::Path, args: &Punctuated<Expr, Token![,]>) {
        if is_named(name, "segments") {
            self.check_segments(name.span(), args);
        } else if self.path != Path::new(I18N_MODULE) {
            if is_i18n_path(path) {
                self.report_message_call(name.span());
            } else if path.segments.len() == 1 {
                self.bare_message_calls.push(name.span());
            }
        }
    }

    fn check_tokens(&mut self, tokens: TokenStream) {
        if let Ok(exprs) = macro_exprs.parse2(tokens.clone()) {
            for expr in &exprs {
                self.visit_expr(expr);
            }
        } else if let Ok(stmts) = syn::Block::parse_within.parse2(tokens.clone()) {
            for stmt in &stmts {
                self.visit_stmt(stmt);
            }
        } else {
            self.check_unparsed(tokens);
        }
    }

    fn check_unparsed(&mut self, tokens: TokenStream) {
        let tokens: Vec<TokenTree> = tokens.into_iter().collect();
        let mut index = 0;
        while index < tokens.len() {
            let token = &tokens[index];
            let before = &tokens[..index];
            let next = tokens.get(index + 1);
            match token {
                TokenTree::Group(group)
                    if let Some(TokenTree::Group(args)) = next
                        && args.delimiter() == Delimiter::Parenthesis
                        && let Some(name) = parenthesized_function(group) =>
                {
                    self.report_value(&name);
                }
                TokenTree::Group(group) => self.check_tokens(group.stream()),
                TokenTree::Ident(_) if is_not_a_call_site(before) => {}
                TokenTree::Ident(ident)
                    if ident == "use"
                        && !matches!(next, Some(TokenTree::Punct(punct)) if punct.as_char() == '<') =>
                {
                    let end = tokens[index..]
                        .iter()
                        .position(|token| matches!(token, TokenTree::Punct(punct) if punct.as_char() == ';'))
                        .map_or(tokens.len(), |end| index + end + 1);
                    self.check_unparsed_use(ident.span(), &tokens[index..end]);
                    index = end;
                    continue;
                }
                TokenTree::Ident(ident) if is_named(ident, "tr") => {
                    if let (Some(TokenTree::Punct(bang)), Some(TokenTree::Group(group))) =
                        (next, tokens.get(index + 2))
                        && bang.as_char() == '!'
                    {
                        self.check_tr(ident.span(), group.stream());
                        index += 3;
                        continue;
                    }
                }
                TokenTree::Ident(ident) if is_named(ident, "segments") => {
                    if let Some(TokenTree::Group(group)) = next
                        && group.delimiter() == Delimiter::Parenthesis
                    {
                        match Punctuated::<Expr, Token![,]>::parse_terminated.parse2(group.stream())
                        {
                            Ok(args) => {
                                self.check_segments(ident.span(), &args);
                                for arg in &args {
                                    self.visit_expr(arg);
                                }
                            }
                            Err(error) => {
                                self.report(
                                    ident.span(),
                                    &format!("segments: cannot parse the call: {error}"),
                                );
                                self.check_unparsed(group.stream());
                            }
                        }
                        index += 2;
                        continue;
                    }
                    if follows_i18n(before) {
                        self.report_value(ident);
                    }
                }
                TokenTree::Ident(ident)
                    if is_named(ident, "message") && self.path != Path::new(I18N_MODULE) =>
                {
                    let called = matches!(next, Some(TokenTree::Group(group)) if group.delimiter() == Delimiter::Parenthesis);
                    if follows_i18n(before) {
                        if called {
                            self.report_message_call(ident.span());
                        } else {
                            self.report_value(ident);
                        }
                    // `other::message(..)`は`i18n`の外の関数を呼んでいる。
                    } else if called
                        && !matches!(before, [.., TokenTree::Punct(punct)] if punct.as_char() == ':')
                    {
                        self.bare_message_calls.push(ident.span());
                    }
                }
                _ => {}
            }
            index += 1;
        }
    }

    /// `use`のパスは値としての使用ではないため、`segments`や`message`の名前を探さない。
    fn check_unparsed_use(&mut self, span: Span, tokens: &[TokenTree]) {
        let tokens: TokenStream = tokens.iter().cloned().collect();
        match syn::parse2::<syn::ItemUse>(tokens.clone()) {
            Ok(item) => self.check_use(&item),
            Err(_) => {
                let idents: Vec<Ident> = tokens
                    .into_iter()
                    .filter_map(|token| match token {
                        TokenTree::Ident(ident) => Some(ident),
                        _ => None,
                    })
                    .collect();
                if idents.iter().any(|ident| is_named(ident, "i18n"))
                    && idents.iter().any(|ident| ident == "as")
                {
                    self.report(
                        span,
                        "use: cannot read an import from i18n that uses `as`, so the renamed calls cannot be checked; import it under its own name",
                    );
                }
            }
        }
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
                "{} is used without calling it, so its arguments cannot be checked; call it directly",
                ident.unraw()
            ),
        );
    }

    fn check_tr(&mut self, span: Span, tokens: TokenStream) {
        let parsed = (|input: ParseStream| {
            let id: Expr = input.parse()?;
            let mut names = Vec::new();
            let mut values = Vec::new();
            while !input.is_empty() {
                input.parse::<Token![,]>()?;
                if input.is_empty() {
                    break;
                }
                let name: Ident = input.parse()?;
                input.parse::<Token![=]>()?;
                values.push(input.parse::<Expr>()?);
                names.push(name.to_string());
            }
            Ok((id, names, values))
        })
        .parse2(tokens);
        match parsed {
            Ok((id, names, values)) => {
                self.check_ids("tr!", span, &id, names.into_iter().collect());
                self.visit_expr(&id);
                for value in &values {
                    self.visit_expr(value);
                }
            }
            Err(error) => self.report(span, &format!("tr!: cannot parse the call: {error}")),
        }
    }

    fn check_segments(&mut self, span: Span, args: &Punctuated<Expr, Token![,]>) {
        let [id, names] = args.iter().collect::<Vec<_>>()[..] else {
            self.report(span, "segments: expected a message id and argument names");
            return;
        };
        match literal_names(names) {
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
                self.check_ids("segments", span, id, unique);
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

fn checked_function(path: &syn::Path) -> Option<&Ident> {
    let ident = &path.segments.last()?.ident;
    CHECKED_FUNCTIONS
        .iter()
        .any(|name| is_named(ident, name))
        .then_some(ident)
}

/// `i18n::`の下の名前か。ローカル変数などの同名の識別子と区別できるのはこの形だけ。
fn is_i18n_path(path: &syn::Path) -> bool {
    let segments: Vec<_> = path.segments.iter().collect();
    matches!(segments[..], [.., module, _] if is_named(&module.ident, "i18n"))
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

fn matches_body(input: ParseStream) -> syn::Result<(Expr, syn::Pat, Option<Expr>)> {
    let expr = input.parse()?;
    input.parse::<Token![,]>()?;
    let pat = syn::Pat::parse_multi_with_leading_vert(input)?;
    let guard = if input.parse::<Option<Token![if]>>()?.is_some() {
        Some(input.parse()?)
    } else {
        None
    };
    input.parse::<Option<Token![,]>>()?;
    Ok((expr, pat, guard))
}

fn parenthesized_function(group: &proc_macro2::Group) -> Option<Ident> {
    if group.delimiter() != Delimiter::Parenthesis {
        return None;
    }
    let expr = syn::parse2::<Expr>(group.stream()).ok()?;
    let Expr::Path(func) = unparen(&expr) else {
        return None;
    };
    checked_function(&func.path).cloned()
}

/// 直前が`.`・`$`・`fn`なら、その識別子は`i18n`の関数の呼び出しでも値でもない。範囲の`..`は除く。
fn is_not_a_call_site(before: &[TokenTree]) -> bool {
    match before {
        [.., TokenTree::Punct(first), TokenTree::Punct(second)]
            if first.as_char() == '.' && second.as_char() == '.' =>
        {
            false
        }
        [.., TokenTree::Punct(punct)] => matches!(punct.as_char(), '.' | '$'),
        [.., TokenTree::Ident(keyword)] => keyword == "fn",
        _ => false,
    }
}

fn follows_i18n(before: &[TokenTree]) -> bool {
    matches!(
        before,
        [.., TokenTree::Ident(module), TokenTree::Punct(first), TokenTree::Punct(second)]
            if is_named(module, "i18n") && first.as_char() == ':' && second.as_char() == ':'
    )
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
    fn checks_tr_calls_inside_assertion_macros() {
        assert_eq!(
            problems(r#"fn f() { assert_eq!(tr!("value-yse"), "Yes"); }"#),
            ["example.rs:1: value-yse: unknown message id"]
        );
    }

    #[test]
    fn checks_tr_calls_inside_closures() {
        assert_eq!(
            problems(r#"fn f() { let label = || tr!("value-yse"); }"#),
            ["example.rs:1: value-yse: unknown message id"]
        );
    }

    #[test]
    fn checks_tr_calls_in_constant_initializers() {
        assert_eq!(
            problems(r#"const LABEL: &str = tr!("value-yse");"#),
            ["example.rs:1: value-yse: unknown message id"]
        );
    }

    #[test]
    fn checks_calls_in_macro_bodies_that_are_not_expressions() {
        assert_eq!(
            problems(
                "fn f() { matches!(x, Some(_) if tr!(\"value-yse\") == y);\n\
                 matches!(x, Some(_) if segments(\"value-yse\", &[]).is_empty());\n\
                 matches!(x, Some(_) if crate::i18n::message(\"value-yes\", None) == y);\n\
                 matches!(x, Some(_) if tr!(id) == y);\n\
                 matches!(x, Some(_) if [i18n::segments].is_empty()); }"
            ),
            [
                "example.rs:1: value-yse: unknown message id",
                "example.rs:2: value-yse: unknown message id",
                "example.rs:3: i18n::message is called directly; call tr! or segments so the arguments are checked",
                "example.rs:4: tr!: message id must be a string literal, or an if/match whose branches are string literals",
                "example.rs:5: segments is used without calling it, so its arguments cannot be checked; call it directly",
            ]
        );
    }

    #[test]
    fn valid_tr_calls_in_a_macro_guard_have_no_problems() {
        assert_eq!(
            problems(r#"fn f() { matches!(label, Some(text) if text == tr!("value-yes")); }"#),
            Vec::<String>::new()
        );
    }

    #[test]
    fn checks_tr_calls_in_macro_rules_bodies() {
        assert_eq!(
            problems(
                "macro_rules! yes_label { () => { tr!(\"value-yes\") }; }\n\
                 macro_rules! typo_label { () => { tr!(\"value-yse\") }; }"
            ),
            ["example.rs:2: value-yse: unknown message id"]
        );
    }

    #[test]
    fn checks_calls_nested_in_arguments_inside_macro_bodies() {
        assert_eq!(
            problems(
                r#"fn f() { matches!(x, Some(_) if tr!("toast-issue-upload-failed", id = 1, reason = tr!("value-on")) == y); }"#
            ),
            ["example.rs:1: value-on: unknown message id"]
        );
    }

    #[test]
    fn reports_renamed_imports_inside_macro_bodies() {
        assert_eq!(
            problems(
                "macro_rules! a { () => {{ use crate::i18n::tr as t; t!(\"value-yse\") }}; }\n\
                 macro_rules! b { () => {{ use crate::i18n::{self as l10n}; l10n::message(\"value-yse\", None) }}; }\n\
                 macro_rules! c { ($x:expr) => {{ use crate::i18n::segments as split; $x }}; }\n\
                 macro_rules! d { ($t:ident) => {{ use crate::i18n::tr as $t; }}; }"
            ),
            [
                "example.rs:1: tr is imported as t, so its calls cannot be checked; import it under its own name",
                "example.rs:2: i18n is imported as l10n, so its calls cannot be checked; import it under its own name",
                "example.rs:3: segments is imported as split, so its calls cannot be checked; import it under its own name",
                "example.rs:4: use: cannot read an import from i18n that uses `as`, so the renamed calls cannot be checked; import it under its own name",
            ]
        );
    }

    #[test]
    fn reports_parenthesized_segments_calls_inside_macro_bodies() {
        assert_eq!(
            problems(
                "fn f() { matches!(x, Some(_) if (segments)(\"value-yse\", &[]).is_empty()); }\n\
                 macro_rules! a { () => { (segments)(\"value-yse\", &[]) }; }\n\
                 macro_rules! b { ($x:expr) => { (segments)(\"value-yse\", $x) }; }\n\
                 macro_rules! c { ($x:expr) => { ((i18n::segments))(\"value-yse\", $x) }; }"
            ),
            [
                "example.rs:1: segments is used without calling it, so its arguments cannot be checked; call it directly",
                "example.rs:2: segments is used without calling it, so its arguments cannot be checked; call it directly",
                "example.rs:3: segments is used without calling it, so its arguments cannot be checked; call it directly",
                "example.rs:4: segments is used without calling it, so its arguments cannot be checked; call it directly",
            ]
        );
    }

    #[test]
    fn imports_inside_macro_bodies_are_not_value_uses() {
        assert_eq!(
            problems(
                "macro_rules! a { () => {{ use crate::i18n::segments; segments(\"journal-header-updated\", &[\"user\", \"date\"]) }}; }\n\
                 macro_rules! b { ($x:expr) => {{ use crate::i18n::segments; $x; }}; }\n\
                 macro_rules! c { ($x:expr) => {{ use crate::i18n::{tr, segments}; $x; }}; }"
            ),
            Vec::<String>::new()
        );
    }

    #[test]
    fn imports_of_message_inside_macro_bodies_make_bare_calls_direct_calls() {
        assert_eq!(
            problems(
                "macro_rules! a { ($x:expr) => {{ use crate::i18n::message; $x; }}; }\n\
                 fn f() { message(\"value-yes\", None) }"
            ),
            [
                "example.rs:2: i18n::message is called directly; call tr! or segments so the arguments are checked"
            ]
        );
    }

    #[test]
    fn ranges_do_not_hide_calls_inside_macro_bodies() {
        assert_eq!(
            problems(
                "macro_rules! a { () => { ..tr!(\"value-yse\") }; }\n\
                 macro_rules! b { ($x:expr) => { $x..tr!(\"value-yse\") }; }\n\
                 macro_rules! c { ($x:expr) => { for _ in 0..segments(\"journal-header-updated\", &[\"user\"]).len() { $x } }; }"
            ),
            [
                "example.rs:1: value-yse: unknown message id",
                "example.rs:2: value-yse: unknown message id",
                "example.rs:3: journal-header-updated: missing argument \"date\"",
            ]
        );
    }

    #[test]
    fn fields_named_segments_inside_macro_bodies_are_skipped() {
        assert_eq!(
            problems("fn f() { matches!(detail.segments.as_slice(), [first] if *first == 0); }"),
            Vec::<String>::new()
        );
    }

    #[test]
    fn macro_metavariables_named_segments_are_skipped() {
        assert_eq!(
            problems(r#"macro_rules! joined { ($segments:expr) => { $segments.join("") }; }"#),
            Vec::<String>::new()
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
            problems(r#"fn f() { segments("journal-header-updated", &["user", "date"]); }"#),
            Vec::<String>::new()
        );
    }

    #[test]
    fn reports_misnamed_segments_arguments() {
        assert_eq!(
            problems(r#"fn f() { segments("journal-header-updated", &["user", "day"]); }"#),
            [
                "example.rs:1: journal-header-updated: missing argument \"date\"; unknown argument \"day\""
            ]
        );
    }

    #[test]
    fn reports_segments_whose_ids_or_names_are_not_literals() {
        assert_eq!(
            problems(
                "fn f() { segments(id, &[\"user\", \"date\"]);\nsegments(\"journal-header-updated\", &names); }"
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
                "fn f() { let f = crate::i18n::segments;\n\
                 (i18n::segments)(\"journal-header-updated\", &[\"user\"]);\n\
                 (segments)(\"journal-header-updated\", &[\"user\"]);\n\
                 ids.map(i18n::message); }"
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
            problems("fn f() { crate::i18n::message(\"value-yes\", None); }"),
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
            problems("fn f() { ((segments))(\"value-yse\", &[]); }"),
            [
                "example.rs:1: segments is used without calling it, so its arguments cannot be checked; call it directly"
            ]
        );
    }

    #[test]
    fn checks_calls_written_as_raw_identifiers() {
        assert_eq!(
            problems(
                "fn f() { crate::i18n::r#tr!(\"value-yse\");\n\
                 crate::i18n::r#segments(\"value-yse\", &[]);\n\
                 use crate::i18n::r#tr as t; }"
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
            problems(r#"fn f() { segments("journal-header-updated", (&["user", "date"])); }"#),
            Vec::<String>::new()
        );
    }

    #[test]
    fn reports_segments_names_given_more_than_once() {
        assert_eq!(
            problems(
                r#"fn f() { segments("journal-header-updated", &["user", "date", "user"]); }"#
            ),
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
