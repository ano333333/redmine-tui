use ratatui::buffer::Buffer;
use ratatui::layout::{Position, Rect, Size};
use ratatui::style::Stylize;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Widget};

use crate::i18n::tr;
use crate::widgets::theme::{ACCENT, SECTION_BAR};
use crate::widgets::{VerticalScrollWidget, VerticalScrollWidgetState};

use super::attachments_list::widget::AttachmentsListWidget;
use super::body::widget::BodyWidget;
use super::children_list::widget::ChildrenListWidget;
use super::custom_fields::widget::CustomFieldsWidget;
use super::header::widget::HeaderWidget;
use super::journals_list::JournalsListWidget;
use super::property::widget::PropertyWidget;

pub struct IssueDetailWidgetState {
    /// 固定したHeaderの下に積むWidgetのスクロール状態。Headerを固定しないときはHeaderも含む。
    vertical_scroll_state: VerticalScrollWidgetState,
}

impl IssueDetailWidgetState {
    pub fn new() -> Self {
        Self {
            vertical_scroll_state: VerticalScrollWidgetState::new(),
        }
    }

    pub fn vertical_scroll_state(&self) -> &VerticalScrollWidgetState {
        &self.vertical_scroll_state
    }

    /// 上に固定するHeaderの行数。Headerが表示行数の半分を超えるときは0を返す。
    /// 0のとき、Headerは本文と一緒にスクロールする。
    ///
    /// 長い題名のHeaderを固定すると、本文を描く行が残らないためである。
    pub fn pinned_header_height(header_height: u16, height: u16) -> u16 {
        if u32::from(header_height) * 2 <= u32::from(height) {
            header_height
        } else {
            0
        }
    }

    /// # Arguments
    ///
    /// * `cursor_global_position` - **HeaderWidgetを含む**全てのWidgetの仮想バッファから見たカーソル位置
    /// * `height` - IssueDetailWidgetの表示行数
    /// * `header_height` - HeaderWidgetの高さ・行数
    pub fn update(&mut self, cursor_global_position: Position, height: u16, header_height: u16) {
        let pinned_height = Self::pinned_header_height(header_height, height);
        if cursor_global_position.y < pinned_height {
            self.vertical_scroll_state.update(
                Position {
                    x: cursor_global_position.x,
                    y: 0,
                },
                1,
            );
            return;
        }

        let content_height = height - pinned_height;
        let content_cursor_position = Position {
            x: cursor_global_position.x,
            y: cursor_global_position.y - pinned_height,
        };

        self.vertical_scroll_state
            .update(content_cursor_position, content_height);
    }

    /// `VerticalScrollWidgetState::follow_content_shift`を、Headerを含む仮想バッファのy座標で呼ぶ。
    /// `update`の前に呼ぶ。
    pub fn follow_content_shift(
        &mut self,
        previous_cursor_y: u16,
        cursor_y: u16,
        height: u16,
        header_height: u16,
    ) {
        let pinned_height = Self::pinned_header_height(header_height, height);
        if cursor_y < pinned_height {
            return;
        }
        self.vertical_scroll_state.follow_content_shift(
            previous_cursor_y.saturating_sub(pinned_height),
            cursor_y - pinned_height,
            height - pinned_height,
        );
    }

    /// **HeaderWidgetを含む**全てのWidgetの仮想バッファから見たカーソル位置を、
    /// クライアント座標に変換する。
    ///
    /// # Arguments
    ///
    /// * `cursor_global_position` - **HeaderWidgetを含む**全てのWidgetの仮想バッファから見たカーソル位置
    /// * `area` - このWidgetを描画するクライアント領域
    /// * `header_height` - HeaderWidgetの高さ・行数
    pub fn calc_cursor_area_position(
        &self,
        cursor_global_position: Position,
        area: Rect,
        header_height: u16,
    ) -> Position {
        let pinned_height = Self::pinned_header_height(header_height, area.height);
        if cursor_global_position.y < pinned_height {
            return Position {
                x: area.x + cursor_global_position.x,
                y: area.y + cursor_global_position.y,
            };
        }

        let content_area = Rect::new(
            area.x,
            area.y + pinned_height,
            area.width,
            area.height - pinned_height,
        );
        let content_cursor_position = Position {
            x: cursor_global_position.x,
            y: cursor_global_position.y - pinned_height,
        };

        self.vertical_scroll_state
            .calc_cursor_area_position(content_cursor_position, content_area)
    }
}

pub struct IssueDetailWidget<'a> {
    pub header: HeaderWidget<'a>,
    pub property: PropertyWidget<'a>,
    pub custom_fields: CustomFieldsWidget,
    pub body: BodyWidget<'a>,
    pub attachments_list: AttachmentsListWidget<'a>,
    pub children_list: ChildrenListWidget<'a>,
    pub journals_list: JournalsListWidget<'a>,
    pub state: &'a IssueDetailWidgetState,
}

impl<'a> Widget for IssueDetailWidget<'a> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let width = area.width;
        let header_height = self.header.line_count(width) as u16;
        let pinned_height =
            IssueDetailWidgetState::pinned_header_height(header_height, area.height);

        let scroll_area = Rect::new(
            area.x,
            area.y + pinned_height,
            area.width,
            area.height - pinned_height,
        );
        let mut scroll_widget = VerticalScrollWidget::new(
            &self.state.vertical_scroll_state,
            Size::new(width, scroll_area.height),
        );
        if pinned_height > 0 {
            self.header
                .render(Rect::new(area.x, area.y, area.width, pinned_height), buf);
        } else {
            scroll_widget.render_widget(self.header, header_height);
        }

        let property_line_count = self.property.line_count(width) as u16;
        let custom_fields_line_count = self.custom_fields.line_count(width) as u16;
        let body_line_count = u16::try_from(self.body.line_count(width)).unwrap_or(u16::MAX);
        let attachments_line_count = self.attachments_list.line_count();
        let children_line_count = self.children_list.line_count();
        let journals_line_count = self.journals_list.line_count(width);

        scroll_widget.render_widget(self.property, property_line_count);
        scroll_widget.render_widget(self.custom_fields, custom_fields_line_count);
        scroll_widget.render_widget(
            SectionHeader::new(tr!("property-description")),
            SectionHeader::LINE_COUNT,
        );
        let body_y = scroll_widget.next_widget_y();
        let body_images = self.body.images();
        scroll_widget.render_widget(self.body, body_line_count);
        for placement in body_images {
            let Some(y) = body_y.checked_add(placement.position.y) else {
                continue;
            };
            scroll_widget.render_image(Position::new(placement.position.x, y), placement.image);
        }
        scroll_widget.render_widget(Paragraph::new(""), 1);
        scroll_widget.render_widget(self.attachments_list, attachments_line_count);
        scroll_widget.render_widget(self.children_list, children_line_count);
        scroll_widget.render_widget(
            SectionHeader::new(tr!("detail-section-history")),
            SectionHeader::LINE_COUNT,
        );
        let journals_y = scroll_widget.next_widget_y();
        let journal_images = self.journals_list.images(width);
        scroll_widget.render_widget(self.journals_list, journals_line_count);
        for placement in journal_images {
            let Some(y) = journals_y.checked_add(placement.position.y) else {
                continue;
            };
            scroll_widget.render_image(Position::new(placement.position.x, y), placement.image);
        }

        scroll_widget.render(scroll_area, buf);
    }
}

/// `(空行) ▌ 見出し (空行)` の3行でセクションの切れ目を示す小さなWidget。
pub struct SectionHeader {
    title: Option<String>,
}

impl SectionHeader {
    /// 空行 + 見出し + 空行。
    pub const LINE_COUNT: u16 = 3;

    pub fn new(title: String) -> Self {
        Self { title: Some(title) }
    }
}

impl Widget for SectionHeader {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let Some(title) = self.title else {
            return;
        };
        if area.height < 2 {
            return;
        }

        let line = Line::from(vec![
            Span::from(SECTION_BAR).fg(ACCENT),
            Span::from(format!(" {title}")).bold(),
        ]);
        Paragraph::new(line).render(Rect::new(area.x, area.y + 1, area.width, 1), buf);
    }
}

#[cfg(test)]
mod tests {
    use ratatui::layout::{Position, Rect};

    use super::*;
    use crate::components::issue::detail::body::widget::BodyWidgetState;
    use crate::components::issue::detail::children_list::widget::{
        ChildIssueDetail, ChildIssueRow,
    };
    use crate::components::issue::detail::header::widget::HeaderBadge;
    use crate::components::issue::detail::journals_list::journals_list_item::widget::{
        RemoteJournalItemView, ResolvedJournalDetail,
    };
    use crate::components::issue::detail::journals_list::journals_list_item::{
        JournalItemWidget, JournalItemWidgetState,
    };
    use crate::components::issue::detail::property::PropertyRow;
    use crate::components::issue::detail::property::widget::PropertyValue;
    use crate::entities::{IssueAggregate, IssueStatus, Journal};
    use crate::test_support::{local_datetime, render_snapshot, sample_issue_aggregate};
    use crate::vos::{IssueId, JournalId};

    const WIDTH: u16 = 40;
    const HEIGHT: u16 = 10;
    const TALL_HEIGHT: u16 = 42;

    struct IssueDetailWidgetFixture {
        title: String,
        status: String,
        tracker: String,
        priority: String,
        project: String,
        person_in_charge: Option<String>,
        target_version: Option<String>,
        component: String,
        body_state: BodyWidgetState,
        child_issue: IssueAggregate,
        child_status: IssueStatus,
        journal: Journal,
        journal_state: JournalItemWidgetState,
    }

    impl IssueDetailWidgetFixture {
        fn new(width: u16) -> Self {
            let body =
                "Body first line\n\nBody paragraph with enough words to wrap in narrow layouts."
                    .to_string();
            let mut body_state = BodyWidgetState::new();
            body_state.update(width, &body);

            let journal_user = "alice".to_string();
            let journal_updated_on = local_datetime("2026-01-15T00:00:00+09:00");
            let journal_notes =
                "Journal note first paragraph\n\nJournal note second paragraph".to_string();
            let mut journal_state = JournalItemWidgetState::new();
            journal_state.update(
                width,
                &journal_user,
                Some(&journal_updated_on),
                &journal_notes,
            );
            let journal = Journal {
                id: JournalId::new(1),
                issue_id: IssueId::new(1),
                user: journal_user,
                updated_on: Some(journal_updated_on),
                details: vec![],
                notes: journal_notes,
            };

            Self {
                title: "Issue detail widget snapshot".to_string(),
                status: "In Progress".to_string(),
                tracker: "Bug".to_string(),
                priority: "critical".to_string(),
                project: "Sample Project".to_string(),
                person_in_charge: Some("alice".to_string()),
                target_version: Some("2026 Spring".to_string()),
                component: "Admin UI".to_string(),
                body_state,
                child_issue: sample_issue_aggregate(
                    7,
                    "Open child",
                    5.into(),
                    Some(1),
                    Some("2026-01-10T00:00:00+09:00"),
                    Some("2026-01-20T00:00:00+09:00"),
                    35,
                ),
                child_status: IssueStatus {
                    id: 5.into(),
                    name: "進行中".to_string(),
                    is_closed: false,
                },
                journal,
                journal_state,
            }
        }

        fn widget<'a>(&'a self, state: &'a IssueDetailWidgetState) -> IssueDetailWidget<'a> {
            IssueDetailWidget {
                header: self.header_widget(),
                property: self.property_widget(),
                custom_fields: self.custom_fields_widget(),
                body: self.body_widget(),
                attachments_list: self.attachments_list_widget(),
                children_list: self.children_list_widget(),
                journals_list: self.journals_list_widget(),
                state,
            }
        }

        fn attachments_list_widget(&self) -> AttachmentsListWidget<'_> {
            AttachmentsListWidget::new(vec![], None, true, None)
        }

        fn header_widget(&self) -> HeaderWidget<'_> {
            HeaderWidget::new(HeaderBadge::Issue(42.into()), &self.title, None, None, None)
        }

        fn property_widget(&self) -> PropertyWidget<'_> {
            PropertyWidget::new(
                vec![
                    (
                        PropertyRow::Author,
                        PropertyValue::Text(Some("author".into())),
                    ),
                    (
                        PropertyRow::CreatedOn,
                        PropertyValue::Date(Some(local_datetime("2026-01-10T00:00:00+09:00"))),
                    ),
                    (
                        PropertyRow::UpdatedOn,
                        PropertyValue::Date(Some(local_datetime("2026-01-15T00:00:00+09:00"))),
                    ),
                    (
                        PropertyRow::Status,
                        PropertyValue::Text(Some(self.status.as_str().into())),
                    ),
                    (
                        PropertyRow::Tracker,
                        PropertyValue::Text(Some(self.tracker.as_str().into())),
                    ),
                    (
                        PropertyRow::Priority,
                        PropertyValue::Text(Some(self.priority.as_str().into())),
                    ),
                    (
                        PropertyRow::Project,
                        PropertyValue::Text(Some(self.project.as_str().into())),
                    ),
                    (
                        PropertyRow::AssignedTo,
                        PropertyValue::Text(self.person_in_charge.as_deref().map(Into::into)),
                    ),
                    (
                        PropertyRow::TargetVersion,
                        PropertyValue::Text(self.target_version.as_deref().map(Into::into)),
                    ),
                    (
                        PropertyRow::StartDate,
                        PropertyValue::Date(Some(local_datetime("2026-01-10T00:00:00+09:00"))),
                    ),
                    (
                        PropertyRow::DueDate,
                        PropertyValue::Date(Some(local_datetime("2026-01-20T00:00:00+09:00"))),
                    ),
                    (PropertyRow::DoneRatio, PropertyValue::Ratio(65)),
                    (
                        PropertyRow::EstimatedHours,
                        PropertyValue::Hours(Some(13.0)),
                    ),
                    (PropertyRow::SpentHours, PropertyValue::Hours(Some(8.5))),
                    (
                        PropertyRow::Category,
                        PropertyValue::Text(Some(self.component.as_str().into())),
                    ),
                ],
                Some(3),
            )
        }

        fn custom_fields_widget(&self) -> CustomFieldsWidget {
            CustomFieldsWidget::new(vec![], None)
        }

        fn body_widget(&self) -> BodyWidget<'_> {
            BodyWidget::new(&self.body_state, false)
        }

        fn children_list_widget(&self) -> ChildrenListWidget<'_> {
            ChildrenListWidget::new(
                1,
                0,
                1,
                vec![ChildIssueRow {
                    id: self.child_issue.issue.id,
                    subject: &self.child_issue.issue.subject,
                    descendant_count: 0,
                    detail: Some(ChildIssueDetail {
                        issue_status: Some(&self.child_status),
                        assigned_to_name: Some("alice"),
                        start_date: self.child_issue.start_date,
                        due_date: self.child_issue.due_date,
                        done_ratio: self.child_issue.done_ratio,
                    }),
                }],
                Some(0),
            )
        }

        fn journals_list_widget(&self) -> JournalsListWidget<'_> {
            let details = vec![ResolvedJournalDetail::Attr {
                field_label: "Assignee".to_string(),
                old_display: "(none)".to_string(),
                new_display: "bob".to_string(),
            }];
            let view = RemoteJournalItemView {
                user: &self.journal.user,
                updated_on: self.journal.updated_on.as_ref(),
                state_marker: String::new(),
            };
            JournalsListWidget::new(
                vec![JournalItemWidget::new(
                    view,
                    details,
                    &self.journal_state,
                    false,
                )],
                false,
                true,
            )
        }

        fn header_height(&self, width: u16) -> u16 {
            self.header_widget().line_count(width) as u16
        }

        fn journals_start_y(&self, width: u16) -> u16 {
            self.header_height(width)
                + self.property_widget().line_count(width) as u16
                + self.custom_fields_widget().line_count(width) as u16
                // SectionHeader::LINE_COUNT
                + 3
                + self.body_widget().line_count(width) as u16
                + 1
                + self.attachments_list_widget().line_count()
                + self.children_list_widget().line_count()
                // SectionHeader::LINE_COUNT
                + 3
        }
    }

    fn assert_cursor_position_after_update(
        state: &mut IssueDetailWidgetState,
        cursor_global_position: Position,
        height: u16,
        header_height: u16,
        expected_cursor_area_position: Position,
    ) {
        state.update(cursor_global_position, height, header_height);
        assert_eq!(
            state.calc_cursor_area_position(
                cursor_global_position,
                Rect::new(0, 0, WIDTH, height),
                header_height,
            ),
            expected_cursor_area_position
        );
    }

    #[test]
    fn snapshot_issue_detail_cursor_in_header_keeps_content_at_top() {
        let fixture = IssueDetailWidgetFixture::new(WIDTH);
        let mut state = IssueDetailWidgetState::new();
        let header_height = fixture.header_height(WIDTH);
        let cursor = Position { x: 2, y: 2 };

        assert_cursor_position_after_update(
            &mut state,
            cursor,
            HEIGHT,
            header_height,
            Position { x: 2, y: 2 },
        );

        render_snapshot(
            "issue_detail_cursor_in_header",
            WIDTH,
            HEIGHT,
            fixture.widget(&state),
        );
    }

    #[test]
    fn snapshot_issue_detail_cursor_in_visible_content_keeps_content_at_top() {
        let fixture = IssueDetailWidgetFixture::new(WIDTH);
        let mut state = IssueDetailWidgetState::new();
        let header_height = fixture.header_height(WIDTH);
        let cursor = Position {
            x: 0,
            y: header_height + 3,
        };

        assert_cursor_position_after_update(
            &mut state,
            cursor,
            HEIGHT,
            header_height,
            Position {
                x: 0,
                y: header_height + 3,
            },
        );

        render_snapshot(
            "issue_detail_cursor_in_visible_content",
            WIDTH,
            HEIGHT,
            fixture.widget(&state),
        );
    }

    #[test]
    fn snapshot_issue_detail_tall_area_shows_children_and_journals_without_scrolling() {
        let fixture = IssueDetailWidgetFixture::new(WIDTH);
        let mut state = IssueDetailWidgetState::new();
        let header_height = fixture.header_height(WIDTH);
        let cursor = Position {
            x: 0,
            y: fixture.journals_start_y(WIDTH) + 1,
        };

        assert_cursor_position_after_update(&mut state, cursor, TALL_HEIGHT, header_height, cursor);

        render_snapshot(
            "issue_detail_tall_area_children_and_journals",
            WIDTH,
            TALL_HEIGHT,
            fixture.widget(&state),
        );
    }

    #[test]
    fn snapshot_issue_detail_header_over_half_height_scrolls_with_content() {
        // Header 2行・表示3行なので、Headerは半分を超えて固定されない。
        let fixture = IssueDetailWidgetFixture::new(WIDTH);
        let mut state = IssueDetailWidgetState::new();
        let height = 3;
        // Header 2行 + Propertyの2行目(Created)
        let cursor = Position { x: 0, y: 3 };

        assert_cursor_position_after_update(
            &mut state,
            cursor,
            height,
            fixture.header_height(WIDTH),
            Position { x: 0, y: 2 },
        );

        render_snapshot(
            "issue_detail_header_over_half_height_scrolls_with_content",
            WIDTH,
            height,
            fixture.widget(&state),
        );
    }

    #[test]
    fn snapshot_issue_detail_long_title_keeps_focused_property_visible() {
        let mut fixture = IssueDetailWidgetFixture::new(WIDTH);
        fixture.title = "long ".repeat(40);
        let mut state = IssueDetailWidgetState::new();
        let height = 6;
        // Header 7行(題名6行 + 空行) + Status(Propertyの4行目)
        let cursor = Position { x: 16, y: 10 };

        assert_cursor_position_after_update(
            &mut state,
            cursor,
            height,
            fixture.header_height(WIDTH),
            Position { x: 16, y: 5 },
        );

        render_snapshot(
            "issue_detail_long_title_keeps_focused_property_visible",
            WIDTH,
            height,
            fixture.widget(&state),
        );
    }

    #[test]
    fn snapshot_issue_detail_long_title_returns_into_view_when_cursor_moves_to_header() {
        let mut fixture = IssueDetailWidgetFixture::new(WIDTH);
        fixture.title = "long ".repeat(40);
        let mut state = IssueDetailWidgetState::new();
        let height = 6;
        let header_height = fixture.header_height(WIDTH);
        state.update(Position { x: 16, y: 10 }, height, header_height);

        assert_cursor_position_after_update(
            &mut state,
            Position { x: 5, y: 0 },
            height,
            header_height,
            Position { x: 5, y: 0 },
        );

        render_snapshot(
            "issue_detail_long_title_returns_into_view",
            WIDTH,
            height,
            fixture.widget(&state),
        );
    }

    #[test]
    fn follow_content_shift_measures_the_cursor_below_the_pinned_header() {
        let mut state = IssueDetailWidgetState::new();
        // Header 4行を固定した残りの6行に、y=25〜30が入る。
        state.update(Position { x: 2, y: 30 }, 10, 4);

        // y=23は見えている範囲の上に出るが、Headerの4行を引かずに比べると範囲内に見える。
        state.follow_content_shift(30, 23, 10, 4);

        assert_cursor_position_after_update(
            &mut state,
            Position { x: 2, y: 23 },
            10,
            4,
            Position { x: 2, y: 9 },
        );
    }

    #[test]
    fn snapshot_issue_detail_header_of_half_height_stays_pinned() {
        // Header 3行(題名2行 + 空行)・表示6行なので、Headerはちょうど半分で固定される。
        let mut fixture = IssueDetailWidgetFixture::new(WIDTH);
        fixture.title = "long ".repeat(10);
        let mut state = IssueDetailWidgetState::new();
        let height = 6;
        // Header 3行 + Status(Propertyの4行目)
        let cursor = Position { x: 16, y: 6 };

        // 固定したHeader 3行の下に、Propertyの1行目から3行目までが入る。
        // Statusを入れるため本文だけを1行スクロールする。
        assert_cursor_position_after_update(
            &mut state,
            cursor,
            height,
            fixture.header_height(WIDTH),
            Position { x: 16, y: 5 },
        );

        render_snapshot(
            "issue_detail_header_of_half_height_stays_pinned",
            WIDTH,
            height,
            fixture.widget(&state),
        );
    }
}
