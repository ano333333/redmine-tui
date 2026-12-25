//! 外部editorの起動要求と、editorで編集したテキストの反映。

use crate::components::custom_field_value::write_custom_field_value;
use crate::components::{EditorTarget, RequestSink};
use crate::platform::editor::EditorRequest;
use crate::stores::{
    Action, DeletedJournalState, IssueAction, IssueState, JournalAction, LocalJournalState,
    RemoteJournalState, Store,
};
use crate::vos::IssueId;

use super::AppComponent;

/// Storeの状態遷移違反とeditor sessionの二重起動を防ぐため、editorの起動を要求できる状態かを最終確認する。
///
/// 各Componentの操作可否判定はUIイベントを抑制する責務として残し、この境界でも検査する。
pub(super) fn can_start_editing(context: &EditorTarget, editor_open: bool, store: &Store) -> bool {
    if editor_open {
        return false;
    }
    match context {
        EditorTarget::IssueBody { id } | EditorTarget::CustomField { issue_id: id, .. } => {
            !matches!(store.try_get_issue_state(*id), Some(IssueState::Uploading))
        }
        EditorTarget::RemoteJournal {
            issue_id,
            journal_id,
        } => !matches!(
            store.get_remote_journal(*issue_id, *journal_id).state,
            RemoteJournalState::Uploading { .. }
                | RemoteJournalState::Conflicted { .. }
                | RemoteJournalState::Deleting
        ),
        EditorTarget::LocalJournal { issue_id } => matches!(
            store.try_get_local_journal(*issue_id),
            Some(entry) if matches!(entry.state, LocalJournalState::LocalOnly { .. })
        ),
        EditorTarget::DeletedJournal {
            issue_id,
            original_id,
        } => matches!(
            store.get_deleted_journal(*issue_id, *original_id).state,
            DeletedJournalState::Pending { .. }
        ),
        EditorTarget::NewIssueSubject { .. } | EditorTarget::NewIssueDescription { .. } => true,
    }
}

/// 1行の値にするため、editorで入力した改行と連続する空白を1つの空白にまとめ、前後の空白を除く。
fn single_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

impl AppComponent<'_> {
    /// editorの起動を要求できる状態なら、文脈を保持してeditorを起動する。
    pub(super) fn start_editing(
        &mut self,
        context: EditorTarget,
        initial_text: String,
        sink: &mut RequestSink,
    ) {
        if can_start_editing(
            &context,
            self.pending_editor_context.is_some(),
            self.dispatcher.borrow().store(),
        ) {
            self.pending_editor_context = Some(context);
            sink.request_editor(EditorRequest { initial_text });
        }
    }

    /// Local Journalを作り、空の本文でeditorを起動する。
    ///
    /// `CreateLocal`はまだ消費されておらず`can_start_editing`はLocal Journalを見つけられないため、
    /// editorが開いていないことだけを確かめる。
    pub(super) fn create_local_journal_and_start_editing(
        &mut self,
        issue_id: IssueId,
        sink: &mut RequestSink,
    ) {
        if self.pending_editor_context.is_none() {
            self.dispatcher
                .borrow_mut()
                .dispatch(Action::Journal(JournalAction::CreateLocal { issue_id }));
            self.pending_editor_context = Some(EditorTarget::LocalJournal { issue_id });
            sink.request_editor(EditorRequest {
                initial_text: String::new(),
            });
        }
    }

    /// 成否にかかわらずeditor contextを解放し、通常入力へ戻す。
    pub fn handle_editor_completion(&mut self, result: Result<String, &dyn std::fmt::Display>) {
        let context = self.pending_editor_context.take();
        let edited_text = match result {
            Ok(edited_text) => edited_text,
            Err(error) => {
                self.toast_list.push_editor_failure(error);
                return;
            }
        };
        match context {
            Some(EditorTarget::IssueBody { id }) => {
                self.dispatcher
                    .borrow_mut()
                    .dispatch(IssueAction::UpdateDescription {
                        id,
                        body: edited_text,
                    });
            }
            Some(EditorTarget::CustomField {
                issue_id,
                id,
                is_single_line,
            }) => {
                let value = if is_single_line {
                    single_line(&edited_text)
                } else {
                    // editorが末尾に足す改行を残すと、編集していない値にも差分が生まれる。
                    edited_text.trim_end_matches(['\n', '\r']).to_string()
                };
                let result = write_custom_field_value(
                    &mut self.dispatcher.borrow_mut(),
                    issue_id,
                    id,
                    [value],
                );
                if let Err(toast) = result {
                    self.push_toast(toast);
                }
            }
            Some(EditorTarget::RemoteJournal {
                issue_id,
                journal_id,
            }) => {
                self.dispatcher.borrow_mut().dispatch(Action::Journal(
                    JournalAction::EditRemoteNotes {
                        issue_id,
                        journal_id,
                        notes: edited_text,
                    },
                ));
            }
            Some(EditorTarget::LocalJournal { issue_id }) => {
                self.dispatcher.borrow_mut().dispatch(Action::Journal(
                    JournalAction::EditLocalNotes {
                        issue_id,
                        notes: edited_text,
                    },
                ));
            }
            Some(EditorTarget::DeletedJournal {
                issue_id,
                original_id,
            }) => {
                self.dispatcher.borrow_mut().dispatch(Action::Journal(
                    JournalAction::EditDeletedNotes {
                        issue_id,
                        original_id,
                        notes: edited_text,
                    },
                ));
            }
            Some(
                context @ (EditorTarget::NewIssueSubject { creation_id }
                | EditorTarget::NewIssueDescription { creation_id }),
            ) => {
                // editor中は入力を受け付けないため、下書きは編集を始めたときのまま表示中である。
                let Some(new_issue_component) = self.new_issue_component_mut(creation_id) else {
                    return;
                };
                let draft = new_issue_component.draft();
                let mut draft = draft.borrow_mut();
                match context {
                    EditorTarget::NewIssueSubject { .. } => {
                        draft.subject = single_line(&edited_text);
                    }
                    _ => draft.description = edited_text,
                }
            }
            None => {}
        }
    }
}
