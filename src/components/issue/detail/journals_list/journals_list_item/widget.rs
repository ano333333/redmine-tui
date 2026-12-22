use std::cmp::min;

use ratatui::buffer::Buffer;
use ratatui::layout::{Position, Rect};
use ratatui::prelude::{Line, Span, Stylize};
use ratatui::text::Text;
use ratatui::widgets::{Paragraph, Widget};

use crate::components::issue::detail::markdown_view::{
    MarkdownImagePlacement, MarkdownImages, MarkdownView,
};
use crate::i18n::{Segment, segments, tr};
use crate::stores::{LocalJournalState, RemoteJournalState};
use crate::vos::JournalDetailAttachmentChange;

use crate::widgets::gutter::{GUTTER_WIDTH, Gutter, indented_area};
use crate::widgets::theme::FOCUS_BG;

/// 縦線を引かない末尾の余白行。次のJournalとの区切りになる。
const GUTTER_TRAILING_LINES: u16 = 1;

/// JournalDetailをStoreで解決した、表示用の値。WidgetはStoreを知らない。
#[derive(Debug, PartialEq, Eq)]
pub enum ResolvedJournalDetail {
    Attr {
        field_label: String,
        old_display: String,
        new_display: String,
    },
    Attachment(JournalDetailAttachmentChange),
    CustomFieldValueAdded {
        field_label: String,
        value: String,
    },
    CustomFieldValueDeleted {
        field_label: String,
        value: String,
    },
}

/// Remote Journalの永続entityとローカルの編集状態を描画用に統合した参照。
pub struct RemoteJournalItemView<'a> {
    pub user: &'a str,
    /// 一度も編集されていないjournalはRedmineが`null`を返すため`None`になりうる。
    pub updated_on: Option<&'a chrono::DateTime<chrono::Local>>,
    pub state_marker: String,
}

/// Redmineへ未登録のJournalを、作成者や更新日のない専用headerで描画するための参照。
pub struct LocalJournalItemView<'a> {
    pub state_marker: &'a str,
}

/// Remote固有のmetadataをLocalの表示モデルへ持ち込まず、共通Widgetへ渡す表示種別。
pub enum JournalItemView<'a> {
    Remote(RemoteJournalItemView<'a>),
    Local(LocalJournalItemView<'a>),
}

/// 同期済みの場合は空文字列、未保存の状態ではヘッダーへ付加するラベルを返す。
pub fn state_marker(state: &RemoteJournalState) -> String {
    match state {
        RemoteJournalState::Synced => String::new(),
        RemoteJournalState::Edited { .. } => tr!("journal-state-edited"),
        RemoteJournalState::Uploading { .. } | RemoteJournalState::Conflicted { .. } => {
            tr!("journal-state-uploading")
        }
        RemoteJournalState::Deleting => tr!("journal-state-deleting"),
    }
}

/// 未保存の編集があればその結果、なければ取得時のnotesを返す。
pub fn display_notes<'a>(journal_notes: &'a str, state: &'a RemoteJournalState) -> &'a str {
    match state {
        RemoteJournalState::Synced | RemoteJournalState::Deleting => journal_notes,
        RemoteJournalState::Edited { diff, .. } => &diff.after,
        RemoteJournalState::Uploading { diff } | RemoteJournalState::Conflicted { diff, .. } => {
            &diff.after
        }
    }
}

/// Local Journalが端末内だけにあるか、Redmineへ送信中かを示すheader labelを返す。
pub fn local_state_marker(state: &LocalJournalState) -> String {
    match state {
        LocalJournalState::LocalOnly { .. } => tr!("journal-state-local"),
        LocalJournalState::Uploading => tr!("journal-state-uploading"),
    }
}

pub struct JournalItemWidgetState {
    comment: MarkdownView,
}

impl JournalItemWidgetState {
    pub fn new() -> Self {
        Self {
            comment: MarkdownView::new(),
        }
    }

    #[cfg(test)]
    pub fn update(
        &mut self,
        width: u16,
        _: &str,
        _: Option<&chrono::DateTime<chrono::Local>>,
        notes: &str,
    ) {
        self.update_with_images(width, notes, &MarkdownImages::none());
    }

    /// notesの単独の画像の段落は、`images`で読み込んだ画像を表示し、表示できなければ代わりの文字にする。
    pub fn update_with_images(&mut self, width: u16, notes: &str, images: &MarkdownImages) {
        let placeholder;
        let notes = if notes.is_empty() {
            placeholder = tr!("value-none");
            placeholder.as_str()
        } else {
            notes
        };
        self.comment
            .update(width.saturating_sub(GUTTER_WIDTH), notes, images);
    }

    pub fn comment_line_count(&self) -> u16 {
        self.comment.line_count()
    }

    /// `row`(notesの座標)が折りたたみの見出しの行なら開閉してtrueを返す。次の`update_with_images`から描き直す。
    pub fn toggle_at(&mut self, row: u16) -> bool {
        self.comment.toggle_at(row)
    }
}

pub struct JournalItemWidget<'a> {
    view: JournalItemView<'a>,
    details: Vec<ResolvedJournalDetail>,
    comment_state: &'a JournalItemWidgetState,
    focused: bool,
}

impl<'a> Widget for JournalItemWidget<'a> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let gutter_area = Rect::new(
            area.x,
            area.y,
            area.width,
            area.height.min(
                u16::try_from(self.unclamped_line_count() - u32::from(GUTTER_TRAILING_LINES))
                    .unwrap_or(u16::MAX),
            ),
        );
        let gutter = Gutter::headed_line();
        gutter.render(gutter_area, buf);
        let content = indented_area(area);

        let property_height = u16::try_from(self.details.len())
            .unwrap_or(u16::MAX)
            .saturating_add(3);
        let property = create_property_paragraph(&self.view, &self.details);

        let property_area = Rect::new(
            content.x,
            content.y,
            content.width,
            min(content.height, property_height),
        );
        if property_area.height > 0 {
            property.render(property_area, buf);
        }

        let buf_src = self.comment_state.comment.buffer();
        let comment_y = content.y.saturating_add(property_height);
        let comment_height = content
            .height
            .saturating_sub(property_height)
            .min(buf_src.area.height);
        let width = min(buf_src.area.width, content.width);
        let height = comment_height;
        for y in 0..height {
            for x in 0..width {
                let Some(src_cell) = buf_src.cell((x, y)).cloned() else {
                    continue;
                };
                let dst_x = content.x + x;
                let dst_y = comment_y + y;
                if let Some(dst_cell) = buf.cell_mut((dst_x, dst_y)) {
                    *dst_cell = src_cell;
                }
            }
        }

        if self.focused {
            for y in 0..area.height {
                for x in 0..area.width {
                    if let Some(cell) = buf.cell_mut((area.x + x, area.y + y)) {
                        cell.set_bg(FOCUS_BG);
                    }
                }
            }
        }
    }
}

impl<'a> JournalItemWidget<'a> {
    pub fn new(
        view: impl Into<JournalItemView<'a>>,
        details: Vec<ResolvedJournalDetail>,
        comment_state: &'a JournalItemWidgetState,
        focused: bool,
    ) -> Self {
        Self {
            view: view.into(),
            details,
            comment_state,
            focused,
        }
    }

    pub fn line_count(&self, _: u16) -> u16 {
        u16::try_from(self.unclamped_line_count()).unwrap_or(u16::MAX)
    }

    fn unclamped_line_count(&self) -> u32 {
        u32::try_from(self.details.len())
            .unwrap_or(u32::MAX)
            .saturating_add(u32::from(self.comment_state.comment_line_count()))
            .saturating_add(1 + 1 + 1 + 1)
    }

    /// Widgetの左上から見たnotesの画像の位置。画像の行は空けて描くため、呼び出し側が画面へ直接描く。
    pub fn images(&self) -> Vec<MarkdownImagePlacement> {
        let Some(comment_y) = u16::try_from(self.details.len())
            .ok()
            .and_then(|count| count.checked_add(3))
        else {
            return Vec::new();
        };
        self.comment_state
            .comment
            .images()
            .iter()
            .filter_map(|placement| {
                Some(MarkdownImagePlacement {
                    position: Position::new(
                        placement.position.x + GUTTER_WIDTH,
                        placement.position.y.checked_add(comment_y)?,
                    ),
                    image: placement.image.clone(),
                })
            })
            .collect()
    }
}

fn create_property_paragraph(
    view: &JournalItemView<'_>,
    details: &[ResolvedJournalDetail],
) -> Paragraph<'static> {
    let title = match view {
        JournalItemView::Remote(view) => create_remote_header(view),
        JournalItemView::Local(view) => create_local_header(view),
    };
    let mut lines = vec![title, Line::from("")];
    for detail in details {
        let spans = match detail {
            ResolvedJournalDetail::Attr {
                field_label,
                old_display,
                new_display,
            } => detail_spans(
                segments("journal-detail-attr-changed", &["property", "old", "new"]),
                &[
                    Span::from(field_label.clone()).bold(),
                    Span::from(old_display.clone()).italic(),
                    Span::from(new_display.clone()).italic(),
                ],
            ),
            ResolvedJournalDetail::Attachment(change) => {
                let (segments, filename) = match change {
                    JournalDetailAttachmentChange::Added { filename } => (
                        segments("journal-detail-attachment-added", &["file", "filename"]),
                        filename,
                    ),
                    JournalDetailAttachmentChange::Deleted { filename } => (
                        segments("journal-detail-attachment-deleted", &["file", "filename"]),
                        filename,
                    ),
                };
                detail_spans(
                    segments,
                    &[
                        Span::from(tr!("journal-detail-file")).bold(),
                        Span::from(filename.clone()).italic(),
                    ],
                )
            }
            ResolvedJournalDetail::CustomFieldValueAdded { field_label, value } => {
                custom_field_value_spans(
                    segments("journal-detail-value-added", &["property", "value"]),
                    field_label,
                    value,
                )
            }
            ResolvedJournalDetail::CustomFieldValueDeleted { field_label, value } => {
                custom_field_value_spans(
                    segments("journal-detail-value-deleted", &["property", "value"]),
                    field_label,
                    value,
                )
            }
        };
        lines.push(Line::from(spans).gray());
    }
    lines.push(Line::from(""));
    Paragraph::new(Text::from(lines))
}

fn custom_field_value_spans(
    segments: Vec<Segment>,
    field_label: &str,
    value: &str,
) -> Vec<Span<'static>> {
    detail_spans(
        segments,
        &[
            Span::from(field_label.to_string()).bold(),
            Span::from(value.to_string()).italic(),
        ],
    )
}

/// 変更内容の1行。`args`の各Spanを、`segments`の同じ番号の変数の位置に埋め込む。
fn detail_spans(segments: Vec<Segment>, args: &[Span<'static>]) -> Vec<Span<'static>> {
    let mut spans = vec![Span::from("  ・ ")];
    spans.extend(segments.into_iter().map(|segment| match segment {
        Segment::Text(text) => Span::from(text),
        Segment::Arg(index) => args[index].clone(),
    }));
    spans
}

fn create_remote_header(view: &RemoteJournalItemView<'_>) -> Line<'static> {
    let updated_on_display = view.updated_on.map_or_else(
        || tr!("value-unknown"),
        |updated_on| updated_on.format("%Y/%m/%d").to_string(),
    );
    let args = [
        Span::from(view.user.to_owned()).blue(),
        Span::from(updated_on_display).blue(),
    ];
    let mut spans: Vec<Span<'static>> = segments("journal-header-updated", &["user", "date"])
        .into_iter()
        .map(|segment| match segment {
            Segment::Text(text) => Span::from(text),
            Segment::Arg(index) => args[index].clone(),
        })
        .collect();
    if !view.state_marker.is_empty() {
        // 取得済みのメタデータと区別できるよう、ローカルで遷移する未保存状態を警告色にする。
        spans.push(Span::from(format!(" {}", view.state_marker)).yellow());
    }
    Line::from(spans)
}

fn create_local_header(view: &LocalJournalItemView<'_>) -> Line<'static> {
    Line::from(vec![
        Span::from(tr!("journal-header-local")).blue(),
        Span::from(format!(" {}", view.state_marker)).yellow(),
    ])
}

impl<'a> From<RemoteJournalItemView<'a>> for JournalItemView<'a> {
    fn from(view: RemoteJournalItemView<'a>) -> Self {
        Self::Remote(view)
    }
}

impl<'a> From<LocalJournalItemView<'a>> for JournalItemView<'a> {
    fn from(view: LocalJournalItemView<'a>) -> Self {
        Self::Local(view)
    }
}

#[cfg(test)]
mod tests {
    use chrono::{DateTime, Local};

    use super::*;
    use crate::{
        entities::Journal,
        test_support::{local_datetime, render_snapshot},
        vos::{IssueId, JournalId},
    };

    fn create_journal(user: String, updated_on: DateTime<Local>, notes: &str) -> Journal {
        Journal {
            id: JournalId::new(1),
            issue_id: IssueId::new(1),
            user,
            updated_on: Some(updated_on),
            details: vec![],
            notes: notes.to_owned(),
        }
    }

    fn view_of<'v>(journal: &'v Journal, state_marker: &str) -> RemoteJournalItemView<'v> {
        RemoteJournalItemView {
            user: &journal.user,
            updated_on: journal.updated_on.as_ref(),
            state_marker: state_marker.to_string(),
        }
    }

    fn assigned_to_detail(old: Option<&str>, new: Option<&str>) -> ResolvedJournalDetail {
        ResolvedJournalDetail::Attr {
            field_label: "Assignee".to_string(),
            old_display: old.map(str::to_string).unwrap_or("(none)".to_string()),
            new_display: new.map(str::to_string).unwrap_or("(none)".to_string()),
        }
    }

    fn status_detail(old: &str, new: &str) -> ResolvedJournalDetail {
        ResolvedJournalDetail::Attr {
            field_label: "Status".to_string(),
            old_display: old.to_string(),
            new_display: new.to_string(),
        }
    }

    #[test]
    fn line_count_includes_expected_blank_lines_and_wrapped_comment() {
        let creator = "alice".to_string();
        let updated_at = local_datetime("2026-01-15T00:00:00+09:00");
        let properties = vec![
            status_detail("新規", "進行中"),
            assigned_to_detail(None, Some("bob")),
        ];
        let notes = "short line\n\nwrapping words for the comment area".to_string();
        let width = 20;

        let mut state = JournalItemWidgetState::new();
        state.update(width, &creator, Some(&updated_at), &notes);

        let journal = create_journal(creator, updated_at, &notes);
        let view = view_of(&journal, "");
        let widget = JournalItemWidget::new(view, properties, &state, false);

        assert_eq!(widget.line_count(width), 10);
    }

    #[test]
    fn gutter_reaches_the_last_row_when_the_journal_exceeds_u16_max_rows() {
        let creator = "alice".to_string();
        let updated_at = local_datetime("2026-01-15T00:00:00+09:00");
        // 変更1行、notes 65,531行(段落32,766個と間の空行)、固定の4行で、journalは65,536行になる。
        let notes = "a\n\n".repeat(32_766);
        let mut state = JournalItemWidgetState::new();
        state.update(20, &creator, Some(&updated_at), &notes);
        let journal = create_journal(creator, updated_at, &notes);
        let widget = JournalItemWidget::new(
            view_of(&journal, ""),
            vec![assigned_to_detail(None, Some("bob"))],
            &state,
            false,
        );
        let area = Rect::new(0, 0, 20, u16::MAX);
        let mut buffer = Buffer::empty(area);

        widget.render(area, &mut buffer);

        assert_eq!(buffer[(0, 65_534)].symbol(), "│");
    }

    #[test]
    fn render_with_more_details_than_u16_rows_does_not_panic() {
        let creator = "alice".to_string();
        let updated_at = local_datetime("2026-01-15T00:00:00+09:00");
        let notes = "notes".to_string();
        let mut state = JournalItemWidgetState::new();
        state.update(20, &creator, Some(&updated_at), &notes);
        let journal = create_journal(creator, updated_at, &notes);
        let details = (0..65_533)
            .map(|_| assigned_to_detail(None, Some("bob")))
            .collect();
        let widget = JournalItemWidget::new(view_of(&journal, ""), details, &state, false);
        let area = Rect::new(0, 0, 20, 4);
        let mut buffer = Buffer::empty(area);

        widget.render(area, &mut buffer);
    }

    #[test]
    fn line_count_for_empty_notes_includes_placeholder_line() {
        let creator = "alice".to_string();
        let updated_at = local_datetime("2026-01-15T00:00:00+09:00");
        let properties = vec![assigned_to_detail(None, Some("bob"))];
        let notes = "".to_string();
        let width = 20;

        let mut state = JournalItemWidgetState::new();
        state.update(width, &creator, Some(&updated_at), &notes);

        let journal = create_journal(creator, updated_at, &notes);
        let view = view_of(&journal, "");
        let widget = JournalItemWidget::new(view, properties, &state, false);

        assert_eq!(state.comment_line_count(), 1);
        assert_eq!(widget.line_count(width), 6);
    }

    #[test]
    fn snapshot_journal_item_matches_expected_section_order() {
        let user = "alice".to_string();
        let updated_on = local_datetime("2026-01-15T00:00:00+09:00");
        let details = vec![assigned_to_detail(None, Some("bob"))];
        let notes = "first paragraph\n\nsecond paragraph with wrapping words".to_string();
        let width = 24;

        let mut state = JournalItemWidgetState::new();
        state.update(width, &user, Some(&updated_on), &notes);

        let journal = create_journal(user, updated_on, &notes);
        let view = view_of(&journal, "");
        let widget = JournalItemWidget::new(view, details, &state, true);
        let line_count = widget.line_count(width);

        render_snapshot("journal_item_expected_layout", width, line_count, widget);
    }

    #[test]
    fn snapshot_journal_item_with_attachment_details() {
        let user = "alice".to_string();
        let updated_on = local_datetime("2026-01-15T00:00:00+09:00");
        let details = vec![
            ResolvedJournalDetail::Attachment(JournalDetailAttachmentChange::Added {
                filename: "sample.png".to_string(),
            }),
            ResolvedJournalDetail::Attachment(JournalDetailAttachmentChange::Deleted {
                filename: "old.log".to_string(),
            }),
        ];
        let notes = "".to_string();
        let width = 40;

        let mut state = JournalItemWidgetState::new();
        state.update(width, &user, Some(&updated_on), &notes);

        let journal = create_journal(user, updated_on, &notes);
        let view = view_of(&journal, "");
        let widget = JournalItemWidget::new(view, details, &state, false);
        let line_count = widget.line_count(width);

        render_snapshot("journal_item_attachment_details", width, line_count, widget);
    }

    #[test]
    fn snapshot_journal_item_with_custom_field_value_details() {
        let user = "alice".to_string();
        let updated_on = local_datetime("2026-01-15T00:00:00+09:00");
        let details = vec![
            ResolvedJournalDetail::CustomFieldValueAdded {
                field_label: "Labels".to_string(),
                value: "api".to_string(),
            },
            ResolvedJournalDetail::CustomFieldValueDeleted {
                field_label: "Labels".to_string(),
                value: "docs".to_string(),
            },
        ];
        let notes = "".to_string();
        let width = 40;

        let mut state = JournalItemWidgetState::new();
        state.update(width, &user, Some(&updated_on), &notes);

        let journal = create_journal(user, updated_on, &notes);
        let view = view_of(&journal, "");
        let widget = JournalItemWidget::new(view, details, &state, false);
        let line_count = widget.line_count(width);

        render_snapshot(
            "journal_item_custom_field_value_details",
            width,
            line_count,
            widget,
        );
    }

    #[test]
    fn snapshot_journal_item_clips_without_relayout_when_height_is_short() {
        let user = "alice".to_string();
        let updated_on = local_datetime("2026-01-15T00:00:00+09:00");
        let details = vec![assigned_to_detail(None, Some("bob"))];
        let notes = "first paragraph\n\nsecond paragraph with wrapping words".to_string();
        let width = 24;

        let mut state = JournalItemWidgetState::new();
        state.update(width, &user, Some(&updated_on), &notes);

        let journal = create_journal(user, updated_on, &notes);
        let view = view_of(&journal, "");
        let widget = JournalItemWidget::new(view, details, &state, true);

        render_snapshot("journal_item_clipped_height", width, 5, widget);
    }

    #[test]
    fn snapshot_state_marker_uploading() {
        let user = "alice".to_string();
        let updated_on = local_datetime("2026-01-15T00:00:00+09:00");
        let details = vec![assigned_to_detail(None, Some("bob"))];
        let notes = "uploading notes for the state marker snapshot".to_string();
        let width = 24;

        let mut state = JournalItemWidgetState::new();
        state.update(width, &user, Some(&updated_on), &notes);

        let journal = create_journal(user, updated_on, &notes);
        let view = view_of(&journal, "(uploading)");
        let widget = JournalItemWidget::new(view, details, &state, true);
        let line_count = widget.line_count(width);

        render_snapshot(
            "journal_item_state_marker_uploading",
            width,
            line_count,
            widget,
        );
    }

    #[test]
    fn snapshot_journal_item_empty_notes_renders_placeholder() {
        let user = "alice".to_string();
        let updated_on = local_datetime("2026-01-15T00:00:00+09:00");
        let details = vec![assigned_to_detail(None, Some("bob"))];
        let notes = "".to_string();
        let width = 24;

        let mut state = JournalItemWidgetState::new();
        state.update(width, &user, Some(&updated_on), &notes);

        let journal = create_journal(user, updated_on, &notes);
        let view = view_of(&journal, "");
        let widget = JournalItemWidget::new(view, details, &state, true);
        let line_count = widget.line_count(width);

        render_snapshot(
            "journal_item_empty_notes_placeholder",
            width,
            line_count,
            widget,
        );
    }

    #[test]
    fn snapshot_journal_item_renders_placeholder_when_updated_on_is_none() {
        let user = "alice".to_string();
        let details = vec![assigned_to_detail(None, Some("bob"))];
        let notes = "first paragraph\n\nsecond paragraph with wrapping words".to_string();
        let width = 24;

        let mut state = JournalItemWidgetState::new();
        state.update(width, &user, None, &notes);

        let view = RemoteJournalItemView {
            user: &user,
            updated_on: None,
            state_marker: String::new(),
        };
        let widget = JournalItemWidget::new(view, details, &state, true);
        let line_count = widget.line_count(width);

        render_snapshot(
            "journal_item_updated_on_none_placeholder",
            width,
            line_count,
            widget,
        );
    }
}
