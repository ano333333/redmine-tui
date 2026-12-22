use ratatui::layout::Position;

use crate::platform::input::{InputEvent, KeyCode};
use crate::stores::{DeletedJournalEntry, LocalJournalEntry, RemoteJournalView, Store};
use crate::vos::{EntityIdValue, IssueId, JournalId};

use super::deleted_journal_item::DeletedJournalItemComponent;
use super::deleted_journal_item::EventProcessResult as DeletedEventProcessResult;
use super::journals_list_item::EventProcessResult as ChildEventProcessResult;
use super::journals_list_item::FocusEvent as ChildFocusEvent;
use super::journals_list_item::JournalsListItemComponent;
use super::local_journal_item::EventProcessResult as LocalEventProcessResult;
use super::local_journal_item::LocalJournalItemComponent;
use super::widget::JournalsListWidget;
use crate::components::issue::detail::markdown_view::MarkdownImages;
use crate::widgets::gutter::GUTTER_WIDTH;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
/// RemoteとLocalを同じ一覧でfocusするための、component内だけで使うidentity。
/// Local Journalにdomain IDを発行する代わりには使用しない。
enum JournalItemIdentity {
    Remote(JournalId),
    /// 退避したJournalの元ID。
    Deleted(JournalId),
    Local,
}

pub enum FocusEvent {
    Unfocused,
    CursorEnteredFromAbove,
}

pub enum EventProcessResult {
    CursorLeavedFromBelow,
    CursorLeavedFromAbove,
    EditRequested {
        id: JournalId,
        notes: String,
    },
    EditLocalJournalRequested {
        notes: String,
    },
    CreateLocalJournalRequested,
    SaveLocalJournalRequested,
    DiscardLocalJournalRequested,
    EditDeletedJournalRequested {
        original_id: JournalId,
        notes: String,
    },
    SaveDeletedJournalRequested {
        original_id: JournalId,
    },
    DiscardDeletedJournalRequested {
        original_id: JournalId,
    },
    SaveRequested {
        id: JournalId,
    },
    DeleteRequested {
        id: JournalId,
    },
    Handled,
}

pub struct JournalsListComponent {
    issue_id: IssueId,
    focused_item: Option<JournalItemIdentity>,
    create_button_focused: bool,
    items: Vec<JournalsListItemComponent>,
    deleted_items: Vec<DeletedJournalItemComponent>,
    local_item: Option<LocalJournalItemComponent>,
    width: u16,
}

impl JournalsListComponent {
    pub fn new(issue_id: IssueId) -> Self {
        Self {
            issue_id,
            focused_item: None,
            create_button_focused: false,
            items: vec![],
            deleted_items: vec![],
            local_item: None,
            width: 0,
        }
    }

    pub fn process_event(&mut self, event: InputEvent) -> Option<EventProcessResult> {
        if self.create_button_focused {
            let InputEvent::Key(key) = event;
            return match key.code {
                KeyCode::Enter if self.local_item.is_none() => {
                    Some(EventProcessResult::CreateLocalJournalRequested)
                }
                // Local Journalがある間は作成ボタンが無効なので、押下を消費するだけにする
                KeyCode::Enter => Some(EventProcessResult::Handled),
                KeyCode::Char('k') => {
                    let Some(item) = self
                        .item_count()
                        .checked_sub(1)
                        .and_then(|index| self.item_identity_at(index))
                    else {
                        return Some(EventProcessResult::CursorLeavedFromAbove);
                    };
                    self.create_button_focused = false;
                    self.focused_item = Some(item);
                    self.focus_item(item, ChildFocusEvent::CursorEnteredFromBelow { x: 0 });
                    Some(EventProcessResult::Handled)
                }
                KeyCode::Char('j') => Some(EventProcessResult::CursorLeavedFromBelow),
                _ => None,
            };
        }
        let focused_item = self.focused_item?;
        let result = match focused_item {
            JournalItemIdentity::Remote(id) => self
                .items
                .iter_mut()
                .find(|component| component.id == id.get())?
                .process_event(event)?,
            JournalItemIdentity::Deleted(original_id) => match self
                .deleted_items
                .iter_mut()
                .find(|component| component.original_id == original_id)?
                .process_event(event)?
            {
                DeletedEventProcessResult::CursorLeavedFromBelow { x } => {
                    ChildEventProcessResult::CursorLeavedFromBelow { x }
                }
                DeletedEventProcessResult::CursorLeavedFromAbove { x } => {
                    ChildEventProcessResult::CursorLeavedFromAbove { x }
                }
                DeletedEventProcessResult::EditRequested { notes } => {
                    return Some(EventProcessResult::EditDeletedJournalRequested {
                        original_id,
                        notes,
                    });
                }
                DeletedEventProcessResult::SaveRequested => {
                    return Some(EventProcessResult::SaveDeletedJournalRequested { original_id });
                }
                DeletedEventProcessResult::DiscardRequested => {
                    return Some(EventProcessResult::DiscardDeletedJournalRequested {
                        original_id,
                    });
                }
                DeletedEventProcessResult::Handled => return Some(EventProcessResult::Handled),
            },
            JournalItemIdentity::Local => match self.local_item.as_mut()?.process_event(event)? {
                LocalEventProcessResult::CursorLeavedFromBelow { x } => {
                    ChildEventProcessResult::CursorLeavedFromBelow { x }
                }
                LocalEventProcessResult::CursorLeavedFromAbove { x } => {
                    ChildEventProcessResult::CursorLeavedFromAbove { x }
                }
                LocalEventProcessResult::EditRequested { notes } => {
                    return Some(EventProcessResult::EditLocalJournalRequested { notes });
                }
                LocalEventProcessResult::SaveRequested => {
                    return Some(EventProcessResult::SaveLocalJournalRequested);
                }
                LocalEventProcessResult::DiscardRequested => {
                    return Some(EventProcessResult::DiscardLocalJournalRequested);
                }
                LocalEventProcessResult::Handled => return Some(EventProcessResult::Handled),
            },
        };

        match result {
            ChildEventProcessResult::CursorLeavedFromBelow { x } => {
                let focused_index = self.item_index(focused_item)?;
                if let Some(next_item) = self.item_identity_at(focused_index + 1) {
                    self.unfocus_item(focused_item);
                    self.focused_item = Some(next_item);
                    self.focus_item(next_item, ChildFocusEvent::CursorEnteredFromAbove { x });
                    Some(EventProcessResult::Handled)
                } else {
                    self.unfocus_item(focused_item);
                    self.focused_item = None;
                    self.create_button_focused = true;
                    Some(EventProcessResult::Handled)
                }
            }
            ChildEventProcessResult::CursorLeavedFromAbove { x } => {
                let focused_index = self.item_index(focused_item)?;
                if focused_index > 0 {
                    let previous_item = self.item_identity_at(focused_index - 1)?;
                    self.unfocus_item(focused_item);
                    self.focused_item = Some(previous_item);
                    self.focus_item(previous_item, ChildFocusEvent::CursorEnteredFromBelow { x });
                    Some(EventProcessResult::Handled)
                } else {
                    Some(EventProcessResult::CursorLeavedFromAbove)
                }
            }
            ChildEventProcessResult::EditRequested { id, notes } => {
                Some(EventProcessResult::EditRequested { id, notes })
            }
            ChildEventProcessResult::SaveRequested { id } => {
                Some(EventProcessResult::SaveRequested { id })
            }
            ChildEventProcessResult::DeleteRequested { id } => {
                Some(EventProcessResult::DeleteRequested { id })
            }
            ChildEventProcessResult::Handled => Some(EventProcessResult::Handled),
        }
    }

    pub fn focus_event(&mut self, event: FocusEvent) {
        if let Some(old_item) = self.focused_item {
            self.unfocus_item(old_item);
        }
        self.focused_item = None;
        self.create_button_focused = false;

        match event {
            FocusEvent::Unfocused => {
                self.focused_item = None;
            }
            FocusEvent::CursorEnteredFromAbove => {
                let Some(item) = self.item_identity_at(0) else {
                    self.create_button_focused = true;
                    return;
                };
                self.focused_item = Some(item);
                self.focus_item(item, ChildFocusEvent::CursorEnteredFromAbove { x: 0 });
            }
        }
    }

    #[cfg(test)]
    pub fn update(
        &mut self,
        entries: &[RemoteJournalView<'_>],
        deleted_entries: &[DeletedJournalEntry],
        local_entry: Option<&LocalJournalEntry>,
        width: u16,
    ) -> Option<EventProcessResult> {
        self.update_with_images(
            entries,
            deleted_entries,
            local_entry,
            width,
            &MarkdownImages::none(),
        )
    }

    /// notesの単独の画像の段落は、`images`で読み込んだ画像を表示する。
    pub fn update_with_images(
        &mut self,
        entries: &[RemoteJournalView<'_>],
        deleted_entries: &[DeletedJournalEntry],
        local_entry: Option<&LocalJournalEntry>,
        width: u16,
        images: &MarkdownImages,
    ) -> Option<EventProcessResult> {
        self.width = width;
        // Store同期でfocus対象が消えた場合も、同じ表示位置または新しい末尾から操作を継続する。
        let focused_index = self.focused_item.and_then(|item| self.item_index(item));
        for (index, entry) in entries.iter().enumerate() {
            let journal_id = entry.journal.id;
            // 新しいJournalが末尾以外に追加することはないと考え、
            // journalがself.items[index]に来るまでself.itemsの要素を間引く
            while index < self.items.len() && journal_id.get() != self.items[index].id {
                self.items.remove(index);
            }
            if index >= self.items.len() {
                self.items
                    .push(JournalsListItemComponent::new(self.issue_id, journal_id));
            }
            self.items[index].update_with_images(entry, width, images);
        }

        self.items.truncate(entries.len());
        let mut previous_deleted_items = std::mem::take(&mut self.deleted_items);
        self.deleted_items = deleted_entries
            .iter()
            .map(|entry| {
                let mut component = previous_deleted_items
                    .iter()
                    .position(|component| component.original_id == entry.original_id)
                    .map(|index| previous_deleted_items.remove(index))
                    .unwrap_or_else(|| DeletedJournalItemComponent::new(entry.original_id));
                component.update_with_images(entry, width, images);
                component
            })
            .collect();
        self.local_item = local_entry.map(|entry| {
            let mut component = self
                .local_item
                .take()
                .unwrap_or_else(LocalJournalItemComponent::new);
            component.update_with_images(entry, width, images);
            component
        });
        if let Some(focused_item) = self.focused_item
            && self.item_index(focused_item).is_none()
        {
            self.unfocus_item(focused_item);
            self.focused_item = focused_index.and_then(|index| {
                self.item_identity_at(index.min(self.item_count().saturating_sub(1)))
            });
            if let Some(new_item) = self.focused_item {
                self.focus_item(
                    new_item,
                    ChildFocusEvent::Focused {
                        position: Position { x: 0, y: 0 },
                    },
                );
            } else {
                self.create_button_focused = true;
            }
        }
        None
    }

    pub fn create_widget<'a>(&'a self, store: &'a Store) -> JournalsListWidget<'a> {
        let mut widgets = self
            .items
            .iter()
            .map(|component| component.create_widget(store))
            .collect::<Vec<_>>();
        // 退避したJournalはRemote Journalの時系列から外れたため、Remote一覧の後に退避した順で置く。
        widgets.extend(self.deleted_items.iter().map(|component| {
            component.create_widget(
                self.focused_item == Some(JournalItemIdentity::Deleted(component.original_id)),
            )
        }));
        if let Some(local_item) = &self.local_item {
            // Local JournalはRemote Journalの時系列には属さないため、常にRemote一覧の末尾へ置く。
            widgets.push(
                local_item.create_widget(self.focused_item == Some(JournalItemIdentity::Local)),
            );
        }
        JournalsListWidget::new(
            widgets,
            self.create_button_focused,
            self.local_item.is_none(),
        )
    }

    fn items_line_count(&self, width: u16) -> u16 {
        let items = self
            .items
            .iter()
            .map(|component| component.line_count(width));
        let deleted_items = self
            .deleted_items
            .iter()
            .map(|component| component.line_count(width));
        let local_item = self.local_item.iter().map(|item| item.line_count(width));
        items
            .chain(deleted_items)
            .chain(local_item)
            .fold(0, u16::saturating_add)
    }

    pub fn get_cursor_position(&self, width: u16) -> Position {
        let Some(focused_item) = self.focused_item else {
            if self.create_button_focused {
                return Position::new(GUTTER_WIDTH, self.items_line_count(width));
            }
            return Position::new(0, 0);
        };
        let mut line_count = 0;
        for component in self.items.iter() {
            if focused_item == JournalItemIdentity::Remote(JournalId::new(component.id)) {
                let mut position = component.get_cursor_position();
                position.y = position.y.saturating_add(line_count);
                return position;
            }
            line_count = line_count.saturating_add(component.line_count(width));
        }
        for component in self.deleted_items.iter() {
            if focused_item == JournalItemIdentity::Deleted(component.original_id) {
                let mut position = component.get_cursor_position();
                position.y = position.y.saturating_add(line_count);
                return position;
            }
            line_count = line_count.saturating_add(component.line_count(width));
        }
        if focused_item == JournalItemIdentity::Local
            && let Some(local_item) = self.local_item.as_ref()
        {
            let mut position = local_item.get_cursor_position();
            position.y = position.y.saturating_add(line_count);
            return position;
        }
        Position::new(0, 0)
    }

    fn item_count(&self) -> usize {
        self.items.len() + self.deleted_items.len() + usize::from(self.local_item.is_some())
    }

    fn item_identity_at(&self, index: usize) -> Option<JournalItemIdentity> {
        if let Some(component) = self.items.get(index) {
            return Some(JournalItemIdentity::Remote(JournalId::new(component.id)));
        }
        let deleted_index = index - self.items.len();
        if let Some(component) = self.deleted_items.get(deleted_index) {
            return Some(JournalItemIdentity::Deleted(component.original_id));
        }
        (deleted_index == self.deleted_items.len() && self.local_item.is_some())
            .then_some(JournalItemIdentity::Local)
    }

    fn item_index(&self, item: JournalItemIdentity) -> Option<usize> {
        match item {
            JournalItemIdentity::Remote(id) => self
                .items
                .iter()
                .position(|component| component.id == id.get()),
            JournalItemIdentity::Deleted(original_id) => self
                .deleted_items
                .iter()
                .position(|component| component.original_id == original_id)
                .map(|index| self.items.len() + index),
            JournalItemIdentity::Local => self
                .local_item
                .as_ref()
                .map(|_| self.items.len() + self.deleted_items.len()),
        }
    }

    fn focus_item(&mut self, item: JournalItemIdentity, event: ChildFocusEvent) {
        match item {
            JournalItemIdentity::Remote(id) => {
                if let Some(component) = self
                    .items
                    .iter_mut()
                    .find(|component| component.id == id.get())
                {
                    component.focus_event(event);
                }
            }
            JournalItemIdentity::Deleted(original_id) => {
                if let Some(component) = self
                    .deleted_items
                    .iter_mut()
                    .find(|component| component.original_id == original_id)
                {
                    component.focus_event(event);
                }
            }
            JournalItemIdentity::Local => {
                if let Some(component) = &mut self.local_item {
                    component.focus_event(event);
                }
            }
        }
    }

    fn unfocus_item(&mut self, item: JournalItemIdentity) {
        self.focus_item(item, ChildFocusEvent::Unfocused);
    }
}

#[cfg(test)]
mod tests {
    use crate::platform::input::{InputEvent, KeyCode, KeyEvent, KeyModifiers};
    use crate::stores::RemoteJournalState;

    use super::*;
    use crate::entities::Journal;
    use crate::entities::LocalJournal;
    use crate::stores::{
        Action, JournalAction, JournalFetchedAction, LocalJournalEntry, LocalJournalState,
        RemoteJournalView, Store,
    };
    use crate::test_support::local_datetime;
    use crate::test_support::render_snapshot;
    use crate::vos::{IssueId, JournalId};

    const WIDE_WIDTH: u16 = 32;

    fn key_event(code: KeyCode) -> InputEvent {
        InputEvent::Key(KeyEvent::new(code, KeyModifiers::none()))
    }

    fn ctrl_s_event() -> InputEvent {
        InputEvent::Key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::control()))
    }

    fn entry_state(store: &Store) -> &RemoteJournalState {
        store.get_remote_journal(1, 1).state
    }

    fn create_journal(id: u32, notes: impl Into<String>) -> Journal {
        Journal {
            id: JournalId::new(id),
            issue_id: IssueId::new(1),
            user: "alice".to_string(),
            updated_on: Some(local_datetime("2026-01-15T00:00:00+09:00")),
            details: vec![],
            notes: notes.into(),
        }
    }

    /// 指定したJournalを持つIssue 1を取得済みにしたStore。
    fn issue_with_journals(journals: Vec<Journal>) -> crate::entities::IssueAggregate {
        let mut issue =
            crate::test_support::sample_issue_aggregate(1, "issue", 1.into(), None, None, None, 0);
        issue.journals = journals;
        issue
    }

    fn store_with_journals(journals: Vec<Journal>) -> Store {
        let mut store = Store::new();
        crate::test_support::load_issue(&mut store, issue_with_journals(journals));
        store
    }

    fn store_with_loaded_issue() -> Store {
        store_with_journals(vec![])
    }

    fn register_journal<'s>(store: &'s mut Store, journal: &Journal) -> RemoteJournalView<'s> {
        *store = store_with_journals(vec![journal.clone()]);
        store.get_remote_journal(journal.issue_id, journal.id)
    }

    fn move_right(component: &mut JournalsListComponent, columns: u16) {
        for _ in 0..columns {
            component.process_event(key_event(KeyCode::Char('l')));
        }
    }

    fn focus_create_button(component: &mut JournalsListComponent) {
        component.focus_event(FocusEvent::CursorEnteredFromAbove);
        while !component.create_button_focused {
            component.process_event(key_event(KeyCode::Char('j')));
        }
    }

    fn local_entry(notes: impl Into<String>) -> LocalJournalEntry {
        LocalJournalEntry {
            journal: LocalJournal {
                notes: notes.into(),
            },
            state: LocalJournalState::LocalOnly { failure: None },
        }
    }

    #[test]
    fn cursor_on_a_journal_after_one_longer_than_u16_rows_stops_at_u16_max() {
        let mut component = JournalsListComponent::new(IssueId::new(1));
        let short = store_with_journals(vec![create_journal(1, "a"), create_journal(2, "b")]);
        component.update(&short.get_remote_journals(1), &[], None, 16);
        component.focus_event(FocusEvent::CursorEnteredFromAbove);
        component.process_event(key_event(KeyCode::Char('j')));
        let long = store_with_journals(vec![
            create_journal(1, "a\n\n".repeat(40_000)),
            create_journal(2, "b"),
        ]);

        component.update(&long.get_remote_journals(1), &[], None, 16);

        assert_eq!(component.get_cursor_position(16).y, 65_535);
    }

    #[test]
    fn create_button_after_journals_longer_than_u16_rows_in_total_stops_at_u16_max() {
        let store = store_with_journals(vec![
            create_journal(1, "a\n\n".repeat(16_385)),
            create_journal(2, "b\n\n".repeat(16_385)),
        ]);
        let mut component = JournalsListComponent::new(IssueId::new(1));
        component.update(&store.get_remote_journals(1), &[], None, 16);

        focus_create_button(&mut component);

        assert_eq!(component.get_cursor_position(16).y, 65_535);
    }

    #[test]
    fn create_button_after_local_notes_longer_than_u16_rows_stops_at_u16_max() {
        let entry = local_entry("a\n\n".repeat(40_000));
        let mut component = JournalsListComponent::new(IssueId::new(1));
        component.update(&[], &[], Some(&entry), 16);

        focus_create_button(&mut component);

        assert_eq!(component.get_cursor_position(16).y, 65_535);
    }

    #[test]
    fn process_event_e_on_focused_item_returns_edit_requested() {
        let mut store = store_with_loaded_issue();
        let journal = create_journal(1, "first paragraph");
        register_journal(&mut store, &journal);
        let mut component = JournalsListComponent::new(journal.issue_id);
        component.update(
            &store.get_remote_journals(journal.issue_id),
            &[],
            None,
            WIDE_WIDTH,
        );
        component.focus_event(FocusEvent::CursorEnteredFromAbove);

        let result = component.process_event(key_event(KeyCode::Char('e')));

        match result {
            Some(EventProcessResult::EditRequested { id, notes }) => {
                assert_eq!(id, JournalId::new(1));
                assert_eq!(notes, "first paragraph");
            }
            _ => panic!("expected edit request"),
        }
    }

    #[test]
    fn process_event_e_on_focused_local_item_returns_local_edit_requested() {
        let local_entry = local_entry("local notes");
        let mut component = JournalsListComponent::new(IssueId::new(1));
        component.update(&[], &[], Some(&local_entry), WIDE_WIDTH);
        component.focus_event(FocusEvent::CursorEnteredFromAbove);

        let result = component.process_event(key_event(KeyCode::Char('e')));

        match result {
            Some(EventProcessResult::EditLocalJournalRequested { notes }) => {
                assert_eq!(notes, "local notes");
            }
            _ => panic!("expected local edit request"),
        }
    }

    #[test]
    fn process_event_enter_on_enabled_create_button_returns_create_requested() {
        let mut component = JournalsListComponent::new(IssueId::new(1));
        component.update(&[], &[], None, WIDE_WIDTH);
        component.focus_event(FocusEvent::CursorEnteredFromAbove);

        assert!(matches!(
            component.process_event(key_event(KeyCode::Enter)),
            Some(EventProcessResult::CreateLocalJournalRequested)
        ));
    }

    #[test]
    fn process_event_enter_on_disabled_create_button_returns_handled() {
        let local_entry = local_entry("local notes");
        let mut component = JournalsListComponent::new(IssueId::new(1));
        component.update(&[], &[], Some(&local_entry), WIDE_WIDTH);
        focus_create_button(&mut component);

        assert!(matches!(
            component.process_event(key_event(KeyCode::Enter)),
            Some(EventProcessResult::Handled)
        ));
    }

    #[test]
    fn process_event_ctrl_s_on_edited_focused_item_returns_save_requested() {
        let mut store = store_with_loaded_issue();
        let journal = create_journal(1, "first paragraph");
        register_journal(&mut store, &journal);
        let mut component = JournalsListComponent::new(journal.issue_id);
        component.update(
            &store.get_remote_journals(journal.issue_id),
            &[],
            None,
            WIDE_WIDTH,
        );
        component.focus_event(FocusEvent::CursorEnteredFromAbove);
        store.consume_action(Action::Journal(JournalAction::EditRemoteNotes {
            issue_id: journal.issue_id,
            journal_id: journal.id,
            notes: "edited notes".to_string(),
        }));
        component.update(
            &store.get_remote_journals(journal.issue_id),
            &[],
            None,
            WIDE_WIDTH,
        );

        let result = component.process_event(ctrl_s_event());

        match result {
            Some(EventProcessResult::SaveRequested { id }) => {
                assert_eq!(id, JournalId::new(1));
            }
            _ => panic!("expected save request"),
        }
        assert!(matches!(
            entry_state(&store),
            RemoteJournalState::Edited { .. }
        ));
    }

    #[test]
    fn process_event_ctrl_s_on_synced_focused_item_returns_handled() {
        let mut store = store_with_loaded_issue();
        let journal = create_journal(1, "first paragraph");
        register_journal(&mut store, &journal);
        let mut component = JournalsListComponent::new(journal.issue_id);
        component.update(
            &store.get_remote_journals(journal.issue_id),
            &[],
            None,
            WIDE_WIDTH,
        );
        component.focus_event(FocusEvent::CursorEnteredFromAbove);

        let result = component.process_event(ctrl_s_event());

        assert!(matches!(result, Some(EventProcessResult::Handled)));
    }

    #[test]
    fn process_event_ctrl_s_on_unfocused_list_is_a_no_op() {
        let mut component = JournalsListComponent::new(IssueId::new(1));

        let result = component.process_event(ctrl_s_event());

        assert!(result.is_none());
    }

    #[test]
    fn process_event_moves_from_last_remote_item_through_local_item_and_button() {
        let mut store = store_with_loaded_issue();
        let journal = create_journal(1, "remote notes");
        register_journal(&mut store, &journal);
        let local_entry = local_entry("local notes");
        let mut component = JournalsListComponent::new(journal.issue_id);
        component.update(
            &store.get_remote_journals(journal.issue_id),
            &[],
            Some(&local_entry),
            WIDE_WIDTH,
        );
        component.focus_event(FocusEvent::CursorEnteredFromAbove);
        move_right(&mut component, 3);

        assert!(matches!(
            component.process_event(key_event(KeyCode::Char('j'))),
            Some(EventProcessResult::Handled)
        ));
        assert_eq!(component.focused_item, Some(JournalItemIdentity::Local));
        assert_eq!(
            component.get_cursor_position(WIDE_WIDTH),
            Position::new(5, component.items[0].line_count(WIDE_WIDTH) + 3)
        );

        assert!(matches!(
            component.process_event(key_event(KeyCode::Char('j'))),
            Some(EventProcessResult::Handled)
        ));
        assert!(component.create_button_focused);

        assert!(matches!(
            component.process_event(key_event(KeyCode::Char('j'))),
            Some(EventProcessResult::CursorLeavedFromBelow)
        ));
    }

    #[test]
    fn process_event_moves_from_button_through_local_item_to_last_remote_item() {
        let mut store = store_with_loaded_issue();
        let journal = create_journal(1, "remote notes");
        register_journal(&mut store, &journal);
        let local_entry = local_entry("local notes");
        let mut component = JournalsListComponent::new(journal.issue_id);
        component.update(
            &store.get_remote_journals(journal.issue_id),
            &[],
            Some(&local_entry),
            WIDE_WIDTH,
        );
        focus_create_button(&mut component);

        assert!(matches!(
            component.process_event(key_event(KeyCode::Char('k'))),
            Some(EventProcessResult::Handled)
        ));
        assert_eq!(component.focused_item, Some(JournalItemIdentity::Local));

        assert!(matches!(
            component.process_event(key_event(KeyCode::Char('k'))),
            Some(EventProcessResult::Handled)
        ));
        assert_eq!(
            component.focused_item,
            Some(JournalItemIdentity::Remote(journal.id))
        );
        assert_eq!(
            component.get_cursor_position(WIDE_WIDTH),
            Position::new(2, 3)
        );
    }

    #[test]
    fn empty_list_focuses_create_button_from_above() {
        let mut component = JournalsListComponent::new(IssueId::new(1));
        component.update(&[], &[], None, WIDE_WIDTH);

        component.focus_event(FocusEvent::CursorEnteredFromAbove);
        assert!(component.create_button_focused);
        assert_eq!(
            component.get_cursor_position(WIDE_WIDTH),
            Position::new(2, 0)
        );
    }

    #[test]
    fn empty_list_button_leaves_above_and_below() {
        let mut component = JournalsListComponent::new(IssueId::new(1));
        component.update(&[], &[], None, WIDE_WIDTH);
        component.focus_event(FocusEvent::CursorEnteredFromAbove);

        assert!(matches!(
            component.process_event(key_event(KeyCode::Char('k'))),
            Some(EventProcessResult::CursorLeavedFromAbove)
        ));
        assert!(matches!(
            component.process_event(key_event(KeyCode::Char('j'))),
            Some(EventProcessResult::CursorLeavedFromBelow)
        ));
    }

    #[test]
    fn focus_event_unfocused_releases_local_item_focus() {
        let local_entry = local_entry("local notes");
        let mut component = JournalsListComponent::new(IssueId::new(1));
        component.update(&[], &[], Some(&local_entry), WIDE_WIDTH);
        component.focus_event(FocusEvent::CursorEnteredFromAbove);

        component.focus_event(FocusEvent::Unfocused);

        assert_eq!(component.focused_item, None);
        assert_eq!(
            component.get_cursor_position(WIDE_WIDTH),
            Position::new(0, 0)
        );
        assert!(
            component
                .process_event(key_event(KeyCode::Char('j')))
                .is_none()
        );
    }

    #[test]
    fn update_keeps_local_item_focus() {
        let mut local_entry = local_entry("local notes");
        let mut component = JournalsListComponent::new(IssueId::new(1));
        component.update(&[], &[], Some(&local_entry), WIDE_WIDTH);
        component.focus_event(FocusEvent::CursorEnteredFromAbove);
        move_right(&mut component, 2);
        local_entry.journal.notes = "updated local notes".to_string();

        component.update(&[], &[], Some(&local_entry), WIDE_WIDTH);

        assert_eq!(component.focused_item, Some(JournalItemIdentity::Local));
        assert_eq!(
            component.get_cursor_position(WIDE_WIDTH),
            Position::new(4, 3)
        );
    }

    #[test]
    fn snapshot_focused_local_item() {
        let store = Store::new();
        let local_entry = local_entry("focused local notes");
        let mut component = JournalsListComponent::new(IssueId::new(1));
        component.update(&[], &[], Some(&local_entry), WIDE_WIDTH);
        component.focus_event(FocusEvent::CursorEnteredFromAbove);
        let widget = component.create_widget(&store);
        let line_count = widget.line_count(WIDE_WIDTH);

        render_snapshot(
            "journals_list_local_item_focused",
            WIDE_WIDTH,
            line_count,
            widget,
        );
    }

    #[test]
    fn process_event_ctrl_s_on_local_only_item_returns_save_local_journal_requested() {
        let local_entry = local_entry("local notes");
        let mut component = JournalsListComponent::new(IssueId::new(1));
        component.update(&[], &[], Some(&local_entry), WIDE_WIDTH);
        component.focus_event(FocusEvent::CursorEnteredFromAbove);

        let result = component.process_event(ctrl_s_event());

        assert!(matches!(
            result,
            Some(EventProcessResult::SaveLocalJournalRequested)
        ));
    }

    #[test]
    fn process_event_ctrl_s_on_uploading_local_item_returns_handled() {
        let local_entry = LocalJournalEntry {
            journal: LocalJournal {
                notes: "local notes".to_string(),
            },
            state: LocalJournalState::Uploading,
        };
        let mut component = JournalsListComponent::new(IssueId::new(1));
        component.update(&[], &[], Some(&local_entry), WIDE_WIDTH);
        component.focus_event(FocusEvent::CursorEnteredFromAbove);

        assert!(matches!(
            component.process_event(ctrl_s_event()),
            Some(EventProcessResult::Handled)
        ));
    }

    #[test]
    fn process_event_e_on_uploading_local_item_returns_handled() {
        let local_entry = LocalJournalEntry {
            journal: LocalJournal {
                notes: "local notes".to_string(),
            },
            state: LocalJournalState::Uploading,
        };
        let mut component = JournalsListComponent::new(IssueId::new(1));
        component.update(&[], &[], Some(&local_entry), WIDE_WIDTH);
        component.focus_event(FocusEvent::CursorEnteredFromAbove);

        assert!(matches!(
            component.process_event(key_event(KeyCode::Char('e'))),
            Some(EventProcessResult::Handled)
        ));
    }

    fn uploading_local_component(
        store: &mut Store,
        remote_journals: &[Journal],
    ) -> JournalsListComponent {
        let issue_id = IssueId::new(1);
        *store = store_with_journals(remote_journals.to_vec());
        store.consume_action(Action::Journal(JournalAction::CreateLocal { issue_id }));
        store.consume_action(Action::Journal(JournalAction::EditLocalNotes {
            issue_id,
            notes: "local notes".to_string(),
        }));
        store.consume_action(Action::Journal(JournalAction::StartLocalUpload {
            issue_id,
        }));
        let mut component = JournalsListComponent::new(issue_id);
        component.update(
            &store.get_remote_journals(issue_id),
            &[],
            store.try_get_local_journal(issue_id),
            WIDE_WIDTH,
        );
        component
    }

    fn complete_local_upload(store: &mut Store, journals: Vec<Journal>) {
        store.consume_action(Action::JournalFetched(
            JournalFetchedAction::CompleteLocalUploadWithFetched {
                issue: issue_with_journals(journals),
                children: vec![],
            },
        ));
    }

    #[test]
    fn update_after_local_upload_completion_keeps_the_focus_index_when_more_items_follow() {
        let mut store = store_with_loaded_issue();
        let remotes = vec![create_journal(1, "first"), create_journal(2, "second")];
        let mut component = uploading_local_component(&mut store, &remotes);
        component.focus_event(FocusEvent::CursorEnteredFromAbove);
        component.process_event(key_event(KeyCode::Char('j')));
        assert_eq!(
            component.focused_item,
            Some(JournalItemIdentity::Remote(JournalId::new(2)))
        );
        assert_eq!(
            component.get_cursor_position(WIDE_WIDTH),
            Position::new(2, 8)
        );

        let mut fetched = remotes.clone();
        fetched.push(create_journal(3, "local notes"));
        complete_local_upload(&mut store, fetched);
        component.update(
            &store.get_remote_journals(IssueId::new(1)),
            &[],
            store.try_get_local_journal(IssueId::new(1)),
            WIDE_WIDTH,
        );

        assert_eq!(
            component.focused_item,
            Some(JournalItemIdentity::Remote(JournalId::new(2)))
        );
        assert!(!component.create_button_focused);
    }

    #[test]
    fn update_after_local_upload_completion_clamps_the_focus_index_to_the_last_item() {
        let mut store = store_with_loaded_issue();
        let remotes = vec![create_journal(1, "first")];
        let mut component = uploading_local_component(&mut store, &remotes);
        focus_create_button(&mut component);
        component.process_event(key_event(KeyCode::Char('k')));
        assert_eq!(component.focused_item, Some(JournalItemIdentity::Local));

        complete_local_upload(&mut store, remotes.clone());
        component.update(
            &store.get_remote_journals(IssueId::new(1)),
            &[],
            store.try_get_local_journal(IssueId::new(1)),
            WIDE_WIDTH,
        );

        assert_eq!(
            component.focused_item,
            Some(JournalItemIdentity::Remote(JournalId::new(1)))
        );
        assert!(!component.create_button_focused);
    }

    #[test]
    fn update_after_local_upload_completion_moves_focus_to_the_create_button_when_the_list_is_empty()
     {
        let mut store = store_with_loaded_issue();
        let mut component = uploading_local_component(&mut store, &[]);
        component.focus_event(FocusEvent::CursorEnteredFromAbove);
        assert_eq!(component.focused_item, Some(JournalItemIdentity::Local));

        complete_local_upload(&mut store, vec![]);
        component.update(
            &store.get_remote_journals(IssueId::new(1)),
            &[],
            store.try_get_local_journal(IssueId::new(1)),
            WIDE_WIDTH,
        );

        assert_eq!(component.focused_item, None);
        assert!(component.create_button_focused);
        assert!(matches!(
            component.process_event(key_event(KeyCode::Enter)),
            Some(EventProcessResult::CreateLocalJournalRequested)
        ));
    }

    #[test]
    fn update_moves_focus_to_last_remote_item_when_local_item_disappears() {
        let mut store = store_with_loaded_issue();
        let journal = create_journal(1, "remote notes");
        register_journal(&mut store, &journal);
        let local_entry = local_entry("local notes");
        let mut component = JournalsListComponent::new(journal.issue_id);
        component.update(
            &store.get_remote_journals(journal.issue_id),
            &[],
            Some(&local_entry),
            WIDE_WIDTH,
        );
        focus_create_button(&mut component);
        component.process_event(key_event(KeyCode::Char('k')));

        component.update(
            &store.get_remote_journals(journal.issue_id),
            &[],
            None,
            WIDE_WIDTH,
        );

        assert_eq!(
            component.focused_item,
            Some(JournalItemIdentity::Remote(journal.id))
        );
    }

    #[test]
    fn snapshot_local_only_item_is_after_remote_items() {
        let mut store = store_with_loaded_issue();
        let journal = create_journal(1, "remote notes");
        register_journal(&mut store, &journal);
        store.consume_action(Action::Journal(JournalAction::CreateLocal {
            issue_id: journal.issue_id,
        }));
        store.consume_action(Action::Journal(JournalAction::EditLocalNotes {
            issue_id: journal.issue_id,
            notes: "local notes".to_string(),
        }));
        let mut component = JournalsListComponent::new(journal.issue_id);
        component.update(
            &store.get_remote_journals(journal.issue_id),
            &[],
            store.try_get_local_journal(journal.issue_id),
            WIDE_WIDTH,
        );
        let widget = component.create_widget(&store);
        let line_count = widget.line_count(WIDE_WIDTH);

        render_snapshot(
            "journals_list_local_only_item_after_remote_items",
            WIDE_WIDTH,
            line_count,
            widget,
        );
    }

    #[test]
    fn snapshot_uploading_local_item() {
        let store = Store::new();
        let local_entry = LocalJournalEntry {
            journal: LocalJournal {
                notes: "uploading local notes".to_string(),
            },
            state: LocalJournalState::Uploading,
        };
        let mut component = JournalsListComponent::new(IssueId::new(1));
        component.update(&[], &[], Some(&local_entry), WIDE_WIDTH);
        let widget = component.create_widget(&store);
        let line_count = widget.line_count(WIDE_WIDTH);

        render_snapshot(
            "journals_list_local_item_uploading",
            WIDE_WIDTH,
            line_count,
            widget,
        );
    }

    #[test]
    fn snapshot_empty_list_with_focused_create_button() {
        let store = Store::new();
        let mut component = JournalsListComponent::new(IssueId::new(1));
        component.update(&[], &[], None, WIDE_WIDTH);
        component.focus_event(FocusEvent::CursorEnteredFromAbove);

        let widget = component.create_widget(&store);
        let height = widget.line_count(WIDE_WIDTH);

        render_snapshot(
            "journals_list_empty_with_focused_create_button",
            WIDE_WIDTH,
            height,
            widget,
        );
    }

    #[test]
    fn snapshot_local_item_disables_focused_create_button() {
        let store = Store::new();
        let local_entry = local_entry("local notes");
        let mut component = JournalsListComponent::new(IssueId::new(1));
        component.update(&[], &[], Some(&local_entry), WIDE_WIDTH);
        focus_create_button(&mut component);

        let widget = component.create_widget(&store);
        let height = widget.line_count(WIDE_WIDTH);

        render_snapshot(
            "journals_list_local_item_disables_focused_create_button",
            WIDE_WIDTH,
            height,
            widget,
        );
    }

    #[test]
    fn snapshot_list_clips_create_button() {
        let mut store = store_with_loaded_issue();
        let journal = create_journal(1, "remote notes");
        register_journal(&mut store, &journal);
        let mut component = JournalsListComponent::new(journal.issue_id);
        component.update(
            &store.get_remote_journals(journal.issue_id),
            &[],
            None,
            WIDE_WIDTH,
        );
        focus_create_button(&mut component);
        let widget = component.create_widget(&store);
        let height = widget.line_count(WIDE_WIDTH) - 1;

        render_snapshot(
            "journals_list_clipped_create_button",
            WIDE_WIDTH,
            height,
            widget,
        );
    }

    fn deleted_entry(original_id: u32, notes: &str) -> DeletedJournalEntry {
        DeletedJournalEntry {
            original_id: JournalId::new(original_id),
            notes: notes.to_string(),
            state: crate::stores::DeletedJournalState::Pending { failure: None },
        }
    }

    /// Remote 1件、退避2件、Local 1件を持つ一覧。
    fn list_with_deleted_items(store: &mut Store) -> JournalsListComponent {
        let journal = create_journal(1, "remote notes");
        register_journal(store, &journal);
        let deleted = [
            deleted_entry(7, "deleted seven"),
            deleted_entry(9, "deleted nine"),
        ];
        let local = local_entry("local notes");
        let mut component = JournalsListComponent::new(journal.issue_id);
        component.update(
            &store.get_remote_journals(journal.issue_id),
            &deleted,
            Some(&local),
            WIDE_WIDTH,
        );
        component
    }

    #[test]
    fn deleted_items_are_between_remote_and_local_items_in_focus_order() {
        let mut store = store_with_loaded_issue();
        let mut component = list_with_deleted_items(&mut store);

        assert_eq!(
            (0..component.item_count())
                .map(|index| component.item_identity_at(index))
                .collect::<Vec<_>>(),
            vec![
                Some(JournalItemIdentity::Remote(JournalId::new(1))),
                Some(JournalItemIdentity::Deleted(JournalId::new(7))),
                Some(JournalItemIdentity::Deleted(JournalId::new(9))),
                Some(JournalItemIdentity::Local),
            ]
        );
        focus_create_button(&mut component);
        component.process_event(key_event(KeyCode::Char('k')));
        component.process_event(key_event(KeyCode::Char('k')));
        assert_eq!(
            component.focused_item,
            Some(JournalItemIdentity::Deleted(JournalId::new(9)))
        );
    }

    #[test]
    fn a_focused_deleted_item_requests_edit_save_and_discard_with_its_original_id() {
        let mut store = store_with_loaded_issue();
        let mut component = list_with_deleted_items(&mut store);
        focus_create_button(&mut component);
        component.process_event(key_event(KeyCode::Char('k')));
        component.process_event(key_event(KeyCode::Char('k')));

        assert!(matches!(
            component.process_event(key_event(KeyCode::Char('e'))),
            Some(EventProcessResult::EditDeletedJournalRequested { original_id, notes })
                if original_id == JournalId::new(9) && notes == "deleted nine"
        ));
        assert!(matches!(
            component.process_event(ctrl_s_event()),
            Some(EventProcessResult::SaveDeletedJournalRequested { original_id })
                if original_id == JournalId::new(9)
        ));
        assert!(matches!(
            component.process_event(key_event(KeyCode::Char('d'))),
            Some(EventProcessResult::DiscardDeletedJournalRequested { original_id })
                if original_id == JournalId::new(9)
        ));
    }

    #[test]
    fn d_on_a_focused_remote_item_requests_deletion_with_its_id() {
        let mut store = store_with_loaded_issue();
        let mut component = list_with_deleted_items(&mut store);
        component.focus_event(FocusEvent::CursorEnteredFromAbove);

        assert!(matches!(
            component.process_event(key_event(KeyCode::Char('d'))),
            Some(EventProcessResult::DeleteRequested { id }) if id == JournalId::new(1)
        ));
    }

    #[test]
    fn d_on_the_focused_local_item_requests_discarding_it() {
        let mut store = store_with_loaded_issue();
        let mut component = list_with_deleted_items(&mut store);
        focus_create_button(&mut component);
        component.process_event(key_event(KeyCode::Char('k')));

        assert!(matches!(
            component.process_event(key_event(KeyCode::Char('d'))),
            Some(EventProcessResult::DiscardLocalJournalRequested)
        ));
    }

    #[test]
    fn snapshot_deleted_items_between_remote_and_local_items() {
        let mut store = store_with_loaded_issue();
        let component = list_with_deleted_items(&mut store);
        let widget = component.create_widget(&store);
        let line_count = widget.line_count(WIDE_WIDTH);

        render_snapshot(
            "journals_list_deleted_items_between_remote_and_local",
            WIDE_WIDTH,
            line_count,
            widget,
        );
    }
}
