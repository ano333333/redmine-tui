//! `docs/` の設計文書について、同名のMarkdownとHTMLの対応、ローカルリンク、共通CSSの使い方を検査する。

use std::collections::BTreeSet;
use std::fs;
use std::path::{Component, Path, PathBuf};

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
    Found,
    Missing,
    Outside,
}

/// `path` の字句上の `..` は解決済みとして、symlink をたどった先が `root` の中にあるかを見る。
fn locate(root: &Path, path: &Path) -> Target {
    let (Ok(root), Ok(target)) = (fs::canonicalize(root), fs::canonicalize(root.join(path))) else {
        return Target::Missing;
    };
    if target.starts_with(root) {
        Target::Found
    } else {
        Target::Outside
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
    let (markdown_headings, markdown_links) = parse_markdown(markdown);
    let page = parse_html(html);
    let mut problems = Vec::new();

    if let Some(problem) = compare_headings(&markdown_headings, &page.headings) {
        problems.push(format!("{html_label}: {problem}"));
    }
    if !page.stylesheets.iter().any(|href| {
        local_target(href).and_then(|target| resolve(dir, target))
            == Some(PathBuf::from(STYLESHEET))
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
        (&markdown_label, &markdown_links),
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
            match resolve(dir, target).map_or(Target::Outside, |path| locate(&path)) {
                Target::Outside => problems.push(format!(
                    "{label}: link target `{link}` leaves the workspace"
                )),
                Target::Missing => {
                    problems.push(format!("{label}: link target `{link}` does not exist"));
                }
                Target::Found => {}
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

/// スキームやページ内アンカーだけのリンクは `None`。クエリとフラグメントは除く。
fn local_target(link: &str) -> Option<&str> {
    let path = link.split(['#', '?']).next().unwrap_or_default();
    let has_scheme = path
        .split_once(':')
        .is_some_and(|(scheme, _)| !scheme.contains('/'));
    (!path.is_empty() && !has_scheme && !path.starts_with("//")).then_some(path)
}

/// ワークスペースの外へ出る `..` を含むと `None`。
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
    Some(resolved)
}

/// 見出しは HTML に表示される文字列、リンクは参照定義を含めて文書中の順に返す。生の HTML は HTML と同じ規則で読むが、見出しは HTML ブロックからだけ拾う。
fn parse_markdown(source: &str) -> (Vec<Heading>, Vec<String>) {
    let options =
        Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    let parser = Parser::new_ext(source, options).into_offset_iter();
    // 参照形式のリンクは定義の側で確かめ、使われていない定義の参照先も検査する。
    let mut links: Vec<(usize, String)> = parser
        .reference_definitions()
        .iter()
        .map(|(_, definition)| (definition.span.start, definition.dest.to_string()))
        .collect();
    let mut headings = Vec::new();
    let mut heading: Option<Heading> = None;
    let mut html_block: Option<(usize, String)> = None;
    for (event, range) in parser {
        match event {
            Event::Start(Tag::HtmlBlock) => html_block = Some((range.start, String::new())),
            Event::Html(html) if html_block.is_some() => {
                if let Some((_, block)) = &mut html_block {
                    block.push_str(&html);
                }
            }
            Event::End(TagEnd::HtmlBlock) => {
                if let Some((offset, block)) = html_block.take() {
                    let page = parse_html(&block);
                    headings.extend(page.headings);
                    links.extend(page.links.into_iter().map(|link| (offset, link)));
                }
            }
            Event::Html(html) | Event::InlineHtml(html) => {
                links.extend(
                    parse_html(&html)
                        .links
                        .into_iter()
                        .map(|link| (range.start, link)),
                );
            }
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
    (headings, links.into_iter().map(|(_, link)| link).collect())
}

fn parse_html(source: &str) -> HtmlPage {
    let mut page = HtmlPage::default();
    let mut rest = source;
    while let Some(start) = rest.find('<') {
        rest = &rest[start..];
        if let Some(comment) = rest.strip_prefix("<!--") {
            rest = comment.find("-->").map_or("", |end| &comment[end + 3..]);
            continue;
        }
        let (tag, after) = split_tag(&rest[1..]);
        rest = after;
        let name: String = tag
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric())
            .collect::<String>()
            .to_ascii_lowercase();
        let attributes = parse_attributes(&tag[name.len()..]);
        let attribute = |key: &str| {
            attributes
                .iter()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value.as_str())
        };
        page.links.extend(
            attributes
                .iter()
                .filter(|(name, _)| name == "href" || name == "src")
                .map(|(_, value)| value.clone()),
        );
        // 中身が文書の要素として描画されない要素は、中身を読み飛ばす。`<title>` と `<textarea>` の中ではタグやコメントも文字列として扱われる。
        if name == "template" {
            rest = skip_template(rest);
            continue;
        }
        if matches!(name.as_str(), "script" | "textarea" | "title") {
            rest = skip_past_end_tag(rest, &name);
            continue;
        }
        match name.as_str() {
            "base" if attribute("href").is_some() => page.has_base_url = true,
            "style" => {
                page.has_style = true;
                rest = skip_past_end_tag(rest, "style");
            }
            "link"
                if attribute("disabled").is_none()
                    && attribute("type").is_none_or(|kind| {
                        kind.trim().is_empty() || kind.trim().eq_ignore_ascii_case("text/css")
                    })
                    && attribute("rel").is_some_and(|rel| {
                        let has = |name: &str| {
                            rel.split_whitespace()
                                .any(|token| token.eq_ignore_ascii_case(name))
                        };
                        has("stylesheet") && !has("alternate")
                    }) =>
            {
                page.stylesheets
                    .extend(attribute("href").map(str::to_string));
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                let content_end = heading_end(rest);
                page.headings.push(Heading {
                    level: usize::from(name.as_bytes()[1] - b'0'),
                    text: normalize(&html_text(&rest[..content_end])),
                });
            }
            _ => {}
        }
    }
    page
}

/// `<` の直後から、引用符の外にある最初の `>` までをタグとして切り出す。
fn split_tag(source: &str) -> (&str, &str) {
    let mut quote = None;
    for (index, c) in source.char_indices() {
        match (quote, c) {
            (None, '"' | '\'') => quote = Some(c),
            (Some(open), _) if open == c => quote = None,
            (None, '>') => return (&source[..index], &source[index + 1..]),
            _ => {}
        }
    }
    (source, "")
}

fn skip_past_end_tag<'a>(source: &'a str, name: &str) -> &'a str {
    let end_tag = format!("</{name}");
    match source.to_ascii_lowercase().find(&end_tag) {
        Some(start) => split_tag(&source[start + 1..]).1,
        None => "",
    }
}

/// 入れ子の `<template>` を数え、開始タグの直後から対応する終了タグの後ろまで進める。
fn skip_template(source: &str) -> &str {
    let mut depth = 1;
    let mut rest = source;
    while let Some(start) = rest.find('<') {
        rest = &rest[start..];
        if let Some(comment) = rest.strip_prefix("<!--") {
            rest = comment.find("-->").map_or("", |end| &comment[end + 3..]);
            continue;
        }
        if !starts_tag(rest) {
            rest = &rest[1..];
            continue;
        }
        let (tag, after) = split_tag(&rest[1..]);
        rest = after;
        let (closing, tag) = match tag.strip_prefix('/') {
            Some(tag) => (true, tag),
            None => (false, tag),
        };
        let name_end = tag
            .find(|c: char| !c.is_ascii_alphanumeric())
            .unwrap_or(tag.len());
        if !tag[..name_end].eq_ignore_ascii_case("template") {
            continue;
        }
        if !closing {
            depth += 1;
        } else if depth == 1 {
            return rest;
        } else {
            depth -= 1;
        }
    }
    ""
}

/// `<` の後ろが英字か `/` と英字のときだけタグとみなし、`a < b` のような本文の `<` は文字として扱う。
fn starts_tag(source: &str) -> bool {
    let after = source[1..].strip_prefix('/').unwrap_or(&source[1..]);
    after.starts_with(|c: char| c.is_ascii_alphabetic())
}

fn parse_attributes(source: &str) -> Vec<(String, String)> {
    let mut attributes = Vec::new();
    let mut rest = source.trim_start();
    while !rest.is_empty() {
        let name_end = rest
            .find(|c: char| c == '=' || c.is_whitespace() || c == '/')
            .unwrap_or(rest.len());
        let name = rest[..name_end].to_ascii_lowercase();
        rest = rest[name_end..].trim_start();
        let mut value = String::new();
        if let Some(after) = rest.strip_prefix('=') {
            let after = after.trim_start();
            let (raw, remaining) = match after.chars().next() {
                Some(quote @ ('"' | '\'')) => {
                    let body = &after[1..];
                    let end = body.find(quote).unwrap_or(body.len());
                    (&body[..end], body.get(end + 1..).unwrap_or(""))
                }
                _ => {
                    let end = after.find(char::is_whitespace).unwrap_or(after.len());
                    after.split_at(end)
                }
            };
            value = decode_entities(raw);
            rest = remaining;
        } else if name.is_empty() {
            rest = &rest[1..];
        }
        if !name.is_empty() {
            attributes.push((name, value));
        }
        rest = rest.trim_start();
    }
    attributes
}

/// 開始と終了のレベルが食い違っていても、次の見出しまで読み進めないよう、最初の `</h1>`〜`</h6>` で終える。
fn heading_end(source: &str) -> usize {
    let mut rest = source;
    while let Some(start) = rest.find('<') {
        let at = source.len() - rest.len() + start;
        let tail = &rest[start..];
        if let Some(comment) = tail.strip_prefix("<!--") {
            let Some(end) = comment.find("-->") else {
                return source.len();
            };
            rest = &comment[end + 3..];
            continue;
        }
        if let [b'<', b'/', b'h' | b'H', b'1'..=b'6', ..] = tail.as_bytes() {
            return at;
        }
        rest = if starts_tag(tail) {
            split_tag(&tail[1..]).1
        } else {
            &tail[1..]
        };
    }
    source.len()
}

fn html_text(source: &str) -> String {
    let mut text = String::new();
    let mut rest = source;
    while let Some(start) = rest.find('<') {
        text.push_str(&rest[..start]);
        rest = &rest[start..];
        rest = match rest.strip_prefix("<!--") {
            Some(comment) => comment.find("-->").map_or("", |end| &comment[end + 3..]),
            None => {
                let (tag, after) = split_tag(&rest[1..]);
                // Markdown の改行と同じく、`<br>` は空白として数える。
                if tag
                    .get(..2)
                    .is_some_and(|name| name.eq_ignore_ascii_case("br"))
                    && !tag[2..].starts_with(|c: char| c.is_ascii_alphanumeric())
                {
                    text.push(' ');
                }
                after
            }
        };
    }
    text.push_str(rest);
    decode_entities(&text)
}

/// 名前付き文字参照の表を持たないため、`&...;` を1つずつ pulldown-cmark に渡し、Markdown 側と同じ表でデコードする。
fn decode_entities(source: &str) -> String {
    let mut decoded = String::new();
    let mut rest = source;
    while let Some(start) = rest.find('&') {
        decoded.push_str(&rest[..start]);
        rest = &rest[start..];
        let reference = rest[1..]
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '#'))
            .filter(|&end| rest[1 + end..].starts_with(';'))
            .map(|end| &rest[..end + 2]);
        let Some(reference) = reference else {
            decoded.push('&');
            rest = &rest[1..];
            continue;
        };
        for event in Parser::new(reference) {
            if let Event::Text(text) = event {
                decoded.push_str(&text);
            }
        }
        rest = &rest[reference.len()..];
    }
    decoded.push_str(rest);
    decoded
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
        let existing = [
            Path::new("docs/adrs/002.md"),
            Path::new("docs/adrs/002.html"),
            Path::new("docs/assets/doc.css"),
            Path::new("README.md"),
        ];
        check_pair(
            Path::new("docs/adrs/001"),
            markdown,
            html,
            &|path: &Path| {
                if existing.contains(&path) {
                    Target::Found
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
        assert_eq!(target, Target::Found);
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
    fn reports_broken_links_in_raw_html_of_markdown() {
        assert_eq!(
            problems(
                &format!(
                    "{MARKDOWN}\n<img src=\"missing.png\">\n\nSee <a href=\"003.md\">ADR 3</a>.\n"
                ),
                HTML
            ),
            [
                "docs/adrs/001.md: link target `missing.png` does not exist",
                "docs/adrs/001.md: link target `003.md` does not exist",
            ]
        );
    }

    #[test]
    fn reports_raw_html_headings_of_markdown_missing_from_the_html() {
        assert_eq!(
            problems(&format!("{MARKDOWN}\n<h2>Context</h2>\n"), HTML),
            ["docs/adrs/001.html: heading 3 is nothing, but the markdown has h2 `Context`"]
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
}
