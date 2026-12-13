//! `src/`の層の依存方向と、Widget・FocusStateの責務を構文から検査する。

use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
};

use proc_macro2::{Span, TokenStream, TokenTree};
use syn::{
    Attribute, Expr, ImplItem, Item, Meta, Stmt, Token, TraitItem, UseTree,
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

    fn domain(self) -> bool {
        matches!(self, Entities | Vos)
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
    ("std::os::unix::fs", "filesystem"),
    ("std::os::windows::fs", "filesystem"),
    ("std::os::wasi::fs", "filesystem"),
    ("directories", "filesystem"),
    ("std::process", "process"),
    ("ratatui_image", "native-only image crate"),
    ("image", "native-only image crate"),
];

/// `std::path::Path`と`PathBuf`のうち、filesystemを読む関連関数。
const FILESYSTEM_PATH_FUNCTIONS: &[&str] = &[
    "exists",
    "try_exists",
    "is_file",
    "is_dir",
    "is_symlink",
    "metadata",
    "symlink_metadata",
    "canonicalize",
    "read_dir",
    "read_link",
];

/// domain層がUIとして依存してはいけない外部のpath。
const UI_DEPENDENCIES: &[&str] = &["ratatui"];

/// 共通層がtraitを介さずに使ってはいけないclientsの実装と、その分類。再exportした名前も並べる。
const CLIENT_IMPLEMENTATIONS: &[(&str, &str)] = &[
    ("crate::clients::redmine::default", "HTTP implementation"),
    (
        "crate::clients::redmine::DefaultRedmineClient",
        "HTTP implementation",
    ),
    ("crate::clients::local_file::native", "filesystem"),
    ("crate::clients::redmine::demo", "client implementation"),
    ("crate::clients::local_file::demo", "client implementation"),
];

/// これらのtraitを実装した型をWidgetとみなす。
const WIDGET_TRAITS: &[&str] = &["Widget", "StatefulWidget", "WidgetRef", "StatefulWidgetRef"];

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
    let test_file = |path: &Path| {
        test_modules
            .iter()
            .any(|module| module_location(path).starts_with(module))
    };

    let mut widgets = WidgetCollector::default();
    for (path, file) in &files {
        if !test_file(path) && !test_only(&file.attrs) {
            widgets.visit_file(file);
        }
    }
    let widgets = widgets.finish();

    let mut errors = Vec::new();
    let mut used_exceptions = HashSet::new();
    for (path, file) in &files {
        let findings = inspect(path, file, test_file(path), exceptions, &widgets);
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

fn item_attrs(item: &Item) -> &[Attribute] {
    match item {
        Item::Const(item) => &item.attrs,
        Item::Enum(item) => &item.attrs,
        Item::ExternCrate(item) => &item.attrs,
        Item::Fn(item) => &item.attrs,
        Item::ForeignMod(item) => &item.attrs,
        Item::Impl(item) => &item.attrs,
        Item::Macro(item) => &item.attrs,
        Item::Mod(item) => &item.attrs,
        Item::Static(item) => &item.attrs,
        Item::Struct(item) => &item.attrs,
        Item::Trait(item) => &item.attrs,
        Item::TraitAlias(item) => &item.attrs,
        Item::Type(item) => &item.attrs,
        Item::Union(item) => &item.attrs,
        Item::Use(item) => &item.attrs,
        _ => &[],
    }
}

fn impl_item_attrs(item: &ImplItem) -> &[Attribute] {
    match item {
        ImplItem::Const(item) => &item.attrs,
        ImplItem::Fn(item) => &item.attrs,
        ImplItem::Type(item) => &item.attrs,
        ImplItem::Macro(item) => &item.attrs,
        _ => &[],
    }
}

fn trait_item_attrs(item: &TraitItem) -> &[Attribute] {
    match item {
        TraitItem::Const(item) => &item.attrs,
        TraitItem::Fn(item) => &item.attrs,
        TraitItem::Type(item) => &item.attrs,
        TraitItem::Macro(item) => &item.attrs,
        _ => &[],
    }
}

fn expr_attrs(expr: &Expr) -> &[Attribute] {
    match expr {
        Expr::Array(expr) => &expr.attrs,
        Expr::Assign(expr) => &expr.attrs,
        Expr::Async(expr) => &expr.attrs,
        Expr::Await(expr) => &expr.attrs,
        Expr::Binary(expr) => &expr.attrs,
        Expr::Block(expr) => &expr.attrs,
        Expr::Break(expr) => &expr.attrs,
        Expr::Call(expr) => &expr.attrs,
        Expr::Cast(expr) => &expr.attrs,
        Expr::Closure(expr) => &expr.attrs,
        Expr::Const(expr) => &expr.attrs,
        Expr::Continue(expr) => &expr.attrs,
        Expr::Field(expr) => &expr.attrs,
        Expr::ForLoop(expr) => &expr.attrs,
        Expr::Group(expr) => &expr.attrs,
        Expr::If(expr) => &expr.attrs,
        Expr::Index(expr) => &expr.attrs,
        Expr::Infer(expr) => &expr.attrs,
        Expr::Let(expr) => &expr.attrs,
        Expr::Lit(expr) => &expr.attrs,
        Expr::Loop(expr) => &expr.attrs,
        Expr::Macro(expr) => &expr.attrs,
        Expr::Match(expr) => &expr.attrs,
        Expr::MethodCall(expr) => &expr.attrs,
        Expr::Paren(expr) => &expr.attrs,
        Expr::Path(expr) => &expr.attrs,
        Expr::Range(expr) => &expr.attrs,
        Expr::Reference(expr) => &expr.attrs,
        Expr::Repeat(expr) => &expr.attrs,
        Expr::Return(expr) => &expr.attrs,
        Expr::Struct(expr) => &expr.attrs,
        Expr::Try(expr) => &expr.attrs,
        Expr::TryBlock(expr) => &expr.attrs,
        Expr::Tuple(expr) => &expr.attrs,
        Expr::Unary(expr) => &expr.attrs,
        Expr::Unsafe(expr) => &expr.attrs,
        Expr::While(expr) => &expr.attrs,
        Expr::Yield(expr) => &expr.attrs,
        _ => &[],
    }
}

/// 参照を外した型の、pathの最後の名前。
fn type_name(ty: &syn::Type) -> Option<String> {
    match ty {
        syn::Type::Reference(reference) => type_name(&reference.elem),
        syn::Type::Paren(paren) => type_name(&paren.elem),
        syn::Type::Group(group) => type_name(&group.elem),
        syn::Type::Path(path) => path.path.segments.last().map(|s| s.ident.to_string()),
        _ => None,
    }
}

/// Widgetを実装した型の名前と、それを作る関連関数の名前。
#[derive(Default)]
struct WidgetTypes(HashMap<String, HashSet<String>>);

impl WidgetTypes {
    fn contains(&self, name: &str) -> bool {
        self.0.contains_key(name)
    }

    fn constructs(&self, type_name: &str, function: &str) -> bool {
        self.0
            .get(type_name)
            .is_some_and(|functions| function == "default" || functions.contains(function))
    }
}

/// Widgetを実装した型と、receiverを取らずに`Self`かその型を返す関連関数を集める。
#[derive(Default)]
struct WidgetCollector {
    widgets: HashSet<String>,
    constructors: HashMap<String, HashSet<String>>,
}

impl WidgetCollector {
    fn finish(mut self) -> WidgetTypes {
        WidgetTypes(
            self.widgets
                .into_iter()
                .map(|name| {
                    let functions = self.constructors.remove(&name).unwrap_or_default();
                    (name, functions)
                })
                .collect(),
        )
    }
}

impl Visit<'_> for WidgetCollector {
    fn visit_item(&mut self, item: &Item) {
        if !test_only(item_attrs(item)) {
            visit::visit_item(self, item);
        }
    }

    fn visit_item_impl(&mut self, item: &syn::ItemImpl) {
        let Some(name) = type_name(&item.self_ty) else {
            return;
        };
        if item.trait_.as_ref().is_some_and(|(_, path, _)| {
            path.segments
                .last()
                .is_some_and(|last| WIDGET_TRAITS.iter().any(|t| last.ident == t))
        }) {
            self.widgets.insert(name.clone());
        }
        for member in &item.items {
            if let ImplItem::Fn(function) = member
                && function.sig.receiver().is_none()
                && !test_only(&function.attrs)
                && returns_type(&function.sig.output, &name)
            {
                self.constructors
                    .entry(name.clone())
                    .or_default()
                    .insert(function.sig.ident.to_string());
            }
        }
    }
}

/// 戻り値の型に`Self`か`name`が現れるかどうか。`Option<Self>`のように内側に現れる場合も含む。
fn returns_type(output: &syn::ReturnType, name: &str) -> bool {
    struct Finder<'a> {
        name: &'a str,
        found: bool,
    }
    impl Visit<'_> for Finder<'_> {
        fn visit_ident(&mut self, ident: &proc_macro2::Ident) {
            self.found |= ident == "Self" || ident == self.name;
        }
    }
    let mut finder = Finder { name, found: false };
    finder.visit_return_type(output);
    finder.found
}

#[derive(Default)]
struct Findings {
    errors: Vec<String>,
    used_exceptions: Vec<usize>,
}

enum Verdict {
    Allowed,
    Excepted(usize),
    Forbidden(String),
}

struct Expanded {
    path: Vec<String>,
    /// 先頭の名前が`use`の別名だったときの、その別名が指すpath。
    alias_target: Option<Vec<String>>,
    /// `crate`からのpathか、外部crateからのpathだと分かったかどうか。
    known: bool,
}

struct Checker<'a> {
    path: &'a Path,
    layer: Layer,
    role: Role,
    exceptions: &'a [Exception],
    widgets: &'a WidgetTypes,
    module: Vec<String>,
    /// `use`と`extern crate`で付けた名前と、それが指すpath。ファイル内のscopeは区別しない。
    aliases: HashMap<String, Vec<String>>,
    globs: Vec<Vec<String>>,
    child_modules: HashSet<String>,
    in_test: bool,
    /// 1回目の走査で`use`を集めているあいだは報告しない。
    collecting: bool,
    findings: Findings,
}

fn file_layer(path: &Path) -> Option<Layer> {
    let first = path.strip_prefix(SOURCE_ROOT).ok()?.iter().next()?;
    Layer::of_module(Path::new(first).file_stem()?.to_str()?)
}

fn inspect(
    path: &Path,
    file: &syn::File,
    test_file: bool,
    exceptions: &[Exception],
    widgets: &WidgetTypes,
) -> Findings {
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
    let mut modules = ModuleCollector::default();
    modules.visit_file(file);
    let mut checker = Checker {
        path,
        layer,
        role: Role::of(path),
        exceptions,
        widgets,
        module,
        aliases: HashMap::new(),
        globs: Vec::new(),
        child_modules: modules.0,
        in_test: test_file || test_only(&file.attrs),
        collecting: true,
        findings: Findings::default(),
    };
    // `use`は使う場所より後に書けるので、別名を集めてから検査する。
    checker.visit_file(file);
    checker.collecting = false;
    checker.visit_file(file);
    checker.findings
}

#[derive(Default)]
struct ModuleCollector(HashSet<String>);

impl Visit<'_> for ModuleCollector {
    fn visit_item_mod(&mut self, module: &syn::ItemMod) {
        self.0.insert(module.ident.to_string());
        visit::visit_item_mod(self, module);
    }
}

impl Visit<'_> for Checker<'_> {
    fn visit_item(&mut self, item: &Item) {
        self.unless_test(item_attrs(item), |checker| visit::visit_item(checker, item));
    }

    fn visit_impl_item(&mut self, item: &ImplItem) {
        self.unless_test(impl_item_attrs(item), |checker| {
            visit::visit_impl_item(checker, item)
        });
    }

    fn visit_trait_item(&mut self, item: &TraitItem) {
        self.unless_test(trait_item_attrs(item), |checker| {
            visit::visit_trait_item(checker, item)
        });
    }

    fn visit_stmt(&mut self, stmt: &Stmt) {
        let attrs: &[Attribute] = match stmt {
            Stmt::Local(local) => &local.attrs,
            Stmt::Macro(mac) => &mac.attrs,
            _ => &[],
        };
        self.unless_test(attrs, |checker| visit::visit_stmt(checker, stmt));
    }

    fn visit_expr(&mut self, expr: &Expr) {
        self.unless_test(expr_attrs(expr), |checker| visit::visit_expr(checker, expr));
    }

    fn visit_field(&mut self, field: &syn::Field) {
        self.unless_test(&field.attrs, |checker| visit::visit_field(checker, field));
    }

    fn visit_variant(&mut self, variant: &syn::Variant) {
        self.unless_test(&variant.attrs, |checker| {
            visit::visit_variant(checker, variant)
        });
    }

    fn visit_arm(&mut self, arm: &syn::Arm) {
        self.unless_test(&arm.attrs, |checker| visit::visit_arm(checker, arm));
    }

    fn visit_field_value(&mut self, field: &syn::FieldValue) {
        self.unless_test(&field.attrs, |checker| {
            visit::visit_field_value(checker, field)
        });
    }

    fn visit_item_mod(&mut self, module: &syn::ItemMod) {
        self.module.push(module.ident.to_string());
        visit::visit_item_mod(self, module);
        self.module.pop();
    }

    fn visit_item_use(&mut self, item: &syn::ItemUse) {
        if self.collecting {
            self.collect_use_tree(&item.tree, Vec::new());
        } else {
            self.visit_use_tree_with(&item.tree, Vec::new());
        }
    }

    fn visit_item_extern_crate(&mut self, item: &syn::ItemExternCrate) {
        let name = vec![item.ident.to_string()];
        if !self.collecting {
            self.check_use(&name, item.ident.span());
        } else if let Some((_, rename)) = &item.rename {
            self.collect_alias(rename.to_string(), name);
        }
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

    fn visit_expr_path(&mut self, expr: &syn::ExprPath) {
        visit::visit_expr_path(self, expr);
        let last = expr.path.segments.last();
        if self.role != Role::Other
            && (expr.qself.is_some() || expr.path.segments.len() > 1)
            && let Some(last) = last
            && last.ident == "dispatch"
        {
            let message = format!("{} must not dispatch actions", self.role_name());
            self.report(last.ident.span(), message);
        }
        if self.role == Role::FocusState && self.creates_widget(expr) {
            self.report(expr.span(), "FocusState must not create widgets".into());
        }
    }

    fn visit_expr_struct(&mut self, expr: &syn::ExprStruct) {
        if self.role == Role::FocusState
            && self
                .expanded_names(&expr.path)
                .last()
                .is_some_and(|name| self.widgets.contains(name))
        {
            self.report(
                expr.path.span(),
                "FocusState must not create widgets".into(),
            );
        }
        visit::visit_expr_struct(self, expr);
    }
}

fn path_names(path: &syn::Path) -> Vec<String> {
    path.segments
        .iter()
        .map(|segment| segment.ident.to_string())
        .collect()
}

impl Checker<'_> {
    fn role_name(&self) -> &'static str {
        match self.role {
            Role::Widget => "Widget",
            Role::FocusState => "FocusState",
            Role::Other => self.layer.name(),
        }
    }

    fn unless_test(&mut self, attrs: &[Attribute], visit: impl FnOnce(&mut Self)) {
        let previous = self.in_test;
        self.in_test |= test_only(attrs);
        if !self.in_test {
            visit(self);
        }
        self.in_test = previous;
    }

    /// 別名を展開したpathの名前の並び。展開できなければ書いたとおりの並び。
    fn expanded_names(&self, path: &syn::Path) -> Vec<String> {
        let names = path_names(path);
        if names.is_empty() {
            names
        } else {
            self.expand(&names).path
        }
    }

    /// 式に書いたpathが、Widgetの関連関数による生成か、tuple structとしてのWidgetの生成かどうか。
    fn creates_widget(&self, expr: &syn::ExprPath) -> bool {
        let names = self.expanded_names(&expr.path);
        let Some(last) = names.last() else {
            return false;
        };
        let owner = match &expr.qself {
            Some(qself) => type_name(&qself.ty).map(|name| {
                self.expand(std::slice::from_ref(&name))
                    .path
                    .last()
                    .cloned()
                    .unwrap_or(name)
            }),
            None => names.iter().rev().nth(1).cloned(),
        };
        self.widgets.contains(last)
            || owner.is_some_and(|owner| self.widgets.constructs(&owner, last))
    }

    fn collect_use_tree(&mut self, tree: &UseTree, mut prefix: Vec<String>) {
        match tree {
            UseTree::Path(path) => {
                prefix.push(path.ident.to_string());
                self.collect_use_tree(&path.tree, prefix);
            }
            UseTree::Name(name) => {
                if name.ident != "self" {
                    prefix.push(name.ident.to_string());
                }
                if let Some(last) = prefix.last().cloned() {
                    self.collect_alias(last, prefix);
                }
            }
            UseTree::Rename(rename) => {
                if rename.ident != "self" {
                    prefix.push(rename.ident.to_string());
                }
                self.collect_alias(rename.rename.to_string(), prefix);
            }
            UseTree::Glob(_) => {
                let glob = self.locate(&prefix);
                self.globs.push(glob);
            }
            UseTree::Group(group) => {
                for tree in &group.items {
                    self.collect_use_tree(tree, prefix.clone());
                }
            }
        }
    }

    fn collect_alias(&mut self, name: String, segments: Vec<String>) {
        if segments.is_empty() || self.in_test {
            return;
        }
        let target = self.locate(&segments);
        if target != [name.as_str()] {
            self.aliases.insert(name, target);
        }
    }

    /// `crate`、`super`、`self`と子moduleで始まるpathを、今いるmoduleから`crate`からのpathにする。
    fn locate(&self, segments: &[String]) -> Vec<String> {
        if let Some(path) = self.resolve_relative(segments) {
            path
        } else if segments
            .first()
            .is_some_and(|first| self.child_modules.contains(first))
        {
            let mut path = self.module.clone();
            path.extend_from_slice(segments);
            path
        } else {
            segments.to_vec()
        }
    }

    /// 先頭の別名を、別名でなくなるまで置き換えてから`locate`する。
    fn expand(&self, segments: &[String]) -> Expanded {
        let rest = segments.len().saturating_sub(1);
        let mut path = segments.to_vec();
        let mut aliased = false;
        // 別名どうしが循環していても止まるよう、置き換えの回数を限る。
        for _ in 0..8 {
            match path.first().and_then(|first| self.aliases.get(first)) {
                Some(target) if !matches!(path[0].as_str(), "crate" | "self" | "super") => {
                    path = target.iter().chain(&path[1..]).cloned().collect();
                    aliased = true;
                }
                _ => break,
            }
        }
        let known = aliased
            || path.first().is_some_and(|first| {
                matches!(first.as_str(), "crate" | "$crate" | "self" | "super")
                    || self.child_modules.contains(first)
            });
        let path = self.locate(&path);
        let alias_target = aliased.then(|| path[..path.len() - rest].to_vec());
        Expanded {
            path,
            alias_target,
            known,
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
        if segments.is_empty() {
            return;
        }
        let expanded = self.expand(segments);
        if !self.alias_already_reported(&expanded) {
            self.apply(&expanded.path, span);
        }
    }

    /// 別名が指すpath自体が規則に反するなら、`use`の側で報告済みなので使う場所では報告しない。
    fn alias_already_reported(&self, expanded: &Expanded) -> bool {
        expanded
            .alias_target
            .as_ref()
            .is_some_and(|target| !matches!(self.verdict(target), Verdict::Allowed))
    }

    /// 式や型に書いたpath。
    fn check_written(&mut self, segments: &[String], span: Span) {
        if segments.is_empty() {
            return;
        }
        let expanded = self.expand(segments);
        if expanded.known {
            if !self.alias_already_reported(&expanded) {
                self.apply(&expanded.path, span);
            }
            return;
        }
        // 1語だけのpathは変数などと区別できないので、WidgetとFocusStateで禁じた名前だけを見る。
        if segments.len() == 1 {
            if let Some(message) = self.forbidden_item(segments) {
                self.report(span, message);
            }
            return;
        }
        if self.apply(segments, span) {
            return;
        }
        for glob in self.globs.clone() {
            let glob = self.expand(&glob).path;
            if matches!(self.verdict(&glob), Verdict::Allowed) {
                let path: Vec<String> = glob.iter().chain(segments).cloned().collect();
                if self.apply(&path, span) {
                    return;
                }
            }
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

    /// 規則に反していれば報告し、例外に当たれば記録する。どちらかなら`true`を返す。
    fn apply(&mut self, path: &[String], span: Span) -> bool {
        match self.verdict(path) {
            Verdict::Allowed => false,
            Verdict::Excepted(index) => {
                if !self.collecting {
                    self.findings.used_exceptions.push(index);
                }
                true
            }
            Verdict::Forbidden(message) => {
                self.report(span, message);
                true
            }
        }
    }

    fn verdict(&self, path: &[String]) -> Verdict {
        let verdict = if path.first().is_some_and(|first| first == "crate") {
            self.internal_verdict(path)
        } else {
            self.external_verdict(path)
        };
        match verdict {
            Verdict::Allowed => self
                .forbidden_item(path)
                .map_or(Verdict::Allowed, Verdict::Forbidden),
            verdict => verdict,
        }
    }

    fn internal_verdict(&self, path: &[String]) -> Verdict {
        let Some(target) = path.get(1).and_then(|name| Layer::of_module(name)) else {
            return Verdict::Allowed;
        };
        let shown = path.join("::");
        if target != self.layer
            && self
                .layer
                .allowed()
                .is_some_and(|allowed| !allowed.contains(&target))
        {
            return Verdict::Forbidden(format!(
                "{} must not depend on {} ({shown})",
                self.layer.name(),
                target.name()
            ));
        }
        let forbidden_layers: &[Layer] = match self.role {
            Role::Widget => &[Platform, Usecases],
            Role::FocusState => &[Stores, Entities, Usecases, Clients, I18n],
            Role::Other => &[],
        };
        if forbidden_layers.contains(&target) {
            return Verdict::Forbidden(format!(
                "{} must not depend on {} ({shown})",
                self.role_name(),
                target.name()
            ));
        }
        if self.layer.common()
            && let Some((_, kind)) = CLIENT_IMPLEMENTATIONS
                .iter()
                .find(|(prefix, _)| starts_with_path(path, prefix))
        {
            return Verdict::Forbidden(format!(
                "{} must not depend on {kind} directly ({shown})",
                self.layer.name()
            ));
        }
        Verdict::Allowed
    }

    fn external_verdict(&self, path: &[String]) -> Verdict {
        let kind = if !self.layer.common() {
            None
        } else if let Some((_, kind)) = PLATFORM_DEPENDENCIES
            .iter()
            .find(|(prefix, _)| starts_with_path(path, prefix))
        {
            Some(*kind)
        } else if matches!(
            path,
            [std, path_module, ty, function, ..]
                if std == "std"
                    && path_module == "path"
                    && (ty == "Path" || ty == "PathBuf")
                    && FILESYSTEM_PATH_FUNCTIONS.contains(&function.as_str())
        ) {
            Some("filesystem")
        } else if self.layer.domain()
            && UI_DEPENDENCIES
                .iter()
                .any(|prefix| starts_with_path(path, prefix))
        {
            Some("UI")
        } else {
            None
        };
        let Some(kind) = kind else {
            return Verdict::Allowed;
        };
        if let Some(index) = self.exceptions.iter().position(|exception| {
            self.path == Path::new(exception.file) && starts_with_path(path, exception.target)
        }) {
            return Verdict::Excepted(index);
        }
        Verdict::Forbidden(format!(
            "{} must not depend on {kind} directly ({})",
            self.layer.name(),
            path.join("::")
        ))
    }

    /// WidgetとFocusStateで禁じた型の名前を含むか。名前だけで判定するのでglobの先でも見つかる。
    fn forbidden_item(&self, path: &[String]) -> Option<String> {
        let forbidden_items: &[&str] = match self.role {
            Role::Widget => &["Dispatcher", "RequestSink"],
            Role::FocusState => &["RequestSink"],
            Role::Other => &[],
        };
        path.iter()
            .find(|segment| forbidden_items.contains(&segment.as_str()))
            .map(|item| {
                format!(
                    "{} must not use {item} ({})",
                    self.role_name(),
                    path.join("::")
                )
            })
    }

    fn report(&mut self, span: Span, message: String) {
        if self.in_test || self.collecting {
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
        let found = check(
            &[
                (
                    "src/components/issue/widget.rs",
                    r#"pub struct HeaderWidget { lines: u16 }
impl Widget for HeaderWidget { fn render(self, area: Rect, buf: &mut Buffer) {} }
pub struct BodyWidget;
impl BodyWidget { pub fn new() -> Self { Self } }
impl<'a> Widget for &'a BodyWidget { fn render(self, area: Rect, buf: &mut Buffer) {} }
"#,
                ),
                (
                    "src/components/issue/focus_state.rs",
                    r#"use crate::stores::Store;
use crate::entities::Issue;
use crate::i18n::tr;
fn f() { let _ = HeaderWidget { lines: 1 }; let _ = super::widget::BodyWidget::new(); }
"#,
                ),
            ],
            &[],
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

    #[test]
    fn reports_ui_dependencies_of_domain_layers() {
        assert_eq!(
            check(
                &[
                    ("src/entities/a.rs", "use ratatui::widgets::Widget;"),
                    ("src/vos/a.rs", "fn f(area: ratatui::layout::Rect) {}"),
                    ("src/stores/a.rs", "use ratatui::style::Color;"),
                ],
                &[]
            ),
            [
                "src/entities/a.rs:1:23: entities must not depend on UI directly (ratatui::widgets::Widget)",
                "src/vos/a.rs:1:12: vos must not depend on UI directly (ratatui::layout::Rect)",
            ]
        );
    }

    #[test]
    fn follows_crate_std_and_extern_crate_aliases() {
        let found = check(
            &[
                (
                    "src/clients/a.rs",
                    "use crate as app; use app::stores::Store;",
                ),
                (
                    "src/usecases/a.rs",
                    "use crate as app; fn f() -> app::components::App { todo!() }",
                ),
                (
                    "src/entities/a.rs",
                    "use std as s; fn f() { s::process::exit(1); }",
                ),
                (
                    "src/stores/a.rs",
                    "extern crate tokio as rt; fn f() { rt::spawn(async {}); }",
                ),
            ],
            &[],
        );
        assert_eq!(
            found,
            [
                "src/clients/a.rs:1:36: clients must not depend on stores (crate::stores::Store)",
                "src/usecases/a.rs:1:29: usecases must not depend on components (crate::components::App)",
                "src/entities/a.rs:1:24: entities must not depend on process directly (std::process::exit)",
                "src/stores/a.rs:1:14: stores must not depend on Tokio directly (tokio)",
            ]
        );
    }

    #[test]
    fn reports_a_forbidden_alias_once_where_it_is_imported() {
        assert_eq!(
            errors(
                "src/usecases/a.rs",
                "use crate::components as ui; fn f() -> ui::App { ui::App::new() }"
            ),
            ["src/usecases/a.rs:1:12: usecases must not depend on components (crate::components)"]
        );
    }

    #[test]
    fn expands_paths_through_crate_and_external_globs() {
        let found = check(
            &[
                (
                    "src/usecases/a.rs",
                    "use crate::*; fn f() -> components::App { todo!() }",
                ),
                (
                    "src/stores/a.rs",
                    "use std::*; fn f() { let _ = fs::read(\"x\"); }",
                ),
            ],
            &[],
        );
        assert_eq!(
            found,
            [
                "src/usecases/a.rs:1:25: usecases must not depend on components (crate::components::App)",
                "src/stores/a.rs:1:30: stores must not depend on filesystem directly (std::fs::read)",
            ]
        );
    }

    #[test]
    fn reports_client_implementations_in_common_layers() {
        let found = check(
            &[
                (
                    "src/usecases/a.rs",
                    "fn f() { crate::clients::redmine::default::DefaultRedmineClient::new(\"x\", \"y\"); }",
                ),
                (
                    "src/usecases/c.rs",
                    "use crate::clients::redmine::DefaultRedmineClient;",
                ),
                (
                    "src/components/issue/widget.rs",
                    "fn f() { crate::clients::local_file::native::NativeTempDir::create(); }",
                ),
                (
                    "src/usecases/b.rs",
                    "use crate::clients::redmine::demo::DemoRedmineClient;",
                ),
                (
                    "src/entry/native.rs",
                    "use crate::clients::redmine::DefaultRedmineClient;",
                ),
            ],
            &[],
        );
        assert_eq!(
            found,
            [
                "src/usecases/a.rs:1:10: usecases must not depend on HTTP implementation directly (crate::clients::redmine::default::DefaultRedmineClient::new)",
                "src/usecases/c.rs:1:30: usecases must not depend on HTTP implementation directly (crate::clients::redmine::DefaultRedmineClient)",
                "src/components/issue/widget.rs:1:10: components must not depend on filesystem directly (crate::clients::local_file::native::NativeTempDir::create)",
                "src/usecases/b.rs:1:36: usecases must not depend on client implementation directly (crate::clients::redmine::demo::DemoRedmineClient)",
            ]
        );
    }

    #[test]
    fn keeps_dispatch_out_of_widgets_behind_globs_and_associated_calls() {
        let found = errors(
            "src/components/issue/widget.rs",
            r#"use crate::stores::*;
use crate::components::*;
fn f(d: &mut Dispatcher, s: &mut RequestSink, a: Action) { Dispatcher::dispatch(d, a); }
"#,
        );
        assert_eq!(
            found,
            [
                "src/components/issue/widget.rs:3:14: Widget must not use Dispatcher (Dispatcher)",
                "src/components/issue/widget.rs:3:34: Widget must not use RequestSink (RequestSink)",
                "src/components/issue/widget.rs:3:60: Widget must not use Dispatcher (Dispatcher::dispatch)",
                "src/components/issue/widget.rs:3:72: Widget must not dispatch actions",
            ]
        );
    }

    #[test]
    fn reports_filesystem_queries_through_path_types() {
        let found = errors(
            "src/components/issue/focus_state.rs",
            r#"use std::path::PathBuf;
fn f(p: &std::path::Path, q: &PathBuf) { std::path::Path::exists(p); PathBuf::metadata(q); }
fn g(p: &std::path::Path) -> &std::path::Path { std::path::Path::new("x") }
use std::os::unix::fs::PermissionsExt;
"#,
        );
        assert_eq!(
            found,
            [
                "src/components/issue/focus_state.rs:2:42: components must not depend on filesystem directly (std::path::Path::exists)",
                "src/components/issue/focus_state.rs:2:70: components must not depend on filesystem directly (std::path::PathBuf::metadata)",
                "src/components/issue/focus_state.rs:4:24: components must not depend on filesystem directly (std::os::unix::fs::PermissionsExt)",
            ]
        );
    }

    #[test]
    fn skips_test_only_members_fields_and_statements() {
        let source = r#"
struct A {
    #[cfg(test)]
    field: crate::components::App,
}
enum E {
    #[cfg(test)]
    Variant(crate::components::App),
}
impl A {
    #[cfg(test)]
    fn helper() -> crate::components::App { todo!() }
}
trait T {
    #[cfg(test)]
    fn sample() -> crate::components::App;
}
fn f(x: u8) {
    #[cfg(test)]
    let _x: crate::components::App = todo!();
    #[cfg(test)]
    crate::components::App::new();
    match x {
        #[cfg(test)]
        0 => crate::components::App::new(),
        _ => {}
    }
}
"#;
        assert_eq!(errors("src/usecases/a.rs", source), Vec::<String>::new());
    }

    #[test]
    fn reports_widgets_created_in_focus_states_by_what_implements_widget() {
        let found = check(
            &[
                (
                    "src/widgets/gutter.rs",
                    r#"pub struct Gutter;
impl Gutter { pub fn line() -> Self { Gutter } pub fn width() -> u16 { 2 } }
impl Widget for Gutter { fn render(self, area: Rect, buf: &mut Buffer) {} }
"#,
                ),
                (
                    "src/components/issue/widget.rs",
                    r#"#[derive(Default)]
pub struct SectionHeader;
impl Widget for SectionHeader { fn render(self, area: Rect, buf: &mut Buffer) {} }
pub struct NewIssueBody<'a>(&'a str);
impl<'a> NewIssueBody<'a> { pub fn new(text: &'a str) -> NewIssueBody<'a> { NewIssueBody(text) } }
impl<'a> StatefulWidget for NewIssueBody<'a> { type State = (); }
"#,
                ),
                (
                    "src/components/issue/focus_state.rs",
                    r#"use crate::widgets::gutter::Gutter as G;
use super::widget::{NewIssueBody, SectionHeader};
fn f() -> u16 { let _ = G::line(); let _ = SectionHeader::default(); G::width() }
fn g() { let _ = <NewIssueBody>::new("x"); let _ = NewIssueBody("x"); }
"#,
                ),
            ],
            &[],
        );
        assert_eq!(
            found,
            [
                "src/components/issue/focus_state.rs:3:25: FocusState must not create widgets",
                "src/components/issue/focus_state.rs:3:44: FocusState must not create widgets",
                "src/components/issue/focus_state.rs:4:18: FocusState must not create widgets",
                "src/components/issue/focus_state.rs:4:52: FocusState must not create widgets",
            ]
        );
    }
}
