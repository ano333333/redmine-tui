//! 外部editorの起動要求と、editorで編集したテキストの反映。

use crate::components::RequestSink;
use crate::platform::editor::EditorRequest;
use crate::stores::{
    Action, DeletedJournalState, IssueAction, IssueState, JournalAction, LocalJournalState,
    RemoteJournalState, Store,
};

use super::{AppComponent, MainComponent, PendingEditorContext};

/// Storeの状態遷移違反とeditor sessionの二重起動を防ぐため、editorの起動を要求できる状態かを最終確認する。
///
/// 各Componentの操作可否判定はUIイベントを抑制する責務として残し、この境界でも検査する。
pub(super) fn can_start_editing(
    context: &PendingEditorContext,
    editor_open: bool,
    store: &Store,
) -> bool {
    if editor_open {
        return false;
    }
    match context {
        PendingEditorContext::IssueBody { id } => {
            !matches!(store.try_get_issue_state(*id), Some(IssueState::Uploading))
        }
        PendingEditorContext::RemoteJournal {
            issue_id,
            journal_id,
        } => !matches!(
            store.get_remote_journal(*issue_id, *journal_id).state,
            RemoteJournalState::Uploading { .. } | RemoteJournalState::Conflicted { .. }
        ),
        PendingEditorContext::LocalJournal { issue_id } => matches!(
            store.try_get_local_journal(*issue_id),
            Some(entry) if matches!(entry.state, LocalJournalState::LocalOnly { .. })
        ),
        PendingEditorContext::DeletedJournal {
            issue_id,
            original_id,
        } => matches!(
            store.get_deleted_journal(*issue_id, *original_id).state,
            DeletedJournalState::Pending { .. }
        ),
        PendingEditorContext::NewIssueSubject { .. }
        | PendingEditorContext::NewIssueDescription { .. } => true,
    }
}

/// 題名は1行のため、editorで入力した改行と連続する空白を1つの空白にまとめ、前後の空白を除く。
fn single_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

impl AppComponent<'_> {
    /// editorの起動を要求できる状態なら、文脈を保持してeditorを起動する。
    pub(super) fn start_editing(
        &mut self,
        context: PendingEditorContext,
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
            Some(PendingEditorContext::IssueBody { id }) => {
                self.dispatcher
                    .borrow_mut()
                    .dispatch(IssueAction::UpdateDescription {
                        id,
                        body: edited_text,
                    });
            }
            Some(PendingEditorContext::RemoteJournal {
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
            Some(PendingEditorContext::LocalJournal { issue_id }) => {
                self.dispatcher.borrow_mut().dispatch(Action::Journal(
                    JournalAction::EditLocalNotes {
                        issue_id,
                        notes: edited_text,
                    },
                ));
            }
            Some(PendingEditorContext::DeletedJournal {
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
                context @ (PendingEditorContext::NewIssueSubject { creation_id }
                | PendingEditorContext::NewIssueDescription { creation_id }),
            ) => {
                // editor中は入力を受け付けないため、下書きは編集を始めたときのまま表示中である。
                let Some(MainComponent::NewIssue(new_issue_component)) = &self.main_component
                else {
                    return;
                };
                if new_issue_component.creation_id() != creation_id {
                    return;
                }
                let draft = new_issue_component.draft();
                let mut draft = draft.borrow_mut();
                match context {
                    PendingEditorContext::NewIssueSubject { .. } => {
                        draft.subject = single_line(&edited_text);
                    }
                    _ => draft.description = edited_text,
                }
            }
            None => {}
        }
    }
}
