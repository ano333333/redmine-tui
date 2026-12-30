//! 本文やnotesのMarkdownを、単独の画像の段落を画像に、折りたたみを開閉できる見出しに置き換えてBufferへ描く。

use std::collections::BTreeSet;

use ratatui::buffer::Buffer;
use ratatui::layout::{Position, Rect};
use ratatui::style::Style;
use ratatui::text::{Span, Text};
use ratatui::widgets::{Paragraph, Widget, Wrap};

use super::attachment_image::{AttachmentImageView, resolve_attachment_image};
use crate::entities::Attachment;
use crate::i18n::tr;
use crate::libs::redmine_markdown::{self, Label, RedmineBlock};
use crate::stores::{ImageDisplay, PreparedImage, Store, TerminalImageEncoder};

/// Markdownの画像の参照先を解決するための、Issueの添付ファイルと読み込んだ画像。
pub struct MarkdownImages<'a> {
    source: Option<(&'a Store, &'a [Attachment])>,
}

impl<'a> MarkdownImages<'a> {
    pub fn new(store: &'a Store, attachments: &'a [Attachment]) -> Self {
        Self {
            source: Some((store, attachments)),
        }
    }

    /// 画像を表示しない。画像の段落は代わりの文字で描く。
    pub fn none() -> Self {
        Self { source: None }
    }

    fn resolve(&self, dest: &str) -> AttachmentImageView {
        match self.source {
            Some((store, attachments)) => resolve_attachment_image(store, attachments, dest),
            None => AttachmentImageView::Unavailable,
        }
    }

    fn encoder(&self) -> Option<&'a TerminalImageEncoder> {
        match self.source?.0.get_image_display() {
            ImageDisplay::Enabled { encoder } => Some(encoder),
            ImageDisplay::Disabled => None,
        }
    }
}

/// 折りたたみの描き方。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Folds {
    /// 見出しの行で開閉できる。開いた中身は2列下げる。
    Toggle,
    /// すべて開き、中身を下げずに描く。開閉はできない。
    /// 閉じた見出しだけが違う変更も見えるよう、書かれた閉じた見出しが開いた見出しと違えば、その行も置く。
    Expanded,
}

/// 画像の位置と、表示する幅に合わせた画像。
#[derive(Clone, Debug)]
pub struct MarkdownImagePlacement {
    pub position: Position,
    pub image: PreparedImage,
}

/// Markdownを描いたBufferと、画像を置く位置。画像の行は空けておき、画像は呼び出し側が画面へ直接描く。
pub struct MarkdownView {
    folds: Folds,
    /// 折り返した行の先頭の空白を除くか。
    trim: bool,
    /// 文字のない行も含めて、全体に付けるstyle。
    style: Style,
    buffer: Buffer,
    images: Vec<MarkdownImagePlacement>,
    /// 幅に合わせて縮小した画像。`update`のたびにencodeし直さないよう、元の画像と幅ごとに残す。
    fitted: Vec<FittedImage>,
    /// 前回描いたときの入力。同じなら描き直さない。
    rendered: Option<RenderedInput>,
    /// 前回解析したMarkdownと、その解析結果。`update`は毎フレーム呼ばれるため、同じMarkdownなら解析し直さない。
    parsed: Option<(String, Vec<RedmineBlock>)>,
    /// 開閉を`parse`の`open`から切り替えた折りたたみ。折りたたみを前順に数えた番号で持つ。
    toggled: BTreeSet<usize>,
    /// 描いた見出しの行の範囲と、その折りたたみの番号。
    summaries: Vec<(std::ops::Range<u16>, usize)>,
}

#[derive(PartialEq)]
struct RenderedInput {
    width: u16,
    style: Style,
    markdown: String,
    toggled: BTreeSet<usize>,
    images: Vec<ImageInput>,
}

/// 画像の段落の表示に関わる状態。読み込みが進んだら描き直す。
enum ImageInput {
    Ready(PreparedImage),
    Loading,
    Failed,
    Unavailable,
}

impl PartialEq for ImageInput {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Ready(image), Self::Ready(other)) => image.ptr_eq(other),
            (Self::Loading, Self::Loading)
            | (Self::Failed, Self::Failed)
            | (Self::Unavailable, Self::Unavailable) => true,
            _ => false,
        }
    }
}

impl From<&AttachmentImageView> for ImageInput {
    fn from(view: &AttachmentImageView) -> Self {
        match view {
            AttachmentImageView::Ready(image) => Self::Ready(image.clone()),
            AttachmentImageView::Loading => Self::Loading,
            AttachmentImageView::Failed => Self::Failed,
            AttachmentImageView::Unavailable => Self::Unavailable,
        }
    }
}

struct FittedImage {
    source: PreparedImage,
    width: u16,
    fitted: PreparedImage,
}

impl MarkdownView {
    pub fn new() -> Self {
        Self::with_folds(Folds::Toggle, true)
    }

    /// 折りたたみをすべて開いて描く。
    pub fn expanded(trim: bool) -> Self {
        Self::with_folds(Folds::Expanded, trim)
    }

    fn with_folds(folds: Folds, trim: bool) -> Self {
        Self {
            folds,
            trim,
            style: Style::default(),
            buffer: Buffer::empty(Rect::new(0, 0, 0, 0)),
            images: Vec::new(),
            fitted: Vec::new(),
            rendered: None,
            parsed: None,
            toggled: BTreeSet::new(),
            summaries: Vec::new(),
        }
    }

    /// 次の`update`から、全体に`style`を付けて描く。
    pub fn set_style(&mut self, style: Style) {
        self.style = style;
    }

    pub fn update(&mut self, width: u16, markdown: &str, images: &MarkdownImages) {
        if self
            .rendered
            .as_ref()
            .is_some_and(|rendered| rendered.markdown != markdown)
        {
            self.toggled.clear();
        }
        if self
            .parsed
            .as_ref()
            .is_none_or(|(parsed, _)| parsed != markdown)
        {
            self.parsed = Some((markdown.to_string(), redmine_markdown::parse(markdown)));
        }
        let blocks = self.parsed.as_ref().map_or(&[][..], |(_, blocks)| blocks);
        let mut items = Vec::new();
        layout(
            blocks,
            0,
            self.folds,
            &self.toggled,
            &mut 0,
            images,
            &mut items,
        );
        let input = RenderedInput {
            width,
            style: self.style,
            markdown: markdown.to_string(),
            toggled: self.toggled.clone(),
            images: items
                .iter()
                .filter_map(|item| match &item.kind {
                    ItemKind::Image { view, .. } => Some(ImageInput::from(view)),
                    ItemKind::Text(_) | ItemKind::Summary { .. } => None,
                })
                .collect(),
        };
        if self.rendered.as_ref() == Some(&input) {
            return;
        }
        self.rendered = Some(input);

        let encoder = images.encoder();
        let mut fitted = Vec::new();
        let mut parts: Vec<(u16, Part, Option<usize>)> = Vec::new();
        for Item { x, kind } in items {
            let inner = width.saturating_sub(x);
            let (part, fold) = match kind {
                ItemKind::Text(text) => (Part::Text(tui_markdown::from_str(text)), None),
                ItemKind::Summary { label, index } => (Part::Text(Text::from(label)), index),
                ItemKind::Image { source, view } => {
                    let part = match view {
                        AttachmentImageView::Ready(image) => {
                            match encoder
                                .and_then(|encoder| self.fit(encoder, &image, inner, &mut fitted))
                            {
                                Some(image) => Part::Image(image),
                                None => {
                                    Part::Text(fallback(source, Some(tr!("markdown-image-failed"))))
                                }
                            }
                        }
                        AttachmentImageView::Loading => {
                            Part::Text(fallback(source, Some(tr!("markdown-image-loading"))))
                        }
                        AttachmentImageView::Failed => {
                            Part::Text(fallback(source, Some(tr!("markdown-image-failed"))))
                        }
                        AttachmentImageView::Unavailable => Part::Text(fallback(source, None)),
                    };
                    (part, None)
                }
            };
            parts.push((x, part, fold));
        }
        self.fitted = fitted;

        // tui-markdownは段落の間に空行を入れるため、分けたブロックの間にも1行空ける。
        let heights: Vec<u16> = parts
            .iter()
            .map(|(x, part, _)| part.height(width.saturating_sub(*x), self.trim))
            .collect();
        let gaps = u16::try_from(parts.len().saturating_sub(1)).unwrap_or(u16::MAX);
        let height = heights
            .iter()
            .fold(gaps, |sum, height| sum.saturating_add(*height));
        let mut buffer = Buffer::empty(Rect::new(0, 0, width, height));
        buffer.set_style(buffer.area, self.style);
        let mut placements = Vec::new();
        let mut summaries = Vec::new();
        let mut next_y: u32 = 0;
        for ((x, part, fold), part_height) in parts.into_iter().zip(heights) {
            let Some(y) = u16::try_from(next_y).ok().filter(|y| *y < height) else {
                break;
            };
            if let Some(index) = fold {
                summaries.push((y..y.saturating_add(part_height), index));
            }
            match part {
                Part::Text(text) => paragraph(text, self.trim).render(
                    Rect::new(x, y, width.saturating_sub(x), part_height),
                    &mut buffer,
                ),
                Part::Image(image) => placements.push(MarkdownImagePlacement {
                    position: Position::new(x, y),
                    image,
                }),
            }
            next_y = u32::from(y) + u32::from(part_height) + 1;
        }
        self.buffer = buffer;
        self.images = placements;
        self.summaries = summaries;
    }

    /// `row`が折りたたみの見出しの行なら、その折りたたみを開閉してtrueを返す。次の`update`から描き直す。
    pub fn toggle_at(&mut self, row: u16) -> bool {
        let Some(&(_, index)) = self.summaries.iter().find(|(rows, _)| rows.contains(&row)) else {
            return false;
        };
        if !self.toggled.remove(&index) {
            self.toggled.insert(index);
        }
        true
    }

    /// 描いたBuffer。画像の行は空いている。
    pub fn buffer(&self) -> &Buffer {
        &self.buffer
    }

    /// 描いたBufferの左上から、`area`に入る範囲を`buf`へ写す。
    pub fn copy_to(&self, area: Rect, buf: &mut Buffer) {
        let width = self.buffer.area.width.min(area.width);
        let height = self.buffer.area.height.min(area.height);
        for y in 0..height {
            for x in 0..width {
                let Some(source) = self.buffer.cell((x, y)) else {
                    continue;
                };
                if let Some(cell) = buf.cell_mut((area.x + x, area.y + y)) {
                    *cell = source.clone();
                }
            }
        }
    }

    pub fn line_count(&self) -> u16 {
        self.buffer.area.height
    }

    /// Bufferの左上から見た画像の位置。
    pub fn images(&self) -> &[MarkdownImagePlacement] {
        &self.images
    }

    fn fit(
        &self,
        encoder: &TerminalImageEncoder,
        image: &PreparedImage,
        width: u16,
        fitted: &mut Vec<FittedImage>,
    ) -> Option<PreparedImage> {
        let cached = self
            .fitted
            .iter()
            .chain(fitted.iter())
            .find(|cached| cached.width == width && cached.source.ptr_eq(image))
            .map(|cached| cached.fitted.clone());
        let result = match cached {
            Some(result) => result,
            None => encoder.fit_width(image, width).ok()?,
        };
        if !fitted
            .iter()
            .any(|cached| cached.width == width && cached.source.ptr_eq(image))
        {
            fitted.push(FittedImage {
                source: image.clone(),
                width,
                fitted: result.clone(),
            });
        }
        Some(result)
    }
}

/// 左端から`x`列下げて描くブロック。
struct Item<'a> {
    x: u16,
    kind: ItemKind<'a>,
}

enum ItemKind<'a> {
    Text(&'a str),
    Image {
        source: &'a str,
        view: AttachmentImageView,
    },
    /// 折りたたみの見出し。`index`は折りたたみを前順に数えた番号で、開閉できない見出しは持たない。
    Summary {
        label: String,
        index: Option<usize>,
    },
}

/// `blocks`を描く順に並べる。開いた折りたたみの中身は2列ずつ下げ、閉じた折りたたみの中の画像は解決しない。
fn layout<'a>(
    blocks: &'a [RedmineBlock],
    x: u16,
    folds: Folds,
    toggled: &BTreeSet<usize>,
    next_index: &mut usize,
    images: &MarkdownImages,
    items: &mut Vec<Item<'a>>,
) {
    for block in blocks {
        let kind = match block {
            RedmineBlock::Text(text) => ItemKind::Text(text),
            RedmineBlock::Image { dest, source, .. } => ItemKind::Image {
                source,
                view: images.resolve(dest),
            },
            RedmineBlock::Collapsible {
                closed,
                opened,
                children,
                ..
            } if folds == Folds::Expanded => {
                let label = label_text(opened);
                // 引数のない`{{collapse}}`の既定の見出しまで2行にしない。
                if let Label::Text(closed) = closed
                    && *closed != label
                {
                    items.push(Item {
                        x,
                        kind: ItemKind::Summary {
                            label: format!("▶ {closed}"),
                            index: None,
                        },
                    });
                }
                items.push(Item {
                    x,
                    kind: ItemKind::Summary {
                        label: format!("▼ {label}"),
                        index: None,
                    },
                });
                layout(children, x, folds, toggled, next_index, images, items);
                continue;
            }
            RedmineBlock::Collapsible {
                closed,
                opened,
                open,
                children,
            } => {
                let index = *next_index;
                *next_index += 1;
                let open = *open != toggled.contains(&index);
                let label = if open {
                    format!("▼ {}", label_text(opened))
                } else {
                    format!("▶ {}", label_text(closed))
                };
                items.push(Item {
                    x,
                    kind: ItemKind::Summary {
                        label,
                        index: Some(index),
                    },
                });
                if open {
                    layout(
                        children,
                        x.saturating_add(2),
                        folds,
                        toggled,
                        next_index,
                        images,
                        items,
                    );
                } else {
                    *next_index += count_collapsibles(children);
                }
                continue;
            }
        };
        items.push(Item { x, kind });
    }
}

fn count_collapsibles(blocks: &[RedmineBlock]) -> usize {
    blocks
        .iter()
        .map(|block| match block {
            RedmineBlock::Collapsible { children, .. } => 1 + count_collapsibles(children),
            RedmineBlock::Text(_) | RedmineBlock::Image { .. } => 0,
        })
        .sum()
}

enum Part<'a> {
    Text(Text<'a>),
    Image(PreparedImage),
}

impl Part<'_> {
    fn height(&self, width: u16, trim: bool) -> u16 {
        match self {
            Part::Text(text) => {
                u16::try_from(paragraph(text.clone(), trim).line_count(width)).unwrap_or(u16::MAX)
            }
            Part::Image(image) => image.size().height,
        }
    }
}

fn paragraph(text: Text<'_>, trim: bool) -> Paragraph<'_> {
    Paragraph::new(text).wrap(Wrap { trim })
}

/// 見出しの文字。既定の見出しは表示する言語の文字にする。
fn label_text(label: &Label) -> String {
    match label {
        Label::Text(text) => text.clone(),
        Label::Show => tr!("markdown-collapse-show"),
        Label::Hide => tr!("markdown-collapse-hide"),
        Label::Details => tr!("markdown-details"),
    }
}

/// tui-markdownの`ImageFallback::AltText`の文字に、画像の状態を付ける。
fn fallback(source: &str, suffix: Option<String>) -> Text<'_> {
    let mut text = tui_markdown::from_str(source);
    if let (Some(suffix), Some(line)) = (suffix, text.lines.last_mut()) {
        line.spans.push(Span::from(suffix));
    }
    text
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use ratatui::layout::Size;
    use unicode_width::UnicodeWidthStr;

    use super::*;
    use crate::stores::{AttachmentImageAction, ImageAction, ImageKey, SettingsAction};
    use crate::test_support::{sample_attachment, sample_prepared_image, test_image_encoder};
    use crate::vos::AttachmentId;

    const KEY: ImageKey = ImageKey::AttachmentOriginal {
        id: AttachmentId::new(1),
    };

    fn attachments() -> Vec<Attachment> {
        let mut attachment = sample_attachment(1, Some("image/png"), false);
        attachment.filename = "sample.png".to_string();
        vec![attachment]
    }

    fn store_with(actions: Vec<crate::stores::Action>) -> Store {
        let mut store = Store::new();
        store.consume_action(
            SettingsAction::SetImageDisplay(ImageDisplay::Enabled {
                encoder: test_image_encoder(),
            })
            .into(),
        );
        for action in actions {
            store.consume_action(action);
        }
        store
    }

    fn loading_actions() -> Vec<crate::stores::Action> {
        vec![
            AttachmentImageAction::Start {
                attachment_id: AttachmentId::new(1),
                key: KEY,
            }
            .into(),
        ]
    }

    /// テスト用のencoderのフォントは10x20pxのため、`width`x`height`pxは`width / 10`x`height / 20`セルになる。
    fn ready_store(width: u32, height: u32) -> Store {
        let mut actions = loading_actions();
        actions.push(
            ImageAction::Loaded {
                key: KEY,
                path: PathBuf::from("/tmp/image"),
            }
            .into(),
        );
        actions.push(
            ImageAction::Prepared {
                key: KEY,
                image: sample_prepared_image(width, height),
            }
            .into(),
        );
        store_with(actions)
    }

    fn lines(view: &MarkdownView) -> Vec<String> {
        let buffer = view.buffer();
        // 全角文字の2セル目は空白のため、その前のセルが全角文字なら読み飛ばす。
        (0..buffer.area.height)
            .map(|y| {
                let mut line = String::new();
                let mut skip = false;
                for x in 0..buffer.area.width {
                    let symbol = buffer[(x, y)].symbol();
                    if !std::mem::take(&mut skip) {
                        line.push_str(symbol);
                        skip = symbol.width() > 1;
                    }
                }
                line.trim_end().to_string()
            })
            .collect()
    }

    #[test]
    fn single_newline_in_a_paragraph_starts_a_new_row() {
        let mut view = MarkdownView::new();

        view.update(40, "line1\nline2", &MarkdownImages::none());

        assert_eq!(lines(&view), vec!["line1", "line2"]);
    }

    #[test]
    fn ready_image_leaves_its_rows_empty_between_the_text() {
        let store = ready_store(40, 40);
        let attachments = attachments();
        let mut view = MarkdownView::new();

        view.update(
            20,
            "before\n\n![](sample.png)\n\nafter",
            &MarkdownImages::new(&store, &attachments),
        );

        assert_eq!(lines(&view), vec!["before", "", "", "", "", "after"]);
        let [placement] = view.images() else {
            panic!("expected one image");
        };
        assert_eq!(placement.position, Position::new(0, 2));
        assert_eq!(placement.image.size(), Size::new(4, 2));
    }

    #[test]
    fn image_wider_than_the_width_is_shrunk_once() {
        let store = ready_store(100, 40);
        let attachments = attachments();
        let images = MarkdownImages::new(&store, &attachments);
        let mut view = MarkdownView::new();

        view.update(5, "![](sample.png)", &images);
        let first = view.images()[0].image.clone();
        view.update(5, "![](sample.png)", &images);

        assert_eq!(first.size(), Size::new(5, 1));
        assert!(view.images()[0].image.ptr_eq(&first));
    }

    #[test]
    fn loading_image_is_shown_as_text_with_its_state() {
        let store = store_with(loading_actions());
        let attachments = attachments();
        let mut view = MarkdownView::new();

        view.update(
            40,
            "![](sample.png)",
            &MarkdownImages::new(&store, &attachments),
        );

        assert_eq!(lines(&view), vec!["[img] sample.png (loading)"]);
        assert!(view.images().is_empty());
    }

    #[test]
    fn failed_image_is_shown_as_text_with_its_state() {
        let mut actions = loading_actions();
        actions.push(ImageAction::Fail { key: KEY }.into());
        let store = store_with(actions);
        let attachments = attachments();
        let mut view = MarkdownView::new();

        view.update(
            40,
            "![](sample.png)",
            &MarkdownImages::new(&store, &attachments),
        );

        assert_eq!(lines(&view), vec!["[img] sample.png (could not be loaded)"]);
    }

    #[test]
    fn image_without_images_is_shown_as_alt_text() {
        let mut view = MarkdownView::new();

        view.update(40, "![screen](sample.png)", &MarkdownImages::none());

        assert_eq!(lines(&view), vec!["[img] screen"]);
    }

    #[test]
    fn deeply_nested_details_are_laid_out_and_dropped_without_overflowing_the_stack() {
        let markdown = format!(
            "{}x{}",
            "<details>".repeat(100_000),
            "</details>".repeat(100_000)
        );
        let mut view = MarkdownView::new();

        view.update(20, &markdown, &MarkdownImages::none());

        assert_eq!(lines(&view), vec!["▶ Details"]);
        drop(view);
    }

    #[test]
    fn text_longer_than_u16_rows_is_cut_at_u16_max_rows() {
        let markdown = "a\n\n".repeat(40_000);
        let mut view = MarkdownView::new();

        view.update(20, &markdown, &MarkdownImages::none());

        assert_eq!(view.line_count(), 65_535);
    }

    #[test]
    fn parts_longer_than_u16_rows_in_total_are_cut_at_u16_max_rows() {
        let markdown = "a\n\n{{collapse\nx\n}}\n\n".repeat(40_000);
        let mut view = MarkdownView::new();

        view.update(20, &markdown, &MarkdownImages::none());

        assert_eq!(view.line_count(), 65_535);
    }

    #[test]
    fn image_after_text_longer_than_u16_rows_is_not_placed() {
        let store = ready_store(40, 40);
        let attachments = attachments();
        let markdown = "a\n\n".repeat(40_000) + "![](sample.png)";
        let mut view = MarkdownView::new();

        view.update(20, &markdown, &MarkdownImages::new(&store, &attachments));

        assert!(view.images().is_empty());
    }

    #[test]
    fn closed_collapse_shows_only_its_closed_label() {
        let mut view = MarkdownView::new();

        view.update(20, "{{collapse\nhidden\n}}", &MarkdownImages::none());

        assert_eq!(lines(&view), vec!["▶ Show"]);
    }

    #[test]
    fn expanded_collapse_is_drawn_open_with_its_label_and_unindented_children() {
        let mut view = MarkdownView::expanded(false);

        view.update(
            10,
            "{{collapse(*More*)\nhidden\n}}",
            &MarkdownImages::none(),
        );

        assert_eq!(lines(&view), vec!["▼ *More*", "", "hidden"]);
    }

    #[test]
    fn expanded_collapse_without_arguments_draws_only_the_opened_label() {
        let mut view = MarkdownView::expanded(false);

        view.update(10, "{{collapse\nhidden\n}}", &MarkdownImages::none());

        assert_eq!(lines(&view), vec!["▼ Hide", "", "hidden"]);
    }

    #[test]
    fn expanded_collapse_with_a_different_closed_label_draws_both_labels() {
        let mut view = MarkdownView::expanded(false);

        view.update(
            10,
            "{{collapse(*Show*, Hide)\nhidden\n}}",
            &MarkdownImages::none(),
        );

        assert_eq!(lines(&view), vec!["▶ *Show*", "", "▼ Hide", "", "hidden"]);
    }

    #[test]
    fn expanded_collapse_is_not_toggled_at_its_label_row() {
        let mut view = MarkdownView::expanded(false);
        view.update(10, "{{collapse\nhidden\n}}", &MarkdownImages::none());

        assert!(!view.toggle_at(0));
    }

    #[test]
    fn style_is_applied_to_rows_with_and_without_text() {
        let mut view = MarkdownView::expanded(false);
        view.set_style(Style::default().bg(ratatui::style::Color::Blue));

        view.update(4, "a\n\nb", &MarkdownImages::none());

        let buffer = view.buffer();
        assert_eq!(
            [buffer[(0, 0)].bg, buffer[(3, 1)].bg, buffer[(3, 2)].bg],
            [ratatui::style::Color::Blue; 3]
        );
    }

    #[test]
    fn untrimmed_view_keeps_the_indent_of_a_code_line() {
        let mut view = MarkdownView::expanded(false);

        view.update(6, "```\n  x\n```", &MarkdownImages::none());

        assert_eq!(lines(&view), vec!["```", "  x", "```"]);
    }

    #[test]
    fn trimmed_view_removes_the_indent_of_a_code_line() {
        let mut view = MarkdownView::expanded(true);

        view.update(6, "```\n  x\n```", &MarkdownImages::none());

        assert_eq!(lines(&view), vec!["```", "x", "```"]);
    }

    #[test]
    fn copy_to_writes_only_the_rows_and_columns_inside_the_area() {
        let mut view = MarkdownView::expanded(false);
        view.update(3, "abc\n\ndef", &MarkdownImages::none());
        let mut buffer = Buffer::with_lines(["....", "....", "...."]);

        view.copy_to(Rect::new(1, 1, 2, 1), &mut buffer);

        assert_eq!(buffer, Buffer::with_lines(["....", ".ab.", "...."]));
    }

    #[test]
    fn open_details_shows_its_label_and_indented_children() {
        let mut view = MarkdownView::new();

        view.update(
            20,
            "<details open>\n<summary>More</summary>\n\nhidden\n\n</details>",
            &MarkdownImages::none(),
        );

        assert_eq!(lines(&view), vec!["▼ More", "", "  hidden"]);
    }

    #[test]
    fn toggle_at_a_summary_row_opens_and_closes_the_collapse() {
        let markdown = "before\n\n{{collapse(More)\nhidden\n}}";
        let mut view = MarkdownView::new();
        view.update(20, markdown, &MarkdownImages::none());

        assert!(view.toggle_at(2));
        view.update(20, markdown, &MarkdownImages::none());
        assert_eq!(lines(&view), vec!["before", "", "▼ More", "", "  hidden"]);

        assert!(view.toggle_at(2));
        view.update(20, markdown, &MarkdownImages::none());
        assert_eq!(lines(&view), vec!["before", "", "▶ More"]);
    }

    #[test]
    fn toggle_at_a_row_other_than_a_summary_changes_nothing() {
        let markdown = "before\n\n{{collapse(More)\nhidden\n}}";
        let mut view = MarkdownView::new();
        view.update(20, markdown, &MarkdownImages::none());

        assert!(!view.toggle_at(0));
        assert!(!view.toggle_at(1));
        view.update(20, markdown, &MarkdownImages::none());

        assert_eq!(lines(&view), vec!["before", "", "▶ More"]);
    }

    #[test]
    fn nested_collapse_indents_its_children_by_four() {
        let mut view = MarkdownView::new();

        view.update(
            20,
            "<details open>\n<summary>Outer</summary>\n\n\
             <details open>\n<summary>Inner</summary>\n\nhidden\n\n</details>\n\n</details>",
            &MarkdownImages::none(),
        );

        assert_eq!(
            lines(&view),
            vec!["▼ Outer", "", "  ▼ Inner", "", "    hidden"]
        );
    }

    #[test]
    fn toggled_state_resets_when_the_markdown_changes() {
        let mut view = MarkdownView::new();
        view.update(20, "{{collapse(More)\nhidden\n}}", &MarkdownImages::none());
        assert!(view.toggle_at(0));
        view.update(20, "{{collapse(More)\nhidden\n}}", &MarkdownImages::none());

        view.update(20, "{{collapse(Other)\nhidden\n}}", &MarkdownImages::none());

        assert_eq!(lines(&view), vec!["▶ Other"]);
    }

    #[test]
    fn ready_image_in_an_open_collapse_is_placed_at_its_indent() {
        let store = ready_store(40, 40);
        let attachments = attachments();
        let mut view = MarkdownView::new();

        view.update(
            20,
            "<details open>\n<summary>More</summary>\n\n![](sample.png)\n\n</details>",
            &MarkdownImages::new(&store, &attachments),
        );

        let [placement] = view.images() else {
            panic!("expected one image");
        };
        assert_eq!(placement.position, Position::new(2, 2));
    }
}
