//! `docs/` の設計文書について、同名のMarkdownとHTMLの対応、ローカルリンク、共通CSSの使い方を検査する。

use std::collections::BTreeSet;
use std::fs;
use std::path::{Component, Path, PathBuf};

use html5ever::tendril::TendrilSink;
use html5ever::tree_builder::TreeBuilderOpts;
use html5ever::{ParseOpts, QualName, local_name, ns};
use markup5ever_rcdom::{Handle, NodeData, RcDom};
use percent_encoding::percent_decode_str;
use pulldown_cmark::{Event, LinkType, Options, Parser, Tag, TagEnd};
use walkdir::WalkDir;

const DOCS_DIR: &str = "docs";
const ASSETS_DIR: &str = "docs/assets";
const STYLESHEET: &str = "docs/assets/doc.css";

#[derive(Debug, PartialEq)]
struct Heading {
    level: usize,
    text: String,
}

struct MarkdownPage {
    headings: Vec<Heading>,
    links: Vec<String>,
    raw_html_lines: Vec<usize>,
}

#[derive(Default)]
struct HtmlPage {
    headings: Vec<Heading>,
    links: Vec<String>,
    stylesheets: Vec<String>,
    has_style: bool,
    has_base_url: bool,
}

pub(crate) fn check_docs(args: Vec<String>) -> Result<(), String> {
    if let Some(arg) = args.first() {
        if arg == "--help" || arg == "-h" {
            println!("{}", crate::usage());
            return Ok(());
        }
        return Err(format!(
            "unknown check-docs option: {arg}\n\n{}",
            crate::usage()
        ));
    }

    if !Path::new(DOCS_DIR).is_dir() {
        return Err("run check-docs from the workspace root".into());
    }
    let root = Path::new(".");
    let (stems, mut problems) = pair_files(&doc_files(root)?);
    for stem in stems {
        let markdown = read(&with_suffix(&stem, "md"))?;
        let html = read(&with_suffix(&stem, "html"))?;
        problems.extend(check_pair(&stem, &markdown, &html, &|path: &Path| {
            locate(root, path)
        }));
    }

    if problems.is_empty() {
        Ok(())
    } else {
        Err(problems.join("\n"))
    }
}

/// `docs/assets/` を除く `docs/` 以下のファイルを、`root` からのパスで返す。
fn doc_files(root: &Path) -> Result<BTreeSet<PathBuf>, String> {
    let assets = root.join(ASSETS_DIR);
    let mut files = BTreeSet::new();
    for entry in WalkDir::new(root.join(DOCS_DIR))
        .into_iter()
        .filter_entry(|entry| !entry.path().starts_with(&assets))
    {
        let entry = entry.map_err(|err| err.to_string())?;
        if !entry.path().is_file() {
            continue;
        }
        let path = entry.path().strip_prefix(root).unwrap_or(entry.path());
        files.insert(path.to_path_buf());
    }
    Ok(files)
}

#[derive(Debug, PartialEq)]
enum Target {
    File,
    Directory,
    /// 名前付きパイプなど、通常ファイルでもディレクトリでもないもの。
    Special,
    Missing,
    Outside,
}

/// `path` の字句上の `..` は解決済みとして、symlink をたどった先が `root` の中にあるかを見る。
fn locate(root: &Path, path: &Path) -> Target {
    let (Ok(root), Ok(target)) = (fs::canonicalize(root), fs::canonicalize(root.join(path))) else {
        return Target::Missing;
    };
    if !target.starts_with(root) {
        Target::Outside
    } else if target.is_dir() {
        Target::Directory
    } else if target.is_file() {
        Target::File
    } else {
        Target::Special
    }
}

/// Markdown と HTML が両方ある拡張子抜きのパスと、片方しかないファイルの報告を返す。
fn pair_files(files: &BTreeSet<PathBuf>) -> (Vec<PathBuf>, Vec<String>) {
    let stems: BTreeSet<PathBuf> = files
        .iter()
        .filter(|path| {
            path.extension()
                .is_some_and(|ext| ext == "md" || ext == "html")
        })
        .map(|path| path.with_extension(""))
        .collect();
    let mut pairs = Vec::new();
    let mut problems = Vec::new();
    for stem in stems {
        let markdown = with_suffix(&stem, "md");
        let html = with_suffix(&stem, "html");
        match (files.contains(&markdown), files.contains(&html)) {
            (true, true) => pairs.push(stem),
            (true, false) => problems.push(format!(
                "{}: missing {}",
                markdown.display(),
                html.display()
            )),
            _ => problems.push(format!(
                "{}: missing {}",
                html.display(),
                markdown.display()
            )),
        }
    }
    (pairs, problems)
}

/// `001.v2` の `.v2` を拡張子として置き換えないよう、末尾に足す。
fn with_suffix(stem: &Path, extension: &str) -> PathBuf {
    let mut path = stem.as_os_str().to_owned();
    path.push(".");
    path.push(extension);
    path.into()
}

fn read(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|err| format!("failed to read {}: {err}", path.display()))
}

/// `stem` は拡張子を除いたワークスペースからのパスで、リンクの起点と報告の名前に使う。
fn check_pair(
    stem: &Path,
    markdown: &str,
    html: &str,
    locate: &dyn Fn(&Path) -> Target,
) -> Vec<String> {
    let markdown_label = with_suffix(stem, "md").display().to_string();
    let html_label = with_suffix(stem, "html").display().to_string();
    let dir = stem.parent().unwrap_or(Path::new(""));
    let markdown = parse_markdown(markdown);
    let page = parse_html(html);
    let mut problems: Vec<String> = markdown
        .raw_html_lines
        .iter()
        .map(|line| {
            format!(
                "{markdown_label}:{line}: raw HTML is not allowed in Markdown; write diagrams in Mermaid"
            )
        })
        .collect();

    if let Some(problem) = compare_headings(&markdown.headings, &page.headings) {
        problems.push(format!("{html_label}: {problem}"));
    }
    if !page.stylesheets.iter().any(|href| {
        local_target(href)
            .and_then(|target| resolve(dir, &target))
            .is_some_and(|path| path.as_os_str() == STYLESHEET && locate(&path) == Target::File)
    }) {
        problems.push(format!("{html_label}: does not load {STYLESHEET}"));
    }
    if page.has_base_url {
        problems.push(format!(
            "{html_label}: has a <base> element with href; links must be relative to the file"
        ));
    }
    if page.has_style {
        problems.push(format!(
            "{html_label}: has a <style> element; put styles in {STYLESHEET}"
        ));
    }
    for (label, links) in [
        (&markdown_label, &markdown.links),
        (&html_label, &page.links),
    ] {
        for link in links {
            let Some(target) = local_target(link) else {
                continue;
            };
            // GitHub は `/` をリポジトリのルート、ブラウザはサイトやファイルシステムのルートから読むため、どちらでも同じ先を指す相対パスだけを認める。
            if target.starts_with('/') {
                problems.push(format!(
                    "{label}: link target `{link}` is absolute; use a relative path"
                ));
                continue;
            }
            match resolve(dir, &target).map_or(Target::Outside, |path| locate(&path)) {
                Target::Outside => problems.push(format!(
                    "{label}: link target `{link}` leaves the workspace"
                )),
                Target::Missing => {
                    problems.push(format!("{label}: link target `{link}` does not exist"));
                }
                Target::File | Target::Directory | Target::Special => {}
            }
        }
    }
    problems
}

fn compare_headings(markdown: &[Heading], html: &[Heading]) -> Option<String> {
    let show = |heading: Option<&Heading>| match heading {
        Some(Heading { level, text }) => format!("h{level} `{text}`"),
        None => "nothing".to_string(),
    };
    (0..markdown.len().max(html.len())).find_map(|index| {
        let expected = markdown.get(index);
        let found = html.get(index);
        (expected != found).then(|| {
            format!(
                "heading {} is {}, but the markdown has {}",
                index + 1,
                show(found),
                show(expected)
            )
        })
    })
}

/// スキームやページ内アンカーだけのリンクは `None`。クエリとフラグメントは除き、パーセントエンコードをデコードする。
fn local_target(link: &str) -> Option<String> {
    let path = link.split(['#', '?']).next().unwrap_or_default();
    // `123:a.html` のようにスキームの構文に合わない接頭辞は、ブラウザと同じく相対パスとして読む。
    let has_scheme = path.split_once(':').is_some_and(|(scheme, _)| {
        scheme.starts_with(|c: char| c.is_ascii_alphabetic())
            && scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
    });
    (!path.is_empty() && !has_scheme && !path.starts_with("//"))
        .then(|| percent_decode_str(path).decode_utf8_lossy().into_owned())
}

/// ワークスペースの外へ出る `..` を含むと `None`。末尾の `/` や `/.` はディレクトリだけを指すよう `/` を残す。
fn resolve(dir: &Path, target: &str) -> Option<PathBuf> {
    let mut resolved = PathBuf::new();
    for component in dir.join(target).components() {
        match component {
            Component::ParentDir => {
                if !resolved.pop() {
                    return None;
                }
            }
            Component::CurDir => {}
            other => resolved.push(other),
        }
    }
    if matches!(target.rsplit('/').next(), Some("" | "." | "..")) {
        resolved.push("");
    }
    Some(resolved)
}

/// 見出しは HTML に表示される文字列、リンクは参照定義を含めて文書中の順に返す。生の HTML は中身を読まず、コメントだけのものを除いて書いた行を返す。
fn parse_markdown(source: &str) -> MarkdownPage {
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_FOOTNOTES;
    let parser = Parser::new_ext(source, options).into_offset_iter();
    // 参照形式のリンクは定義の側で確かめ、使われていない定義の参照先も検査する。
    let mut links: Vec<(usize, String)> = parser
        .reference_definitions()
        .iter()
        .map(|(_, definition)| (definition.span.start, definition.dest.to_string()))
        .collect();
    let mut headings = Vec::new();
    let mut heading: Option<Heading> = None;
    let mut raw_html_lines = Vec::new();
    let mut html_block: Option<(usize, String)> = None;
    // pulldown-cmark の HTML 出力と同じく、脚注の参照と定義のうち先に現れた順に番号を振る。
    let mut footnotes: Vec<String> = Vec::new();
    let mut footnote_number = |label: &str| match footnotes.iter().position(|known| known == label)
    {
        Some(index) => index + 1,
        None => {
            footnotes.push(label.to_string());
            footnotes.len()
        }
    };
    let line_of = |offset: usize| source[..offset].matches('\n').count() + 1;
    for (event, range) in parser {
        match event {
            // HTML ブロックの `Html` は行ごとに届くため、複数行のコメントもブロック全体で判定する。
            Event::Start(Tag::HtmlBlock) => html_block = Some((range.start, String::new())),
            Event::End(TagEnd::HtmlBlock) => {
                if let Some((offset, block)) = html_block.take()
                    && !is_only_comments(&block)
                {
                    raw_html_lines.push(line_of(offset));
                }
            }
            Event::Html(html) | Event::InlineHtml(html) => match &mut html_block {
                Some((_, block)) => block.push_str(&html),
                None => {
                    if !is_only_comments(&html) {
                        raw_html_lines.push(line_of(range.start));
                    }
                }
            },
            Event::Start(Tag::Heading { level, .. }) => {
                heading = Some(Heading {
                    level: level as usize,
                    text: String::new(),
                });
            }
            Event::End(TagEnd::Heading(_)) => {
                if let Some(mut finished) = heading.take() {
                    finished.text = normalize(&finished.text);
                    headings.push(finished);
                }
            }
            Event::Text(text) | Event::Code(text) => {
                if let Some(heading) = &mut heading {
                    heading.text.push_str(&text);
                }
            }
            Event::FootnoteReference(label) => {
                let number = footnote_number(&label);
                if let Some(heading) = &mut heading {
                    heading.text.push_str(&number.to_string());
                }
            }
            Event::Start(Tag::FootnoteDefinition(label)) => {
                footnote_number(&label);
            }
            Event::SoftBreak | Event::HardBreak => {
                if let Some(heading) = &mut heading {
                    heading.text.push(' ');
                }
            }
            Event::Start(
                Tag::Link {
                    link_type,
                    dest_url,
                    ..
                }
                | Tag::Image {
                    link_type,
                    dest_url,
                    ..
                },
            ) if matches!(link_type, LinkType::Inline | LinkType::Autolink) => {
                links.push((range.start, dest_url.to_string()));
            }
            _ => {}
        }
    }
    links.sort_by_key(|(offset, _)| *offset);
    raw_html_lines.dedup();
    MarkdownPage {
        headings,
        links: links.into_iter().map(|(_, link)| link).collect(),
        raw_html_lines,
    }
}

/// `<!-->` のように手書きの走査とブラウザで終わりがずれるコメントがあるため、HTML5 として読んで判定する。
/// HTML5 は `<?demo?>` もコメントとして読むため、書かれた文字列が `<!-- -->` と空白だけであることも求める。
fn is_only_comments(html: &str) -> bool {
    let mut rest = html.trim_ascii_start();
    while !rest.is_empty() {
        let Some(comment) = rest.strip_prefix("<!--") else {
            return false;
        };
        // `<!-->` と `<!--->` も空のコメントとして閉じる。
        let after = match comment
            .strip_prefix('>')
            .or_else(|| comment.strip_prefix("->"))
        {
            Some(after) => after,
            None => match comment.split_once("-->") {
                Some((_, after)) => after,
                None => return false,
            },
        };
        rest = after.trim_ascii_start();
    }
    let dom = html5ever::parse_fragment(
        RcDom::default(),
        parse_options(),
        QualName::new(None, ns!(html), local_name!("body")),
        Vec::new(),
        false,
    )
    .one(html);
    let fragment = dom.document.children.borrow();
    fragment.iter().all(|root| {
        root.children.borrow().iter().all(|node| match &node.data {
            NodeData::Comment { .. } => true,
            NodeData::Text { contents } => contents.borrow().trim_ascii().is_empty(),
            _ => false,
        })
    })
}

fn parse_html(source: &str) -> HtmlPage {
    let dom = html5ever::parse_document(RcDom::default(), parse_options()).one(source);
    collect(&dom.document)
}

/// スクリプトを無効として読み、`<noscript>` の中身も要素として検査する。
fn parse_options() -> ParseOpts {
    ParseOpts {
        tree_builder: TreeBuilderOpts {
            scripting_enabled: false,
            ..Default::default()
        },
        ..Default::default()
    }
}

fn collect(document: &Handle) -> HtmlPage {
    let mut page = HtmlPage::default();
    visit(document, false, &mut page);
    page
}

/// `<template>` の中身は別の断片に置かれ、子として現れないため読まない。
fn visit(node: &Handle, in_noscript: bool, page: &mut HtmlPage) {
    let mut in_noscript = in_noscript;
    if let NodeData::Element { name, attrs, .. } = &node.data {
        let attrs = attrs.borrow();
        let attribute = |key: &str| {
            attrs
                .iter()
                .find(|attr| &*attr.name.local == key)
                .map(|attr| attr.value.as_ref())
        };
        page.links.extend(
            attrs
                .iter()
                .filter(|attr| matches!(&*attr.name.local, "href" | "src"))
                .map(|attr| normalize_url(&attr.value)),
        );
        // SVG の `<style>` も文書に効くため、名前空間を問わず数える。
        if &*name.local == "style" {
            page.has_style = true;
        }
        // SVG や MathML の中の `<link>` や `<h1>` は HTML の要素として働かない。
        if name.ns == ns!(html) {
            match &*name.local {
                "base" if attribute("href").is_some() => page.has_base_url = true,
                "noscript" => in_noscript = true,
                // スクリプトが有効なブラウザは `<noscript>` の中の `<link>` を読み込まないため、CSS の読み込みとみなさない。
                "link"
                    if !in_noscript
                        && attribute("disabled").is_none()
                        && attribute("type").is_none_or(|kind| {
                            kind.trim().is_empty() || kind.trim().eq_ignore_ascii_case("text/css")
                        })
                        && attribute("rel").is_some_and(|rel| {
                            let has = |name: &str| {
                                rel.split_ascii_whitespace()
                                    .any(|token| token.eq_ignore_ascii_case(name))
                            };
                            has("stylesheet") && !has("alternate")
                        }) =>
                {
                    page.stylesheets
                        .extend(attribute("href").map(normalize_url));
                }
                level @ ("h1" | "h2" | "h3" | "h4" | "h5" | "h6") => {
                    let mut text = String::new();
                    push_text(node, &mut text);
                    page.headings.push(Heading {
                        level: usize::from(level.as_bytes()[1] - b'0'),
                        text: normalize(&text),
                    });
                }
                _ => {}
            }
        }
    }
    for child in node.children.borrow().iter() {
        visit(child, in_noscript, page);
    }
}

/// ブラウザと同じく、前後の ASCII 空白と、どこにあってもタブと改行を除く。
fn normalize_url(url: &str) -> String {
    url.trim_ascii()
        .chars()
        .filter(|c| !matches!(c, '\t' | '\n' | '\r'))
        .collect()
}

fn push_text(node: &Handle, text: &mut String) {
    for child in node.children.borrow().iter() {
        match &child.data {
            NodeData::Text { contents } => text.push_str(&contents.borrow()),
            NodeData::Element { name, attrs, .. } if name.ns == ns!(html) => match &*name.local {
                // Markdown の改行と同じく、`<br>` は空白として数える。
                "br" => text.push(' '),
                // Markdown の見出しは画像の alt を文字列に含める。
                "img" => {
                    if let Some(alt) = attrs
                        .borrow()
                        .iter()
                        .find(|attr| &*attr.name.local == "alt")
                    {
                        text.push_str(&alt.value);
                    }
                }
                // スクリプトが有効なブラウザで表示されない要素の中身は数えない。
                "script" | "style" | "template" | "noscript" => {}
                _ => push_text(child, text),
            },
            _ => push_text(child, text),
        }
    }
}

fn normalize(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    const MARKDOWN: &str = "# 1. Title\n\n## Status\n\nSee [ADR 2](002.md#context).\n";
    const HTML: &str = r#"<!doctype html>
<html lang="ja">
  <head>
    <link rel="stylesheet" href="../assets/doc.css" />
  </head>
  <body>
<h1>1. Title</h1>
<h2 id="status">Status</h2>
<p>See <a href="002.html#context">ADR 2</a>.</p>
  </body>
</html>
"#;

    fn problems(markdown: &str, html: &str) -> Vec<String> {
        problems_with_directories(markdown, html, &[])
    }

    fn problems_with_directories(markdown: &str, html: &str, directories: &[&str]) -> Vec<String> {
        let existing = [
            Path::new("docs/adrs/002.md"),
            Path::new("docs/adrs/002.html"),
            Path::new("docs/assets/doc.css"),
            Path::new("docs/adrs/a b.png"),
            Path::new("docs/adrs/図.png"),
            Path::new("README.md"),
        ];
        check_pair(
            Path::new("docs/adrs/001"),
            markdown,
            html,
            &|path: &Path| {
                // 末尾の `/` を区別するため、`Path` の比較ではなく文字列で比べる。
                // `directories` に挙げたパスは、`existing` にあってもディレクトリとして扱う。
                if directories
                    .iter()
                    .any(|known| Path::new(known).as_os_str() == path.as_os_str())
                {
                    Target::Directory
                } else if existing
                    .iter()
                    .any(|known| known.as_os_str() == path.as_os_str())
                {
                    Target::File
                } else {
                    Target::Missing
                }
            },
        )
    }

    fn workspace(name: &str) -> PathBuf {
        let root =
            std::env::temp_dir().join(format!("xtask-check-docs-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("docs/adrs")).unwrap();
        root
    }

    #[test]
    fn directories_are_not_paired_as_documents() {
        let root = workspace("directories");
        fs::create_dir_all(root.join("docs/adrs/topic.md")).unwrap();
        fs::write(root.join("docs/adrs/001.md"), "").unwrap();
        let files = doc_files(&root);
        fs::remove_dir_all(&root).unwrap();
        assert_eq!(files, Ok([PathBuf::from("docs/adrs/001.md")].into()));
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_to_files_outside_the_workspace_leave_it() {
        let root = workspace("symlink-outside");
        let outside = root.with_extension("outside.txt");
        fs::write(&outside, "").unwrap();
        fs::create_dir_all(root.join("docs/assets")).unwrap();
        std::os::unix::fs::symlink(&outside, root.join("docs/assets/out.txt")).unwrap();
        let target = locate(&root, Path::new("docs/assets/out.txt"));
        fs::remove_dir_all(&root).unwrap();
        fs::remove_file(&outside).unwrap();
        assert_eq!(target, Target::Outside);
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_to_files_inside_the_workspace_are_found() {
        let root = workspace("symlink-inside");
        fs::write(root.join("docs/adrs/002.md"), "").unwrap();
        std::os::unix::fs::symlink("002.md", root.join("docs/adrs/link.md")).unwrap();
        let target = locate(&root, Path::new("docs/adrs/link.md"));
        fs::remove_dir_all(&root).unwrap();
        assert_eq!(target, Target::File);
    }

    #[test]
    fn reports_a_base_url() {
        assert_eq!(
            problems(
                MARKDOWN,
                &HTML.replace("<head>", "<head><base href=\"https://example.com/\">")
            ),
            [
                "docs/adrs/001.html: has a <base> element with href; links must be relative to the file"
            ]
        );
    }

    #[test]
    fn stylesheets_inside_textareas_do_not_count_as_loading_the_shared_stylesheet() {
        assert_eq!(
            problems(
                MARKDOWN,
                &HTML
                    .replace("<link ", "<textarea><link ")
                    .replace("doc.css\" />", "doc.css\" /></textarea>")
            ),
            ["docs/adrs/001.html: does not load docs/assets/doc.css"]
        );
    }

    #[test]
    fn end_tags_that_only_start_with_textarea_do_not_close_the_textarea() {
        assert_eq!(
            problems(
                MARKDOWN,
                &HTML
                    .replace("<link ", "<textarea></textareax><link ")
                    .replace("doc.css\" />", "doc.css\" /></textarea>")
            ),
            ["docs/adrs/001.html: does not load docs/assets/doc.css"]
        );
    }

    #[test]
    fn stylesheets_inside_noscript_do_not_count_as_loading_the_shared_stylesheet() {
        assert_eq!(
            problems(
                MARKDOWN,
                &HTML
                    .replace("<link ", "<noscript><link ")
                    .replace("doc.css\" />", "doc.css\" /></noscript>")
            ),
            ["docs/adrs/001.html: does not load docs/assets/doc.css"]
        );
    }

    #[test]
    fn reports_page_specific_styles_inside_noscript() {
        assert_eq!(
            problems(
                MARKDOWN,
                &HTML.replace(
                    "</head>",
                    "<noscript><style>h1 { color: red; }</style></noscript></head>"
                )
            ),
            ["docs/adrs/001.html: has a <style> element; put styles in docs/assets/doc.css"]
        );
    }

    #[test]
    fn stylesheets_inside_nested_templates_do_not_count_as_loading_the_shared_stylesheet() {
        assert_eq!(
            problems(
                MARKDOWN,
                &HTML
                    .replace("<link ", "<template><template></template><link ")
                    .replace("doc.css\" />", "doc.css\" /></template>")
            ),
            ["docs/adrs/001.html: does not load docs/assets/doc.css"]
        );
    }

    #[test]
    fn heading_end_tags_inside_attribute_values_do_not_end_the_heading() {
        assert!(
            problems(
                MARKDOWN,
                &HTML.replace(
                    "<h2 id=\"status\">Status</h2>",
                    "<h2><span title=\"</h2>\">Status</span></h2>"
                )
            )
            .is_empty()
        );
    }

    #[test]
    fn line_breaks_in_html_headings_match_markdown_hard_breaks() {
        assert!(
            problems(
                &format!("{MARKDOWN}\nA  \nB\n---\n"),
                &HTML.replace("</body>", "<h2>A<br>B</h2></body>")
            )
            .is_empty()
        );
    }

    #[test]
    fn matching_pages_have_no_problems() {
        assert!(problems(MARKDOWN, HTML).is_empty());
    }

    #[test]
    fn headings_match_after_removing_inline_markup() {
        assert!(
            problems(
                "## `lib.rs`を導入する\n### try\\_接頭辞と**強調**と[リンク](002.md)\n",
                "<link rel=\"stylesheet\" href=\"../assets/doc.css\">\n\
                 <h2 id=\"lib\"><code>lib.rs</code>を導入する</h2>\n\
                 <h3>try_接頭辞と<strong>強調</strong>と<a href=\"002.html\">リンク</a></h3>\n"
            )
            .is_empty()
        );
    }

    #[test]
    fn headings_inside_code_blocks_and_comments_are_ignored() {
        assert!(
            problems(
                "# Title\n```sh\n# not a heading\n```\n",
                "<!-- <h2>skeleton</h2> <style></style> -->\n\
                 <link rel=\"stylesheet\" href=\"../assets/doc.css\">\n<h1>Title</h1>\n\
                 <pre><code># not a heading\n</code></pre>\n"
            )
            .is_empty()
        );
    }

    #[test]
    fn reports_the_first_heading_that_differs() {
        assert_eq!(
            problems(
                MARKDOWN,
                &HTML.replace("<h2 id=\"status\">Status</h2>", "<h3>Status</h3>")
            ),
            ["docs/adrs/001.html: heading 2 is h3 `Status`, but the markdown has h2 `Status`"]
        );
    }

    #[test]
    fn reports_a_heading_missing_from_the_html() {
        assert_eq!(
            problems(&format!("{MARKDOWN}## Context\n"), HTML),
            ["docs/adrs/001.html: heading 3 is nothing, but the markdown has h2 `Context`"]
        );
    }

    #[test]
    fn reports_html_without_the_shared_stylesheet() {
        assert_eq!(
            problems(
                MARKDOWN,
                &HTML.replace("rel=\"stylesheet\"", "rel=\"icon\"")
            ),
            ["docs/adrs/001.html: does not load docs/assets/doc.css"]
        );
    }

    #[test]
    fn reports_page_specific_styles() {
        assert_eq!(
            problems(
                MARKDOWN,
                &HTML.replace("</head>", "<style>h1 { color: red; }</style></head>")
            ),
            ["docs/adrs/001.html: has a <style> element; put styles in docs/assets/doc.css"]
        );
    }

    #[test]
    fn reports_broken_local_links_in_both_formats() {
        assert_eq!(
            problems(
                &MARKDOWN.replace("002.md", "003.md"),
                &HTML.replace("002.html", "003.html")
            ),
            [
                "docs/adrs/001.md: link target `003.md#context` does not exist",
                "docs/adrs/001.html: link target `003.html#context` does not exist",
            ]
        );
    }

    #[test]
    fn external_links_anchors_and_code_are_not_checked() {
        assert!(
            problems(
                "# 1. Title\n\n## Status\n\n[a](https://example.com/x.md) [b](#status) \
                 `[c](missing.md)`\n```md\n[d](missing.md)\n```\n",
                &HTML.replace(
                    "</body>",
                    "<a href=\"mailto:a@example.com\">m</a><a href=\"#status\">s</a></body>"
                )
            )
            .is_empty()
        );
    }

    #[test]
    fn reports_broken_reference_links() {
        assert_eq!(
            problems(
                &format!("{MARKDOWN}\nSee [ADR 3][adr].\n\n[adr]: 003.md\n"),
                HTML
            ),
            ["docs/adrs/001.md: link target `003.md` does not exist"]
        );
    }

    #[test]
    fn reports_setext_headings_missing_from_the_html() {
        assert_eq!(
            problems(&format!("{MARKDOWN}\nContext\n-------\n"), HTML),
            ["docs/adrs/001.html: heading 3 is nothing, but the markdown has h2 `Context`"]
        );
    }

    #[test]
    fn reports_indented_headings_missing_from_the_html() {
        assert_eq!(
            problems(&format!("{MARKDOWN}\n   ## Context\n"), HTML),
            ["docs/adrs/001.html: heading 3 is nothing, but the markdown has h2 `Context`"]
        );
    }

    #[test]
    fn reports_broken_links_after_a_quoted_greater_than_sign() {
        assert_eq!(
            problems(
                MARKDOWN,
                &HTML.replace(
                    "</body>",
                    "<a title=\"x > y\" href=\"003.html\">c</a></body>"
                )
            ),
            ["docs/adrs/001.html: link target `003.html` does not exist"]
        );
    }

    #[test]
    fn reports_links_that_leave_the_workspace() {
        assert_eq!(
            problems(
                &format!("{MARKDOWN}\n[readme](../../../README.md)\n"),
                &HTML.replace("</body>", "<a href=\"../../../README.md\">r</a></body>")
            ),
            [
                "docs/adrs/001.md: link target `../../../README.md` leaves the workspace",
                "docs/adrs/001.html: link target `../../../README.md` leaves the workspace",
            ]
        );
    }

    #[test]
    fn disabled_stylesheets_do_not_count_as_loading_the_shared_stylesheet() {
        assert_eq!(
            problems(MARKDOWN, &HTML.replace("<link ", "<link disabled ")),
            ["docs/adrs/001.html: does not load docs/assets/doc.css"]
        );
    }

    #[test]
    fn stylesheets_inside_templates_do_not_count_as_loading_the_shared_stylesheet() {
        assert_eq!(
            problems(
                MARKDOWN,
                &HTML
                    .replace("<link ", "<template><link ")
                    .replace("doc.css\" />", "doc.css\" /></template>")
            ),
            ["docs/adrs/001.html: does not load docs/assets/doc.css"]
        );
    }

    #[test]
    fn closing_hashes_need_a_preceding_space() {
        assert!(
            problems(
                &format!("{MARKDOWN}\n## C#\n"),
                &HTML.replace("</body>", "<h2>C#</h2></body>")
            )
            .is_empty()
        );
    }

    #[test]
    fn underscore_emphasis_is_removed_from_headings() {
        assert!(
            problems(
                &format!("{MARKDOWN}\n## _Draft_ note\n"),
                &HTML.replace("</body>", "<h2><em>Draft</em> note</h2></body>")
            )
            .is_empty()
        );
    }

    #[test]
    fn a_longer_fence_is_not_closed_by_a_shorter_one() {
        assert!(
            problems(
                &format!("{MARKDOWN}\n````md\n```sh\n# not a heading\n```\n````\n"),
                HTML
            )
            .is_empty()
        );
    }

    #[test]
    fn character_references_in_html_headings_are_decoded() {
        assert!(
            problems(
                &format!("{MARKDOWN}\n## A → B → C\n"),
                &HTML.replace("</body>", "<h2>A &rarr; B &#x2192; C</h2></body>")
            )
            .is_empty()
        );
    }

    #[test]
    fn the_shared_stylesheet_may_have_a_query() {
        assert!(problems(MARKDOWN, &HTML.replace("doc.css", "doc.css?v=2")).is_empty());
    }

    #[test]
    fn headings_inside_markdown_html_comments_are_ignored() {
        assert!(problems(&format!("{MARKDOWN}\n<!--\n## Draft\n-->\n"), HTML).is_empty());
    }

    #[test]
    fn reports_broken_script_sources() {
        assert_eq!(
            problems(
                MARKDOWN,
                &HTML.replace(
                    "</head>",
                    "<script defer src=\"../assets/missing.js\"></script></head>"
                )
            ),
            ["docs/adrs/001.html: link target `../assets/missing.js` does not exist"]
        );
    }

    #[test]
    fn reports_raw_html_blocks_in_markdown() {
        assert_eq!(
            problems(&format!("{MARKDOWN}\n<div>\nA\n</div>\n"), HTML),
            [
                // MARKDOWN の5行と空行の次の7行目。
                "docs/adrs/001.md:7: raw HTML is not allowed in Markdown; write diagrams in Mermaid"
            ]
        );
    }

    #[test]
    fn reports_inline_raw_html_in_markdown() {
        assert_eq!(
            problems(
                &format!("{MARKDOWN}\nSee <a href=\"missing.md\">ADR 3.\n"),
                HTML
            ),
            ["docs/adrs/001.md:7: raw HTML is not allowed in Markdown; write diagrams in Mermaid"]
        );
    }

    #[test]
    fn comment_only_html_blocks_in_markdown_are_allowed() {
        assert!(
            problems(
                &format!("{MARKDOWN}\n<!-- a -->\n<!--\nb\n-->\n\nText <!-- c --> here.\n"),
                HTML
            )
            .is_empty()
        );
    }

    #[test]
    fn html_inside_markdown_code_is_allowed() {
        assert!(
            problems(
                &format!(
                    "{MARKDOWN}\n```mermaid\nflowchart LR\n  A[\"a<br/>b\"] --> B\n```\n\n`<br/>`\n"
                ),
                HTML
            )
            .is_empty()
        );
    }

    #[test]
    fn reports_absolute_links() {
        assert_eq!(
            problems(
                &format!("{MARKDOWN}\n[readme](/README.md)\n"),
                &HTML.replace("</body>", "<a href=\"/README.md\">r</a></body>")
            ),
            [
                "docs/adrs/001.md: link target `/README.md` is absolute; use a relative path",
                "docs/adrs/001.html: link target `/README.md` is absolute; use a relative path",
            ]
        );
    }

    #[test]
    fn alternate_stylesheets_do_not_count_as_loading_the_shared_stylesheet() {
        assert_eq!(
            problems(
                MARKDOWN,
                &HTML.replace("rel=\"stylesheet\"", "rel=\"alternate stylesheet\"")
            ),
            ["docs/adrs/001.html: does not load docs/assets/doc.css"]
        );
    }

    #[test]
    fn non_css_stylesheets_do_not_count_as_loading_the_shared_stylesheet() {
        assert_eq!(
            problems(
                MARKDOWN,
                &HTML.replace("<link ", "<link type=\"text/plain\" ")
            ),
            ["docs/adrs/001.html: does not load docs/assets/doc.css"]
        );
    }

    #[test]
    fn comments_inside_html_headings_do_not_end_the_heading() {
        assert_eq!(
            problems(
                MARKDOWN,
                &HTML.replace(
                    "<h1>1. Title</h1>",
                    "<h1>1. Title<!-- </h1> --> changed</h1>"
                )
            ),
            [
                "docs/adrs/001.html: heading 1 is h1 `1. Title changed`, but the markdown has h1 `1. Title`"
            ]
        );
    }

    #[test]
    fn uppercase_html_heading_end_tags_end_the_heading() {
        assert!(
            problems(
                MARKDOWN,
                &HTML.replace("<h1>1. Title</h1>", "<H1>1. Title</H1>")
            )
            .is_empty()
        );
    }

    #[test]
    fn comment_markers_inside_the_title_do_not_hide_styles() {
        assert_eq!(
            problems(
                MARKDOWN,
                &HTML.replace(
                    "<head>",
                    "<head><title>T <!--</title><style>p { color: red; }</style><!-- -->"
                )
            ),
            ["docs/adrs/001.html: has a <style> element; put styles in docs/assets/doc.css"]
        );
    }

    #[test]
    fn footnotes_are_not_links() {
        assert!(
            problems(
                &format!("{MARKDOWN}\n本文[^1]。\n\n[^1]: 補足の説明です。\n"),
                HTML
            )
            .is_empty()
        );
    }

    #[test]
    fn reports_broken_links_inside_footnotes() {
        assert_eq!(
            problems(
                &format!("{MARKDOWN}\n本文[^1]。\n\n[^1]: [ADR 3](003.md)\n"),
                HTML
            ),
            ["docs/adrs/001.md: link target `003.md` does not exist"]
        );
    }

    #[test]
    fn percent_encoded_link_paths_are_decoded() {
        assert!(
            problems(
                &format!("{MARKDOWN}\n[a](a%20b.png) [b](%E5%9B%B3.png)\n"),
                &HTML.replace(
                    "</body>",
                    "<a href=\"a%20b.png\">a</a><a href=\"%E5%9B%B3.png\">b</a></body>"
                )
            )
            .is_empty()
        );
    }

    #[test]
    fn image_alt_text_in_headings_matches_markdown() {
        assert!(
            problems(
                &format!("{MARKDOWN}\n## ![logo](a%20b.png) Logo\n"),
                &HTML.replace(
                    "</body>",
                    "<h2><img src=\"a%20b.png\" alt=\"logo\"> Logo</h2></body>"
                )
            )
            .is_empty()
        );
    }

    #[test]
    fn stylesheets_inside_svg_do_not_count_as_loading_the_shared_stylesheet() {
        assert_eq!(
            problems(
                MARKDOWN,
                &HTML
                    .replace("<link ", "<svg><link ")
                    .replace("doc.css\" />", "doc.css\" /></svg>")
            ),
            ["docs/adrs/001.html: does not load docs/assets/doc.css"]
        );
    }

    #[test]
    fn reports_styles_inside_svg() {
        assert_eq!(
            problems(
                MARKDOWN,
                &HTML.replace(
                    "</body>",
                    "<svg><style>h1 { color: red; }</style></svg></body>"
                )
            ),
            ["docs/adrs/001.html: has a <style> element; put styles in docs/assets/doc.css"]
        );
    }

    #[test]
    fn reports_raw_html_between_markdown_comments() {
        assert_eq!(
            problems(
                &format!("{MARKDOWN}\n<!--> <style>p {{ color: red; }}</style> <!-- -->\n"),
                HTML
            ),
            ["docs/adrs/001.md:7: raw HTML is not allowed in Markdown; write diagrams in Mermaid"]
        );
    }

    #[test]
    fn link_targets_with_a_trailing_slash_must_be_directories() {
        assert_eq!(
            problems(MARKDOWN, &HTML.replace("doc.css\"", "doc.css/\"")),
            [
                "docs/adrs/001.html: does not load docs/assets/doc.css",
                "docs/adrs/001.html: link target `../assets/doc.css/` does not exist",
            ]
        );
    }

    #[test]
    fn whitespace_around_html_urls_is_ignored() {
        assert!(
            problems(
                MARKDOWN,
                &HTML.replace("\"../assets/doc.css\"", "\" ../assets/doc.css \"")
            )
            .is_empty()
        );
    }

    #[test]
    fn rel_tokens_are_split_only_on_ascii_whitespace() {
        assert_eq!(
            problems(
                MARKDOWN,
                &HTML.replace("rel=\"stylesheet\"", "rel=\"stylesheet&nbsp;other\"")
            ),
            ["docs/adrs/001.html: does not load docs/assets/doc.css"]
        );
    }

    #[test]
    fn script_and_style_text_is_not_part_of_html_headings() {
        assert!(
            problems(
                MARKDOWN,
                &HTML.replace(
                    "<h1>1. Title</h1>",
                    "<h1>1. Title<script>void 0</script><noscript>x</noscript></h1>"
                )
            )
            .is_empty()
        );
    }

    #[test]
    fn dotted_file_names_pair_with_their_own_counterpart() {
        let files = [
            "docs/adrs/001.md",
            "docs/adrs/001.html",
            "docs/adrs/001.v2.md",
            "docs/adrs/002.v2.md",
            "docs/adrs/002.v2.html",
        ]
        .map(PathBuf::from)
        .into();
        assert_eq!(
            pair_files(&files),
            (
                vec![
                    PathBuf::from("docs/adrs/001"),
                    PathBuf::from("docs/adrs/002.v2")
                ],
                vec!["docs/adrs/001.v2.md: missing docs/adrs/001.v2.html".to_string()]
            )
        );
    }

    #[test]
    fn directories_are_located_as_directories() {
        let root = workspace("directory-target");
        let target = locate(&root, Path::new("docs/adrs"));
        fs::remove_dir_all(&root).unwrap();
        assert_eq!(target, Target::Directory);
    }

    #[cfg(unix)]
    #[test]
    fn named_pipes_are_not_located_as_files() {
        let root = workspace("named-pipe-target");
        let status = std::process::Command::new("mkfifo")
            .arg(root.join("docs/adrs/pipe.css"))
            .status()
            .unwrap();
        let target = locate(&root, Path::new("docs/adrs/pipe.css"));
        fs::remove_dir_all(&root).unwrap();
        assert!(status.success());
        assert_eq!(target, Target::Special);
    }

    #[test]
    fn a_directory_at_the_shared_stylesheet_path_does_not_count_as_loading_it() {
        assert_eq!(
            problems_with_directories(MARKDOWN, HTML, &["docs/assets/doc.css"]),
            ["docs/adrs/001.html: does not load docs/assets/doc.css"]
        );
    }

    #[test]
    fn links_to_directories_are_allowed() {
        assert!(
            problems_with_directories(
                &MARKDOWN.replace("002.md#context", "topic"),
                &HTML.replace("002.html#context", "topic"),
                &["docs/adrs/topic"]
            )
            .is_empty()
        );
    }

    #[test]
    fn prefixes_that_are_not_url_schemes_are_checked_as_local_paths() {
        assert_eq!(
            problems(
                MARKDOWN,
                &HTML.replace("002.html#context", "123:missing.html")
            ),
            ["docs/adrs/001.html: link target `123:missing.html` does not exist"]
        );
    }

    #[test]
    fn link_targets_ending_with_a_dot_segment_must_be_directories() {
        assert_eq!(
            problems(MARKDOWN, &HTML.replace("002.html#context", "002.html/.")),
            ["docs/adrs/001.html: link target `002.html/.` does not exist"]
        );
    }

    #[test]
    fn footnote_numbers_in_markdown_headings_match_html_superscripts() {
        assert!(
            problems(
                "# 1. Title\n\nText[^a].\n\n## Status[^b]\n\n[^a]: A.\n[^b]: B.\n",
                &HTML
                    .replace(
                        "<h2 id=\"status\">Status</h2>",
                        "<h2>Status<sup>2</sup></h2>"
                    )
                    .replace("<p>See <a href=\"002.html#context\">ADR 2</a>.</p>", "")
            )
            .is_empty()
        );
    }

    #[test]
    fn reports_processing_instructions_in_markdown() {
        assert_eq!(
            problems(&format!("{MARKDOWN}\nText <?demo?> here.\n"), HTML),
            ["docs/adrs/001.md:7: raw HTML is not allowed in Markdown; write diagrams in Mermaid"]
        );
    }

    #[test]
    fn empty_markdown_comments_are_allowed() {
        assert!(problems(&format!("{MARKDOWN}\n<!-->\n\n<!--->\n"), HTML).is_empty());
    }

    #[test]
    fn tabs_and_newlines_inside_html_urls_are_ignored() {
        assert!(
            problems(
                MARKDOWN,
                &HTML
                    .replace("doc.css", "doc.&#9;css")
                    .replace("002.html", "002.&#10;html")
            )
            .is_empty()
        );
    }
}
