use ratatui::layout::Position;

use crate::entities::CustomFieldFormat;
use crate::i18n::tr;
use crate::platform::input::InputEvent;
use crate::stores::{RemoteJournalState, RemoteJournalView, Store};
use crate::vos::{
    EntityIdValue, IssueId, JournalDetail, JournalDetailAttr, JournalDetailCustomField, JournalId,
};

use super::focus_state;
pub use super::focus_state::FocusEvent;
use super::focus_state::FocusState;
use super::widget::RemoteJournalItemView;
use super::widget::{ResolvedJournalDetail, display_notes, state_marker};
use super::{JournalItemWidget, JournalItemWidgetState};
use crate::components::issue::detail::custom_field_display::{
    custom_field_name, format_custom_value_item,
};
use crate::components::issue::detail::markdown_view::MarkdownImages;

fn none_display() -> String {
    tr!("value-none")
}

fn unknown_display() -> String {
    tr!("value-unknown")
}

fn resolve_journal_details(details: &[JournalDetail], store: &Store) -> Vec<ResolvedJournalDetail> {
    details
        .iter()
        .map(|detail| match detail {
            JournalDetail::Attr(attr) => resolve_attr(attr, store),
            JournalDetail::Attachment(attachment) => {
                ResolvedJournalDetail::Attachment(attachment.change.clone())
            }
            JournalDetail::CustomField(field) => resolve_custom_field(field, store),
        })
        .collect()
}

/// `multiple`のフィールドは、Redmineが値1つの追加・削除ごとに片側だけを持つdetailを作る。
fn resolve_custom_field(detail: &JournalDetailCustomField, store: &Store) -> ResolvedJournalDetail {
    let field_label = custom_field_name(store, detail.id);
    let definition = store.get_custom_field(detail.id);
    if definition.is_some_and(|field| field.format == CustomFieldFormat::Text) {
        return ResolvedJournalDetail::Attr {
            field_label,
            old_display: tr!("value-changed"),
            new_display: tr!("value-changed"),
        };
    }
    let format = |raw: &Option<String>| {
        raw.as_deref()
            .and_then(|raw| format_custom_value_item(store, detail.id, raw))
    };
    let multiple = definition.is_some_and(|field| field.multiple);
    match (multiple, format(&detail.old), format(&detail.new)) {
        (true, None, Some(value)) => {
            ResolvedJournalDetail::CustomFieldValueAdded { field_label, value }
        }
        (true, Some(value), None) => {
            ResolvedJournalDetail::CustomFieldValueDeleted { field_label, value }
        }
        (_, old, new) => ResolvedJournalDetail::Attr {
            field_label,
            old_display: old.unwrap_or_else(none_display),
            new_display: new.unwrap_or_else(none_display),
        },
    }
}

fn resolve_attr(attr: &JournalDetailAttr, store: &Store) -> ResolvedJournalDetail {
    let (field_label, old_display, new_display) = match attr {
        JournalDetailAttr::StatusId { old, new } => (
            tr!("property-status"),
            store
                .get_issue_status(*old)
                .map_or(unknown_display(), |v| v.name.clone()),
            store
                .get_issue_status(*new)
                .map_or(unknown_display(), |v| v.name.clone()),
        ),
        JournalDetailAttr::TrackerId { old, new } => (
            tr!("property-tracker"),
            store
                .get_tracker(*old)
                .map_or(unknown_display(), |v| v.name.clone()),
            store
                .get_tracker(*new)
                .map_or(unknown_display(), |v| v.name.clone()),
        ),
        JournalDetailAttr::ProjectId { old, new } => (
            tr!("property-project"),
            store
                .get_project(*old)
                .map_or(unknown_display(), |v| v.name.clone()),
            store
                .get_project(*new)
                .map_or(unknown_display(), |v| v.name.clone()),
        ),
        JournalDetailAttr::Subject { old, new } => {
            (tr!("property-subject"), old.clone(), new.clone())
        }
        JournalDetailAttr::Description => (
            tr!("property-description"),
            tr!("value-changed"),
            tr!("value-changed"),
        ),
        JournalDetailAttr::CategoryId { old, new } => (
            tr!("property-category"),
            resolve_optional(*old, |id| store.get_category(id).map(|v| v.name.clone())),
            resolve_optional(*new, |id| store.get_category(id).map(|v| v.name.clone())),
        ),
        JournalDetailAttr::AssignedToId { old, new } => (
            tr!("property-assignee"),
            resolve_optional(*old, |id| store.get_user(id).map(|v| v.name.clone())),
            resolve_optional(*new, |id| store.get_user(id).map(|v| v.name.clone())),
        ),
        JournalDetailAttr::PriorityId { old, new } => (
            tr!("property-priority"),
            store
                .get_priority(*old)
                .map_or(unknown_display(), |v| v.name.clone()),
            store
                .get_priority(*new)
                .map_or(unknown_display(), |v| v.name.clone()),
        ),
        JournalDetailAttr::FixedVersionId { old, new } => (
            tr!("property-target-version"),
            resolve_optional(*old, |id| {
                store.get_target_version(id).map(|v| v.name.clone())
            }),
            resolve_optional(*new, |id| {
                store.get_target_version(id).map(|v| v.name.clone())
            }),
        ),
        JournalDetailAttr::AuthorId { old, new } => (
            tr!("property-author"),
            store
                .get_user(*old)
                .map_or(unknown_display(), |v| v.name.clone()),
            store
                .get_user(*new)
                .map_or(unknown_display(), |v| v.name.clone()),
        ),
        JournalDetailAttr::StartDate { old, new } => (
            tr!("property-start-date"),
            format_date(*old),
            format_date(*new),
        ),
        JournalDetailAttr::DueDate { old, new } => (
            tr!("property-due-date"),
            format_date(*old),
            format_date(*new),
        ),
        JournalDetailAttr::DoneRatio { old, new } => (
            tr!("property-done-ratio"),
            format!("{}%", old),
            format!("{}%", new),
        ),
        JournalDetailAttr::EstimatedHours { old, new } => (
            tr!("property-estimated-hours"),
            old.map_or(none_display(), |v| format!("{}h", v)),
            new.map_or(none_display(), |v| format!("{}h", v)),
        ),
        JournalDetailAttr::ParentId { old, new } => (
            tr!("property-parent-issue"),
            resolve_optional(*old, |id| Some(resolve_issue_label(id, store))),
            resolve_optional(*new, |id| Some(resolve_issue_label(id, store))),
        ),
        JournalDetailAttr::ChildId { old, new } => (
            tr!("property-child-issues"),
            resolve_optional(*old, |id| Some(resolve_issue_label(id, store))),
            resolve_optional(*new, |id| Some(resolve_issue_label(id, store))),
        ),
        JournalDetailAttr::IsPrivate { old, new } => (
            tr!("property-private"),
            format_bool(*old),
            format_bool(*new),
        ),
    };
    ResolvedJournalDetail::Attr {
        field_label,
        old_display,
        new_display,
    }
}

fn resolve_optional<Id: EntityIdValue>(
    id: Option<Id>,
    lookup: impl FnOnce(Id) -> Option<String>,
) -> String {
    id.and_then(lookup).unwrap_or_else(none_display)
}

fn resolve_issue_label(id: crate::vos::IssueId, store: &Store) -> String {
    if store.try_get_issue_state(id).is_none() {
        return format!("#{}", id);
    }
    let (issue, _) = store.get_issue(id);
    format!("#{} {}", id, issue.subject())
}

fn format_date(date: Option<chrono::DateTime<chrono::Local>>) -> String {
    date.map_or_else(none_display, |d| d.format("%Y/%m/%d").to_string())
}

fn format_bool(b: bool) -> String {
    tr!(if b { "value-yes" } else { "value-no" })
}

pub enum EventProcessResult {
    CursorLeavedFromBelow { x: u16 },
    CursorLeavedFromAbove { x: u16 },
    EditRequested { id: JournalId, notes: String },
    SaveRequested { id: JournalId },
    DeleteRequested { id: JournalId },
    Handled,
}

pub struct JournalsListItemComponent {
    pub id: u32,
    issue_id: IssueId,
    notes: String,
    state: RemoteJournalState,
    detail_count: usize,
    comment_line_count: u16,
    focus_state: FocusState,
    widget_state: JournalItemWidgetState,
}

impl JournalsListItemComponent {
    pub fn new(issue_id: IssueId, journal_id: JournalId) -> Self {
        Self {
            id: journal_id.get(),
            issue_id,
            notes: String::new(),
            state: RemoteJournalState::Synced,
            detail_count: 0,
            comment_line_count: 0,
            focus_state: FocusState::new(),
            widget_state: JournalItemWidgetState::new(),
        }
    }

    /// 保存対象がない状態、または保存や削除の処理中の入力として保存キーを消費するかを返す。
    fn save_key_is_no_op(&self) -> bool {
        matches!(
            self.state,
            RemoteJournalState::Synced
                | RemoteJournalState::Uploading { .. }
                | RemoteJournalState::Conflicted { .. }
                | RemoteJournalState::Deleting
        )
    }

    pub fn process_event(&mut self, event: InputEvent) -> Option<EventProcessResult> {
        self.focus_state
            .process_event(event)
            .and_then(|result| match result {
                focus_state::EventProcessResult::CursorLeavedFromBelow { x } => {
                    Some(EventProcessResult::CursorLeavedFromBelow { x })
                }
                focus_state::EventProcessResult::CursorLeavedFromAbove { x } => {
                    Some(EventProcessResult::CursorLeavedFromAbove { x })
                }
                focus_state::EventProcessResult::Edit => Some(EventProcessResult::EditRequested {
                    id: JournalId::new(self.id),
                    notes: self.notes.clone(),
                }),
                // 見出しの行でなければ、割り当てのないキーと同じく処理しない
                focus_state::EventProcessResult::Toggle { row } => self
                    .widget_state
                    .toggle_at(row)
                    .then_some(EventProcessResult::Handled),
                focus_state::EventProcessResult::SaveRequested => {
                    Some(EventProcessResult::SaveRequested {
                        id: JournalId::new(self.id),
                    })
                }
                focus_state::EventProcessResult::Handled => Some(EventProcessResult::Handled),
                focus_state::EventProcessResult::DiscardRequested => {
                    Some(EventProcessResult::DeleteRequested {
                        id: JournalId::new(self.id),
                    })
                }
            })
    }

    pub fn focus_event(&mut self, event: FocusEvent) {
        self.focus_state.focus_event(event);
    }

    #[cfg(test)]
    pub fn update(&mut self, entry: &RemoteJournalView<'_>, width: u16) {
        self.update_with_images(entry, width, &MarkdownImages::none());
    }

    pub fn update_with_images(
        &mut self,
        entry: &RemoteJournalView<'_>,
        width: u16,
        images: &MarkdownImages,
    ) {
        let journal = entry.journal;
        let notes = display_notes(&journal.notes, entry.state).to_owned();
        self.notes = notes;
        self.state = entry.state.clone();
        self.detail_count = journal.details.len();
        self.widget_state
            .update_with_images(width, &self.notes, images);
        self.comment_line_count = self.widget_state.comment_line_count();
        self.focus_state.update(
            width,
            self.detail_count,
            self.comment_line_count,
            self.save_key_is_no_op(),
        );
    }

    pub fn create_widget<'a>(&'a self, store: &'a Store) -> JournalItemWidget<'a> {
        let entry = store.get_remote_journal(self.issue_id, JournalId::new(self.id));
        let view = RemoteJournalItemView {
            user: &entry.journal.user,
            updated_on: entry.journal.updated_on.as_ref(),
            state_marker: state_marker(entry.state),
        };
        JournalItemWidget::new(
            view,
            resolve_journal_details(&entry.journal.details, store),
            &self.widget_state,
            self.focus_state.is_focused(),
        )
    }

    pub fn line_count(&self, _: u16) -> u16 {
        u16::try_from(self.detail_count)
            .unwrap_or(u16::MAX)
            .saturating_add(self.comment_line_count)
            .saturating_add(1 + 1 + 1 + 1)
    }

    pub fn get_cursor_position(&self) -> Position {
        self.focus_state.get_cursor_position()
    }
}

#[cfg(test)]
mod tests {
    use crate::platform::input::{InputEvent, KeyCode, KeyEvent, KeyModifiers};

    use super::*;
    use crate::{
        entities::CustomField,
        entities::Journal,
        stores::{Action, JournalAction, RemoteJournalView, Store},
        test_support::{local_datetime, render_snapshot, sync_sample_masters},
        vos::{
            CustomFieldId, IssueId, IssueStatusId, JournalDetail, JournalDetailAttr,
            JournalDetailCustomField, JournalId, UserId,
        },
    };

    const WIDE_WIDTH: u16 = 32;
    const NARROW_WIDTH: u16 = 18;
    /// headerの末尾に付く状態の表示が切れない幅。
    const HEADER_WIDTH: u16 = 40;

    fn key_event(code: KeyCode) -> InputEvent {
        InputEvent::Key(KeyEvent::new(code, KeyModifiers::none()))
    }

    fn ctrl_s_event() -> InputEvent {
        InputEvent::Key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::control()))
    }

    fn make_edited<'s>(store: &'s mut Store, journal: &Journal) -> RemoteJournalView<'s> {
        store.consume_action(Action::Journal(JournalAction::EditRemoteNotes {
            issue_id: journal.issue_id,
            journal_id: journal.id,
            notes: "edited notes".to_string(),
        }));
        store.get_remote_journal(journal.issue_id, journal.id)
    }

    fn make_uploading<'s>(store: &'s mut Store, journal: &Journal) -> RemoteJournalView<'s> {
        store.consume_action(Action::Journal(JournalAction::EditRemoteNotes {
            issue_id: journal.issue_id,
            journal_id: journal.id,
            notes: "edited notes".to_string(),
        }));
        store.consume_action(Action::Journal(JournalAction::StartRemoteUpload {
            issue_id: journal.issue_id,
            journal_id: journal.id,
        }));
        store.get_remote_journal(journal.issue_id, journal.id)
    }

    fn start_deletion<'s>(store: &'s mut Store, journal: &Journal) -> RemoteJournalView<'s> {
        store.consume_action(Action::Journal(JournalAction::StartRemoteDeletion {
            issue_id: journal.issue_id,
            journal_id: journal.id,
        }));
        store.get_remote_journal(journal.issue_id, journal.id)
    }

    fn fixture_store() -> Store {
        fixture_store_with_journals(vec![])
    }

    /// マスターデータと、指定したJournalを持つIssue 1を登録したStore。
    fn fixture_store_with_journals(journals: Vec<Journal>) -> Store {
        let mut store = Store::new();
        sync_sample_masters(&mut store);
        let mut issue =
            crate::test_support::sample_issue_aggregate(1, "issue", 1.into(), None, None, None, 0);
        issue.journals = journals;
        crate::test_support::load_issue(&mut store, issue);
        store
    }

    fn create_journal(id: u32, details: Vec<JournalDetail>, notes: impl Into<String>) -> Journal {
        Journal {
            id: JournalId::new(id),
            issue_id: IssueId::new(1),
            user: "alice".to_string(),
            updated_on: Some(local_datetime("2026-01-15T00:00:00+09:00")),
            details,
            notes: notes.into(),
        }
    }

    fn assigned_to_detail(old: Option<u32>, new: Option<u32>) -> JournalDetail {
        JournalDetail::Attr(JournalDetailAttr::AssignedToId {
            old: old.map(UserId::new),
            new: new.map(UserId::new),
        })
    }

    fn status_detail(old: u32, new: u32) -> JournalDetail {
        JournalDetail::Attr(JournalDetailAttr::StatusId {
            old: IssueStatusId::new(old),
            new: IssueStatusId::new(new),
        })
    }

    fn details() -> Vec<JournalDetail> {
        vec![status_detail(1, 2), assigned_to_detail(None, Some(1001))]
    }

    fn one_detail() -> Vec<JournalDetail> {
        vec![assigned_to_detail(None, Some(1001))]
    }

    fn notes() -> &'static str {
        "first paragraph\n\nsecond paragraph with wrapping words"
    }

    fn updated_notes() -> &'static str {
        "updated notes with enough text to wrap onto a different set of rendered lines"
    }

    fn register_journal<'s>(store: &'s mut Store, journal: &Journal) -> RemoteJournalView<'s> {
        *store = fixture_store_with_journals(vec![journal.clone()]);
        store.get_remote_journal(journal.issue_id, journal.id)
    }

    fn component_with_update(
        store: &mut Store,
        journal: &Journal,
        width: u16,
    ) -> JournalsListItemComponent {
        let mut component = JournalsListItemComponent::new(journal.issue_id, journal.id);
        let entry = register_journal(store, journal);
        component.update(&entry, width);
        component
    }

    fn assert_layout_contract(
        component: &JournalsListItemComponent,
        width: u16,
        line_count: u16,
        cursor: Position,
    ) {
        assert_eq!(component.line_count(width), line_count);
        assert_eq!(component.get_cursor_position(), cursor);
    }

    #[test]
    fn update_initial_state_is_unfocused_and_rendered() {
        let mut store = fixture_store();
        let journal = create_journal(1, details(), notes());
        let mut component = JournalsListItemComponent::new(journal.issue_id, journal.id);

        component.update(&register_journal(&mut store, &journal), WIDE_WIDTH);

        assert_layout_contract(&component, WIDE_WIDTH, 10, Position::new(0, 0));
        render_snapshot(
            "journals_list_item_component_initial_unfocused",
            WIDE_WIDTH,
            component.line_count(WIDE_WIDTH),
            component.create_widget(&store),
        );
    }

    #[test]
    fn snapshot_state_marker_edited_after_edit_remote_notes() {
        let mut store = fixture_store();
        let journal = create_journal(1, one_detail(), notes());
        let mut component = component_with_update(&mut store, &journal, WIDE_WIDTH);
        store.consume_action(Action::Journal(JournalAction::EditRemoteNotes {
            issue_id: journal.issue_id,
            journal_id: journal.id,
            notes: "edited notes for the marker snapshot".to_string(),
        }));

        component.update(
            &store.get_remote_journal(journal.issue_id, journal.id),
            WIDE_WIDTH,
        );

        render_snapshot(
            "journals_list_item_component_state_marker_edited",
            WIDE_WIDTH,
            component.line_count(WIDE_WIDTH),
            component.create_widget(&store),
        );
    }

    #[test]
    fn snapshot_deleting_journal_shows_the_marker_and_its_notes() {
        let mut store = fixture_store();
        let journal = create_journal(1, one_detail(), notes());
        let mut component = component_with_update(&mut store, &journal, HEADER_WIDTH);

        component.update(&start_deletion(&mut store, &journal), HEADER_WIDTH);

        render_snapshot(
            "journals_list_item_component_deleting",
            HEADER_WIDTH,
            component.line_count(HEADER_WIDTH),
            component.create_widget(&store),
        );
    }

    #[test]
    fn update_changed_notes_updates_line_count_and_widget() {
        let mut store = fixture_store();
        let initial_journal = create_journal(1, one_detail(), notes());
        let mut component = component_with_update(&mut store, &initial_journal, WIDE_WIDTH);
        let updated_journal = create_journal(1, one_detail(), updated_notes());

        component.update(&register_journal(&mut store, &updated_journal), WIDE_WIDTH);

        assert_layout_contract(&component, WIDE_WIDTH, 8, Position::new(0, 0));
        render_snapshot(
            "journals_list_item_component_update_changed_notes",
            WIDE_WIDTH,
            component.line_count(WIDE_WIDTH),
            component.create_widget(&store),
        );
    }

    #[test]
    fn focus_event_updates_cursor_and_widget_focus() {
        let mut store = fixture_store();
        let journal = create_journal(1, details(), notes());
        let mut component = component_with_update(&mut store, &journal, WIDE_WIDTH);

        component.focus_event(FocusEvent::CursorEnteredFromAbove { x: 6 });

        assert_layout_contract(&component, WIDE_WIDTH, 10, Position::new(2, 2));
        render_snapshot(
            "journals_list_item_component_focus_from_above_to_detail",
            WIDE_WIDTH,
            component.line_count(WIDE_WIDTH),
            component.create_widget(&store),
        );
    }

    const COLLAPSE_NOTES: &str = "{{collapse(More)\nhidden\n}}";

    #[test]
    fn process_event_enter_on_notes_summary_row_opens_the_collapse() {
        let mut store = fixture_store();
        let journal = create_journal(1, vec![], COLLAPSE_NOTES);
        let mut component = component_with_update(&mut store, &journal, WIDE_WIDTH);
        component.focus_event(FocusEvent::CursorEnteredFromAbove { x: 0 });

        let result = component.process_event(key_event(KeyCode::Enter));
        component.update(
            &store.get_remote_journal(journal.issue_id, journal.id),
            WIDE_WIDTH,
        );

        assert!(matches!(result, Some(EventProcessResult::Handled)));
        // 1(header) + 1(空行) + 1(空行) + 3(見出し・空行・中身) + 1(末尾の余白)
        assert_layout_contract(&component, WIDE_WIDTH, 7, Position::new(2, 3));
        render_snapshot(
            "journals_list_item_component_enter_opens_collapse",
            WIDE_WIDTH,
            component.line_count(WIDE_WIDTH),
            component.create_widget(&store),
        );
    }

    #[test]
    fn process_event_enter_on_notes_non_summary_row_is_not_handled() {
        let mut store = fixture_store();
        let journal = create_journal(1, vec![], "plain notes");
        let mut component = component_with_update(&mut store, &journal, WIDE_WIDTH);
        component.focus_event(FocusEvent::CursorEnteredFromAbove { x: 0 });

        let result = component.process_event(key_event(KeyCode::Enter));

        assert!(result.is_none());
    }

    #[test]
    fn unfocused_removes_widget_focus() {
        let mut store = fixture_store();
        let journal = create_journal(1, details(), notes());
        let mut component = component_with_update(&mut store, &journal, WIDE_WIDTH);
        component.focus_event(FocusEvent::CursorEnteredFromAbove { x: 6 });

        component.focus_event(FocusEvent::Unfocused);

        assert_layout_contract(&component, WIDE_WIDTH, 10, Position::new(0, 0));
        render_snapshot(
            "journals_list_item_component_unfocused",
            WIDE_WIDTH,
            component.line_count(WIDE_WIDTH),
            component.create_widget(&store),
        );
    }

    #[test]
    fn process_event_delegates_to_focus_state() {
        let mut store = fixture_store();
        let journal = create_journal(1, details(), notes());
        let mut component = component_with_update(&mut store, &journal, WIDE_WIDTH);
        component.focus_event(FocusEvent::CursorEnteredFromAbove { x: 0 });

        let result = component.process_event(key_event(KeyCode::Char('j')));

        assert!(matches!(result, Some(EventProcessResult::Handled)));
        assert_layout_contract(&component, WIDE_WIDTH, 10, Position::new(2, 3));
    }

    #[test]
    fn process_event_e_on_notes_position_returns_edit_requested_with_current_notes() {
        let mut store = fixture_store();
        let journal = create_journal(1, one_detail(), notes());
        let mut component = component_with_update(&mut store, &journal, WIDE_WIDTH);
        component.focus_event(FocusEvent::CursorEnteredFromBelow { x: 0 });

        let result = component.process_event(key_event(KeyCode::Char('e')));

        match result {
            Some(EventProcessResult::EditRequested {
                id,
                notes: edit_notes,
            }) => {
                assert_eq!(id, JournalId::new(1));
                assert_eq!(edit_notes, notes());
            }
            _ => panic!("expected edit request"),
        }
    }

    #[test]
    fn update_passes_latest_width_and_comment_line_count_to_focus_state() {
        let mut store = fixture_store();
        let journal = create_journal(1, one_detail(), notes());
        let mut component = component_with_update(&mut store, &journal, WIDE_WIDTH);
        component.focus_event(FocusEvent::Focused {
            position: Position::new(31, 6),
        });

        component.update(
            &store.get_remote_journal(journal.issue_id, journal.id),
            NARROW_WIDTH,
        );

        assert_layout_contract(&component, NARROW_WIDTH, 10, Position::new(19, 6));
    }

    #[test]
    fn process_event_ctrl_s_on_edited_returns_save_requested() {
        let mut store = fixture_store();
        let journal = create_journal(1, one_detail(), notes());
        let mut component = component_with_update(&mut store, &journal, WIDE_WIDTH);
        component.update(&make_edited(&mut store, &journal), WIDE_WIDTH);
        component.focus_event(FocusEvent::CursorEnteredFromBelow { x: 0 });

        let result = component.process_event(ctrl_s_event());

        match result {
            Some(EventProcessResult::SaveRequested { id }) => {
                assert_eq!(id, JournalId::new(1));
            }
            _ => panic!("expected save request"),
        }
    }

    #[test]
    fn process_event_ctrl_s_on_synced_returns_handled() {
        let mut store = fixture_store();
        let journal = create_journal(1, one_detail(), notes());
        let mut component = component_with_update(&mut store, &journal, WIDE_WIDTH);
        component.focus_event(FocusEvent::CursorEnteredFromBelow { x: 0 });

        let result = component.process_event(ctrl_s_event());

        assert!(matches!(result, Some(EventProcessResult::Handled)));
    }

    #[test]
    fn process_event_ctrl_s_on_uploading_returns_handled() {
        let mut store = fixture_store();
        let journal = create_journal(1, one_detail(), notes());
        let mut component = component_with_update(&mut store, &journal, WIDE_WIDTH);
        component.update(&make_uploading(&mut store, &journal), WIDE_WIDTH);
        component.focus_event(FocusEvent::CursorEnteredFromBelow { x: 0 });

        let result = component.process_event(ctrl_s_event());

        assert!(matches!(result, Some(EventProcessResult::Handled)));
    }

    #[test]
    fn process_event_ctrl_s_on_deleting_returns_handled() {
        let mut store = fixture_store();
        let journal = create_journal(1, one_detail(), notes());
        let mut component = component_with_update(&mut store, &journal, WIDE_WIDTH);
        component.update(&start_deletion(&mut store, &journal), WIDE_WIDTH);
        component.focus_event(FocusEvent::CursorEnteredFromBelow { x: 0 });

        let result = component.process_event(ctrl_s_event());

        assert!(matches!(result, Some(EventProcessResult::Handled)));
    }

    #[test]
    fn d_on_a_detail_row_and_a_notes_row_requests_deletion_with_the_journal_id() {
        let mut store = fixture_store();
        let journal = create_journal(1, one_detail(), notes());
        let mut component = component_with_update(&mut store, &journal, WIDE_WIDTH);

        for (row, focus_event) in [
            ("detail", FocusEvent::CursorEnteredFromAbove { x: 0 }),
            ("notes", FocusEvent::CursorEnteredFromBelow { x: 0 }),
        ] {
            component.focus_event(focus_event);

            let result = component.process_event(key_event(KeyCode::Char('d')));

            assert!(
                matches!(
                    result,
                    Some(EventProcessResult::DeleteRequested { id }) if id == JournalId::new(1)
                ),
                "{row}"
            );
        }
    }

    #[test]
    fn resolve_journal_details_status_falls_back_to_unknown_for_missing_ids() {
        let mut store = fixture_store();
        let journal = create_journal(1, vec![status_detail(1, 99), status_detail(99, 2)], notes());
        register_journal(&mut store, &journal);

        let details = resolve_journal_details(&journal.details, &store);

        let [
            ResolvedJournalDetail::Attr {
                field_label: first_label,
                old_display: first_old,
                new_display: first_new,
            },
            ResolvedJournalDetail::Attr {
                field_label: second_label,
                old_display: second_old,
                new_display: second_new,
            },
        ] = details.as_slice()
        else {
            panic!("status details were not resolved as attributes");
        };
        assert_eq!(*first_label, "Status");
        assert_eq!(
            *first_old,
            store
                .get_issue_status(IssueStatusId::new(1))
                .unwrap()
                .name
                .clone()
        );
        assert_eq!(first_new, "(unknown)");

        assert_eq!(*second_label, "Status");
        assert_eq!(second_old, "(unknown)");
        assert_eq!(
            *second_new,
            store
                .get_issue_status(IssueStatusId::new(2))
                .unwrap()
                .name
                .clone()
        );
    }

    #[test]
    fn update_passes_latest_property_count_to_focus_state() {
        let mut store = fixture_store();
        let initial_journal = create_journal(1, details(), notes());
        let mut component = component_with_update(&mut store, &initial_journal, WIDE_WIDTH);
        component.focus_event(FocusEvent::Focused {
            position: Position::new(0, 3),
        });
        let updated_journal = create_journal(1, one_detail(), notes());

        component.update(&register_journal(&mut store, &updated_journal), WIDE_WIDTH);

        assert_layout_contract(&component, WIDE_WIDTH, 9, Position::new(2, 2));
    }

    const SEVERITY: u32 = 3;
    const LABELS: u32 = 4;
    const MEMO: u32 = 5;

    fn custom_field(id: u32, name: &str, multiple: bool) -> CustomField {
        custom_field_with_format(id, name, CustomFieldFormat::List, multiple)
    }

    fn custom_field_with_format(
        id: u32,
        name: &str,
        format: CustomFieldFormat,
        multiple: bool,
    ) -> CustomField {
        CustomField {
            id: CustomFieldId::new(id),
            name: name.to_string(),
            format,
            multiple,
            is_required: false,
            possible_values: vec![],
        }
    }

    fn store_with_custom_fields() -> Store {
        let mut store = fixture_store();
        store.consume_action(Action::SyncCustomFields {
            custom_fields: vec![
                custom_field(SEVERITY, "Severity", false),
                custom_field(LABELS, "Labels", true),
                custom_field_with_format(MEMO, "Memo", CustomFieldFormat::Text, false),
            ],
        });
        store
    }

    fn resolve_custom_field_detail(
        id: u32,
        old: Option<&str>,
        new: Option<&str>,
    ) -> Vec<ResolvedJournalDetail> {
        let detail = JournalDetail::CustomField(JournalDetailCustomField {
            id: CustomFieldId::new(id),
            old: old.map(str::to_string),
            new: new.map(str::to_string),
        });
        resolve_journal_details(&[detail], &store_with_custom_fields())
    }

    fn changed(field_label: &str, old: &str, new: &str) -> ResolvedJournalDetail {
        ResolvedJournalDetail::Attr {
            field_label: field_label.to_string(),
            old_display: old.to_string(),
            new_display: new.to_string(),
        }
    }

    #[test]
    fn single_custom_field_change_is_resolved_as_a_change() {
        assert_eq!(
            resolve_custom_field_detail(SEVERITY, Some("Medium"), Some("High")),
            vec![changed("Severity", "Medium", "High")]
        );
    }

    #[test]
    fn single_custom_field_without_old_value_shows_none() {
        assert_eq!(
            resolve_custom_field_detail(SEVERITY, None, Some("High")),
            vec![changed("Severity", "(none)", "High")]
        );
    }

    #[test]
    fn multiple_custom_field_with_only_new_value_is_resolved_as_added() {
        assert_eq!(
            resolve_custom_field_detail(LABELS, None, Some("api")),
            vec![ResolvedJournalDetail::CustomFieldValueAdded {
                field_label: "Labels".to_string(),
                value: "api".to_string(),
            }]
        );
    }

    #[test]
    fn multiple_custom_field_with_only_old_value_is_resolved_as_deleted() {
        assert_eq!(
            resolve_custom_field_detail(LABELS, Some("docs"), None),
            vec![ResolvedJournalDetail::CustomFieldValueDeleted {
                field_label: "Labels".to_string(),
                value: "docs".to_string(),
            }]
        );
    }

    #[test]
    fn multiple_custom_field_with_both_values_is_resolved_as_a_change() {
        assert_eq!(
            resolve_custom_field_detail(LABELS, Some("docs"), Some("api")),
            vec![changed("Labels", "docs", "api")]
        );
    }

    #[test]
    fn undefined_custom_field_is_resolved_as_a_change_named_by_id() {
        assert_eq!(
            resolve_custom_field_detail(99, None, Some("api")),
            vec![changed("#99", "(none)", "api")]
        );
    }

    #[test]
    fn text_custom_field_change_hides_both_values() {
        assert_eq!(
            resolve_custom_field_detail(
                MEMO,
                Some("first line\nsecond line"),
                Some("first line\nthird line")
            ),
            vec![changed("Memo", "(changed)", "(changed)")]
        );
    }
}
