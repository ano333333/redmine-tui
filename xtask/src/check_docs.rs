//! `docs/` の設計文書について、同名のMarkdownとHTMLの対応、ローカルリンク、共通CSSの使い方を検査する。

use std::collections::BTreeSet;
use std::fs;
use std::path::{Component, Path, PathBuf};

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
    let mut stems = BTreeSet::new();
    for entry in WalkDir::new(DOCS_DIR)
        .into_iter()
        .filter_entry(|entry| !entry.path().starts_with(ASSETS_DIR))
    {
        let entry = entry.map_err(|err| err.to_string())?;
        let path = entry.path();
        if path
            .extension()
            .is_some_and(|ext| ext == "md" || ext == "html")
        {
            stems.insert(path.with_extension(""));
        }
    }

    let mut problems = Vec::new();
    for stem in stems {
        let markdown_path = stem.with_extension("md");
        let html_path = stem.with_extension("html");
        let (markdown, html) = match (read(&markdown_path)?, read(&html_path)?) {
            (Some(markdown), Some(html)) => (markdown, html),
            (Some(_), None) => {
                problems.push(format!(
                    "{}: missing {}",
                    markdown_path.display(),
                    html_path.display()
                ));
                continue;
            }
            (None, _) => {
                problems.push(format!(
                    "{}: missing {}",
                    html_path.display(),
                    markdown_path.display()
                ));
                continue;
            }
        };
        problems.extend(check_pair(&stem, &markdown, &html, &|path: &Path| {
            path.exists()
        }));
    }

    if problems.is_empty() {
        Ok(())
    } else {
        Err(problems.join("\n"))
    }
}

fn read(path: &Path) -> Result<Option<String>, String> {
    if !path.exists() {
        return Ok(None);
    }
    fs::read_to_string(path)
        .map(Some)
        .map_err(|err| format!("failed to read {}: {err}", path.display()))
}

/// `stem` は拡張子を除いたワークスペースからのパスで、リンクの起点と報告の名前に使う。
fn check_pair(
    stem: &Path,
    markdown: &str,
    html: &str,
    exists: &dyn Fn(&Path) -> bool,
) -> Vec<String> {
    let markdown_label = stem.with_extension("md").display().to_string();
    let html_label = stem.with_extension("html").display().to_string();
    let dir = stem.parent().unwrap_or(Path::new(""));
    let (markdown_headings, markdown_links) = parse_markdown(markdown);
    let page = parse_html(html);
    let mut problems = Vec::new();

    if let Some(problem) = compare_headings(&markdown_headings, &page.headings) {
        problems.push(format!("{html_label}: {problem}"));
    }
    if !page
        .stylesheets
        .iter()
        .any(|href| resolve(dir, href) == Path::new(STYLESHEET))
    {
        problems.push(format!("{html_label}: does not load {STYLESHEET}"));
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
            if let Some(target) = local_target(link)
                && !exists(&resolve(dir, target))
            {
                problems.push(format!("{label}: link target `{link}` does not exist"));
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

fn resolve(dir: &Path, target: &str) -> PathBuf {
    let mut resolved = PathBuf::new();
    for component in dir.join(target).components() {
        match component {
            Component::ParentDir => {
                resolved.pop();
            }
            Component::CurDir => {}
            other => resolved.push(other),
        }
    }
    resolved
}

/// コードブロックとコードスパンの中の見出しやリンクは読まない。
fn parse_markdown(source: &str) -> (Vec<Heading>, Vec<String>) {
    let mut headings = Vec::new();
    let mut links = Vec::new();
    let mut fence: Option<&str> = None;
    for line in source.lines() {
        let trimmed = line.trim_start();
        if let Some(marker) = fence {
            if trimmed.starts_with(marker) {
                fence = None;
            }
            continue;
        }
        if let Some(marker) = ["```", "~~~"].into_iter().find(|m| trimmed.starts_with(m)) {
            fence = Some(marker);
            continue;
        }
        let level = line.chars().take_while(|&c| c == '#').count();
        if (1..=6).contains(&level) && line[level..].starts_with(' ') {
            let content = line[level..].trim().trim_end_matches('#').trim_end();
            headings.push(Heading {
                level,
                text: normalize(&markdown_inline_text(content)),
            });
        }
        let text = without_code_spans(line);
        let mut rest = text.as_str();
        while let Some(start) = rest.find("](") {
            rest = &rest[start + 2..];
            let end = rest.find(')').unwrap_or(rest.len());
            let target = rest[..end].split_whitespace().next().unwrap_or_default();
            links.push(target.trim_matches(['<', '>']).to_string());
            rest = &rest[end..];
        }
    }
    (headings, links)
}

/// コードスパンの中身をリンクとして読まないよう、中身を空白で伏せる。
fn without_code_spans(line: &str) -> String {
    let mut result = String::new();
    let mut in_code = false;
    for c in line.chars() {
        if c == '`' {
            in_code = !in_code;
            result.push(c);
        } else if in_code {
            result.push(' ');
        } else {
            result.push(c);
        }
    }
    result
}

/// 見出しをHTMLで表示される文字列に寄せる。強調とリンクのURL、エスケープの `\` を除く。
fn markdown_inline_text(source: &str) -> String {
    let mut text = String::new();
    let mut chars = source.chars().peekable();
    let mut in_code = false;
    while let Some(c) = chars.next() {
        match c {
            '`' => in_code = !in_code,
            _ if in_code => text.push(c),
            '\\' => text.extend(chars.next()),
            '*' | '[' => {}
            ']' if chars.peek() == Some(&'(') => {
                for c in chars.by_ref() {
                    if c == ')' {
                        break;
                    }
                }
            }
            _ => text.push(c),
        }
    }
    text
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
        let end = rest.find('>').unwrap_or(rest.len() - 1);
        let tag = &rest[1..end];
        rest = &rest[end + 1..];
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
        match name.as_str() {
            "style" => page.has_style = true,
            "link" if attribute("rel") == Some("stylesheet") => {
                page.stylesheets
                    .extend(attribute("href").map(str::to_string));
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                // 開始と終了のレベルが食い違っていても、次の見出しまで読み進めない。
                let content_end = rest.find("</h").unwrap_or(rest.len());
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

fn html_text(source: &str) -> String {
    let mut text = String::new();
    let mut in_tag = false;
    for c in source.chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => text.push(c),
            _ => {}
        }
    }
    decode_entities(&text)
}

fn decode_entities(source: &str) -> String {
    source
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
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
        ];
        check_pair(
            Path::new("docs/adrs/001"),
            markdown,
            html,
            &|path: &Path| existing.contains(&path),
        )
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
}
