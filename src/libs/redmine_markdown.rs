//! Redmine式のMarkdownを、単独の画像の段落と、`{{collapse}}`や`<details>`の折りたたみと、それ以外の文章に分ける。

use std::ops::Range;

use html5gum::{DefaultEmitter, Span, Token as HtmlToken, Tokenizer};
use pulldown_cmark::{Event, LinkType, Options, Parser, Tag, TagEnd};

/// 本文の一部。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RedmineBlock {
    /// tui-markdownで描く文章。
    Text(String),
    /// 画像1つだけからなる段落。`alt`は説明、`dest`は参照先、`source`は段落の末尾の改行を含む元のMarkdown。
    Image {
        alt: String,
        dest: String,
        source: String,
    },
    /// Redmineの折りたたみ。
    Collapsible {
        closed: Label,
        opened: Label,
        open: bool,
        children: Vec<RedmineBlock>,
    },
}

/// 見出し。既定の見出しは表示する言語で決まるので、種類だけ持つ。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Label {
    Text(String),
    Show,
    Hide,
    Details,
}

/// `markdown`を解析し、最上位の段落のうち画像1つだけからなるものを画像のブロックに、
/// `{{collapse}}`と`<details>`を折りたたみのブロックにする。
///
/// `{{collapse}}`は、コードの外で行頭から始まり、前後が文章の端か空行のときだけ閉じた折りたたみにする。
/// Redmineは見出しやリストの直後のものも折りたたむが、ここでは文章に残す。
/// `<details>`は最上位のHTMLブロックの中のタグだけを折りたたみにし、最初の`<summary>`を見出しにする。
/// 閉じていない`<details>`は文章の終わりで閉じ、対応する`<details>`のない`</details>`は文章に残す。
/// 文中の画像やマクロやタグ、リストや引用の中の画像やタグ、コードブロックの中の記法は文章に残す。
/// エスケープした`!{{collapse}}`はコードの外では`!`を除いた文章にする。空白だけの文章は返さない。
/// 文章と画像の`source`は、`\r`を除き、段落の中の1つだけの改行をhard breakに、コードの外の`$`を`\$`に書き換えた後のMarkdown。
/// 折りたたみは`MAX_FOLD_DEPTH`段まで入れ子にし、それより深い`{{collapse}}`と`<details>`のタグは文章に残す。
pub fn parse(markdown: &str) -> Vec<RedmineBlock> {
    parse_at(markdown, 0)
}

// 折りたたみの組み立て、描画、破棄はどれも入れ子の深さだけ再帰するため、深い入れ子でスタックがあふれないよう段数を抑える。
const MAX_FOLD_DEPTH: usize = 32;

/// `depth`段の折りたたみの中にある`markdown`を解析する。
fn parse_at(markdown: &str, depth: usize) -> Vec<RedmineBlock> {
    // Redmineは解析の前に`\r`を除く。
    let markdown = markdown.replace('\r', "");
    let markdown = markdown.as_str();
    let mut tree = Tree::new(depth);
    let mut copied = 0;
    for (range, token) in tokens(markdown) {
        // 空行を含むHTMLブロックの中のマクロのように、前のトークンと重なるものは文章に残す。
        if range.start < copied {
            continue;
        }
        tree.push_text(&markdown[copied..range.start]);
        copied = range.end;
        match token {
            Token::Drop => {}
            Token::Collapse(collapse) => match tree.depth() {
                Some(depth) => tree.push_block(collapse.to_block(depth)),
                None => tree.push_text(&markdown[range]),
            },
            Token::DetailsOpen { open } => {
                if !tree.open(open) {
                    tree.push_text(&markdown[range]);
                }
            }
            Token::Summary { label, source } => {
                if !tree.set_label(label) {
                    tree.push_text(&source);
                }
            }
            Token::DetailsClose => {
                if !tree.close() {
                    tree.push_text(&markdown[range]);
                }
            }
        }
    }
    tree.push_text(&markdown[copied..]);
    tree.finish()
}

/// 折りたたみの区切りになる記法。
enum Token {
    /// エスケープの`!`。
    Drop,
    Collapse(Collapse),
    DetailsOpen {
        open: bool,
    },
    /// `<summary>…</summary>`。`source`はエスケープの`!`を除いた元の文章。
    Summary {
        label: String,
        source: String,
    },
    DetailsClose,
}

/// 折りたたみの区切りを元の文章の順に返す。
fn tokens(markdown: &str) -> Vec<(Range<usize>, Token)> {
    let scan = Scan::new(markdown);
    let mut tokens = Vec::new();
    // マクロもコードの範囲も前から順に並び、コードの範囲は重ならないので、見る位置を進めながら比べる。
    let mut code = scan.code.iter().peekable();
    // Redmineはマクロを、Markdownの解析の前に元の文章から探す。
    for found in find_macros(markdown) {
        while code.next_if(|code| code.end <= found.range.start).is_some() {}
        if !markdown[found.name.clone()].eq_ignore_ascii_case("collapse")
            || code
                .peek()
                .is_some_and(|code| code.contains(&found.range.start))
        {
            continue;
        }
        if found.escaped {
            tokens.push((found.range.start..found.range.start + 1, Token::Drop));
        } else if stands_alone(markdown, &found.range) {
            let collapse = Collapse::from_match(markdown, &found);
            tokens.push((found.range, Token::Collapse(collapse)));
        }
    }
    let drops: Vec<usize> = tokens
        .iter()
        .filter(|(_, token)| matches!(token, Token::Drop))
        .map(|(range, _)| range.start)
        .collect();
    let collapses: Vec<Range<usize>> = tokens
        .iter()
        .filter(|(_, token)| matches!(token, Token::Collapse(_)))
        .map(|(range, _)| range.clone())
        .collect();
    for block in scan.html_blocks {
        // 折りたたみの本文のHTMLは、本文を解析するときに扱う。
        if !contains(&collapses, block.start) {
            tokens.extend(details_tags(markdown, block, &drops));
        }
    }
    tokens.sort_by_key(|(range, _)| range.start);
    tokens
}

/// 前から順に並んだ重ならない`ranges`のどれかが`position`を含むか。
fn contains(ranges: &[Range<usize>], position: usize) -> bool {
    ranges
        .get(ranges.partition_point(|range| range.end <= position))
        .is_some_and(|range| range.contains(&position))
}

/// HTMLブロックの中の`<details>`、`</details>`、`<summary>…</summary>`。
/// `drops`は前から順に並んだエスケープの`!`の位置。
fn details_tags(
    markdown: &str,
    block: Range<usize>,
    drops: &[usize],
) -> Vec<(Range<usize>, Token)> {
    // `<summary>`の中のエスケープの`!`は`parse_at`で除けないので、除いてから読む。
    let drops = &drops[drops.partition_point(|drop| *drop < block.start)
        ..drops.partition_point(|drop| *drop < block.end)];
    let mut source = String::with_capacity(block.len());
    let mut copied = block.start;
    for drop in drops {
        source.push_str(&markdown[copied..*drop]);
        copied = drop + 1;
    }
    source.push_str(&markdown[copied..block.end]);
    // 除いた後の文章での各`!`の位置。タグの位置を元の文章の位置に戻すために使う。
    let removed: Vec<usize> = drops
        .iter()
        .enumerate()
        .map(|(count, drop)| drop - block.start - count)
        .collect();
    let original = |position: usize| {
        block.start + position + removed.partition_point(|removed| *removed < position)
    };
    let mut emitter = DefaultEmitter::<usize>::new_with_span();
    // `<textarea>`や`<script>`などの中のタグに見える文字列を、ブラウザと同じく文字列として読む。
    emitter.naively_switch_states(true);
    let html: Vec<HtmlToken<usize>> = Tokenizer::new_with_emitter(source.as_str(), emitter)
        .map(|token| match token {
            Ok(token) => token,
            Err(never) => match never {},
        })
        .collect();
    let summary_ends = summary_ends(&html);
    let mut tags = Vec::new();
    let mut index = 0;
    while index < html.len() {
        let current = &html[index];
        index += 1;
        let (span, token) = match current {
            HtmlToken::StartTag(tag) if tag.name == b"details" => (
                tag.span,
                Token::DetailsOpen {
                    open: tag.attributes.contains_key(b"open".as_slice()),
                },
            ),
            HtmlToken::EndTag(tag) if tag.name == b"details" => (tag.span, Token::DetailsClose),
            HtmlToken::StartTag(tag) if tag.name == b"summary" => {
                let Some(summary_end) = summary_ends[index - 1] else {
                    continue;
                };
                let label: Vec<u8> = html[index..summary_end.label_end]
                    .iter()
                    .filter_map(|token| match token {
                        HtmlToken::String(text) => Some(text.as_slice()),
                        _ => None,
                    })
                    .flatten()
                    .copied()
                    .collect();
                index = summary_end.next;
                let label = String::from_utf8_lossy(&label).trim().to_string();
                let span = Span {
                    start: tag.span.start,
                    end: summary_end.end,
                };
                (
                    span,
                    Token::Summary {
                        label,
                        source: source[span.start..span.end].to_string(),
                    },
                )
            }
            _ => continue,
        };
        tags.push((original(span.start)..original(span.end), token));
    }
    tags
}

/// `<summary>`の見出しの終わり。
#[derive(Clone, Copy)]
struct SummaryEnd {
    /// 見出しの文字の後ろの閉じタグの位置。
    label_end: usize,
    /// 次に読むトークンの位置。囲む`<details>`の`</details>`は折りたたみを閉じるために読み残す。
    next: usize,
    /// `<summary>`の範囲の終わりの文字の位置。
    end: usize,
}

/// 各`<summary>`の位置に、ブラウザと同じく`</summary>`か囲む`<details>`の`</details>`の先に来るほうを求める。
/// `<summary>`ごとに後ろを探し直さないよう、終わりの見つかっていない`<summary>`を積んで前から一度だけ読む。
fn summary_ends(html: &[HtmlToken<usize>]) -> Vec<Option<SummaryEnd>> {
    let mut ends = vec![None; html.len()];
    // `<summary>`の位置とその外側の`<details>`の深さ。深さは積んだ順に減らない。
    let mut pending: Vec<(usize, isize)> = Vec::new();
    let mut depth = 0isize;
    for (index, token) in html.iter().enumerate() {
        match token {
            HtmlToken::StartTag(tag) if tag.name == b"summary" => pending.push((index, depth)),
            HtmlToken::StartTag(tag) if tag.name == b"details" => depth += 1,
            HtmlToken::EndTag(tag) if tag.name == b"summary" => {
                for (start, _) in pending.drain(..) {
                    ends[start] = Some(SummaryEnd {
                        label_end: index,
                        next: index + 1,
                        end: tag.span.end,
                    });
                }
            }
            HtmlToken::EndTag(tag) if tag.name == b"details" => {
                depth -= 1;
                while let Some((start, _)) = pending.pop_if(|(_, outer)| *outer > depth) {
                    ends[start] = Some(SummaryEnd {
                        label_end: index,
                        next: index,
                        end: tag.span.start,
                    });
                }
            }
            _ => {}
        }
    }
    ends
}

/// 開いている`<details>`を積み、閉じたときに折りたたみのブロックにする。
struct Tree {
    root: Container,
    details: Vec<Details>,
    /// `root`を囲む折りたたみの段数。
    base: usize,
    /// 段数の上限を超えたため文章に残した、閉じていない`<details>`の数。
    overflow: usize,
}

impl Tree {
    fn new(base: usize) -> Self {
        Self {
            root: Container::default(),
            details: Vec::new(),
            base,
            overflow: 0,
        }
    }

    /// 次の折りたたみを置ける場合に、その外側の段数を返す。
    fn depth(&self) -> Option<usize> {
        let depth = self.base + self.details.len();
        (self.overflow == 0 && depth < MAX_FOLD_DEPTH).then_some(depth)
    }

    fn current(&mut self) -> &mut Container {
        match self.details.last_mut() {
            Some(details) => &mut details.container,
            None => &mut self.root,
        }
    }

    fn push_text(&mut self, text: &str) {
        self.current().text.push_str(text);
    }

    fn push_block(&mut self, block: RedmineBlock) {
        let container = self.current();
        container.flush();
        container.blocks.push(block);
    }

    /// 段数の上限を超えなければ`<details>`を開く。
    fn open(&mut self, open: bool) -> bool {
        if self.depth().is_none() {
            self.overflow += 1;
            return false;
        }
        self.details.push(Details {
            open,
            label: None,
            container: Container::default(),
        });
        true
    }

    /// 開いている`<details>`に見出しがまだなければ`label`を見出しにする。
    fn set_label(&mut self, label: String) -> bool {
        match self.details.last_mut() {
            Some(details) if self.overflow == 0 && details.label.is_none() => {
                details.label = Some(Label::Text(label));
                true
            }
            _ => false,
        }
    }

    /// 開いている`<details>`があれば閉じる。文章に残した`<details>`に対応するものは閉じない。
    fn close(&mut self) -> bool {
        if self.overflow > 0 {
            self.overflow -= 1;
            return false;
        }
        let Some(details) = self.details.pop() else {
            return false;
        };
        let label = details.label.unwrap_or(Label::Details);
        self.push_block(RedmineBlock::Collapsible {
            closed: label.clone(),
            opened: label,
            open: details.open,
            children: details.container.into_blocks(),
        });
        true
    }

    fn finish(mut self) -> Vec<RedmineBlock> {
        self.overflow = 0;
        while self.close() {}
        self.root.into_blocks()
    }
}

struct Details {
    open: bool,
    label: Option<Label>,
    container: Container,
}

/// 解析したブロックと、まだ解析していない後ろの文章。
#[derive(Default)]
struct Container {
    blocks: Vec<RedmineBlock>,
    text: String,
}

impl Container {
    fn flush(&mut self) {
        self.blocks
            .extend(parse_text(&std::mem::take(&mut self.text)));
    }

    fn into_blocks(mut self) -> Vec<RedmineBlock> {
        self.flush();
        self.blocks
    }
}

/// 最上位の段落のうち画像1つだけからなるものを画像のブロックにし、残りを文章にする。
fn parse_text(markdown: &str) -> Vec<RedmineBlock> {
    let markdown = with_hard_breaks(markdown);
    let markdown = markdown.as_str();
    let mut blocks = Vec::new();
    let mut text_start = 0;
    for (range, alt, dest) in standalone_images(markdown) {
        push_text(&mut blocks, &markdown[text_start..range.start]);
        blocks.push(RedmineBlock::Image {
            alt,
            dest,
            source: markdown[range.clone()].to_string(),
        });
        text_start = range.end;
    }
    push_text(&mut blocks, &markdown[text_start..]);
    blocks
}

/// コードの範囲と最上位のHTMLブロックの範囲。
struct Scan {
    code: Vec<Range<usize>>,
    html_blocks: Vec<Range<usize>>,
}

impl Scan {
    fn new(markdown: &str) -> Self {
        let mut scan = Self {
            code: Vec::new(),
            html_blocks: Vec::new(),
        };
        let mut depth = 0usize;
        let options = parse_options().difference(Options::ENABLE_MATH);
        for (event, range) in Parser::new_ext(markdown, options).into_offset_iter() {
            match event {
                Event::Start(Tag::HtmlBlock) if depth == 0 => scan.html_blocks.push(range),
                Event::Start(Tag::CodeBlock(_)) | Event::Code(_) => scan.code.push(range),
                _ => {}
            }
            match event {
                Event::Start(_) => depth += 1,
                Event::End(_) => depth -= 1,
                _ => {}
            }
        }
        scan
    }
}

/// `range`が行頭から行末までを占め、前後の行が文章の端か空行か。
fn stands_alone(markdown: &str, range: &Range<usize>) -> bool {
    let before = &markdown[..range.start];
    let after = &markdown[range.end..];
    let blank_before = match before.strip_suffix('\n') {
        Some(before) => before.rsplit('\n').next().is_some_and(is_blank),
        None => before.is_empty(),
    };
    let blank_after = match after.strip_prefix('\n') {
        Some(after) => after.split('\n').next().is_some_and(is_blank),
        None => after.is_empty(),
    };
    blank_before && blank_after
}

fn is_blank(line: &str) -> bool {
    line.trim_ascii().is_empty()
}

/// `{{collapse}}`マクロの引数と本文。
struct Collapse {
    args: Option<String>,
    block: Option<String>,
}

impl Collapse {
    fn from_match(markdown: &str, found: &MacroMatch) -> Self {
        Self {
            args: found.args.clone().map(|args| markdown[args].to_string()),
            block: found.block.clone().map(|block| markdown[block].to_string()),
        }
    }

    /// Redmineの`collapse`マクロと同じく、引数がなければ既定の見出しにし、本文を別の文書として解析する。
    /// `depth`はこの折りたたみの外側の段数。
    fn to_block(&self, depth: usize) -> RedmineBlock {
        let args = self.args.as_deref().map(split_args).unwrap_or_default();
        let label =
            |arg: Option<&String>, default| arg.map_or(default, |arg| Label::Text(arg.clone()));
        RedmineBlock::Collapsible {
            closed: label(args.first(), Label::Show),
            opened: label(args.get(1).or(args.first()), Label::Hide),
            open: false,
            children: parse_at(
                self.block.as_deref().unwrap_or_default().trim_ascii(),
                depth + 1,
            ),
        }
    }
}

/// Redmineの`MACROS_RE`に一致したマクロの範囲。`range`はエスケープの`!`を含む。
struct MacroMatch {
    range: Range<usize>,
    escaped: bool,
    name: Range<usize>,
    args: Option<Range<usize>>,
    block: Option<Range<usize>>,
}

/// Redmineの`MACROS_RE`で`gsub`するのと同じく、前から重ならないようにマクロを探す。
fn find_macros(markdown: &str) -> Vec<MacroMatch> {
    let closes = MacroCloses::new(markdown);
    let mut found = Vec::new();
    let mut position = 0;
    while let Some(offset) = markdown[position..].find(['!', '{']) {
        let start = position + offset;
        match closes.macro_at(start) {
            Some(matched) => {
                position = matched.range.end;
                found.push(matched);
            }
            None => position = start + 1,
        }
    }
    found
}

/// マクロの閉じになりうる位置。候補ごとに残りの文章を読み直さないよう、最初に一度だけ集める。
struct MacroCloses<'a> {
    markdown: &'a str,
    /// `\n}}`の`\n`の位置。
    blocks: Vec<usize>,
    /// `)}}`の`)`の位置。
    args: Vec<usize>,
    newlines: Vec<usize>,
}

impl<'a> MacroCloses<'a> {
    fn new(markdown: &'a str) -> Self {
        let positions = |pattern: &str| {
            markdown
                .match_indices(pattern)
                .map(|(index, _)| index)
                .collect::<Vec<_>>()
        };
        Self {
            markdown,
            blocks: positions("\n}}"),
            args: positions(")}}"),
            newlines: positions("\n"),
        }
    }

    /// `!?{{name(args)?(\n block \n)?}}`の形で、引数は改行を含まない最短の`)`まで、本文は最短の`\n}}`までを読む。
    fn macro_at(&self, start: usize) -> Option<MacroMatch> {
        let bytes = self.markdown.as_bytes();
        let escaped = bytes[start] == b'!';
        let open = start + usize::from(escaped);
        if !bytes[open..].starts_with(b"{{") {
            return None;
        }
        let name_start = open + 2;
        let name_end = name_start
            + bytes[name_start..]
                .iter()
                .take_while(|byte| byte.is_ascii_alphanumeric() || **byte == b'_')
                .count();
        if name_end == name_start {
            return None;
        }
        let (args, (block, end)) = match self.args_close(name_end) {
            Some(close) => (Some(name_end + 1..close), self.macro_end(close + 1)?),
            None => (None, self.macro_end(name_end)?),
        };
        Some(MacroMatch {
            range: start..end,
            escaped,
            name: name_start..name_end,
            args,
            block,
        })
    }

    /// `(`と同じ行の`)`のうち、後ろに本文と閉じが続く最初のものの位置。
    fn args_close(&self, name_end: usize) -> Option<usize> {
        if self.markdown.as_bytes().get(name_end) != Some(&b'(') {
            return None;
        }
        let args_start = name_end + 1;
        let line_end = first_at(&self.newlines, args_start).unwrap_or(self.markdown.len());
        // `)`の後ろが`}}`でも`\n`でもなければ閉じられない。`\n`が続く`)`は行末のひとつだけ。
        first_at(&self.args, args_start)
            .filter(|close| *close < line_end)
            .or_else(|| {
                let close = line_end.checked_sub(1)?;
                (close >= args_start
                    && self.markdown.as_bytes()[close] == b')'
                    && self.macro_end(line_end).is_some())
                .then_some(close)
            })
    }

    /// `position`から本文と閉じの`}}`を読み、本文の範囲とマクロの終わりを返す。
    fn macro_end(&self, position: usize) -> Option<(Option<Range<usize>>, usize)> {
        let rest = &self.markdown[position..];
        if rest.starts_with("}}") {
            return Some((None, position + 2));
        }
        if !rest.starts_with('\n') {
            return None;
        }
        let newline = first_at(&self.blocks, position + 1)?;
        Some((Some(position..newline + 1), newline + 3))
    }
}

/// 昇順の`positions`のうち、`position`以降で最初のもの。
fn first_at(positions: &[usize], position: usize) -> Option<usize> {
    positions
        .get(positions.partition_point(|found| *found < position))
        .copied()
}

/// Redmineのマクロの引数と同じく、引用符の外のカンマで分け、末尾の空の引数を除き、囲む引用符を外す。
fn split_args(args: &str) -> Vec<String> {
    let mut pieces = Vec::new();
    let mut start = 0;
    // カンマは後ろに続く`"`が偶数個のときだけ区切りになる。カンマごとに数え直さないよう、前から数えた個数を全体から引く。
    let mut quotes_after = args.matches('"').count();
    let mut counted = 0;
    for (comma, _) in args.match_indices(',') {
        quotes_after -= args[counted..comma].matches('"').count();
        counted = comma;
        if !quotes_after.is_multiple_of(2) {
            continue;
        }
        pieces.push(args[start..comma].trim_end_matches(|c: char| c.is_ascii_whitespace()));
        start = args.len()
            - args[comma + 1..]
                .trim_start_matches(|c: char| c.is_ascii_whitespace())
                .len();
    }
    pieces.push(&args[start..]);
    while pieces.last().is_some_and(|piece| piece.is_empty()) {
        pieces.pop();
    }
    pieces
        .into_iter()
        .map(|piece| {
            let piece = match piece
                .strip_prefix('"')
                .and_then(|piece| piece.strip_suffix('"'))
            {
                Some(inner) => inner,
                None => piece,
            };
            piece.replace("\"\"", "\"")
        })
        .collect()
}

/// soft breakの改行の前に空白2つを足してhard breakにし、コードの外の`$`をエスケープする。
fn with_hard_breaks(markdown: &str) -> String {
    // Redmineは`common_mark_enable_hardbreaks`が既定でtrueのため、段落の中の1つだけの改行を`<br>`で描く。
    // tui-markdownはsoft breakを空白で描くので、Redmineと同じ行の分け方になるようMarkdownの側で書き換える。
    let mut rewritten = String::with_capacity(markdown.len());
    let mut copied = 0;
    // コードブロックと自動リンクの中では`\`がエスケープにならないため、`$`を書き換えない。
    let mut in_literal = false;
    // Redmineは数式の拡張を使わないため、`$`を文字として解析する。
    // tui-markdownは`$…$`を数式として描き、間の改行を落とすので、`$`をエスケープして文字のまま渡す。
    let options = parse_options().difference(Options::ENABLE_MATH);
    for (event, range) in Parser::new_ext(markdown, options).into_offset_iter() {
        match event {
            Event::Start(Tag::CodeBlock(_))
            | Event::Start(Tag::Link {
                link_type: LinkType::Autolink | LinkType::Email,
                ..
            }) => in_literal = true,
            Event::End(TagEnd::CodeBlock | TagEnd::Link) => in_literal = false,
            Event::SoftBreak => {
                if let Some(offset) = markdown[range.clone()].find('\n') {
                    let newline = range.start + offset;
                    rewritten.push_str(&markdown[copied..newline]);
                    rewritten.push_str("  ");
                    copied = newline;
                }
            }
            Event::Text(_) if !in_literal => {
                for (offset, _) in markdown[range.clone()].match_indices('$') {
                    let dollar = range.start + offset;
                    if markdown[..dollar].ends_with('\\') {
                        continue;
                    }
                    rewritten.push_str(&markdown[copied..dollar]);
                    rewritten.push('\\');
                    copied = dollar;
                }
            }
            _ => {}
        }
    }
    rewritten.push_str(&markdown[copied..]);
    rewritten
}

fn push_text(blocks: &mut Vec<RedmineBlock>, text: &str) {
    if !text.trim().is_empty() {
        blocks.push(RedmineBlock::Text(text.to_string()));
    }
}

/// 最上位の段落のうち、画像1つだけからなるものの範囲、説明、参照先を返す。
fn standalone_images(markdown: &str) -> Vec<(Range<usize>, String, String)> {
    let mut images = Vec::new();
    let mut depth = 0usize;
    let mut paragraph: Option<ParagraphScan> = None;
    for (event, range) in Parser::new_ext(markdown, parse_options()).into_offset_iter() {
        match event {
            Event::Start(Tag::Paragraph) if depth == 0 => {
                depth += 1;
                paragraph = Some(ParagraphScan::new(range));
            }
            Event::End(TagEnd::Paragraph) if depth == 1 => {
                depth -= 1;
                if let Some(image) = paragraph.take().and_then(ParagraphScan::into_image) {
                    images.push(image);
                }
            }
            Event::Start(tag) => {
                depth += 1;
                if let Some(scan) = paragraph.as_mut() {
                    scan.start(tag);
                }
            }
            Event::End(tag) => {
                depth -= 1;
                if let Some(scan) = paragraph.as_mut() {
                    scan.end(tag);
                }
            }
            event => {
                if let Some(scan) = paragraph.as_mut() {
                    scan.inline(event);
                }
            }
        }
    }
    images
}

/// 段落の中身が画像1つだけかを、イベントを受け取りながら調べる。
struct ParagraphScan {
    range: Range<usize>,
    image: Option<(String, String)>,
    in_image: bool,
    only_image: bool,
}

impl ParagraphScan {
    fn new(range: Range<usize>) -> Self {
        Self {
            range,
            image: None,
            in_image: false,
            only_image: true,
        }
    }

    fn start(&mut self, tag: Tag<'_>) {
        match tag {
            Tag::Image { dest_url, .. } if self.image.is_none() && !self.in_image => {
                self.in_image = true;
                self.image = Some((String::new(), dest_url.into_string()));
            }
            _ if self.in_image => {}
            _ => self.only_image = false,
        }
    }

    fn end(&mut self, tag: TagEnd) {
        if tag == TagEnd::Image && self.in_image {
            self.in_image = false;
        }
    }

    fn inline(&mut self, event: Event<'_>) {
        match (&mut self.image, self.in_image, event) {
            (Some((alt, _)), true, Event::Text(text) | Event::Code(text)) => alt.push_str(&text),
            (_, true, _) => {}
            (_, false, Event::Text(text)) if text.trim().is_empty() => {}
            _ => self.only_image = false,
        }
    }

    fn into_image(self) -> Option<(Range<usize>, String, String)> {
        let (alt, dest) = self.image?;
        self.only_image.then_some((self.range, alt, dest))
    }
}

/// tui-markdownの`from_str_with_options`と同じ拡張。段落の区切りを同じに解釈するため合わせる。
fn parse_options() -> Options {
    Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_HEADING_ATTRIBUTES
        | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS
        | Options::ENABLE_SUPERSCRIPT
        | Options::ENABLE_SUBSCRIPT
        | Options::ENABLE_MATH
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_DEFINITION_LIST
        | Options::ENABLE_GFM
        | Options::ENABLE_TABLES
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(alt: &str, dest: &str, source: &str) -> RedmineBlock {
        RedmineBlock::Image {
            alt: alt.to_string(),
            dest: dest.to_string(),
            source: source.to_string(),
        }
    }

    fn text(text: &str) -> RedmineBlock {
        RedmineBlock::Text(text.to_string())
    }

    fn collapsible(closed: Label, opened: Label, children: Vec<RedmineBlock>) -> RedmineBlock {
        RedmineBlock::Collapsible {
            closed,
            opened,
            open: false,
            children,
        }
    }

    fn details(label: Label, open: bool, children: Vec<RedmineBlock>) -> RedmineBlock {
        RedmineBlock::Collapsible {
            closed: label.clone(),
            opened: label,
            open,
            children,
        }
    }

    fn label(text: &str) -> Label {
        Label::Text(text.to_string())
    }

    #[test]
    fn single_newline_in_a_paragraph_becomes_a_hard_break() {
        assert_eq!(parse("line1\nline2"), vec![text("line1  \nline2")]);
    }

    #[test]
    fn single_newline_in_a_list_item_becomes_a_hard_break() {
        assert_eq!(parse("- line1\n  line2"), vec![text("- line1  \n  line2")]);
    }

    #[test]
    fn single_newline_in_a_blockquote_becomes_a_hard_break() {
        assert_eq!(parse("> line1\n> line2"), vec![text("> line1  \n> line2")]);
    }

    #[test]
    fn newline_in_a_fenced_code_block_is_unchanged() {
        let markdown = "```\nline1\nline2\n```";

        assert_eq!(parse(markdown), vec![text(markdown)]);
    }

    #[test]
    fn newline_in_an_html_block_is_unchanged() {
        let markdown = "<div>\nline1\nline2\n</div>";

        assert_eq!(parse(markdown), vec![text(markdown)]);
    }

    #[test]
    fn two_space_hard_break_is_not_doubled() {
        let markdown = "line1  \nline2";

        assert_eq!(parse(markdown), vec![text(markdown)]);
    }

    #[test]
    fn backslash_hard_break_is_not_doubled() {
        let markdown = "line1\\\nline2";

        assert_eq!(parse(markdown), vec![text(markdown)]);
    }

    #[test]
    fn carriage_return_is_removed_before_the_hard_break() {
        assert_eq!(parse("line1\r\nline2"), vec![text("line1  \nline2")]);
    }

    #[test]
    fn blank_line_between_paragraphs_is_unchanged() {
        let markdown = "para1\n\npara2";

        assert_eq!(parse(markdown), vec![text(markdown)]);
    }

    #[test]
    fn newline_between_dollar_signs_becomes_a_hard_break() {
        assert_eq!(
            parse("US$5 and\nEUR$6"),
            vec![text("US\\$5 and  \nEUR\\$6")]
        );
    }

    #[test]
    fn dollar_sign_in_code_is_not_escaped() {
        let markdown = "`$a$`\n\n```\n$b$\n```";

        assert_eq!(parse(markdown), vec![text(markdown)]);
    }

    #[test]
    fn dollar_sign_in_an_autolink_is_not_escaped() {
        let markdown = "<https://example.com/$a>";

        assert_eq!(parse(markdown), vec![text(markdown)]);
    }

    #[test]
    fn escaped_dollar_sign_is_not_escaped_twice() {
        let markdown = "\\$5";

        assert_eq!(parse(markdown), vec![text(markdown)]);
    }

    #[test]
    fn standalone_image_becomes_an_image_block() {
        assert_eq!(
            parse("![](sample.png)"),
            vec![image("", "sample.png", "![](sample.png)")]
        );
    }

    #[test]
    fn text_around_an_image_is_kept_in_order() {
        let markdown = "before\n\n![screen *shot*](a.png)\n\nafter";

        assert_eq!(
            parse(markdown),
            vec![
                text("before\n\n"),
                image("screen shot", "a.png", "![screen *shot*](a.png)\n"),
                text("\nafter"),
            ]
        );
    }

    #[test]
    fn consecutive_standalone_images_become_separate_blocks() {
        assert_eq!(
            parse("![](a.png)\n\n![](b.png)\n"),
            vec![
                image("", "a.png", "![](a.png)\n"),
                image("", "b.png", "![](b.png)\n"),
            ]
        );
    }

    #[test]
    fn image_inside_a_sentence_stays_text() {
        let markdown = "see ![](a.png) here";

        assert_eq!(parse(markdown), vec![text(markdown)]);
    }

    #[test]
    fn two_images_in_one_paragraph_stay_text() {
        let markdown = "![](a.png) ![](b.png)";

        assert_eq!(parse(markdown), vec![text(markdown)]);
    }

    #[test]
    fn image_inside_a_list_stays_text() {
        let markdown = "- ![](a.png)";

        assert_eq!(parse(markdown), vec![text(markdown)]);
    }

    #[test]
    fn image_syntax_inside_a_code_block_stays_text() {
        let markdown = "```\n![](a.png)\n```";

        assert_eq!(parse(markdown), vec![text(markdown)]);
    }

    #[test]
    fn link_wrapping_an_image_stays_text() {
        let markdown = "[![](a.png)](https://example.com)";

        assert_eq!(parse(markdown), vec![text(markdown)]);
    }

    #[test]
    fn collapse_without_arguments_uses_the_default_labels() {
        assert_eq!(
            parse("{{collapse\nhidden\n}}"),
            vec![collapsible(Label::Show, Label::Hide, vec![text("hidden")])]
        );
    }

    #[test]
    fn collapse_with_one_argument_uses_it_for_both_labels() {
        assert_eq!(
            parse("{{collapse(More)\nhidden\n}}"),
            vec![collapsible(
                label("More"),
                label("More"),
                vec![text("hidden")]
            )]
        );
    }

    #[test]
    fn collapse_with_two_arguments_uses_them_for_closed_and_opened() {
        assert_eq!(
            parse("{{collapse(More, Less)\nhidden\n}}"),
            vec![collapsible(
                label("More"),
                label("Less"),
                vec![text("hidden")]
            )]
        );
    }

    #[test]
    fn comma_inside_quotes_does_not_split_the_arguments() {
        assert_eq!(
            parse("{{collapse(\"a, b\",\"say \"\"c\"\"\")\nhidden\n}}"),
            vec![collapsible(
                label("a, b"),
                label("say \"c\""),
                vec![text("hidden")]
            )]
        );
    }

    #[test]
    fn collapse_name_is_case_insensitive() {
        assert_eq!(
            parse("{{Collapse\nhidden\n}}"),
            vec![collapsible(Label::Show, Label::Hide, vec![text("hidden")])]
        );
    }

    #[test]
    fn collapse_body_is_parsed_as_its_own_document() {
        assert_eq!(
            parse("{{collapse\n![](a.png)\n\nline1\nline2\n}}"),
            vec![collapsible(
                Label::Show,
                Label::Hide,
                vec![image("", "a.png", "![](a.png)\n"), text("\nline1  \nline2"),]
            )]
        );
    }

    #[test]
    fn text_around_a_collapse_is_kept_in_order() {
        assert_eq!(
            parse("before\n\n{{collapse\nhidden\n}}\n\nafter"),
            vec![
                text("before\n\n"),
                collapsible(Label::Show, Label::Hide, vec![text("hidden")]),
                text("\n\nafter"),
            ]
        );
    }

    #[test]
    fn collapse_inside_a_fenced_code_block_stays_text() {
        let markdown = "```\n\n{{collapse\nhidden\n}}\n\n```";

        assert_eq!(parse(markdown), vec![text(markdown)]);
    }

    #[test]
    fn collapse_right_after_a_paragraph_line_stays_text() {
        assert_eq!(
            parse("before\n{{collapse\nhidden\n}}"),
            vec![text("before  \n{{collapse  \nhidden  \n}}")]
        );
    }

    #[test]
    fn collapse_followed_by_a_line_of_text_stays_text() {
        assert_eq!(
            parse("{{collapse\nhidden\n}}\nafter"),
            vec![text("{{collapse  \nhidden  \n}}  \nafter")]
        );
    }

    #[test]
    fn escaped_collapse_inside_code_keeps_the_exclamation_mark() {
        let markdown = "`!{{collapse}}`";

        assert_eq!(parse(markdown), vec![text(markdown)]);
    }

    #[test]
    fn collapse_inside_a_sentence_stays_text() {
        assert_eq!(
            parse("see {{collapse\nhidden\n}} here"),
            vec![text("see {{collapse  \nhidden  \n}} here")]
        );
    }

    #[test]
    fn escaped_collapse_becomes_text_without_the_exclamation_mark() {
        assert_eq!(
            parse("!{{collapse\nhidden\n}}"),
            vec![text("{{collapse  \nhidden  \n}}")]
        );
    }

    #[test]
    fn nested_collapse_closes_the_outer_one_at_the_first_closing_braces() {
        // Redmineのマクロの本文は最短の`\n}}`で終わるため、内側の閉じで外側が閉じる。
        assert_eq!(
            parse("{{collapse\nouter\n\n{{collapse\ninner\n}}\n\n}}"),
            vec![
                collapsible(
                    Label::Show,
                    Label::Hide,
                    vec![text("outer\n\n{{collapse  \ninner")]
                ),
                text("\n\n}}"),
            ]
        );
    }

    #[test]
    fn collapse_without_a_body_can_be_nested() {
        assert_eq!(
            parse("{{collapse\nouter\n\n{{collapse(x)}}\n}}"),
            vec![collapsible(
                Label::Show,
                Label::Hide,
                vec![
                    text("outer\n\n"),
                    collapsible(label("x"), label("x"), vec![]),
                ]
            )]
        );
    }

    #[test]
    fn closing_braces_not_right_after_a_newline_do_not_close_a_collapse() {
        let markdown = "{{collapse\nhidden\n  }}";

        assert_eq!(parse(markdown), vec![text("{{collapse  \nhidden  \n  }}")]);
    }

    #[test]
    fn collapse_with_crlf_line_endings_is_recognized() {
        assert_eq!(
            parse("{{collapse\r\nhidden\r\n}}"),
            vec![collapsible(Label::Show, Label::Hide, vec![text("hidden")])]
        );
    }

    #[test]
    fn collapse_inside_the_block_of_another_macro_stays_text() {
        assert_eq!(
            parse("{{other\n{{collapse\nhidden\n}}"),
            vec![text("{{other  \n{{collapse  \nhidden  \n}}")]
        );
    }

    #[test]
    fn details_with_a_summary_becomes_a_closed_collapsible() {
        assert_eq!(
            parse("<details>\n<summary>A</summary>\n\n*x*\n\n</details>"),
            vec![details(label("A"), false, vec![text("\n\n\n*x*\n\n")])]
        );
    }

    #[test]
    fn open_attribute_opens_the_details() {
        assert_eq!(
            parse("<DETAILS class=\"a b\" open=\"\">\n<summary>A</summary>\n\nx\n\n</details>"),
            vec![details(label("A"), true, vec![text("\n\n\nx\n\n")])]
        );
    }

    #[test]
    fn details_without_a_summary_uses_the_default_label() {
        assert_eq!(
            parse("<details>\n\nx\n\n</details>"),
            vec![details(Label::Details, false, vec![text("\n\nx\n\n")])]
        );
    }

    #[test]
    fn second_summary_in_the_same_details_stays_text() {
        assert_eq!(
            parse("<details>\n<summary>A</summary>\n<summary>B</summary>\n\nx\n\n</details>"),
            vec![details(
                label("A"),
                false,
                vec![text("\n\n<summary>B</summary>\n\nx\n\n")]
            )]
        );
    }

    #[test]
    fn escaped_collapse_in_a_summary_label_loses_the_exclamation_mark() {
        assert_eq!(
            parse("<details><summary>!{{collapse}}</summary>x</details>"),
            vec![details(label("{{collapse}}"), false, vec![text("x")])]
        );
    }

    #[test]
    fn escaped_collapse_in_a_second_summary_loses_the_exclamation_mark() {
        assert_eq!(
            parse(
                "<details>\n<summary>A</summary>\n<summary>!{{collapse}}</summary>\n\nx\n\n</details>"
            ),
            vec![details(
                label("A"),
                false,
                vec![text("\n\n<summary>{{collapse}}</summary>\n\nx\n\n")]
            )]
        );
    }

    #[test]
    fn summary_label_drops_inner_tags_and_decodes_entities() {
        assert_eq!(
            parse("<details><summary>R&amp;D <b>now</b></summary>\n\nx\n\n</details>"),
            vec![details(label("R&D now"), false, vec![text("\n\nx\n\n")])]
        );
    }

    #[test]
    fn closing_tag_inside_a_comment_does_not_close_the_details() {
        assert_eq!(
            parse("<details><!-- </details> -->secret</details>"),
            vec![details(
                Label::Details,
                false,
                vec![text("<!-- </details> -->secret")]
            )]
        );
    }

    #[test]
    fn closing_tag_inside_a_textarea_does_not_close_the_details() {
        assert_eq!(
            parse("<details><summary>A</summary><textarea></details></textarea>hidden</details>"),
            vec![details(
                label("A"),
                false,
                vec![text("<textarea></details></textarea>hidden")]
            )]
        );
    }

    #[test]
    fn greater_than_sign_inside_a_quoted_attribute_does_not_end_the_tag() {
        assert_eq!(
            parse("<details title=\">\" open>B</details>"),
            vec![details(Label::Details, true, vec![text("B")])]
        );
    }

    #[test]
    fn less_than_sign_in_a_summary_stays_in_the_label() {
        assert_eq!(
            parse("<details><summary>2 < 3</summary>B</details>"),
            vec![details(label("2 < 3"), false, vec![text("B")])]
        );
    }

    #[test]
    fn closing_details_ends_an_unclosed_summary_and_closes_the_details() {
        assert_eq!(
            parse("<details><summary>A</details>para<details><summary>B</summary>x</details>"),
            vec![
                details(label("A"), false, vec![]),
                text("para"),
                details(label("B"), false, vec![text("x")]),
            ]
        );
    }

    #[test]
    fn details_nested_inside_a_summary_does_not_end_it() {
        assert_eq!(
            parse("<details><summary>A<details>B</details>C</summary>x</details>"),
            vec![details(label("ABC"), false, vec![text("x")])]
        );
    }

    #[test]
    fn nested_details_become_nested_collapsibles() {
        assert_eq!(
            parse(
                "<details>\n<summary>A</summary>\n\nouter\n\n<details>\n<summary>B</summary>\n\ninner\n\n</details>\n\n</details>"
            ),
            vec![details(
                label("A"),
                false,
                vec![
                    text("\n\n\nouter\n\n"),
                    details(label("B"), false, vec![text("\n\n\ninner\n\n")]),
                ]
            )]
        );
    }

    #[test]
    fn collapse_inside_details_becomes_a_child() {
        assert_eq!(
            parse("<details>\n<summary>A</summary>\n\n{{collapse\nhidden\n}}\n\n</details>"),
            vec![details(
                label("A"),
                false,
                vec![collapsible(Label::Show, Label::Hide, vec![text("hidden")])]
            )]
        );
    }

    #[test]
    fn details_inside_collapse_becomes_a_child() {
        assert_eq!(
            parse("{{collapse\n<details>\n<summary>A</summary>\n\nx\n\n</details>\n}}"),
            vec![collapsible(
                Label::Show,
                Label::Hide,
                vec![details(label("A"), false, vec![text("\n\n\nx\n\n")])]
            )]
        );
    }

    #[test]
    fn unclosed_details_closes_at_the_end() {
        assert_eq!(
            parse("before\n\n<details>\n<summary>A</summary>\n\nx"),
            vec![
                text("before\n\n"),
                details(label("A"), false, vec![text("\n\n\nx")]),
            ]
        );
    }

    #[test]
    fn closing_tag_without_an_open_details_stays_text() {
        let markdown = "x\n\n</details>";

        assert_eq!(parse(markdown), vec![text(markdown)]);
    }

    #[test]
    fn details_inside_a_fenced_code_block_stays_text() {
        let markdown = "```\n<details>\n<summary>A</summary>\n</details>\n```";

        assert_eq!(parse(markdown), vec![text(markdown)]);
    }

    #[test]
    fn details_inside_a_list_stays_text() {
        let markdown = "- item\n\n  <details><summary>L</summary>\n\n  in list\n\n  </details>";

        assert_eq!(parse(markdown), vec![text(markdown)]);
    }

    /// `inner`を見出しのない閉じた`<details>`の折りたたみで`depth`段囲む。
    fn nested_details(depth: usize, inner: Vec<RedmineBlock>) -> Vec<RedmineBlock> {
        (0..depth).fold(inner, |children, _| {
            vec![details(Label::Details, false, children)]
        })
    }

    #[test]
    fn details_nested_up_to_the_limit_all_become_collapsibles() {
        let markdown = format!("{}x{}", "<details>".repeat(32), "</details>".repeat(32));

        assert_eq!(parse(&markdown), nested_details(32, vec![text("x")]));
    }

    #[test]
    fn details_nested_past_the_limit_stay_text() {
        let markdown = format!("{}x{}", "<details>".repeat(33), "</details>".repeat(33));

        assert_eq!(
            parse(&markdown),
            nested_details(32, vec![text("<details>x</details>")])
        );
    }

    #[test]
    fn collapse_nested_past_the_limit_stays_text() {
        let markdown = format!(
            "{}\n\n{{{{collapse\nx\n}}}}\n\n{}",
            "<details>".repeat(32),
            "</details>".repeat(32)
        );

        assert_eq!(
            parse(&markdown),
            nested_details(32, vec![text("\n\n{{collapse  \nx  \n}}\n\n")])
        );
    }

    #[test]
    fn details_inside_a_collapse_at_the_limit_stays_text() {
        let markdown = format!(
            "{}\n\n{{{{collapse\n<details>x</details>\n}}}}\n\n{}",
            "<details>".repeat(31),
            "</details>".repeat(31)
        );

        assert_eq!(
            parse(&markdown),
            nested_details(
                31,
                vec![collapsible(
                    Label::Show,
                    Label::Hide,
                    vec![text("<details>x</details>")]
                )]
            )
        );
    }

    #[test]
    fn details_inside_a_sentence_stays_text() {
        let markdown = "text <details><summary>inline</summary>y</details> more";

        assert_eq!(parse(markdown), vec![text(markdown)]);
    }
}
