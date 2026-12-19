//! ポップアップで描くMarkdownを、画像も文字のまま、Redmine式の改行に書き換える。

use crate::libs::redmine_markdown::{self, RedmineBlock};

/// `tui_markdown::from_str`に渡すMarkdownを返す。
pub fn popup_markdown(markdown: &str) -> String {
    redmine_markdown::parse(markdown)
        .iter()
        .map(|block| match block {
            RedmineBlock::Text(text) => text.as_str(),
            RedmineBlock::Image { source, .. } => source.as_str(),
        })
        .collect::<Vec<_>>()
        // 空白だけの文章は`parse`が返さないので、ブロックの間の空行を補う。
        .join("\n")
}
