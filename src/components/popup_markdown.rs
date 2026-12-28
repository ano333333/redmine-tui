//! ポップアップで描くMarkdownを、画像も文字のまま、折りたたみは開いて、Redmine式の改行に書き換える。

use ratatui::style::Style;
use ratatui::text::Text;
use tui_markdown::{DefaultStyleSheet, Options, StyleSheet};

use crate::i18n::tr;
use crate::libs::redmine_markdown::{self, Label, RedmineBlock};

/// `tui_markdown::from_str`に渡すMarkdownを返す。
pub fn popup_markdown(markdown: &str) -> String {
    open_collapsibles(redmine_markdown::parse(markdown))
        .iter()
        .filter_map(|block| match block {
            RedmineBlock::Text(text) => Some(text.as_str()),
            RedmineBlock::Image { source, .. } => Some(source.as_str()),
            RedmineBlock::Collapsible { .. } => None,
        })
        .collect::<Vec<_>>()
        // 空白だけの文章は`parse`が返さないので、ブロックの間の空行を補う。
        .join("\n")
}

/// `popup_markdown`が返したMarkdownを、描く文字にする。
/// `selected`なら背景色を付けず、先に塗った選択色を残す。
pub fn popup_text(markdown: &str, selected: bool) -> Text<'_> {
    if selected {
        tui_markdown::from_str_with_options(markdown, &Options::new(NoBackgroundStyleSheet))
    } else {
        tui_markdown::from_str(markdown)
    }
}

/// 既定のstyleのうち、背景色を持つ見出しとコードから背景色だけを除く。
#[derive(Clone)]
struct NoBackgroundStyleSheet;

impl StyleSheet for NoBackgroundStyleSheet {
    fn heading(&self, level: u8) -> Style {
        Style {
            bg: None,
            ..DefaultStyleSheet.heading(level)
        }
    }

    fn code(&self) -> Style {
        Style {
            bg: None,
            ..DefaultStyleSheet.code()
        }
    }
}

/// 折りたたみを、見出しの行と中身のブロックに置き換える。
/// 閉じた見出しだけが違う変更も見えるよう、書かれた閉じた見出しが開いた見出しと違えば、その行も置く。
fn open_collapsibles(blocks: Vec<RedmineBlock>) -> Vec<RedmineBlock> {
    let mut opened = Vec::new();
    for block in blocks {
        match block {
            RedmineBlock::Collapsible {
                closed,
                opened: label,
                children,
                ..
            } => {
                let label = label_text(&label);
                // 引数のない`{{collapse}}`の既定の見出しまで2行にしない。
                if let Label::Text(closed) = closed
                    && closed != label
                {
                    opened.push(RedmineBlock::Text(format!(
                        "▶ {}\n",
                        escape_markdown(&closed)
                    )));
                }
                opened.push(RedmineBlock::Text(format!(
                    "▼ {}\n",
                    escape_markdown(&label)
                )));
                opened.extend(open_collapsibles(children));
            }
            block => opened.push(block),
        }
    }
    opened
}

/// 見出しの文字。既定の見出しは表示する言語の文字にする。
pub fn label_text(label: &Label) -> String {
    match label {
        Label::Text(text) => text.clone(),
        Label::Show => tr!("markdown-collapse-show"),
        Label::Hide => tr!("markdown-collapse-hide"),
        Label::Details => tr!("markdown-details"),
    }
}

/// 見出しの記号をMarkdownの記法として解釈させない。
fn escape_markdown(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for c in text.chars() {
        if c.is_ascii_punctuation() {
            escaped.push('\\');
        }
        escaped.push(c);
    }
    escaped
}

#[cfg(test)]
mod tests {
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;
    use ratatui::widgets::{Paragraph, Widget};

    use super::*;

    #[test]
    fn collapse_is_drawn_open_with_its_label() {
        let markdown = popup_markdown("{{collapse(*More*)\nhidden\n}}");
        let mut buffer = Buffer::empty(Rect::new(0, 0, 10, 3));

        Paragraph::new(tui_markdown::from_str(&markdown)).render(buffer.area, &mut buffer);

        assert_eq!(
            buffer,
            Buffer::with_lines(["▼ *More*  ", "          ", "hidden    "])
        );
    }

    #[test]
    fn collapse_without_arguments_draws_only_the_opened_label() {
        let markdown = popup_markdown("{{collapse\nhidden\n}}");
        let mut buffer = Buffer::empty(Rect::new(0, 0, 10, 3));

        Paragraph::new(tui_markdown::from_str(&markdown)).render(buffer.area, &mut buffer);

        assert_eq!(
            buffer,
            Buffer::with_lines(["▼ Hide    ", "          ", "hidden    "])
        );
    }

    #[test]
    fn collapse_with_a_different_closed_label_draws_both_labels() {
        let markdown = popup_markdown("{{collapse(*Show*, Hide)\nhidden\n}}");
        let mut buffer = Buffer::empty(Rect::new(0, 0, 10, 5));

        Paragraph::new(tui_markdown::from_str(&markdown)).render(buffer.area, &mut buffer);

        assert_eq!(
            buffer,
            Buffer::with_lines([
                "▶ *Show*  ",
                "          ",
                "▼ Hide    ",
                "          ",
                "hidden    "
            ])
        );
    }
}
