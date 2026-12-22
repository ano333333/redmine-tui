//! IssueStoreのうち、取得済みIssueのJournalの編集・保存と、その取得結果の取り込み。

use super::{IssueEntry, IssueStore, LoadedIssue};
use crate::stores::issue_journals::{JournalAction, JournalFetchedAction};
use crate::stores::journal_state::{
    DeletedJournalEntry, LocalJournalEntry, RemoteJournalState, RemoteJournalUploadConflict,
    RemoteJournalView,
};
use crate::vos::{IssueId, JournalId, JournalNotesDiff};

impl IssueStore {
    pub(in crate::stores) fn consume_journal_fetched_action(
        &mut self,
        action: JournalFetchedAction,
    ) {
        let issue_id = action.issue_id();
        match action {
            JournalFetchedAction::CompleteRemoteUpload {
                journal_id,
                issue,
                children,
            } => self.take_in_upload_fetch(issue, children, |journal_states| {
                journal_states.complete_remote_upload(issue_id, journal_id)
            }),
            JournalFetchedAction::DetectRemoteUploadConflict {
                journal_id,
                issue,
                children,
            } => {
                let server_notes = issue
                    .journals
                    .iter()
                    .find(|journal| journal.id == journal_id)
                    .unwrap_or_else(|| {
                        panic!("fetched issue {issue_id} does not contain journal {journal_id}")
                    })
                    .notes
                    .clone();
                self.take_in_upload_fetch(issue, children, |journal_states| {
                    journal_states.detect_remote_upload_conflict(issue_id, journal_id, server_notes)
                })
            }
            JournalFetchedAction::EvacuateMissingRemoteUpload {
                journal_id,
                notes,
                issue,
                children,
            } => {
                if issue
                    .journals
                    .iter()
                    .any(|journal| journal.id == journal_id)
                {
                    panic!("fetched issue {issue_id} still contains journal {journal_id}");
                }
                self.take_in_upload_fetch(issue, children, |journal_states| {
                    journal_states.return_missing_remote_upload(issue_id, journal_id, notes)
                })
            }
            JournalFetchedAction::CompleteRemoteDeletion {
                journal_id,
                issue,
                children,
            } => self.take_in_upload_fetch(issue, children, |journal_states| {
                journal_states.end_remote_deletion(issue_id, journal_id, "complete")
            }),
            JournalFetchedAction::AbortRemoteDeletion {
                journal_id,
                issue,
                children,
            } => {
                if !issue
                    .journals
                    .iter()
                    .any(|journal| journal.id == journal_id)
                {
                    panic!("fetched issue {issue_id} does not contain journal {journal_id}");
                }
                self.take_in_upload_fetch(issue, children, |journal_states| {
                    journal_states.end_remote_deletion(issue_id, journal_id, "abort")
                })
            }
            JournalFetchedAction::CompleteLocalUploadWithFetched { issue, children } => self
                .take_in_upload_fetch(issue, children, |journal_states| {
                    journal_states.complete_local_upload(issue_id)
                }),
            JournalFetchedAction::CompleteDeletedUploadWithFetched {
                original_id,
                issue,
                children,
            } => self.take_in_upload_fetch(issue, children, |journal_states| {
                journal_states.complete_deleted_upload(issue_id, original_id)
            }),
        }
    }

    pub(in crate::stores) fn consume_journal_action(&mut self, action: JournalAction) {
        let issue_id = action.issue_id();
        if matches!(
            action,
            JournalAction::StartLocalUpload { .. }
                | JournalAction::StartRemoteUpload { .. }
                | JournalAction::StartRemoteDeletion { .. }
                | JournalAction::StartDeletedUpload { .. }
        ) {
            assert!(
                !self.attachment_uploads.contains_key(&issue_id),
                "cannot start journal upload while an attachment of issue {issue_id} is uploading"
            );
        }
        match &action {
            JournalAction::StartLocalUpload { .. } => assert!(
                !matches!(self.entries.get(&issue_id), Some(IssueEntry::Uploading(_))),
                "cannot start local journal upload while issue {issue_id} is uploading"
            ),
            JournalAction::StartRemoteUpload { .. } => assert!(
                !matches!(self.entries.get(&issue_id), Some(IssueEntry::Uploading(_))),
                "cannot start remote journal upload while issue {issue_id} is uploading"
            ),
            JournalAction::StartRemoteDeletion { .. } => assert!(
                !matches!(self.entries.get(&issue_id), Some(IssueEntry::Uploading(_))),
                "cannot start remote journal deletion while issue {issue_id} is uploading"
            ),
            JournalAction::StartDeletedUpload { .. } => assert!(
                !matches!(self.entries.get(&issue_id), Some(IssueEntry::Uploading(_))),
                "cannot start deleted journal upload while issue {issue_id} is uploading"
            ),
            _ => {}
        }
        let state_name = Self::entry_state_name(self.entries.get(&issue_id));
        let Some(LoadedIssue {
            issue,
            journal_states,
        }) = self
            .entries
            .get_mut(&issue_id)
            .and_then(IssueEntry::loaded_mut)
        else {
            panic!("cannot update journals of issue {issue_id} while it is {state_name}");
        };
        journal_states.consume_action(&mut issue.journals, action);
    }

    /// Issueが取得済みでない場合は空のVecを返す。
    pub(in crate::stores) fn get_remote_journals(
        &self,
        issue_id: impl Into<IssueId>,
    ) -> Vec<RemoteJournalView<'_>> {
        let issue_id = issue_id.into();
        let Some(LoadedIssue {
            issue,
            journal_states,
        }) = self.try_get_loaded(issue_id)
        else {
            return Vec::new();
        };
        issue
            .journals
            .iter()
            .map(|journal| RemoteJournalView {
                journal,
                state: journal_states
                    .remote_state(journal.id)
                    .expect("every journal of a loaded issue has a state"),
            })
            .collect()
    }

    #[track_caller]
    pub(in crate::stores) fn get_remote_journal(
        &self,
        issue_id: impl Into<IssueId>,
        journal_id: impl Into<JournalId>,
    ) -> RemoteJournalView<'_> {
        let issue_id = issue_id.into();
        let journal_id = journal_id.into();
        match self
            .get_remote_journals(issue_id)
            .into_iter()
            .find(|entry| entry.journal.id == journal_id)
        {
            Some(entry) => entry,
            None => panic!("remote journal {journal_id} is not registered for issue {issue_id}"),
        }
    }

    pub(in crate::stores) fn try_get_local_journal(
        &self,
        issue_id: impl Into<IssueId>,
    ) -> Option<&LocalJournalEntry> {
        self.try_get_loaded(issue_id.into())
            .and_then(|loaded| loaded.journal_states.local())
    }

    /// Issueが取得済みでない場合は空のsliceを返す。
    pub(in crate::stores) fn get_deleted_journals(
        &self,
        issue_id: impl Into<IssueId>,
    ) -> &[DeletedJournalEntry] {
        self.try_get_loaded(issue_id.into())
            .map(|loaded| loaded.journal_states.deleted())
            .unwrap_or(&[])
    }

    pub(in crate::stores) fn has_uploading_journal(&self, issue_id: impl Into<IssueId>) -> bool {
        self.try_get_loaded(issue_id.into())
            .is_some_and(|loaded| loaded.journal_states.has_uploading())
    }

    pub(in crate::stores) fn can_delete_remote_journal(
        &self,
        issue_id: impl Into<IssueId>,
        journal_id: impl Into<JournalId>,
    ) -> bool {
        let issue_id = issue_id.into();
        let Some(loaded) = self.try_get_loaded(issue_id) else {
            return false;
        };
        matches!(
            loaded.journal_states.remote_state(journal_id.into()),
            Some(RemoteJournalState::Synced | RemoteJournalState::Edited { .. })
        ) && !matches!(self.entries.get(&issue_id), Some(IssueEntry::Uploading(_)))
            && !loaded.journal_states.has_uploading()
            && !self.attachment_uploads.contains_key(&issue_id)
    }

    pub(in crate::stores) fn try_get_remote_journal_upload_conflict(
        &self,
        issue_id: impl Into<IssueId>,
        journal_id: impl Into<JournalId>,
    ) -> Option<(&JournalNotesDiff, &RemoteJournalUploadConflict)> {
        let loaded = self.try_get_loaded(issue_id.into())?;
        match loaded.journal_states.remote_state(journal_id.into())? {
            RemoteJournalState::Conflicted { diff, conflict } => Some((diff, conflict)),
            _ => None,
        }
    }
}
