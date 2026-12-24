use ratatui::buffer::Buffer;
use ratatui::layout::{Rect, Size};
use ratatui::style::Stylize;
use ratatui::text::Line;
use ratatui::widgets::{Paragraph, Widget};

use crate::components::issue::detail::IssueDetailWidgetState;
use crate::components::issue::detail::attachments_list::widget::AttachmentsListWidget;
use crate::components::issue::detail::body::widget::BodyWidget;
use crate::components::issue::detail::header::widget::HeaderWidget;
use crate::components::issue::detail::property::widget::PropertyWidget;
use crate::components::issue::detail::widget::SectionHeader;
use crate::i18n::tr;
use crate::widgets::VerticalScrollWidget;
use crate::widgets::theme::MUTED;

/// 新規作成の下書きを詳細画面と同じWidgetで積み、最下行にキー操作のヒントを置く。
pub struct NewIssueWidget<'a> {
    pub header: HeaderWidget<'a>,
    pub property: PropertyWidget<'a>,
    pub body: BodyWidget<'a>,
    pub attachments_list: AttachmentsListWidget<'a>,
    pub state: &'a IssueDetailWidgetState,
    pub submitting: bool,
}

impl NewIssueWidget<'_> {
    /// 最下行のヒントを除いた、下書きを描く領域。
    pub fn content_area(area: Rect) -> Rect {
        Rect::new(area.x, area.y, area.width, area.height.saturating_sub(1))
    }
}

impl Widget for NewIssueWidget<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let content = Self::content_area(area);
        let width = content.width;
        let header_height = self.header.line_count(width) as u16;
        let pinned_height =
            IssueDetailWidgetState::pinned_header_height(header_height, content.height);

        let scroll_area = Rect::new(
            content.x,
            content.y + pinned_height,
            width,
            content.height - pinned_height,
        );
        let mut scroll_widget = VerticalScrollWidget::new(
            self.state.vertical_scroll_state(),
            Size::new(width, scroll_area.height),
        );
        if pinned_height > 0 {
            self.header
                .render(Rect::new(content.x, content.y, width, pinned_height), buf);
        } else {
            scroll_widget.render_widget(self.header, header_height);
        }
        let property_line_count = self.property.line_count(width) as u16;
        let body_line_count = self.body.line_count(width) as u16;
        let attachments_line_count = self.attachments_list.line_count();
        scroll_widget.render_widget(self.property, property_line_count);
        scroll_widget.render_widget(
            SectionHeader::new(tr!("property-description")),
            SectionHeader::LINE_COUNT,
        );
        scroll_widget.render_widget(self.body, body_line_count);
        scroll_widget.render_widget(Paragraph::new(""), 1);
        scroll_widget.render_widget(self.attachments_list, attachments_line_count);
        scroll_widget.render(scroll_area, buf);

        if area.height > 0 {
            let hint = tr!(if self.submitting {
                "new-issue-submitting-hint"
            } else {
                "new-issue-hint"
            });
            Paragraph::new(Line::from(hint).fg(MUTED)).render(
                Rect::new(area.x, area.y + area.height - 1, area.width, 1),
                buf,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use std::borrow::Cow;

    use super::*;
    use crate::components::issue::detail::attachments_list::widget::AttachmentRow;
    use crate::components::issue::detail::body::widget::BodyWidgetState;
    use crate::components::issue::detail::header::focus_state::FocusedRow;
    use crate::components::issue::detail::header::widget::{
        HeaderBadge, ParentIssue, TitleDecorater,
    };
    use crate::components::issue::detail::property::PropertyRow;
    use crate::components::issue::detail::property::widget::PropertyValue;
    use crate::test_support::render_snapshot;
    use crate::vos::IssueId;

    fn text(value: &str) -> PropertyValue<'_> {
        PropertyValue::Text(Some(Cow::Borrowed(value)))
    }

    fn property(focused_index: Option<usize>) -> PropertyWidget<'static> {
        PropertyWidget::new(
            vec![
                (PropertyRow::Status, text("(default)")),
                (PropertyRow::Tracker, text("Bug")),
                (PropertyRow::Project, text("Sample Project")),
                (PropertyRow::EstimatedHours, PropertyValue::Hours(None)),
            ],
            focused_index,
        )
    }

    fn body_state(width: u16) -> BodyWidgetState {
        let mut state = BodyWidgetState::new();
        state.update(width, "再現手順");
        state
    }

    #[test]
    fn snapshot_child_draft_with_attachments_in_one_column() {
        const WIDTH: u16 = 60;
        let body_state = body_state(WIDTH);
        render_snapshot(
            "new_issue_child_draft_with_attachments",
            WIDTH,
            20,
            NewIssueWidget {
                header: HeaderWidget::new(
                    HeaderBadge::Draft,
                    "ログイン画面の不具合",
                    Some(ParentIssue::Loaded {
                        id: IssueId::new(3),
                        subject: "親のIssue",
                    }),
                    None,
                    None,
                ),
                property: property(Some(1)),
                body: BodyWidget::new(&body_state, false),
                attachments_list: AttachmentsListWidget::new(
                    ["screen.png", "log.txt"]
                        .map(|filename| AttachmentRow {
                            filename,
                            details: None,
                        })
                        .into(),
                    None,
                    true,
                    None,
                ),
                state: &IssueDetailWidgetState::new(),
                submitting: false,
            },
        );
    }

    #[test]
    fn snapshot_submitting_draft_disables_the_add_attachment_row() {
        const WIDTH: u16 = 80;
        let body_state = body_state(WIDTH);
        render_snapshot(
            "new_issue_submitting_draft",
            WIDTH,
            16,
            NewIssueWidget {
                header: HeaderWidget::new(
                    HeaderBadge::Draft,
                    "ログイン画面の不具合",
                    None,
                    Some(FocusedRow::Title),
                    Some(TitleDecorater::Creating),
                ),
                property: property(None),
                body: BodyWidget::new(&body_state, false),
                attachments_list: AttachmentsListWidget::new(Vec::new(), None, false, None),
                state: &IssueDetailWidgetState::new(),
                submitting: true,
            },
        );
    }
}
