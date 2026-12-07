//! Issueの取得・編集・uploadに伴う状態を保持し、Actionで遷移させる。
//! entryのvariantで本体・差分・失敗・競合の保持可能な組合せを制限する。
//! Actionごとの遷移前提条件は受理時に検査する。
//! 同じIssueのuploadは、Issue属性、Journal、添付ファイルの追加を合わせて1件に限る。

use std::collections::{HashMap, HashSet};

use super::image_store::ImageKey;
use super::issue_attachments::{AttachmentAction, AttachmentUpload, AttachmentUploadStage};
use super::issue_journals::{IssueJournalStates, JournalAction, JournalFetchedAction};
use super::journal_state::{
    DeletedJournalEntry, LocalJournalEntry, RemoteJournalState, RemoteJournalUploadConflict,
    RemoteJournalView,
};
use crate::entities::{IssueAggregate, IssueChild, IssueView, Journal};
use crate::vos::issue_property_diff::{
    IssueAssignedToIdDiff, IssueCategoryIdDiff, IssueDescriptionDiff, IssueDoneRatioDiff,
    IssueDueDateDiff, IssueEstimatedHoursDiff, IssuePriorityIdDiff, IssueProjectIdDiff,
    IssueStartDateDiff, IssueStatusIdDiff, IssueTargetVersionIdDiff, IssueTrackerIdDiff,
    fold_property_diffs,
};
use crate::vos::{
    AttachmentId, CategoryId, IssueId, IssuePropertyDiff, IssueStatusId, JournalId,
    JournalNotesDiff, PriorityId, ProjectId, TargetVersionId, TrackerId, UserId,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IssueState {
    Synced,
    Edited,
    Uploading,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IssueFetchState {
    Fetching,
    FetchFailed { message: String },
}

#[derive(Debug)]
enum IssueEntry {
    Fetching,
    FetchFailed { message: String },
    Synced(IssueEntrySynced),
    Edited(IssueEntryEdited),
    Uploading(IssueEntryUploading),
}

/// Issue本体とJournalの状態。Synced・Edited・Uploadingの間の遷移では、作り直さずにそのまま移す。
#[derive(Debug)]
struct LoadedIssue {
    issue: IssueAggregate,
    journal_states: IssueJournalStates,
}

#[derive(Debug)]
struct IssueEntrySynced {
    loaded: LoadedIssue,
    /// PUT後の確認の取得に失敗した理由。PUTで確定した基準値は、サーバーで付いた更新日時や
    /// Journalを含まない。
    confirmation_failure: Option<String>,
}

#[derive(Debug)]
struct IssueEntryEdited {
    loaded: LoadedIssue,
    diffs: Vec<IssuePropertyDiff>,
    failure: Option<String>,
}

#[derive(Debug)]
struct IssueEntryUploading {
    loaded: LoadedIssue,
    phase: UploadPhase,
}

#[derive(Debug)]
enum UploadPhase {
    Preflighting {
        diffs: Vec<IssuePropertyDiff>,
    },
    /// 保存前の取得で検出した競合の解決を待っている。
    Conflicted {
        diffs: Vec<IssuePropertyDiff>,
        conflict: Box<IssueUploadConflict>,
    },
    /// 保存前の取得で競合がなかったdiffのPUTの結果を待っている。
    Putting {
        diffs: Vec<IssuePropertyDiff>,
    },
    /// PUT後の確認の取得の結果を待っている。送信したdiffは基準値へ適用済み。
    Confirming,
}

impl UploadPhase {
    fn diffs(&self) -> &[IssuePropertyDiff] {
        match self {
            UploadPhase::Preflighting { diffs }
            | UploadPhase::Conflicted { diffs, .. }
            | UploadPhase::Putting { diffs } => diffs,
            UploadPhase::Confirming => &[],
        }
    }
}

impl IssueEntry {
    fn loaded(&self) -> Option<&LoadedIssue> {
        match self {
            IssueEntry::Synced(IssueEntrySynced { loaded, .. })
            | IssueEntry::Edited(IssueEntryEdited { loaded, .. })
            | IssueEntry::Uploading(IssueEntryUploading { loaded, .. }) => Some(loaded),
            IssueEntry::Fetching | IssueEntry::FetchFailed { .. } => None,
        }
    }

    fn loaded_mut(&mut self) -> Option<&mut LoadedIssue> {
        match self {
            IssueEntry::Synced(IssueEntrySynced { loaded, .. })
            | IssueEntry::Edited(IssueEntryEdited { loaded, .. })
            | IssueEntry::Uploading(IssueEntryUploading { loaded, .. }) => Some(loaded),
            IssueEntry::Fetching | IssueEntry::FetchFailed { .. } => None,
        }
    }

    fn state_name(&self) -> &'static str {
        match self {
            IssueEntry::Fetching => "Fetching",
            IssueEntry::FetchFailed { .. } => "FetchFailed",
            IssueEntry::Synced(_) => "Synced",
            IssueEntry::Edited(_) => "Edited",
            IssueEntry::Uploading(IssueEntryUploading { phase, .. }) => match phase {
                UploadPhase::Preflighting { .. } => "Uploading (preflighting)",
                UploadPhase::Conflicted { .. } => "Uploading (conflicted)",
                UploadPhase::Putting { .. } => "Uploading (putting)",
                UploadPhase::Confirming => "Uploading (confirming)",
            },
        }
    }
}

impl LoadedIssue {
    /// 取得したIssueを基準値にし、Journalは`take_in_fetched_journals`と同じく取り込む。
    fn take_in_fetched(&mut self, mut fetched: IssueAggregate) {
        let journals = std::mem::take(&mut fetched.journals);
        let previous = std::mem::replace(&mut self.issue, fetched);
        self.issue.journals = previous.journals;
        self.take_in_fetched_journals(journals);
    }

    /// 取得したJournalを、編集・下書き・退避データを引き継ぎながら取り込む。
    fn take_in_fetched_journals(&mut self, fetched: Vec<Journal>) {
        let current = std::mem::take(&mut self.issue.journals);
        self.issue.journals = self.journal_states.merge_fetched(current, fetched);
    }
}

#[derive(Debug)]
struct IssueUploadConflict {
    server_issue: IssueAggregate,
    conflicts: Vec<IssuePropertyDiff>,
}

pub enum IssueAction {
    StartFetching {
        id: IssueId,
    },
    FetchFailed {
        id: IssueId,
        message: String,
    },
    StartUpload {
        id: IssueId,
    },
    CancelUpload {
        id: IssueId,
    },
    ClearUploadConflicts {
        id: IssueId,
    },
    FailUpload {
        id: IssueId,
        message: String,
    },
    /// 保存前の取得でIssue属性の競合を検出した結果を保持する。
    ///
    /// Issue属性の基準値は競合の解決後に取得し直すまで更新しない。取得したJournalと子一覧は
    /// この時点で取り込む。保存前の取得を待つUploading以外の状態の場合はpanicする。
    UploadConflictsDetected {
        server_issue: IssueAggregate,
        conflicts: Vec<IssuePropertyDiff>,
        children: Vec<IssueChild>,
    },
    /// 保存前の取得で競合がなかった結果として、取得したIssueを基準値にし、diffを送信するdiffに置き換える。
    ///
    /// 競合の続行では送信するdiffがStoreのdiffと異なるため、置き換えて表示を送信内容に合わせる。
    /// 取得したJournalと子一覧もこの時点で取り込む。保存前の取得を待つUploading以外の状態の場合は
    /// panicする。
    UploadPreflightSucceeded {
        server_issue: IssueAggregate,
        children: Vec<IssueChild>,
        diffs: Vec<IssuePropertyDiff>,
    },
    /// Issue属性のPUTが成功した結果として、送信した`diffs`を基準値へ適用し、diffを空にする。
    ///
    /// 確認の取得が終わるまでUploadingのまま残す。PUTを待つUploading以外の状態、または`diffs`が
    /// 基準値と競合する場合はpanicする。
    UploadPutSucceeded {
        id: IssueId,
        diffs: Vec<IssuePropertyDiff>,
    },
    /// PUT後の確認の取得に失敗した結果として、PUTで確定した基準値のままSyncedへ戻し、`message`を残す。
    ///
    /// 確認の取得を待つUploading以外の状態の場合はpanicする。
    UploadConfirmFailed {
        id: IssueId,
        message: String,
    },
    /// 確認の取得だけをやり直すため、確認の取得に失敗したSyncedを、確認の取得を待つUploadingへ戻す。
    ///
    /// 確認の取得に失敗したSynced以外の状態の場合、または同じIssueのJournalが保存中の場合はpanicする。
    RetryUploadConfirmation {
        id: IssueId,
    },
    /// Issue属性の保存が成功した後、取得したIssueを新しい基準値としてSyncedへ戻す。
    ///
    /// Journalの編集・下書き・退避データは取得したJournalを取り込みながら引き継ぐ。
    /// 確認の取得を待つUploading以外の状態の場合はpanicする。
    UploadSucceeded {
        issue: IssueAggregate,
        children: Vec<IssueChild>,
    },
    UpdateDescription {
        id: IssueId,
        body: String,
    },
    UpdateStatus {
        id: IssueId,
        status_id: IssueStatusId,
    },
    UpdateTracker {
        id: IssueId,
        tracker_id: TrackerId,
    },
    /// 対象バージョンとカテゴリーはproject単位のため、移動先で無効にならないよう未設定に戻す。
    UpdateProject {
        id: IssueId,
        project_id: ProjectId,
    },
    UpdatePriority {
        id: IssueId,
        priority_id: PriorityId,
    },
    UpdateAssignedTo {
        id: IssueId,
        assigned_to_id: Option<UserId>,
    },
    UpdateTargetVersion {
        id: IssueId,
        target_version_id: Option<TargetVersionId>,
    },
    UpdateCategory {
        id: IssueId,
        category_id: Option<CategoryId>,
    },
    UpdateDoneRatio {
        id: IssueId,
        done_ratio: u16,
    },
    UpdateEstimatedHours {
        id: IssueId,
        estimated_hours: Option<f64>,
    },
    UpdateStartDate {
        id: IssueId,
        start_date: Option<chrono::DateTime<chrono::Local>>,
    },
    UpdateDueDate {
        id: IssueId,
        due_date: Option<chrono::DateTime<chrono::Local>>,
    },
}

pub(super) struct IssueStore {
    entries: HashMap<IssueId, IssueEntry>,
    /// 詳細取得で得た子Issueの一覧。子Issue自身の詳細の取得状態とは独立して保持する。
    children: HashMap<IssueId, Vec<IssueChild>>,
    /// 取得済みIssueへ追加中の添付ファイル。Issue属性の状態が変わっても引き継ぐよう、entryとは別に持つ。
    attachment_uploads: HashMap<IssueId, AttachmentUpload>,
    /// 添付ファイルの表示に使う画像。Issueを取得し直しても引き継ぐよう、entryとは別に持つ。
    attachment_images: HashMap<AttachmentId, ImageKey>,
}

impl IssueStore {
    pub(super) fn new() -> Self {
        Self {
            entries: HashMap::new(),
            children: HashMap::new(),
            attachment_uploads: HashMap::new(),
            attachment_images: HashMap::new(),
        }
    }

    pub(super) fn try_get_attachment_image_key(&self, id: AttachmentId) -> Option<ImageKey> {
        self.attachment_images.get(&id).copied()
    }

    pub(super) fn set_attachment_image_key(&mut self, id: AttachmentId, key: ImageKey) {
        self.attachment_images.insert(id, key);
    }

    pub(super) fn consume_action(&mut self, action: IssueAction) {
        match action {
            IssueAction::StartFetching { id } => {
                // UIとfetch usecaseは未登録またはFetchFailedの場合にだけこのActionを発行する。
                // Fetchingや取得済み状態への着弾は呼び出し側の不変条件違反として拒否する。
                match self.entries.get(&id) {
                    None | Some(IssueEntry::FetchFailed { .. }) => {}
                    entry => panic!(
                        "cannot start fetching issue {id} while it is {}",
                        Self::entry_state_name(entry)
                    ),
                }
                self.entries.insert(id, IssueEntry::Fetching);
            }
            IssueAction::FetchFailed { id, message } => {
                // 新しい同期結果やローカル編集を遅延した失敗で破棄しないよう、
                // Fetching以外への着弾は制御破綻として拒否する。
                match self.entries.get(&id) {
                    Some(IssueEntry::Fetching) => {}
                    None => panic!("fetch failed for issue {id} without an issue state"),
                    entry => panic!(
                        "fetch failed while issue {id} is {}",
                        Self::entry_state_name(entry)
                    ),
                }
                self.entries.insert(id, IssueEntry::FetchFailed { message });
            }
            IssueAction::StartUpload { id } => {
                assert!(
                    !self.has_uploading_journal(id),
                    "cannot start issue upload while a journal of issue {id} is uploading"
                );
                assert!(
                    !self.attachment_uploads.contains_key(&id),
                    "cannot start issue upload while an attachment of issue {id} is uploading"
                );
                self.transition(id, "start issue upload", |entry| match entry {
                    IssueEntry::Edited(IssueEntryEdited { loaded, diffs, .. }) => {
                        Ok(IssueEntry::Uploading(IssueEntryUploading {
                            loaded,
                            phase: UploadPhase::Preflighting { diffs },
                        }))
                    }
                    entry => Err(Box::new(entry)),
                });
            }
            IssueAction::CancelUpload { id } => {
                self.transition(id, "cancel issue upload", |entry| match entry {
                    IssueEntry::Uploading(IssueEntryUploading {
                        loaded,
                        phase:
                            UploadPhase::Preflighting { diffs } | UploadPhase::Conflicted { diffs, .. },
                    }) => Ok(IssueEntry::Edited(IssueEntryEdited {
                        loaded,
                        diffs,
                        failure: None,
                    })),
                    entry => Err(Box::new(entry)),
                });
            }
            IssueAction::ClearUploadConflicts { id } => {
                self.transition(id, "clear issue upload conflicts", |entry| match entry {
                    IssueEntry::Uploading(IssueEntryUploading {
                        loaded,
                        phase: UploadPhase::Conflicted { diffs, .. },
                    }) => Ok(IssueEntry::Uploading(IssueEntryUploading {
                        loaded,
                        phase: UploadPhase::Preflighting { diffs },
                    })),
                    entry => Err(Box::new(entry)),
                });
            }
            IssueAction::FailUpload { id, message } => {
                self.transition(id, "fail issue upload", |entry| match entry {
                    IssueEntry::Uploading(IssueEntryUploading {
                        loaded,
                        phase: UploadPhase::Preflighting { diffs } | UploadPhase::Putting { diffs },
                    }) => Ok(IssueEntry::Edited(IssueEntryEdited {
                        loaded,
                        diffs,
                        failure: Some(message),
                    })),
                    entry => Err(Box::new(entry)),
                });
            }
            IssueAction::UploadConflictsDetected {
                server_issue,
                conflicts,
                children,
            } => {
                let id = server_issue.issue.id;
                self.assert_fetched_journals_are_valid(id, &server_issue.journals);
                self.transition(id, "retain issue upload conflicts", |entry| match entry {
                    IssueEntry::Uploading(IssueEntryUploading {
                        mut loaded,
                        phase: UploadPhase::Preflighting { diffs },
                    }) => {
                        loaded.take_in_fetched_journals(server_issue.journals.clone());
                        Ok(IssueEntry::Uploading(IssueEntryUploading {
                            loaded,
                            phase: UploadPhase::Conflicted {
                                diffs,
                                conflict: Box::new(IssueUploadConflict {
                                    server_issue,
                                    conflicts,
                                }),
                            },
                        }))
                    }
                    entry => Err(Box::new(entry)),
                });
                self.children.insert(id, children);
            }
            IssueAction::UploadPreflightSucceeded {
                server_issue,
                children,
                diffs,
            } => {
                let id = server_issue.issue.id;
                self.assert_fetched_journals_are_valid(id, &server_issue.journals);
                self.transition(id, "apply issue upload preflight", |entry| match entry {
                    IssueEntry::Uploading(IssueEntryUploading {
                        mut loaded,
                        phase: UploadPhase::Preflighting { .. },
                    }) => {
                        loaded.take_in_fetched(server_issue);
                        Ok(IssueEntry::Uploading(IssueEntryUploading {
                            loaded,
                            phase: UploadPhase::Putting { diffs },
                        }))
                    }
                    entry => Err(Box::new(entry)),
                });
                self.children.insert(id, children);
            }
            IssueAction::UploadPutSucceeded { id, diffs } => match self.entries.get_mut(&id) {
                Some(IssueEntry::Uploading(
                    uploading @ IssueEntryUploading {
                        phase: UploadPhase::Putting { .. },
                        ..
                    },
                )) => {
                    uploading.loaded.issue = uploading
                        .loaded
                        .issue
                        .with_property_diffs(&diffs)
                        .unwrap_or_else(|_| panic!("sent diffs conflict with issue {id}"));
                    uploading.phase = UploadPhase::Confirming;
                }
                entry => panic!(
                    "cannot apply issue upload put while issue {id} is {}",
                    Self::entry_state_name(entry.as_deref())
                ),
            },
            IssueAction::UploadConfirmFailed { id, message } => {
                self.transition(
                    id,
                    "finish issue upload without confirmation",
                    |entry| match entry {
                        IssueEntry::Uploading(IssueEntryUploading {
                            loaded,
                            phase: UploadPhase::Confirming,
                        }) => Ok(IssueEntry::Synced(IssueEntrySynced {
                            loaded,
                            confirmation_failure: Some(message),
                        })),
                        entry => Err(Box::new(entry)),
                    },
                );
            }
            IssueAction::RetryUploadConfirmation { id } => {
                assert!(
                    !self.has_uploading_journal(id),
                    "cannot retry issue upload confirmation while a journal of issue {id} is uploading"
                );
                assert!(
                    !self.attachment_uploads.contains_key(&id),
                    "cannot retry issue upload confirmation while an attachment of issue {id} is uploading"
                );
                self.transition(id, "retry issue upload confirmation", |entry| match entry {
                    IssueEntry::Synced(IssueEntrySynced {
                        loaded,
                        confirmation_failure: Some(_),
                    }) => Ok(IssueEntry::Uploading(IssueEntryUploading {
                        loaded,
                        phase: UploadPhase::Confirming,
                    })),
                    entry => Err(Box::new(entry)),
                });
            }
            IssueAction::UploadSucceeded { issue, children } => {
                let id = issue.issue.id;
                self.assert_fetched_journals_are_valid(id, &issue.journals);
                self.transition(id, "complete issue upload", |entry| match entry {
                    IssueEntry::Uploading(IssueEntryUploading {
                        mut loaded,
                        phase: UploadPhase::Confirming,
                    }) => {
                        loaded.take_in_fetched(issue);
                        Ok(IssueEntry::Synced(IssueEntrySynced {
                            loaded,
                            confirmation_failure: None,
                        }))
                    }
                    entry => Err(Box::new(entry)),
                });
                self.children.insert(id, children);
            }
            IssueAction::UpdateDescription { id, body } => self.update_issue(id, |issue| {
                let before = issue.description().to_string();
                IssuePropertyDiff::Description(IssueDescriptionDiff {
                    before,
                    after: body,
                })
            }),
            IssueAction::UpdateStatus { id, status_id } => self.update_issue(id, |issue| {
                let before = issue.status_id();
                IssuePropertyDiff::StatusId(IssueStatusIdDiff {
                    before,
                    after: status_id,
                })
            }),
            IssueAction::UpdateTracker { id, tracker_id } => self.update_issue(id, |issue| {
                let before = issue.tracker_id();
                IssuePropertyDiff::TrackerId(IssueTrackerIdDiff {
                    before,
                    after: tracker_id,
                })
            }),
            IssueAction::UpdateProject { id, project_id } => {
                self.update_issue_with_diffs(id, |issue| {
                    let mut diffs = vec![IssuePropertyDiff::ProjectId(IssueProjectIdDiff {
                        before: issue.project_id(),
                        after: project_id,
                    })];
                    if let Some(before) = issue.target_version_id() {
                        diffs.push(IssuePropertyDiff::TargetVersionId(
                            IssueTargetVersionIdDiff {
                                before: Some(before),
                                after: None,
                            },
                        ));
                    }
                    if let Some(before) = issue.category_id() {
                        diffs.push(IssuePropertyDiff::CategoryId(IssueCategoryIdDiff {
                            before: Some(before),
                            after: None,
                        }));
                    }
                    diffs
                })
            }
            IssueAction::UpdatePriority { id, priority_id } => self.update_issue(id, |issue| {
                let before = issue.priority_id();
                IssuePropertyDiff::PriorityId(IssuePriorityIdDiff {
                    before,
                    after: priority_id,
                })
            }),
            IssueAction::UpdateAssignedTo { id, assigned_to_id } => {
                self.update_issue(id, |issue| {
                    let before = issue.assigned_to_id();
                    IssuePropertyDiff::AssignedToId(IssueAssignedToIdDiff {
                        before,
                        after: assigned_to_id,
                    })
                })
            }
            IssueAction::UpdateTargetVersion {
                id,
                target_version_id,
            } => self.update_issue(id, |issue| {
                let before = issue.target_version_id();
                IssuePropertyDiff::TargetVersionId(IssueTargetVersionIdDiff {
                    before,
                    after: target_version_id,
                })
            }),
            IssueAction::UpdateCategory { id, category_id } => self.update_issue(id, |issue| {
                let before = issue.category_id();
                IssuePropertyDiff::CategoryId(IssueCategoryIdDiff {
                    before,
                    after: category_id,
                })
            }),
            IssueAction::UpdateDoneRatio { id, done_ratio } => self.update_issue(id, |issue| {
                let before = issue.done_ratio();
                IssuePropertyDiff::DoneRatio(IssueDoneRatioDiff {
                    before,
                    after: done_ratio,
                })
            }),
            IssueAction::UpdateEstimatedHours {
                id,
                estimated_hours,
            } => self.update_issue(id, |issue| {
                let before = issue.estimated_hours();
                IssuePropertyDiff::EstimatedHours(IssueEstimatedHoursDiff {
                    before,
                    after: estimated_hours,
                })
            }),
            IssueAction::UpdateStartDate { id, start_date } => self.update_issue(id, |issue| {
                let before = issue.start_date();
                IssuePropertyDiff::StartDate(IssueStartDateDiff {
                    before,
                    after: start_date,
                })
            }),
            IssueAction::UpdateDueDate { id, due_date } => self.update_issue(id, |issue| {
                let before = issue.due_date();
                IssuePropertyDiff::DueDate(IssueDueDateDiff {
                    before,
                    after: due_date,
                })
            }),
        }
    }

    /// 初回取得の結果を、Issue本体とJournalが揃った状態で登録する。
    pub(super) fn complete_fetch(
        &mut self,
        id: IssueId,
        issue: IssueAggregate,
        children: Vec<IssueChild>,
    ) {
        // 新しい同期結果やローカル編集を遅延した成功で上書きしないよう、
        // Fetching以外への着弾は制御破綻として拒否する。
        match self.entries.get(&id) {
            Some(IssueEntry::Fetching) => {}
            None => panic!("fetch succeeded for issue {id} without an issue state"),
            entry => panic!(
                "fetch succeeded while issue {id} is {}",
                Self::entry_state_name(entry)
            ),
        }
        let actual_id = issue.issue.id;
        if actual_id != id {
            panic!("fetch succeeded with mismatched issue id: requested {id}, got {actual_id}");
        }
        self.assert_fetched_journals_are_valid(id, &issue.journals);
        let journal_states = IssueJournalStates::synced(&issue.journals);
        self.entries.insert(
            id,
            IssueEntry::Synced(IssueEntrySynced {
                loaded: LoadedIssue {
                    issue,
                    journal_states,
                },
                confirmation_failure: None,
            }),
        );
        self.children.insert(id, children);
    }

    /// 詳細取得で得た子Issueの一覧を返す。子一覧を取得していないIssueでは空のsliceを返す。
    pub(super) fn get_issue_children(&self, issue_id: impl Into<IssueId>) -> &[IssueChild] {
        self.children
            .get(&issue_id.into())
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    pub(super) fn consume_journal_fetched_action(&mut self, action: JournalFetchedAction) {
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

    pub(super) fn consume_journal_action(&mut self, action: JournalAction) {
        let issue_id = action.issue_id();
        if matches!(
            action,
            JournalAction::StartLocalUpload { .. }
                | JournalAction::StartRemoteUpload { .. }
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

    pub(super) fn consume_attachment_action(&mut self, action: AttachmentAction) {
        match action {
            AttachmentAction::StartUpload { issue_id, filename } => {
                let entry = self.entries.get(&issue_id);
                match entry {
                    Some(IssueEntry::Synced(IssueEntrySynced { loaded, .. }))
                    | Some(IssueEntry::Edited(IssueEntryEdited { loaded, .. })) => assert!(
                        !loaded.journal_states.has_uploading(),
                        "cannot start attachment upload while a journal of issue {issue_id} is uploading"
                    ),
                    _ => panic!(
                        "cannot start attachment upload while issue {issue_id} is {}",
                        Self::entry_state_name(entry)
                    ),
                }
                assert!(
                    !self.attachment_uploads.contains_key(&issue_id),
                    "cannot start attachment upload while another attachment of issue {issue_id} is uploading"
                );
                self.attachment_uploads.insert(
                    issue_id,
                    AttachmentUpload {
                        filename,
                        stage: AttachmentUploadStage::Uploading,
                    },
                );
            }
            AttachmentAction::UploadSucceeded { issue_id } => self.advance_attachment_upload(
                issue_id,
                AttachmentUploadStage::Uploading,
                AttachmentUploadStage::Attaching,
            ),
            AttachmentAction::AttachSucceeded { issue_id } => self.advance_attachment_upload(
                issue_id,
                AttachmentUploadStage::Attaching,
                AttachmentUploadStage::Confirming,
            ),
            AttachmentAction::ConfirmSucceeded { issue, children } => {
                let issue_id = issue.issue.id;
                let stage = self
                    .attachment_uploads
                    .get(&issue_id)
                    .map(|upload| upload.stage);
                assert_eq!(
                    stage,
                    Some(AttachmentUploadStage::Confirming),
                    "cannot confirm attachment upload of issue {issue_id} at {stage:?}"
                );
                self.take_in_upload_fetch(issue, children, |_| {});
                self.attachment_uploads.remove(&issue_id);
            }
            AttachmentAction::FailUpload { issue_id } => {
                assert!(
                    self.attachment_uploads.remove(&issue_id).is_some(),
                    "cannot fail attachment upload of issue {issue_id} without an upload"
                );
            }
        }
    }

    fn advance_attachment_upload(
        &mut self,
        issue_id: IssueId,
        from: AttachmentUploadStage,
        to: AttachmentUploadStage,
    ) {
        let upload = self.attachment_uploads.get_mut(&issue_id);
        let stage = upload.as_ref().map(|upload| upload.stage);
        assert_eq!(
            stage,
            Some(from),
            "cannot advance attachment upload of issue {issue_id} from {from:?} at {stage:?}"
        );
        upload.unwrap().stage = to;
    }

    /// Journal保存または添付ファイル追加の取得結果を取り込む。`transition`で対象Journalの状態を
    /// 遷移させてから、Issue本体・Journal・子一覧を取得値にする。
    ///
    /// Issue属性の差分は基準値と独立に保持するため、Editedのまま差分を残す。
    fn take_in_upload_fetch(
        &mut self,
        fetched: IssueAggregate,
        children: Vec<IssueChild>,
        transition: impl FnOnce(&mut IssueJournalStates),
    ) {
        let id = fetched.issue.id;
        self.assert_fetched_journals_are_valid(id, &fetched.journals);
        let state_name = Self::entry_state_name(self.entries.get(&id));
        let loaded = match self.entries.get_mut(&id) {
            Some(IssueEntry::Synced(synced)) => {
                // 取得したIssueはPUT後のサーバーの値を含むため、確認の取得の代わりになる。
                synced.confirmation_failure = None;
                &mut synced.loaded
            }
            Some(IssueEntry::Edited(edited)) => &mut edited.loaded,
            _ => panic!("cannot take in an upload result while issue {id} is {state_name}"),
        };
        transition(&mut loaded.journal_states);
        loaded.take_in_fetched(fetched);
        self.children.insert(id, children);
    }

    // Storeへ到達した取得結果のIDと所有関係の不整合は、取得失敗ではなくAction生成側の制御破綻として拒否する。
    fn assert_fetched_journals_are_valid(&self, issue_id: IssueId, journals: &[Journal]) {
        let mut seen: HashSet<JournalId> = HashSet::with_capacity(journals.len());
        for journal in journals {
            let journal_id = journal.id;
            if !seen.insert(journal_id) {
                panic!(
                    "fetched journals for issue {issue_id} contain duplicate journal {journal_id}"
                );
            }
            if journal.issue_id != issue_id {
                panic!(
                    "fetched journal {journal_id} of issue {issue_id} has issue {}",
                    journal.issue_id
                );
            }
        }
        for (other_issue_id, entry) in &self.entries {
            if *other_issue_id == issue_id {
                continue;
            }
            let Some(other) = entry.loaded() else {
                continue;
            };
            if let Some(journal) = other
                .issue
                .journals
                .iter()
                .find(|registered| seen.contains(&registered.id))
            {
                panic!(
                    "remote journal {} is already registered for issue {other_issue_id}",
                    journal.id
                );
            }
        }
    }

    fn try_get_loaded(&self, issue_id: IssueId) -> Option<&LoadedIssue> {
        self.entries.get(&issue_id)?.loaded()
    }

    #[track_caller]
    pub(super) fn get_issue(&self, issue_id: impl Into<IssueId>) -> (IssueView<'_>, IssueState) {
        let issue_id = issue_id.into();
        let entry = self.entries.get(&issue_id);
        match Self::loaded_view(entry) {
            Some(loaded) => loaded,
            None => panic!(
                "cannot get issue {issue_id} while it is {}",
                Self::entry_state_name(entry)
            ),
        }
    }

    pub(super) fn get_issues(&self) -> impl Iterator<Item = (IssueView<'_>, IssueState)> {
        self.entries
            .values()
            .filter_map(|entry| Self::loaded_view(Some(entry)))
    }

    fn loaded_view(entry: Option<&IssueEntry>) -> Option<(IssueView<'_>, IssueState)> {
        match entry? {
            IssueEntry::Synced(IssueEntrySynced { loaded, .. }) => {
                Some((IssueView::new(&loaded.issue, &[]), IssueState::Synced))
            }
            IssueEntry::Edited(IssueEntryEdited { loaded, diffs, .. }) => {
                Some((IssueView::new(&loaded.issue, diffs), IssueState::Edited))
            }
            IssueEntry::Uploading(IssueEntryUploading { loaded, phase }) => Some((
                IssueView::new(&loaded.issue, phase.diffs()),
                IssueState::Uploading,
            )),
            IssueEntry::Fetching | IssueEntry::FetchFailed { .. } => None,
        }
    }

    pub(super) fn get_issue_property_diffs(
        &self,
        issue_id: impl Into<IssueId>,
    ) -> &[IssuePropertyDiff] {
        match self.entries.get(&issue_id.into()) {
            Some(IssueEntry::Edited(IssueEntryEdited { diffs, .. })) => &diffs[..],
            Some(IssueEntry::Uploading(IssueEntryUploading { phase, .. })) => phase.diffs(),
            _ => &[],
        }
    }

    pub(super) fn try_get_issue_upload_conflict(
        &self,
        id: IssueId,
    ) -> Option<(&IssueAggregate, &[IssuePropertyDiff])> {
        match self.entries.get(&id) {
            Some(IssueEntry::Uploading(IssueEntryUploading {
                phase: UploadPhase::Conflicted { conflict, .. },
                ..
            })) => Some((&conflict.server_issue, &conflict.conflicts[..])),
            _ => None,
        }
    }

    pub(super) fn try_get_issue_upload_failure(&self, id: IssueId) -> Option<&str> {
        match self.entries.get(&id) {
            Some(IssueEntry::Edited(IssueEntryEdited {
                failure: Some(failure),
                ..
            })) => Some(failure.as_str()),
            _ => None,
        }
    }

    pub(super) fn try_get_issue_confirmation_failure(&self, id: IssueId) -> Option<&str> {
        match self.entries.get(&id) {
            Some(IssueEntry::Synced(IssueEntrySynced {
                confirmation_failure: Some(failure),
                ..
            })) => Some(failure.as_str()),
            _ => None,
        }
    }

    pub(super) fn try_get_issue_state(&self, issue_id: impl Into<IssueId>) -> Option<IssueState> {
        match self.entries.get(&issue_id.into()) {
            Some(IssueEntry::Synced(_)) => Some(IssueState::Synced),
            Some(IssueEntry::Edited(_)) => Some(IssueState::Edited),
            Some(IssueEntry::Uploading(_)) => Some(IssueState::Uploading),
            _ => None,
        }
    }

    pub(super) fn try_get_issue_fetch_state(
        &self,
        issue_id: impl Into<IssueId>,
    ) -> Option<IssueFetchState> {
        match self.entries.get(&issue_id.into()) {
            Some(IssueEntry::Fetching) => Some(IssueFetchState::Fetching),
            Some(IssueEntry::FetchFailed { message }) => Some(IssueFetchState::FetchFailed {
                message: message.clone(),
            }),
            _ => None,
        }
    }

    /// Issueが取得済みでない場合は空のVecを返す。
    pub(super) fn get_remote_journals(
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
    pub(super) fn get_remote_journal(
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

    pub(super) fn try_get_local_journal(
        &self,
        issue_id: impl Into<IssueId>,
    ) -> Option<&LocalJournalEntry> {
        self.try_get_loaded(issue_id.into())
            .and_then(|loaded| loaded.journal_states.local())
    }

    /// Issueが取得済みでない場合は空のsliceを返す。
    pub(super) fn get_deleted_journals(
        &self,
        issue_id: impl Into<IssueId>,
    ) -> &[DeletedJournalEntry] {
        self.try_get_loaded(issue_id.into())
            .map(|loaded| loaded.journal_states.deleted())
            .unwrap_or(&[])
    }

    pub(super) fn try_get_attachment_upload(
        &self,
        issue_id: impl Into<IssueId>,
    ) -> Option<&AttachmentUpload> {
        self.attachment_uploads.get(&issue_id.into())
    }

    pub(super) fn has_uploading_journal(&self, issue_id: impl Into<IssueId>) -> bool {
        self.try_get_loaded(issue_id.into())
            .is_some_and(|loaded| loaded.journal_states.has_uploading())
    }

    pub(super) fn try_get_remote_journal_upload_conflict(
        &self,
        issue_id: impl Into<IssueId>,
        journal_id: impl Into<JournalId>,
    ) -> Option<(&JournalNotesDiff, &RemoteJournalUploadConflict)> {
        let loaded = self.try_get_loaded(issue_id.into())?;
        match loaded.journal_states.remote_state(journal_id.into())? {
            RemoteJournalState::Uploading {
                diff,
                conflict: Some(conflict),
            } => Some((diff, conflict)),
            _ => None,
        }
    }

    fn entry_state_name(entry: Option<&IssueEntry>) -> &'static str {
        entry.map_or("Unregistered", IssueEntry::state_name)
    }

    /// `step`が受理しない状態として`Err`で返したentryは、元に戻してからpanicする。
    #[track_caller]
    fn transition(
        &mut self,
        id: IssueId,
        operation: &str,
        step: impl FnOnce(IssueEntry) -> Result<IssueEntry, Box<IssueEntry>>,
    ) {
        let Some(entry) = self.entries.remove(&id) else {
            panic!("cannot {operation} while issue {id} is Unregistered");
        };
        match step(entry) {
            Ok(next) => {
                self.entries.insert(id, next);
            }
            Err(entry) => {
                let state_name = entry.state_name();
                self.entries.insert(id, *entry);
                panic!("cannot {operation} while issue {id} is {state_name}");
            }
        }
    }

    fn update_issue(&mut self, id: IssueId, edit: impl FnOnce(IssueView<'_>) -> IssuePropertyDiff) {
        self.update_issue_with_diffs(id, |issue| vec![edit(issue)]);
    }

    /// 1つの操作で複数のpropertyを変更する場合に、変更したproperty分のdiffをまとめて記録する。
    ///
    /// `edit`は編集を反映した現在の値を受け取り、その値を`before`にしたdiffを返す。
    fn update_issue_with_diffs(
        &mut self,
        id: IssueId,
        edit: impl FnOnce(IssueView<'_>) -> Vec<IssuePropertyDiff>,
    ) {
        self.transition(id, "update issue", |entry| {
            let (loaded, mut diffs, failure) = match entry {
                IssueEntry::Synced(IssueEntrySynced { loaded, .. }) => (loaded, Vec::new(), None),
                IssueEntry::Edited(IssueEntryEdited {
                    loaded,
                    diffs,
                    failure,
                }) => (loaded, diffs, failure),
                entry => return Err(Box::new(entry)),
            };
            let edited = edit(IssueView::new(&loaded.issue, &diffs));
            diffs.extend(edited);
            // diffは編集履歴として順に残し、差し引きで変更がなくなった時点でSyncedへ戻す。
            Ok(if fold_property_diffs(&diffs).is_empty() {
                IssueEntry::Synced(IssueEntrySynced {
                    loaded,
                    confirmation_failure: None,
                })
            } else {
                IssueEntry::Edited(IssueEntryEdited {
                    loaded,
                    diffs,
                    failure,
                })
            })
        });
    }
}
