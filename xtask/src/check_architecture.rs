//! `src/`の層の依存方向と、Widget・FocusStateの責務を構文から検査する。

use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};

use proc_macro2::{Span, TokenStream, TokenTree};
use syn::{
    Attribute, Item, Meta, Token, UseTree,
    punctuated::Punctuated,
    spanned::Spanned,
    visit::{self, Visit},
};
use walkdir::WalkDir;

const SOURCE_ROOT: &str = "src";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Layer {
    Boot,
    Clients,
    Libs,
    Components,
    Widgets,
    Platform,
    I18n,
    Usecases,
    Stores,
    Entities,
    Vos,
}

use Layer::*;

impl Layer {
    fn of_module(name: &str) -> Option<Layer> {
        Some(match name {
            "main" | "entry" | "runner" | "logging" => Boot,
            "clients" => Clients,
            "libs" => Libs,
            "components" => Components,
            "widgets" => Widgets,
            "platform" => Platform,
            "i18n" => I18n,
            "usecases" => Usecases,
            "stores" => Stores,
            "entities" => Entities,
            "vos" => Vos,
            _ => return None,
        })
    }

    fn name(self) -> &'static str {
        match self {
            Boot => "boot",
            Clients => "clients",
            Libs => "libs",
            Components => "components",
            Widgets => "widgets",
            Platform => "platform",
            I18n => "i18n",
            Usecases => "usecases",
            Stores => "stores",
            Entities => "entities",
            Vos => "vos",
        }
    }

    /// 自分以外に依存してよい層。`None`は制限なし。
    fn allowed(self) -> Option<&'static [Layer]> {
        Some(match self {
            Boot => return None,
            Components => &[
                Widgets, Platform, I18n, Usecases, Stores, Clients, Entities, Vos,
            ],
            Widgets | Platform | I18n => &[I18n, Usecases, Stores, Clients, Entities, Vos],
            Usecases => &[Stores, Clients, Entities, Vos],
            Stores => &[Entities, Vos],
            // libsはclientsの実装から使うため、clientsと同じくstoresとusecasesを禁じる。
            Clients => &[Libs, Entities, Vos],
            Libs => &[Entities, Vos],
            Entities => &[Vos],
            Vos => &[],
        })
    }

    fn common(self) -> bool {
        matches!(
            self,
            Components | Widgets | Stores | Usecases | Entities | Vos
        )
    }
}

/// 共通層が直接依存してはいけない外部のpathと、その分類。
const PLATFORM_DEPENDENCIES: &[(&str, &str)] = &[
    ("crossterm", "crossterm"),
    ("ratzilla", "Ratzilla"),
    ("web_sys", "DOM"),
    ("js_sys", "DOM"),
    ("wasm_bindgen", "DOM"),
    ("wasm_bindgen_futures", "DOM"),
    ("tokio", "Tokio"),
    ("reqwest", "HTTP implementation"),
    ("std::net", "network"),
    ("std::fs", "filesystem"),
    ("directories", "filesystem"),
    ("std::process", "process"),
    ("ratatui_image", "native-only image crate"),
    ("image", "native-only image crate"),
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    Widget,
    FocusState,
    Other,
}

impl Role {
    fn of(path: &Path) -> Role {
        if path
            .file_name()
            .is_some_and(|name| name == "focus_state.rs")
        {
            Role::FocusState
        } else if path.file_name().is_some_and(|name| name == "widget.rs")
            || path.starts_with("src/widgets")
        {
            Role::Widget
        } else {
            Role::Other
        }
    }
}

/// 規則に反するが理由があって許す依存。対象のファイルとpathの前方一致で限定する。
struct Exception {
    file: &'static str,
    target: &'static str,
}

/// architecture.mdが、wasm32でbuildできない画像crateを`stores/terminal_image.rs`の型からだけ使うと定めている。
const EXCEPTIONS: &[Exception] = &[
    Exception {
        file: "src/stores/terminal_image.rs",
        target: "ratatui_image",
    },
    Exception {
        file: "src/stores/terminal_image.rs",
        target: "image",
    },
];

pub(crate) fn check_architecture(args: Vec<String>) -> Result<(), String> {
    if let Some(arg) = args.first() {
        if arg == "--help" || arg == "-h" {
            println!("{}", crate::usage());
            return Ok(());
        }
        return Err(format!(
            "unknown check-architecture option: {arg}\n\n{}",
            crate::usage()
        ));
    }
    if !Path::new("xtask/src").is_dir() {
        return Err("run check-architecture from the workspace root".into());
    }

    let mut sources = Vec::new();
    for entry in WalkDir::new(SOURCE_ROOT).sort_by_file_name() {
        let entry = entry.map_err(|err| err.to_string())?;
        let path = entry.path();
        if path.extension().is_some_and(|ext| ext == "rs") {
            let source =
                fs::read_to_string(path).map_err(|err| format!("{}: {err}", path.display()))?;
            sources.push((path.to_path_buf(), source));
        }
    }
    let errors = check_sources(&sources, EXCEPTIONS)?;
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("\n"))
    }
}

fn check_sources(
    sources: &[(PathBuf, String)],
    exceptions: &[Exception],
) -> Result<Vec<String>, String> {
    let mut files = Vec::new();
    for (path, source) in sources {
        let file = syn::parse_file(source).map_err(|err| format!("{}: {err}", path.display()))?;
        files.push((path.as_path(), file));
    }
    let test_modules: Vec<PathBuf> = files
        .iter()
        .flat_map(|(path, file)| test_module_paths(path, file))
        .collect();

    let mut errors = Vec::new();
    let mut used_exceptions = HashSet::new();
    for (path, file) in &files {
        let test_file = test_modules
            .iter()
            .any(|module| module_location(path).starts_with(module));
        let findings = inspect(path, file, test_file, exceptions);
        errors.extend(findings.errors);
        used_exceptions.extend(findings.used_exceptions);
    }
    for (index, exception) in exceptions.iter().enumerate() {
        if !used_exceptions.contains(&index) {
            errors.push(format!(
                "{}: unused exception for {}",
                exception.file, exception.target
            ));
        }
    }
    Ok(errors)
}

/// moduleの位置。`mod.rs`と`main.rs`はディレクトリ、それ以外は拡張子を除いたpathで表す。
fn module_location(path: &Path) -> PathBuf {
    match path.file_name().and_then(|name| name.to_str()) {
        Some("mod.rs" | "main.rs") => path.parent().unwrap().to_path_buf(),
        _ => path.with_extension(""),
    }
}

/// ファイル直下の`#[cfg(test)] mod x;`が指すmoduleの位置。
fn test_module_paths(path: &Path, file: &syn::File) -> Vec<PathBuf> {
    let base = module_location(path);
    file.items
        .iter()
        .filter_map(|item| match item {
            Item::Mod(module) if module.content.is_none() && test_only(&module.attrs) => {
                let declared = module.attrs.iter().find_map(|attr| match &attr.meta {
                    Meta::NameValue(value) if attr.path().is_ident("path") => match &value.value {
                        syn::Expr::Lit(syn::ExprLit {
                            lit: syn::Lit::Str(literal),
                            ..
                        }) => Some(literal.value()),
                        _ => None,
                    },
                    _ => None,
                });
                Some(match declared {
                    Some(relative) => module_location(&path.parent().unwrap().join(relative)),
                    None => base.join(module.ident.to_string()),
                })
            }
            _ => None,
        })
        .collect()
}

fn test_only(attrs: &[Attribute]) -> bool {
    attrs.iter().any(|attr| {
        (attr.path().is_ident("cfg")
            && attr
                .parse_args::<Meta>()
                .is_ok_and(|meta| cfg_test_only(&meta)))
            || attr
                .path()
                .segments
                .last()
                .is_some_and(|name| name.ident == "test")
    })
}

fn cfg_test_only(meta: &Meta) -> bool {
    match meta {
        Meta::Path(path) => path.is_ident("test"),
        Meta::NameValue(value) => {
            value.path.is_ident("feature")
                && matches!(
                    &value.value,
                    syn::Expr::Lit(syn::ExprLit { lit: syn::Lit::Str(name), .. })
                        if name.value() == "container-tests" || name.value() == "e2e-tests"
                )
        }
        Meta::List(list) => {
            let Ok(nested) = list.parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
            else {
                return false;
            };
            if list.path.is_ident("all") {
                nested.iter().any(cfg_test_only)
            } else if list.path.is_ident("any") {
                !nested.is_empty() && nested.iter().all(cfg_test_only)
            } else {
                false
            }
        }
    }
}

#[derive(Default)]
struct Findings {
    errors: Vec<String>,
    used_exceptions: Vec<usize>,
}

struct Checker<'a> {
    path: &'a Path,
    layer: Layer,
    role: Role,
    exceptions: &'a [Exception],
    module: Vec<String>,
    /// `use`と`mod`でファイルに取り込まれた名前。これで始まるpathは外部crateとみなさない。
    local_names: HashSet<String>,
    child_modules: HashSet<String>,
    in_test: bool,
    findings: Findings,
}

fn file_layer(path: &Path) -> Option<Layer> {
    let first = path.strip_prefix(SOURCE_ROOT).ok()?.iter().next()?;
    Layer::of_module(Path::new(first).file_stem()?.to_str()?)
}

fn inspect(path: &Path, file: &syn::File, test_file: bool, exceptions: &[Exception]) -> Findings {
    let Some(layer) = file_layer(path) else {
        return Findings::default();
    };
    let mut module = vec!["crate".to_string()];
    let location = module_location(path);
    module.extend(
        location
            .strip_prefix(SOURCE_ROOT)
            .unwrap()
            .iter()
            .map(|part| part.to_string_lossy().into_owned()),
    );
    let mut names = NameCollector::default();
    names.visit_file(file);
    let mut checker = Checker {
        path,
        layer,
        role: Role::of(path),
        exceptions,
        module,
        local_names: names.imported.union(&names.modules).cloned().collect(),
        child_modules: names.modules,
        in_test: test_file || test_only(&file.attrs),
        findings: Findings::default(),
    };
    checker.visit_file(file);
    checker.findings
}

#[derive(Default)]
struct NameCollector {
    imported: HashSet<String>,
    modules: HashSet<String>,
}

impl Visit<'_> for NameCollector {
    fn visit_use_name(&mut self, name: &syn::UseName) {
        self.imported.insert(name.ident.to_string());
    }

    fn visit_use_rename(&mut self, rename: &syn::UseRename) {
        self.imported.insert(rename.rename.to_string());
    }

    fn visit_item_mod(&mut self, module: &syn::ItemMod) {
        self.modules.insert(module.ident.to_string());
        visit::visit_item_mod(self, module);
    }
}

fn item_attrs(item: &Item) -> &[Attribute] {
    match item {
        Item::Const(item) => &item.attrs,
        Item::Enum(item) => &item.attrs,
        Item::Fn(item) => &item.attrs,
        Item::Impl(item) => &item.attrs,
        Item::Macro(item) => &item.attrs,
        Item::Mod(item) => &item.attrs,
        Item::Static(item) => &item.attrs,
        Item::Struct(item) => &item.attrs,
        Item::Trait(item) => &item.attrs,
        Item::Type(item) => &item.attrs,
        Item::Use(item) => &item.attrs,
        _ => &[],
    }
}

impl Visit<'_> for Checker<'_> {
    fn visit_item(&mut self, item: &Item) {
        let previous = self.in_test;
        self.in_test |= test_only(item_attrs(item));
        if !self.in_test {
            visit::visit_item(self, item);
        }
        self.in_test = previous;
    }

    fn visit_item_mod(&mut self, module: &syn::ItemMod) {
        self.module.push(module.ident.to_string());
        visit::visit_item_mod(self, module);
        self.module.pop();
    }

    fn visit_item_use(&mut self, item: &syn::ItemUse) {
        self.visit_use_tree_with(&item.tree, Vec::new());
    }

    fn visit_path(&mut self, path: &syn::Path) {
        let segments: Vec<String> = path
            .segments
            .iter()
            .map(|segment| segment.ident.to_string())
            .collect();
        self.check_written(&segments, path.span());
        visit::visit_path(self, path);
    }

    fn visit_macro(&mut self, mac: &syn::Macro) {
        visit::visit_macro(self, mac);
        self.check_tokens(mac.tokens.clone());
    }

    fn visit_expr_method_call(&mut self, call: &syn::ExprMethodCall) {
        if call.method == "dispatch" && self.role != Role::Other {
            let message = format!("{} must not dispatch actions", self.role_name());
            self.report(call.method.span(), message);
        }
        visit::visit_expr_method_call(self, call);
    }

    fn visit_expr_struct(&mut self, expr: &syn::ExprStruct) {
        if self.role == Role::FocusState && names_widget(&expr.path, 1) {
            self.report(
                expr.path.span(),
                "FocusState must not create widgets".into(),
            );
        }
        visit::visit_expr_struct(self, expr);
    }

    fn visit_expr_call(&mut self, call: &syn::ExprCall) {
        if self.role == Role::FocusState
            && let syn::Expr::Path(func) = &*call.func
            && func
                .path
                .segments
                .last()
                .is_some_and(|name| name.ident == "new")
            && names_widget(&func.path, 2)
        {
            self.report(
                func.path.span(),
                "FocusState must not create widgets".into(),
            );
        }
        visit::visit_expr_call(self, call);
    }
}

/// 後ろから`position`番目のsegmentが`Widget`で終わる型名かどうか。
fn names_widget(path: &syn::Path, position: usize) -> bool {
    path.segments
        .iter()
        .rev()
        .nth(position - 1)
        .is_some_and(|segment| segment.ident.to_string().ends_with("Widget"))
}

impl Checker<'_> {
    fn role_name(&self) -> &'static str {
        match self.role {
            Role::Widget => "Widget",
            Role::FocusState => "FocusState",
            Role::Other => self.layer.name(),
        }
    }

    fn visit_use_tree_with(&mut self, tree: &UseTree, mut prefix: Vec<String>) {
        match tree {
            UseTree::Path(path) => {
                prefix.push(path.ident.to_string());
                self.visit_use_tree_with(&path.tree, prefix);
            }
            UseTree::Name(name) => {
                if name.ident != "self" {
                    prefix.push(name.ident.to_string());
                }
                self.check_use(&prefix, name.ident.span());
            }
            UseTree::Rename(rename) => {
                if rename.ident != "self" {
                    prefix.push(rename.ident.to_string());
                }
                self.check_use(&prefix, rename.ident.span());
            }
            UseTree::Glob(glob) => self.check_use(&prefix, glob.star_token.span()),
            UseTree::Group(group) => {
                for tree in &group.items {
                    self.visit_use_tree_with(tree, prefix.clone());
                }
            }
        }
    }

    /// `crate`、`super`、`self`で始まるpathを`crate`からのpathにする。
    /// それ以外のpathと、`crate`より上へ出る`super`は`None`を返す。
    fn resolve_relative(&self, segments: &[String]) -> Option<Vec<String>> {
        let mut base = self.module.clone();
        let mut rest = segments;
        match segments.first()?.as_str() {
            "crate" | "$crate" => {
                base.truncate(1);
                rest = &segments[1..];
            }
            "self" => rest = &segments[1..],
            "super" => {
                while rest.first().is_some_and(|part| part == "super") {
                    if base.len() == 1 {
                        return None;
                    }
                    base.pop();
                    rest = &rest[1..];
                }
            }
            _ => return None,
        }
        base.extend_from_slice(rest);
        Some(base)
    }

    fn check_use(&mut self, segments: &[String], span: Span) {
        let Some(first) = segments.first() else {
            return;
        };
        let resolved = if let Some(path) = self.resolve_relative(segments) {
            path
        } else if self.child_modules.contains(first) {
            let mut path = self.module.clone();
            path.extend_from_slice(segments);
            path
        } else {
            segments.to_vec()
        };
        self.check_dependency(&resolved, span);
    }

    /// 式や型に書いたpath。`use`で取り込んだ名前で始まるものは`use`の側で検査済みとして飛ばす。
    fn check_written(&mut self, segments: &[String], span: Span) {
        if let Some(path) = self.resolve_relative(segments) {
            self.check_dependency(&path, span);
        } else if segments.len() > 1 && !self.local_names.contains(&segments[0]) {
            self.check_dependency(segments, span);
        }
    }

    /// マクロの本体は構文木にならないので、`a::b`の並びをpathとして拾う。
    fn check_tokens(&mut self, tokens: TokenStream) {
        let tokens: Vec<TokenTree> = tokens.into_iter().collect();
        let mut index = 0;
        while index < tokens.len() {
            let (first, span) = match (&tokens[index], tokens.get(index + 1)) {
                (TokenTree::Group(group), _) => {
                    self.check_tokens(group.stream());
                    index += 1;
                    continue;
                }
                (TokenTree::Punct(dollar), Some(TokenTree::Ident(ident)))
                    if dollar.as_char() == '$' && ident == "crate" =>
                {
                    index += 2;
                    ("$crate".to_string(), ident.span())
                }
                (TokenTree::Ident(ident), _) => {
                    index += 1;
                    (ident.to_string(), ident.span())
                }
                _ => {
                    index += 1;
                    continue;
                }
            };
            let mut segments = vec![first];
            while let (
                Some(TokenTree::Punct(colon)),
                Some(TokenTree::Punct(_)),
                Some(TokenTree::Ident(next)),
            ) = (
                tokens.get(index),
                tokens.get(index + 1),
                tokens.get(index + 2),
            ) && colon.as_char() == ':'
                && colon.spacing() == proc_macro2::Spacing::Joint
            {
                segments.push(next.to_string());
                index += 3;
            }
            self.check_written(&segments, span);
        }
    }

    fn check_dependency(&mut self, path: &[String], span: Span) {
        if path.first().is_some_and(|first| first == "crate") {
            self.check_internal(path, span);
        } else {
            self.check_external(path, span);
        }
    }

    fn check_internal(&mut self, path: &[String], span: Span) {
        let Some(target) = path.get(1).and_then(|name| Layer::of_module(name)) else {
            return;
        };
        let shown = path.join("::");
        if target != self.layer
            && self
                .layer
                .allowed()
                .is_some_and(|allowed| !allowed.contains(&target))
        {
            let message = format!(
                "{} must not depend on {} ({shown})",
                self.layer.name(),
                target.name()
            );
            self.report(span, message);
            return;
        }
        let (forbidden_layers, forbidden_items): (&[Layer], &[&str]) = match self.role {
            Role::Widget => (&[Platform, Usecases], &["Dispatcher", "RequestSink"]),
            Role::FocusState => (
                &[Stores, Entities, Usecases, Clients, I18n],
                &["RequestSink"],
            ),
            Role::Other => (&[], &[]),
        };
        if forbidden_layers.contains(&target) {
            let message = format!(
                "{} must not depend on {} ({shown})",
                self.role_name(),
                target.name()
            );
            self.report(span, message);
        } else if let Some(item) = path
            .iter()
            .find(|segment| forbidden_items.contains(&segment.as_str()))
        {
            let message = format!("{} must not use {item} ({shown})", self.role_name());
            self.report(span, message);
        }
    }

    fn check_external(&mut self, path: &[String], span: Span) {
        if !self.layer.common() {
            return;
        }
        let Some((_, kind)) = PLATFORM_DEPENDENCIES
            .iter()
            .find(|(prefix, _)| starts_with_path(path, prefix))
        else {
            return;
        };
        if let Some(index) = self.exceptions.iter().position(|exception| {
            self.path == Path::new(exception.file) && starts_with_path(path, exception.target)
        }) {
            self.findings.used_exceptions.push(index);
            return;
        }
        let message = format!(
            "{} must not depend on {kind} directly ({})",
            self.layer.name(),
            path.join("::")
        );
        self.report(span, message);
    }

    fn report(&mut self, span: Span, message: String) {
        if self.in_test {
            return;
        }
        let start = span.start();
        let error = format!(
            "{}:{}:{}: {message}",
            self.path.display(),
            start.line,
            start.column + 1
        );
        if !self.findings.errors.contains(&error) {
            self.findings.errors.push(error);
        }
    }
}

fn starts_with_path(path: &[String], prefix: &str) -> bool {
    let prefix: Vec<&str> = prefix.split("::").collect();
    path.len() >= prefix.len() && path.iter().zip(&prefix).all(|(a, b)| a == b)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(files: &[(&str, &str)], exceptions: &[Exception]) -> Vec<String> {
        let sources: Vec<(PathBuf, String)> = files
            .iter()
            .map(|(path, source)| (PathBuf::from(path), source.to_string()))
            .collect();
        check_sources(&sources, exceptions).unwrap()
    }

    fn errors(path: &str, source: &str) -> Vec<String> {
        check(&[(path, source)], &[])
    }

    #[test]
    fn reports_location_and_rule() {
        assert_eq!(
            errors(
                "src/usecases/example.rs",
                "use crate::components::AppComponent;"
            ),
            [
                "src/usecases/example.rs:1:24: usecases must not depend on components (crate::components::AppComponent)"
            ]
        );
    }

    #[test]
    fn expands_aliases_groups_globs_and_relative_paths() {
        let found = errors(
            "src/usecases/redmine/example.rs",
            r#"use crate::{stores::Store, components::{self as ui, app::*}};
use super::super::super::components::Popup as P;
fn f() -> crate::components::App { todo!() }
macro_rules! m { () => { $crate::components::X } }
mod inner { use super::super::super::super::components::Y; }
"#,
        );
        assert_eq!(
            found,
            [
                "src/usecases/redmine/example.rs:1:41: usecases must not depend on components (crate::components)",
                "src/usecases/redmine/example.rs:1:58: usecases must not depend on components (crate::components::app)",
                "src/usecases/redmine/example.rs:2:38: usecases must not depend on components (crate::components::Popup)",
                "src/usecases/redmine/example.rs:3:11: usecases must not depend on components (crate::components::App)",
                "src/usecases/redmine/example.rs:4:27: usecases must not depend on components (crate::components::X)",
                "src/usecases/redmine/example.rs:5:57: usecases must not depend on components (crate::components::Y)",
            ]
        );
    }

    #[test]
    fn reports_each_forbidden_layer_direction() {
        for (path, source, rule) in [
            (
                "src/entities/a.rs",
                "use crate::stores::S;",
                "entities must not depend on stores",
            ),
            (
                "src/entities/a.rs",
                "use crate::platform::P;",
                "entities must not depend on platform",
            ),
            (
                "src/vos/a.rs",
                "use crate::entities::E;",
                "vos must not depend on entities",
            ),
            (
                "src/stores/a.rs",
                "use crate::usecases::U;",
                "stores must not depend on usecases",
            ),
            (
                "src/clients/redmine/a.rs",
                "use crate::stores::S;",
                "clients must not depend on stores",
            ),
            (
                "src/clients/a.rs",
                "use crate::usecases::U;",
                "clients must not depend on usecases",
            ),
            (
                "src/libs/a.rs",
                "use crate::stores::S;",
                "libs must not depend on stores",
            ),
            (
                "src/widgets/a.rs",
                "use crate::components::C;",
                "widgets must not depend on components",
            ),
            (
                "src/platform/a.rs",
                "use crate::widgets::W;",
                "platform must not depend on widgets",
            ),
            (
                "src/components/a.rs",
                "use crate::runner::R;",
                "components must not depend on boot",
            ),
        ] {
            let found = errors(path, source);
            assert_eq!(found.len(), 1, "{path}: {source}");
            assert!(found[0].contains(rule), "{}", found[0]);
        }
    }

    #[test]
    fn permits_dependencies_along_the_layers() {
        for (path, source) in [
            (
                "src/components/a.rs",
                "use crate::usecases::UsecaseRequest; use crate::platform::input::InputEvent; use crate::widgets::W;",
            ),
            (
                "src/usecases/a.rs",
                "use crate::stores::Dispatcher; use crate::clients::redmine::RedmineClient;",
            ),
            (
                "src/entities/a.rs",
                "use crate::vos::IssueId; use super::issue::Issue;",
            ),
            (
                "src/clients/redmine/a.rs",
                "use crate::libs::yaml; use crate::entities::Issue;",
            ),
            (
                "src/entry/native.rs",
                "use crate::components::App; use tokio::runtime::Runtime;",
            ),
            (
                "src/platform/a.rs",
                "use crossterm::event; fn f() { std::fs::read(\"x\"); }",
            ),
            (
                "src/stores/a.rs",
                "// use crate::components::App;\nconst S: &str = \"crate::components::App\";",
            ),
            (
                "src/usecases/a.rs",
                "use crate::usecases::image; fn f() { image::fail_image(); }",
            ),
        ] {
            assert_eq!(
                errors(path, source),
                Vec::<String>::new(),
                "{path}: {source}"
            );
        }
    }

    #[test]
    fn reports_platform_dependencies_of_common_layers() {
        let found = errors(
            "src/stores/a.rs",
            r#"use std::fs;
#[cfg(feature = "native")]
use ::tokio::sync::Mutex;
fn f() { reqwest::get("x"); std::process::exit(1); crossterm::terminal::size(); }
fn g() { tokio::select! { _ = web_sys::window() => {} } }
"#,
        );
        assert_eq!(
            found,
            [
                "src/stores/a.rs:1:10: stores must not depend on filesystem directly (std::fs)",
                "src/stores/a.rs:3:20: stores must not depend on Tokio directly (tokio::sync::Mutex)",
                "src/stores/a.rs:4:10: stores must not depend on HTTP implementation directly (reqwest::get)",
                "src/stores/a.rs:4:29: stores must not depend on process directly (std::process::exit)",
                "src/stores/a.rs:4:52: stores must not depend on crossterm directly (crossterm::terminal::size)",
                "src/stores/a.rs:5:10: stores must not depend on Tokio directly (tokio::select)",
                "src/stores/a.rs:5:31: stores must not depend on DOM directly (web_sys::window)",
            ]
        );
    }

    #[test]
    fn skips_test_only_code() {
        let source = r#"
#[cfg(test)]
mod tests { use crate::components::App; }
#[tokio::test]
async fn standalone() { tokio::spawn(async {}); }
#[cfg(all(test, feature = "native"))]
fn helper() -> crate::components::App { todo!() }
#[cfg(feature = "container-tests")]
use crate::stores::S;
#[cfg(any(test, feature = "web-demo"))]
use crate::components::Demo;
"#;
        assert_eq!(
            errors("src/clients/a.rs", source),
            [
                "src/clients/a.rs:11:24: clients must not depend on components (crate::components::Demo)"
            ]
        );
    }

    #[test]
    fn skips_files_of_test_modules_declared_with_cfg_test() {
        let violation = "use crate::components::App;";
        let found = check(
            &[
                (
                    "src/stores/mod.rs",
                    "#[cfg(test)] mod store_tests; mod store;",
                ),
                ("src/stores/store_tests.rs", violation),
                ("src/stores/store.rs", violation),
                (
                    "src/clients/redmine/default.rs",
                    "#[cfg(test)] #[path = \"default_tests/mod.rs\"] mod tests;",
                ),
                ("src/clients/redmine/default_tests/get_issue.rs", violation),
            ],
            &[],
        );
        assert_eq!(
            found,
            [
                "src/stores/store.rs:1:24: stores must not depend on components (crate::components::App)"
            ]
        );
    }

    #[test]
    fn limits_exceptions_to_the_listed_file_and_path() {
        const EXCEPTIONS: &[Exception] = &[Exception {
            file: "src/stores/terminal_image.rs",
            target: "ratatui_image",
        }];
        let found = check(
            &[
                (
                    "src/stores/terminal_image.rs",
                    "use ratatui_image::Image; use tokio::fs;",
                ),
                ("src/stores/other.rs", "use ratatui_image::Image;"),
            ],
            EXCEPTIONS,
        );
        assert_eq!(
            found,
            [
                "src/stores/terminal_image.rs:1:38: stores must not depend on Tokio directly (tokio::fs)",
                "src/stores/other.rs:1:20: stores must not depend on native-only image crate directly (ratatui_image::Image)",
            ]
        );
    }

    #[test]
    fn reports_unused_exceptions() {
        const EXCEPTIONS: &[Exception] = &[Exception {
            file: "src/stores/terminal_image.rs",
            target: "image",
        }];
        assert_eq!(
            check(&[("src/stores/terminal_image.rs", "")], EXCEPTIONS),
            ["src/stores/terminal_image.rs: unused exception for image"]
        );
    }

    #[test]
    fn keeps_dispatch_and_requests_out_of_widgets() {
        let found = errors(
            "src/components/issue/widget.rs",
            r#"use crate::stores::{Dispatcher, PreparedImage};
use crate::components::RequestSink;
use crate::platform::input::InputEvent;
fn f(d: &mut D) { d.dispatch(action); }
"#,
        );
        assert_eq!(
            found,
            [
                "src/components/issue/widget.rs:1:21: Widget must not use Dispatcher (crate::stores::Dispatcher)",
                "src/components/issue/widget.rs:2:24: Widget must not use RequestSink (crate::components::RequestSink)",
                "src/components/issue/widget.rs:3:29: Widget must not depend on platform (crate::platform::input::InputEvent)",
                "src/components/issue/widget.rs:4:21: Widget must not dispatch actions",
            ]
        );
    }

    #[test]
    fn keeps_store_entities_strings_and_widgets_out_of_focus_states() {
        let found = errors(
            "src/components/issue/focus_state.rs",
            r#"use crate::stores::Store;
use crate::entities::Issue;
use crate::i18n::tr;
fn f() { let _ = HeaderWidget { lines: 1 }; let _ = super::widget::BodyWidget::new(); }
"#,
        );
        assert_eq!(
            found,
            [
                "src/components/issue/focus_state.rs:1:20: FocusState must not depend on stores (crate::stores::Store)",
                "src/components/issue/focus_state.rs:2:22: FocusState must not depend on entities (crate::entities::Issue)",
                "src/components/issue/focus_state.rs:3:18: FocusState must not depend on i18n (crate::i18n::tr)",
                "src/components/issue/focus_state.rs:4:18: FocusState must not create widgets",
                "src/components/issue/focus_state.rs:4:53: FocusState must not create widgets",
            ]
        );
    }

    #[test]
    fn permits_layout_constants_and_input_in_focus_states() {
        let source = r#"use crate::platform::input::{InputEvent, KeyCode};
use super::widget::PropertyWidget;
use crate::vos::IssueId;
fn f(width: u16) -> u16 { PropertyWidget::right_column_x(width) + PropertyWidget::VALUE_X }
"#;
        assert_eq!(
            errors("src/components/issue/focus_state.rs", source),
            Vec::<String>::new()
        );
    }
}
