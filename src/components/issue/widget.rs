use ratatui::{
    buffer::Buffer,
    layout::Rect,
    text::{Line, Text},
    widgets::{Paragraph, Widget},
};

use super::detail::IssueDetailWidget;
use crate::i18n::tr;

#[expect(clippy::large_enum_variant, reason = "描画のたびに作ってすぐ捨てる")]
pub(crate) enum IssueWidget<'a> {
    Fetching,
    FetchFailed { message: String },
    Detail(IssueDetailWidget<'a>),
}

impl<'a> IssueWidget<'a> {
    pub(crate) fn fetching() -> Self {
        Self::Fetching
    }
    pub(crate) fn fetch_failed(message: String) -> Self {
        Self::FetchFailed { message }
    }
    pub(crate) fn detail(widget: IssueDetailWidget<'a>) -> Self {
        Self::Detail(widget)
    }
}

impl Widget for IssueWidget<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        match self {
            Self::Fetching => Paragraph::new(tr!("issue-fetching")).render(area, buf),
            Self::FetchFailed { message } => Paragraph::new(Text::from(vec![
                Line::from(message),
                Line::from(tr!("issue-retry-hint")),
            ]))
            .render(area, buf),
            Self::Detail(widget) => widget.render(area, buf),
        }
    }
}
