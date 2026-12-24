//! IssueとJournalの取得・編集・保存・失敗・再試行の操作列で、ローカルの変更が失われないことを検査する。

use proptest::collection::vec;
use proptest::prelude::*;
use proptest::strategy::{NewTree, ValueTree};
use proptest::test_runner::{TestCaseError, TestRunner};

use super::{
    Action, DeletedJournalState, IssueAction, IssueFetchState, IssueState, JournalAction,
    JournalFetchedAction, LocalJournalState, RemoteJournalState, Store,
};
use crate::entities::{IssueAggregate, Journal};
use crate::test_support::sample_issue_aggregate;
use crate::vos::id::EntityIdValue;
use crate::vos::issue_property_diff::{IssueDescriptionDiff, IssueStatusIdDiff};
use crate::vos::{IssueId, IssuePropertyDiff, IssueStatusId, JournalId};

const ISSUE_IDS: [u32; 2] = [1, 2];
const INITIAL_JOURNAL_IDS: [&[u32]; 2] = [&[11, 12], &[21]];
const FIRST_NEW_JOURNAL_ID: u32 = 100;
const DESCRIPTIONS: [&str; 3] = ["d0", "d1", "d2"];
const STATUSES: [u32; 3] = [1, 2, 3];
const NOTES: [&str; 3] = ["n0", "n1", "n2"];
const FETCH_FAILURE: &str = "fetch failed";
const CONFIRM_FAILURE: &str = "confirm failed";
const UPLOAD_FAILURE: &str = "upload failed";

const DESCRIPTION: usize = 0;
const STATUS: usize = 1;
const PROPERTIES: [usize; 2] = [DESCRIPTION, STATUS];

/// Issue属性の値は`DESCRIPTIONS`と`STATUSES`の添字で表す。
type Fields = [usize; 2];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Edit {
    before: usize,
    after: usize,
}

impl Edit {
    fn changes(self) -> bool {
        self.before != self.after
    }
}

type Edits = [Option<Edit>; 2];

#[derive(Clone, Debug)]
struct ServerIssue {
    fields: Fields,
    journals: Vec<(u32, String)>,
    /// サーバーで削除したJournal。戻すと同じIDで再び取得結果に現れる。
    removed_journals: Vec<(u32, String)>,
}

#[derive(Debug)]
enum IssueSlot {
    Unregistered,
    Fetching,
    FetchFailed,
    Loaded(Box<Client>),
}

#[derive(Debug)]
struct Client {
    /// 最後に取り込んだサーバーの値。保存前の取得で競合したときは更新しない。
    baseline: Fields,
    /// 属性ごとの、最初の編集前の値と最後に入力した値。
    edits: Edits,
    phase: Phase,
    remotes: Vec<Remote>,
    local: Option<Local>,
    deleted: Vec<Deleted>,
}

#[derive(Debug)]
enum Phase {
    Idle {
        confirm_failed: bool,
    },
    Preflighting {
        send: Edits,
    },
    Conflicted {
        send: Edits,
        conflicts: [bool; 2],
        server: Fields,
    },
    Putting,
    Confirming,
}

#[derive(Debug)]
struct Remote {
    id: u32,
    body: String,
    edit: Option<NotesEdit>,
    stage: RemoteStage,
}

#[derive(Clone, Debug)]
struct NotesEdit {
    before: String,
    after: String,
}

#[derive(Debug)]
enum RemoteStage {
    Idle {
        failed: bool,
    },
    Uploading {
        /// 保存前の取得でサーバーのnotesと比べる編集前の値。競合の続行では競合検出時のサーバーのnotes。
        compared_before: String,
    },
    Conflicted {
        server_notes: String,
    },
    Deleting,
}

#[derive(Debug)]
struct Local {
    notes: String,
    uploading: bool,
    failed: bool,
}

#[derive(Debug)]
struct Deleted {
    original_id: u32,
    notes: String,
    uploading: bool,
    failed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Op {
    StartFetching(usize),
    FailFetch(usize),
    CompleteFetch(usize),
    ServerEditField {
        issue: usize,
        property: usize,
        value: usize,
    },
    ServerEditJournal {
        issue: usize,
        journal_id: u32,
        notes: usize,
    },
    ServerDeleteJournal {
        issue: usize,
        journal_id: u32,
    },
    ServerRestoreJournal {
        issue: usize,
        journal_id: u32,
    },
    EditField {
        issue: usize,
        property: usize,
        value: usize,
    },
    StartUpload(usize),
    FailPreflight(usize),
    FinishPreflight(usize),
    CancelConflict(usize),
    ContinueConflict {
        issue: usize,
        keep_local: [bool; 2],
    },
    FailPut(usize),
    SucceedPut(usize),
    FailConfirm(usize),
    SucceedConfirm(usize),
    RetryConfirm(usize),
    CreateLocal(usize),
    EditLocal {
        issue: usize,
        notes: usize,
    },
    StartLocalUpload(usize),
    FailLocalUpload(usize),
    DiscardLocal(usize),
    CompleteLocalUpload {
        issue: usize,
        fetched: bool,
        /// 生成時に採番したID。縮小で前の投稿が除かれても変わらない。
        posted_id: u32,
    },
    EditRemote {
        issue: usize,
        journal_id: u32,
        notes: usize,
    },
    StartRemoteUpload {
        issue: usize,
        journal_id: u32,
    },
    FailRemoteUpload {
        issue: usize,
        journal_id: u32,
    },
    FinishRemoteUpload {
        issue: usize,
        journal_id: u32,
    },
    CancelRemoteConflict {
        issue: usize,
        journal_id: u32,
    },
    ResumeRemoteUpload {
        issue: usize,
        journal_id: u32,
    },
    StartRemoteDeletion {
        issue: usize,
        journal_id: u32,
    },
    FailRemoteDeletion {
        issue: usize,
        journal_id: u32,
    },
    FinishRemoteDeletion {
        issue: usize,
        journal_id: u32,
        /// 属性の変更履歴を持つJournalとして、notesだけを空にしてサーバーに残すか。
        has_details: bool,
    },
    EditDeleted {
        issue: usize,
        original_id: u32,
        notes: usize,
    },
    DiscardDeleted {
        issue: usize,
        original_id: u32,
    },
    StartDeletedUpload {
        issue: usize,
        original_id: u32,
    },
    FailDeletedUpload {
        issue: usize,
        original_id: u32,
    },
    CompleteDeletedUpload {
        issue: usize,
        original_id: u32,
        fetched: bool,
        /// 生成時に採番したID。縮小で前の投稿が除かれても変わらない。
        posted_id: u32,
    },
}

impl Client {
    fn new(server: &ServerIssue) -> Self {
        Self {
            baseline: server.fields,
            edits: [None, None],
            phase: Phase::Idle {
                confirm_failed: false,
            },
            remotes: server
                .journals
                .iter()
                .map(|(id, notes)| Remote {
                    id: *id,
                    body: notes.clone(),
                    edit: None,
                    stage: RemoteStage::Idle { failed: false },
                })
                .collect(),
            local: None,
            deleted: Vec::new(),
        }
    }

    fn is_idle(&self) -> bool {
        matches!(self.phase, Phase::Idle { .. })
    }

    fn is_edited(&self) -> bool {
        self.edits.iter().flatten().any(|edit| edit.changes())
    }

    fn journal_busy(&self) -> bool {
        self.local.as_ref().is_some_and(|local| local.uploading)
            || self.deleted.iter().any(|deleted| deleted.uploading)
            || self
                .remotes
                .iter()
                .any(|remote| !matches!(remote.stage, RemoteStage::Idle { .. }))
    }

    fn can_start_journal_upload(&self) -> bool {
        self.is_idle() && !self.journal_busy()
    }

    fn remote_mut(&mut self, journal_id: u32) -> &mut Remote {
        self.remotes
            .iter_mut()
            .find(|remote| remote.id == journal_id)
            .expect("op targets a registered remote journal")
    }

    fn deleted_mut(&mut self, original_id: u32) -> &mut Deleted {
        self.deleted
            .iter_mut()
            .find(|deleted| deleted.original_id == original_id)
            .expect("op targets a registered deleted journal")
    }

    /// 取得したJournalの取り込み。未送信の編集は取得値で消さず、消えた編集中のJournalは退避する。
    /// 退避済みの元IDが再び現れたら、サーバーのnotesから退避したnotesへの編集として戻す。
    fn take_in_journals(&mut self, fetched: &[(u32, String)]) {
        let mut kept = Vec::new();
        for mut remote in std::mem::take(&mut self.remotes) {
            match fetched.iter().find(|(id, _)| *id == remote.id) {
                Some((_, notes)) => {
                    if matches!(remote.stage, RemoteStage::Idle { .. }) {
                        remote.body = notes.clone();
                        if remote
                            .edit
                            .as_ref()
                            .is_some_and(|edit| edit.after == *notes)
                        {
                            remote.edit = None;
                            remote.stage = RemoteStage::Idle { failed: false };
                        }
                    }
                    kept.push(remote);
                }
                None => {
                    if let Some(edit) = remote.edit {
                        self.deleted.push(Deleted {
                            original_id: remote.id,
                            notes: edit.after,
                            uploading: false,
                            failed: false,
                        });
                    }
                }
            }
        }
        self.remotes = fetched
            .iter()
            .map(|(id, notes)| {
                if let Some(index) = self
                    .deleted
                    .iter()
                    .position(|deleted| deleted.original_id == *id)
                {
                    let deleted = self.deleted.remove(index);
                    return Remote {
                        id: *id,
                        body: notes.clone(),
                        edit: (deleted.notes != *notes).then(|| NotesEdit {
                            before: notes.clone(),
                            after: deleted.notes,
                        }),
                        stage: RemoteStage::Idle { failed: false },
                    };
                }
                match kept.iter().position(|remote| remote.id == *id) {
                    Some(index) => kept.remove(index),
                    None => Remote {
                        id: *id,
                        body: notes.clone(),
                        edit: None,
                        stage: RemoteStage::Idle { failed: false },
                    },
                }
            })
            .collect();
    }

    /// Journalの保存に伴う取得の取り込み。Issue属性の編集は残し、基準値だけ取得値にする。
    fn take_in_journal_upload_fetch(&mut self, server: &ServerIssue) {
        self.baseline = server.fields;
        if let Phase::Idle { confirm_failed } = &mut self.phase {
            *confirm_failed = false;
        }
        self.take_in_journals(&server.journals);
    }
}

/// 期待値は、Storeの実装を写さずActionのdocに書かれた仕様から組み立てたこのモデルで求める。
struct World {
    servers: [ServerIssue; 2],
    next_journal_id: u32,
    fetches: [IssueSlot; 2],
}

impl World {
    fn new() -> Self {
        let server = |journal_ids: &[u32]| ServerIssue {
            fields: [0, 0],
            journals: journal_ids
                .iter()
                .map(|id| (*id, NOTES[0].to_string()))
                .collect(),
            removed_journals: Vec::new(),
        };
        Self {
            servers: [
                server(INITIAL_JOURNAL_IDS[0]),
                server(INITIAL_JOURNAL_IDS[1]),
            ],
            next_journal_id: FIRST_NEW_JOURNAL_ID,
            fetches: [IssueSlot::Unregistered, IssueSlot::Unregistered],
        }
    }

    fn client(&self, issue: usize) -> Option<&Client> {
        match &self.fetches[issue] {
            IssueSlot::Loaded(client) => Some(client),
            _ => None,
        }
    }

    fn client_mut(&mut self, issue: usize) -> &mut Client {
        match &mut self.fetches[issue] {
            IssueSlot::Loaded(client) => client,
            _ => panic!("op targets a loaded issue"),
        }
    }

    /// 現在の状態で発行できる操作を返す。引数の組合せが多い操作に選択が偏らないよう、種類ごとにまとめる。
    fn executable_ops(&self) -> Vec<Vec<Op>> {
        let mut families: Vec<Vec<Op>> = Vec::new();
        let mut push = |family: Vec<Op>| {
            if !family.is_empty() {
                families.push(family);
            }
        };
        let issues = 0..ISSUE_IDS.len();
        let loaded = |filter: &dyn Fn(&Client) -> bool| -> Vec<usize> {
            (0..ISSUE_IDS.len())
                .filter(|issue| self.client(*issue).is_some_and(filter))
                .collect()
        };

        push(
            issues
                .clone()
                .filter(|issue| {
                    matches!(
                        self.fetches[*issue],
                        IssueSlot::Unregistered | IssueSlot::FetchFailed
                    )
                })
                .map(Op::StartFetching)
                .collect(),
        );
        let fetching: Vec<usize> = issues
            .clone()
            .filter(|issue| matches!(self.fetches[*issue], IssueSlot::Fetching))
            .collect();
        push(fetching.iter().copied().map(Op::FailFetch).collect());
        push(fetching.iter().copied().map(Op::CompleteFetch).collect());

        push(
            issues
                .clone()
                .flat_map(|issue| {
                    PROPERTIES.into_iter().flat_map(move |property| {
                        (0..3).map(move |value| Op::ServerEditField {
                            issue,
                            property,
                            value,
                        })
                    })
                })
                .collect(),
        );
        push(
            issues
                .clone()
                .flat_map(|issue| {
                    self.servers[issue]
                        .journals
                        .iter()
                        .flat_map(move |(id, _)| {
                            (0..NOTES.len()).map(move |notes| Op::ServerEditJournal {
                                issue,
                                journal_id: *id,
                                notes,
                            })
                        })
                })
                .collect(),
        );
        push(
            issues
                .clone()
                .flat_map(|issue| {
                    self.servers[issue].journals.iter().map(move |(id, _)| {
                        Op::ServerDeleteJournal {
                            issue,
                            journal_id: *id,
                        }
                    })
                })
                .collect(),
        );
        push(
            issues
                .clone()
                .flat_map(|issue| {
                    self.servers[issue]
                        .removed_journals
                        .iter()
                        .map(move |(id, _)| Op::ServerRestoreJournal {
                            issue,
                            journal_id: *id,
                        })
                })
                .collect(),
        );

        push(
            loaded(&Client::is_idle)
                .into_iter()
                .flat_map(|issue| {
                    PROPERTIES.into_iter().flat_map(move |property| {
                        (0..3).map(move |value| Op::EditField {
                            issue,
                            property,
                            value,
                        })
                    })
                })
                .collect(),
        );
        push(
            loaded(&|client| client.is_edited() && client.can_start_journal_upload())
                .into_iter()
                .map(Op::StartUpload)
                .collect(),
        );
        let preflighting = loaded(&|client| matches!(client.phase, Phase::Preflighting { .. }));
        push(
            preflighting
                .iter()
                .copied()
                .map(Op::FailPreflight)
                .collect(),
        );
        push(
            preflighting
                .iter()
                .copied()
                .map(Op::FinishPreflight)
                .collect(),
        );
        let conflicted = loaded(&|client| matches!(client.phase, Phase::Conflicted { .. }));
        push(conflicted.iter().copied().map(Op::CancelConflict).collect());
        push(
            conflicted
                .iter()
                .flat_map(|issue| {
                    [[true, true], [true, false], [false, true], [false, false]]
                        .into_iter()
                        .map(|keep_local| Op::ContinueConflict {
                            issue: *issue,
                            keep_local,
                        })
                })
                .collect(),
        );
        let putting = loaded(&|client| matches!(client.phase, Phase::Putting));
        push(putting.iter().copied().map(Op::FailPut).collect());
        push(putting.iter().copied().map(Op::SucceedPut).collect());
        let confirming = loaded(&|client| matches!(client.phase, Phase::Confirming));
        push(confirming.iter().copied().map(Op::FailConfirm).collect());
        push(confirming.iter().copied().map(Op::SucceedConfirm).collect());
        push(
            loaded(&|client| {
                matches!(
                    client.phase,
                    Phase::Idle {
                        confirm_failed: true
                    }
                ) && !client.journal_busy()
            })
            .into_iter()
            .map(Op::RetryConfirm)
            .collect(),
        );

        push(
            loaded(&|client| client.local.is_none())
                .into_iter()
                .map(Op::CreateLocal)
                .collect(),
        );
        push(
            loaded(&|client| client.local.as_ref().is_some_and(|local| !local.uploading))
                .into_iter()
                .flat_map(|issue| (0..NOTES.len()).map(move |notes| Op::EditLocal { issue, notes }))
                .collect(),
        );
        push(
            loaded(&|client| client.local.as_ref().is_some_and(|local| !local.uploading))
                .into_iter()
                .map(Op::DiscardLocal)
                .collect(),
        );
        push(
            loaded(&|client| client.local.is_some() && client.can_start_journal_upload())
                .into_iter()
                .map(Op::StartLocalUpload)
                .collect(),
        );
        let local_uploading =
            loaded(&|client| client.local.as_ref().is_some_and(|local| local.uploading));
        push(
            local_uploading
                .iter()
                .copied()
                .map(Op::FailLocalUpload)
                .collect(),
        );
        push(
            local_uploading
                .iter()
                .flat_map(|issue| {
                    [true, false].map(|fetched| Op::CompleteLocalUpload {
                        issue: *issue,
                        fetched,
                        posted_id: self.next_journal_id,
                    })
                })
                .collect(),
        );

        let remotes = |filter: &dyn Fn(&Client, &Remote) -> bool| -> Vec<(usize, u32)> {
            (0..ISSUE_IDS.len())
                .filter_map(|issue| self.client(issue).map(|client| (issue, client)))
                .flat_map(|(issue, client)| {
                    client
                        .remotes
                        .iter()
                        .filter(|remote| filter(client, remote))
                        .map(move |remote| (issue, remote.id))
                })
                .collect()
        };
        push(
            remotes(&|_, remote| matches!(remote.stage, RemoteStage::Idle { .. }))
                .into_iter()
                .flat_map(|(issue, journal_id)| {
                    (0..NOTES.len()).map(move |notes| Op::EditRemote {
                        issue,
                        journal_id,
                        notes,
                    })
                })
                .collect(),
        );
        push(
            remotes(&|client, remote| remote.edit.is_some() && client.can_start_journal_upload())
                .into_iter()
                .map(|(issue, journal_id)| Op::StartRemoteUpload { issue, journal_id })
                .collect(),
        );
        let remote_uploading =
            remotes(&|_, remote| matches!(remote.stage, RemoteStage::Uploading { .. }));
        push(
            remote_uploading
                .iter()
                .map(|(issue, journal_id)| Op::FailRemoteUpload {
                    issue: *issue,
                    journal_id: *journal_id,
                })
                .collect(),
        );
        push(
            remote_uploading
                .iter()
                .map(|(issue, journal_id)| Op::FinishRemoteUpload {
                    issue: *issue,
                    journal_id: *journal_id,
                })
                .collect(),
        );
        let remote_conflicted =
            remotes(&|_, remote| matches!(remote.stage, RemoteStage::Conflicted { .. }));
        push(
            remote_conflicted
                .iter()
                .map(|(issue, journal_id)| Op::CancelRemoteConflict {
                    issue: *issue,
                    journal_id: *journal_id,
                })
                .collect(),
        );
        push(
            remote_conflicted
                .iter()
                .map(|(issue, journal_id)| Op::ResumeRemoteUpload {
                    issue: *issue,
                    journal_id: *journal_id,
                })
                .collect(),
        );

        push(
            remotes(&|client, _| client.can_start_journal_upload())
                .into_iter()
                .map(|(issue, journal_id)| Op::StartRemoteDeletion { issue, journal_id })
                .collect(),
        );
        let remote_deleting = remotes(&|_, remote| matches!(remote.stage, RemoteStage::Deleting));
        push(
            remote_deleting
                .iter()
                .map(|(issue, journal_id)| Op::FailRemoteDeletion {
                    issue: *issue,
                    journal_id: *journal_id,
                })
                .collect(),
        );
        push(
            remote_deleting
                .iter()
                .flat_map(|(issue, journal_id)| {
                    [true, false].map(|has_details| Op::FinishRemoteDeletion {
                        issue: *issue,
                        journal_id: *journal_id,
                        has_details,
                    })
                })
                .collect(),
        );

        let deleted = |filter: &dyn Fn(&Client, &Deleted) -> bool| -> Vec<(usize, u32)> {
            (0..ISSUE_IDS.len())
                .filter_map(|issue| self.client(issue).map(|client| (issue, client)))
                .flat_map(|(issue, client)| {
                    client
                        .deleted
                        .iter()
                        .filter(|deleted| filter(client, deleted))
                        .map(move |deleted| (issue, deleted.original_id))
                })
                .collect()
        };
        let deleted_pending = deleted(&|_, deleted| !deleted.uploading);
        push(
            deleted_pending
                .iter()
                .flat_map(|(issue, original_id)| {
                    (0..NOTES.len()).map(|notes| Op::EditDeleted {
                        issue: *issue,
                        original_id: *original_id,
                        notes,
                    })
                })
                .collect(),
        );
        push(
            deleted_pending
                .iter()
                .map(|(issue, original_id)| Op::DiscardDeleted {
                    issue: *issue,
                    original_id: *original_id,
                })
                .collect(),
        );
        push(
            deleted(&|client, deleted| !deleted.uploading && client.can_start_journal_upload())
                .into_iter()
                .map(|(issue, original_id)| Op::StartDeletedUpload { issue, original_id })
                .collect(),
        );
        let deleted_uploading = deleted(&|_, deleted| deleted.uploading);
        push(
            deleted_uploading
                .iter()
                .map(|(issue, original_id)| Op::FailDeletedUpload {
                    issue: *issue,
                    original_id: *original_id,
                })
                .collect(),
        );
        push(
            deleted_uploading
                .iter()
                .flat_map(|(issue, original_id)| {
                    [true, false].map(|fetched| Op::CompleteDeletedUpload {
                        issue: *issue,
                        original_id: *original_id,
                        fetched,
                        posted_id: self.next_journal_id,
                    })
                })
                .collect(),
        );
        families
    }

    /// 投稿のIDは生成時に記録した値を使うため、発行できるかの判定では比べない。
    fn can_apply(&self, op: &Op) -> bool {
        let mut op = op.clone();
        if let Op::CompleteLocalUpload { posted_id, .. }
        | Op::CompleteDeletedUpload { posted_id, .. } = &mut op
        {
            *posted_id = self.next_journal_id;
        }
        self.executable_ops()
            .iter()
            .flatten()
            .any(|executable| *executable == op)
    }

    fn pick(&self, seed: u32) -> Op {
        let families = self.executable_ops();
        let family = &families[seed as usize % families.len()];
        family[(seed as usize / families.len()) % family.len()].clone()
    }

    fn snapshot(&self, issue: usize) -> IssueAggregate {
        let server = &self.servers[issue];
        let mut aggregate = sample_issue_aggregate(
            ISSUE_IDS[issue],
            "issue",
            IssueStatusId::new(STATUSES[server.fields[STATUS]]),
            None,
            None,
            None,
            0,
        );
        aggregate.issue.description = DESCRIPTIONS[server.fields[DESCRIPTION]].to_string();
        aggregate.journals = server
            .journals
            .iter()
            .map(|(id, notes)| Journal {
                id: JournalId::new(*id),
                issue_id: IssueId::new(ISSUE_IDS[issue]),
                user: "user1".to_string(),
                updated_on: None,
                details: vec![],
                notes: notes.clone(),
            })
            .collect();
        aggregate
    }

    fn post_journal(&mut self, issue: usize, posted_id: u32, notes: String) {
        self.servers[issue].journals.push((posted_id, notes));
        self.next_journal_id = posted_id + 1;
    }

    /// モデルを進め、同じ操作をStoreへ発行するActionを返す。
    fn apply(&mut self, op: &Op) -> Vec<Action> {
        match *op {
            Op::StartFetching(issue) => {
                self.fetches[issue] = IssueSlot::Fetching;
                vec![IssueAction::StartFetching { id: id(issue) }.into()]
            }
            Op::FailFetch(issue) => {
                self.fetches[issue] = IssueSlot::FetchFailed;
                vec![
                    IssueAction::FetchFailed {
                        id: id(issue),
                        message: FETCH_FAILURE.to_string(),
                    }
                    .into(),
                ]
            }
            Op::CompleteFetch(issue) => {
                self.fetches[issue] =
                    IssueSlot::Loaded(Box::new(Client::new(&self.servers[issue])));
                vec![Action::IssueFetchSucceeded {
                    id: id(issue),
                    issue: self.snapshot(issue),
                    children: vec![],
                }]
            }
            Op::ServerEditField {
                issue,
                property,
                value,
            } => {
                self.servers[issue].fields[property] = value;
                vec![]
            }
            Op::ServerEditJournal {
                issue,
                journal_id,
                notes,
            } => {
                let journal = self.servers[issue]
                    .journals
                    .iter_mut()
                    .find(|(id, _)| *id == journal_id)
                    .expect("op targets a journal on the server");
                journal.1 = NOTES[notes].to_string();
                vec![]
            }
            Op::ServerDeleteJournal { issue, journal_id } => {
                let server = &mut self.servers[issue];
                let index = server
                    .journals
                    .iter()
                    .position(|(id, _)| *id == journal_id)
                    .expect("op targets a journal on the server");
                let journal = server.journals.remove(index);
                server.removed_journals.push(journal);
                vec![]
            }
            Op::ServerRestoreJournal { issue, journal_id } => {
                let server = &mut self.servers[issue];
                let index = server
                    .removed_journals
                    .iter()
                    .position(|(id, _)| *id == journal_id)
                    .expect("op targets a removed journal");
                let journal = server.removed_journals.remove(index);
                let position = server
                    .journals
                    .iter()
                    .position(|(id, _)| *id > journal_id)
                    .unwrap_or(server.journals.len());
                server.journals.insert(position, journal);
                vec![]
            }
            Op::EditField {
                issue,
                property,
                value,
            } => {
                let client = self.client_mut(issue);
                let before = match client.edits[property] {
                    Some(edit) => edit.before,
                    None => client.baseline[property],
                };
                client.edits[property] = Some(Edit {
                    before,
                    after: value,
                });
                // 差し引きで変更がなくなったらSyncedへ戻り、編集の記録も消える。
                if !client.is_edited() {
                    client.edits = [None, None];
                }
                client.phase = Phase::Idle {
                    confirm_failed: false,
                };
                vec![edit_action(issue, property, value)]
            }
            Op::StartUpload(issue) => {
                let client = self.client_mut(issue);
                let send = client.edits.map(|edit| edit.filter(|edit| edit.changes()));
                client.phase = Phase::Preflighting { send };
                vec![IssueAction::StartUpload { id: id(issue) }.into()]
            }
            Op::FailPreflight(issue) | Op::FailPut(issue) => {
                self.client_mut(issue).phase = Phase::Idle {
                    confirm_failed: false,
                };
                vec![IssueAction::FailUpload { id: id(issue) }.into()]
            }
            Op::FinishPreflight(issue) => {
                let server = self.servers[issue].clone();
                let server_issue = self.snapshot(issue);
                let client = self.client_mut(issue);
                let Phase::Preflighting { send } = client.phase else {
                    unreachable!("op is offered only while preflighting");
                };
                let conflicts = PROPERTIES.map(|property| {
                    send[property].is_some_and(|edit| {
                        let value = server.fields[property];
                        value != edit.before && value != edit.after
                    })
                });
                client.take_in_journals(&server.journals);
                if conflicts.contains(&true) {
                    client.phase = Phase::Conflicted {
                        send,
                        conflicts,
                        server: server.fields,
                    };
                    let mut conflicting = send;
                    for property in PROPERTIES {
                        if !conflicts[property] {
                            conflicting[property] = None;
                        }
                    }
                    vec![
                        IssueAction::UploadConflictsDetected {
                            server_issue,
                            conflicts: diffs(&conflicting),
                            children: vec![],
                        }
                        .into(),
                    ]
                } else {
                    client.baseline = server.fields;
                    client.edits = send;
                    client.phase = Phase::Putting;
                    vec![
                        IssueAction::UploadPreflightSucceeded {
                            server_issue,
                            children: vec![],
                            diffs: diffs(&send),
                        }
                        .into(),
                    ]
                }
            }
            Op::CancelConflict(issue) => {
                self.client_mut(issue).phase = Phase::Idle {
                    confirm_failed: false,
                };
                vec![IssueAction::CancelUpload { id: id(issue) }.into()]
            }
            Op::ContinueConflict { issue, keep_local } => {
                let client = self.client_mut(issue);
                let Phase::Conflicted {
                    send,
                    conflicts,
                    server,
                } = client.phase
                else {
                    unreachable!("op is offered only while conflicted");
                };
                // 競合の続行と同じく、今回競合しなかった属性は前回の再試行の値ではなくStoreが保持する元のdiffで送る。
                let mut retry = client.edits.map(|edit| edit.filter(|edit| edit.changes()));
                for property in PROPERTIES {
                    if let (true, Some(edit)) = (conflicts[property], send[property]) {
                        retry[property] = Some(if keep_local[property] {
                            Edit {
                                before: server[property],
                                after: edit.after,
                            }
                        } else {
                            Edit {
                                before: edit.before,
                                after: server[property],
                            }
                        });
                    }
                }
                client.phase = Phase::Preflighting { send: retry };
                vec![IssueAction::ClearUploadConflicts { id: id(issue) }.into()]
            }
            Op::SucceedPut(issue) => {
                let sent = self.client(issue).expect("loaded").edits;
                for property in PROPERTIES {
                    if let Some(edit) = sent[property] {
                        self.servers[issue].fields[property] = edit.after;
                    }
                }
                let client = self.client_mut(issue);
                for property in PROPERTIES {
                    if let Some(edit) = sent[property] {
                        client.baseline[property] = edit.after;
                    }
                }
                client.edits = [None, None];
                client.phase = Phase::Confirming;
                vec![
                    IssueAction::UploadPutSucceeded {
                        id: id(issue),
                        diffs: diffs(&sent),
                    }
                    .into(),
                ]
            }
            Op::FailConfirm(issue) => {
                self.client_mut(issue).phase = Phase::Idle {
                    confirm_failed: true,
                };
                vec![
                    IssueAction::UploadConfirmFailed {
                        id: id(issue),
                        message: CONFIRM_FAILURE.to_string(),
                    }
                    .into(),
                ]
            }
            Op::RetryConfirm(issue) => {
                self.client_mut(issue).phase = Phase::Confirming;
                vec![IssueAction::RetryUploadConfirmation { id: id(issue) }.into()]
            }
            Op::SucceedConfirm(issue) => {
                let server = self.servers[issue].clone();
                let confirmed = self.snapshot(issue);
                let client = self.client_mut(issue);
                client.baseline = server.fields;
                client.phase = Phase::Idle {
                    confirm_failed: false,
                };
                client.take_in_journals(&server.journals);
                vec![
                    IssueAction::UploadSucceeded {
                        issue: confirmed,
                        children: vec![],
                    }
                    .into(),
                ]
            }
            Op::CreateLocal(issue) => {
                self.client_mut(issue).local = Some(Local {
                    notes: String::new(),
                    uploading: false,
                    failed: false,
                });
                vec![
                    JournalAction::CreateLocal {
                        issue_id: id(issue),
                    }
                    .into(),
                ]
            }
            Op::EditLocal { issue, notes } => {
                let local = self.client_mut(issue).local.as_mut().expect("local");
                local.notes = NOTES[notes].to_string();
                local.failed = false;
                vec![
                    JournalAction::EditLocalNotes {
                        issue_id: id(issue),
                        notes: NOTES[notes].to_string(),
                    }
                    .into(),
                ]
            }
            Op::StartLocalUpload(issue) => {
                let local = self.client_mut(issue).local.as_mut().expect("local");
                local.uploading = true;
                local.failed = false;
                vec![
                    JournalAction::StartLocalUpload {
                        issue_id: id(issue),
                    }
                    .into(),
                ]
            }
            Op::FailLocalUpload(issue) => {
                let local = self.client_mut(issue).local.as_mut().expect("local");
                local.uploading = false;
                local.failed = true;
                vec![
                    JournalAction::FailLocalUpload {
                        issue_id: id(issue),
                        message: UPLOAD_FAILURE.to_string(),
                    }
                    .into(),
                ]
            }
            Op::DiscardLocal(issue) => {
                self.client_mut(issue).local = None;
                vec![
                    JournalAction::DiscardLocal {
                        issue_id: id(issue),
                    }
                    .into(),
                ]
            }
            Op::CompleteLocalUpload {
                issue,
                fetched,
                posted_id,
            } => {
                let local = self.client_mut(issue).local.take().expect("local");
                self.post_journal(issue, posted_id, local.notes);
                if fetched {
                    let server = self.servers[issue].clone();
                    let snapshot = self.snapshot(issue);
                    self.client_mut(issue).take_in_journal_upload_fetch(&server);
                    vec![
                        JournalFetchedAction::CompleteLocalUploadWithFetched {
                            issue: snapshot,
                            children: vec![],
                        }
                        .into(),
                    ]
                } else {
                    vec![
                        JournalAction::CompleteLocalUploadWithoutFetch {
                            issue_id: id(issue),
                        }
                        .into(),
                    ]
                }
            }
            Op::EditRemote {
                issue,
                journal_id,
                notes,
            } => {
                let remote = self.client_mut(issue).remote_mut(journal_id);
                let before = match &remote.edit {
                    Some(edit) => edit.before.clone(),
                    None => remote.body.clone(),
                };
                let after = NOTES[notes].to_string();
                remote.edit = (before != after).then_some(NotesEdit { before, after });
                remote.stage = RemoteStage::Idle { failed: false };
                vec![
                    JournalAction::EditRemoteNotes {
                        issue_id: id(issue),
                        journal_id: JournalId::new(journal_id),
                        notes: NOTES[notes].to_string(),
                    }
                    .into(),
                ]
            }
            Op::StartRemoteUpload { issue, journal_id } => {
                let remote = self.client_mut(issue).remote_mut(journal_id);
                let edit = remote.edit.as_ref().expect("uploading remote has an edit");
                remote.stage = RemoteStage::Uploading {
                    compared_before: edit.before.clone(),
                };
                vec![
                    JournalAction::StartRemoteUpload {
                        issue_id: id(issue),
                        journal_id: JournalId::new(journal_id),
                    }
                    .into(),
                ]
            }
            Op::FailRemoteUpload { issue, journal_id } => {
                self.client_mut(issue).remote_mut(journal_id).stage =
                    RemoteStage::Idle { failed: true };
                vec![
                    JournalAction::FailRemoteUpload {
                        issue_id: id(issue),
                        journal_id: JournalId::new(journal_id),
                        message: UPLOAD_FAILURE.to_string(),
                    }
                    .into(),
                ]
            }
            Op::FinishRemoteUpload { issue, journal_id } => {
                self.finish_remote_upload(issue, journal_id)
            }
            Op::CancelRemoteConflict { issue, journal_id } => {
                self.client_mut(issue).remote_mut(journal_id).stage =
                    RemoteStage::Idle { failed: false };
                vec![
                    JournalAction::CancelRemoteUploadConflict {
                        issue_id: id(issue),
                        journal_id: JournalId::new(journal_id),
                    }
                    .into(),
                ]
            }
            Op::ResumeRemoteUpload { issue, journal_id } => {
                let remote = self.client_mut(issue).remote_mut(journal_id);
                let RemoteStage::Conflicted { server_notes } = &remote.stage else {
                    unreachable!("op is offered only while conflicted");
                };
                remote.stage = RemoteStage::Uploading {
                    compared_before: server_notes.clone(),
                };
                vec![
                    JournalAction::ResumeRemoteUpload {
                        issue_id: id(issue),
                        journal_id: JournalId::new(journal_id),
                    }
                    .into(),
                ]
            }
            Op::StartRemoteDeletion { issue, journal_id } => {
                let remote = self.client_mut(issue).remote_mut(journal_id);
                remote.edit = None;
                remote.stage = RemoteStage::Deleting;
                vec![
                    JournalAction::StartRemoteDeletion {
                        issue_id: id(issue),
                        journal_id: JournalId::new(journal_id),
                    }
                    .into(),
                ]
            }
            Op::FailRemoteDeletion { issue, journal_id } => {
                self.client_mut(issue).remote_mut(journal_id).stage =
                    RemoteStage::Idle { failed: false };
                vec![
                    JournalAction::FailRemoteDeletion {
                        issue_id: id(issue),
                        journal_id: JournalId::new(journal_id),
                    }
                    .into(),
                ]
            }
            Op::FinishRemoteDeletion {
                issue,
                journal_id,
                has_details,
            } => self.finish_remote_deletion(issue, journal_id, has_details),
            Op::EditDeleted {
                issue,
                original_id,
                notes,
            } => {
                let deleted = self.client_mut(issue).deleted_mut(original_id);
                deleted.notes = NOTES[notes].to_string();
                deleted.failed = false;
                vec![
                    JournalAction::EditDeletedNotes {
                        issue_id: id(issue),
                        original_id: JournalId::new(original_id),
                        notes: NOTES[notes].to_string(),
                    }
                    .into(),
                ]
            }
            Op::DiscardDeleted { issue, original_id } => {
                self.client_mut(issue)
                    .deleted
                    .retain(|deleted| deleted.original_id != original_id);
                vec![
                    JournalAction::DiscardDeleted {
                        issue_id: id(issue),
                        original_id: JournalId::new(original_id),
                    }
                    .into(),
                ]
            }
            Op::StartDeletedUpload { issue, original_id } => {
                let deleted = self.client_mut(issue).deleted_mut(original_id);
                deleted.uploading = true;
                deleted.failed = false;
                vec![
                    JournalAction::StartDeletedUpload {
                        issue_id: id(issue),
                        original_id: JournalId::new(original_id),
                    }
                    .into(),
                ]
            }
            Op::FailDeletedUpload { issue, original_id } => {
                let deleted = self.client_mut(issue).deleted_mut(original_id);
                deleted.uploading = false;
                deleted.failed = true;
                vec![
                    JournalAction::FailDeletedUpload {
                        issue_id: id(issue),
                        original_id: JournalId::new(original_id),
                        message: UPLOAD_FAILURE.to_string(),
                    }
                    .into(),
                ]
            }
            Op::CompleteDeletedUpload {
                issue,
                original_id,
                fetched,
                posted_id,
            } => {
                let client = self.client_mut(issue);
                let index = client
                    .deleted
                    .iter()
                    .position(|deleted| deleted.original_id == original_id)
                    .expect("deleted");
                let deleted = client.deleted.remove(index);
                self.post_journal(issue, posted_id, deleted.notes);
                if fetched {
                    let server = self.servers[issue].clone();
                    let snapshot = self.snapshot(issue);
                    self.client_mut(issue).take_in_journal_upload_fetch(&server);
                    vec![
                        JournalFetchedAction::CompleteDeletedUploadWithFetched {
                            original_id: JournalId::new(original_id),
                            issue: snapshot,
                            children: vec![],
                        }
                        .into(),
                    ]
                } else {
                    vec![
                        JournalAction::CompleteDeletedUploadWithoutFetch {
                            issue_id: id(issue),
                            original_id: JournalId::new(original_id),
                        }
                        .into(),
                    ]
                }
            }
        }
    }

    /// 保存前の取得の結果で、退避・競合・保存完了のいずれかへ進める。
    fn finish_remote_upload(&mut self, issue: usize, journal_id: u32) -> Vec<Action> {
        let server_notes = self.servers[issue]
            .journals
            .iter()
            .find(|(id, _)| *id == journal_id)
            .map(|(_, notes)| notes.clone());
        let remote = self.client_mut(issue).remote_mut(journal_id);
        let edit = remote.edit.clone().expect("uploading remote has an edit");
        let RemoteStage::Uploading { compared_before } = &remote.stage else {
            unreachable!("op is offered only while uploading");
        };
        match server_notes {
            None => {
                remote.stage = RemoteStage::Idle { failed: false };
                let server = self.servers[issue].clone();
                let snapshot = self.snapshot(issue);
                self.client_mut(issue).take_in_journal_upload_fetch(&server);
                vec![
                    JournalFetchedAction::EvacuateMissingRemoteUpload {
                        journal_id: JournalId::new(journal_id),
                        notes: edit.after,
                        issue: snapshot,
                        children: vec![],
                    }
                    .into(),
                ]
            }
            Some(server_notes)
                if server_notes != *compared_before && server_notes != edit.after =>
            {
                remote.stage = RemoteStage::Conflicted {
                    server_notes: server_notes.clone(),
                };
                let server = self.servers[issue].clone();
                let snapshot = self.snapshot(issue);
                self.client_mut(issue).take_in_journal_upload_fetch(&server);
                vec![
                    JournalFetchedAction::DetectRemoteUploadConflict {
                        journal_id: JournalId::new(journal_id),
                        issue: snapshot,
                        children: vec![],
                    }
                    .into(),
                ]
            }
            Some(_) => {
                remote.stage = RemoteStage::Idle { failed: false };
                remote.edit = None;
                let journal = self.servers[issue]
                    .journals
                    .iter_mut()
                    .find(|(id, _)| *id == journal_id)
                    .expect("checked above");
                journal.1 = edit.after;
                let server = self.servers[issue].clone();
                let snapshot = self.snapshot(issue);
                self.client_mut(issue).take_in_journal_upload_fetch(&server);
                vec![
                    JournalFetchedAction::CompleteRemoteUpload {
                        journal_id: JournalId::new(journal_id),
                        issue: snapshot,
                        children: vec![],
                    }
                    .into(),
                ]
            }
        }
    }

    /// 削除前の取得でnotesが最後の取得値から変わっていれば中止し、それ以外は削除を完了する。
    fn finish_remote_deletion(
        &mut self,
        issue: usize,
        journal_id: u32,
        has_details: bool,
    ) -> Vec<Action> {
        let journals = &mut self.servers[issue].journals;
        let index = journals.iter().position(|(id, _)| *id == journal_id);
        let server_notes = index.map(|index| journals[index].1.clone());
        let remote = self.client_mut(issue).remote_mut(journal_id);
        remote.stage = RemoteStage::Idle { failed: false };
        let aborted = server_notes.is_some_and(|notes| notes != remote.body);
        if !aborted {
            let journals = &mut self.servers[issue].journals;
            match index {
                Some(index) if has_details => journals[index].1 = String::new(),
                Some(index) => {
                    journals.remove(index);
                }
                None => {}
            }
        }
        let server = self.servers[issue].clone();
        let snapshot = self.snapshot(issue);
        self.client_mut(issue).take_in_journal_upload_fetch(&server);
        let journal_id = JournalId::new(journal_id);
        let action = if aborted {
            JournalFetchedAction::AbortRemoteDeletion {
                journal_id,
                issue: snapshot,
                children: vec![],
            }
        } else {
            JournalFetchedAction::CompleteRemoteDeletion {
                journal_id,
                issue: snapshot,
                children: vec![],
            }
        };
        vec![action.into()]
    }

    fn check(&self, store: &Store) -> Result<(), TestCaseError> {
        for (issue, fetch) in self.fetches.iter().enumerate() {
            let id = id(issue);
            match fetch {
                IssueSlot::Unregistered => {
                    prop_assert_eq!(store.try_get_issue_state(id), None);
                    prop_assert_eq!(store.try_get_issue_fetch_state(id), None);
                }
                IssueSlot::Fetching => prop_assert_eq!(
                    store.try_get_issue_fetch_state(id),
                    Some(IssueFetchState::Fetching)
                ),
                IssueSlot::FetchFailed => prop_assert_eq!(
                    store.try_get_issue_fetch_state(id),
                    Some(IssueFetchState::FetchFailed {
                        message: FETCH_FAILURE.to_string()
                    })
                ),
                IssueSlot::Loaded(client) => {
                    check_issue(store, id, client)?;
                    check_journals(store, id, client)?;
                }
            }
        }
        Ok(())
    }
}

fn check_issue(store: &Store, id: IssueId, client: &Client) -> Result<(), TestCaseError> {
    let (view, state) = store.get_issue(id);
    let expected_state = match client.phase {
        Phase::Idle { .. } if client.is_edited() => IssueState::Edited,
        Phase::Idle { .. } => IssueState::Synced,
        _ => IssueState::Uploading,
    };
    prop_assert_eq!(state, expected_state);
    let shown = [
        description_index(view.description()),
        status_index(view.status_id()),
    ];
    for property in PROPERTIES {
        match client.edits[property] {
            Some(edit) if edit.changes() => prop_assert_eq!(
                shown[property],
                Some(edit.after),
                "property {} must show the last local input",
                property
            ),
            // 差し引きで変更のない属性は、取得値と最後の入力のどちらを表示しても仕様に反しない。
            Some(edit) => prop_assert!(
                shown[property] == Some(edit.after)
                    || shown[property] == Some(client.baseline[property]),
                "property {} must show the last local input or the fetched value, got {:?}",
                property,
                shown[property]
            ),
            None => prop_assert_eq!(
                shown[property],
                Some(client.baseline[property]),
                "property {} must show the fetched value",
                property
            ),
        }
    }
    prop_assert_eq!(
        store.get_issue_property_diffs(id).is_empty(),
        client.edits.iter().all(Option::is_none)
    );
    // 保存の再試行はStoreのdiffから送信内容を作るため、空かどうかだけでなく属性ごとの値まで比べる。
    prop_assert_eq!(
        sent_edits(store.get_issue_property_diffs(id))?,
        client.edits.map(|edit| edit.filter(|edit| edit.changes()))
    );
    match &client.phase {
        Phase::Conflicted {
            send,
            conflicts,
            server,
        } => {
            let (server_issue, conflict_diffs) = store
                .try_get_issue_upload_conflict(id)
                .expect("conflicted issue keeps the conflict");
            prop_assert_eq!(
                server_issue.issue.description.as_str(),
                DESCRIPTIONS[server[DESCRIPTION]]
            );
            prop_assert_eq!(
                server_issue.issue.status_id,
                IssueStatusId::new(STATUSES[server[STATUS]])
            );
            // 競合の続行は競合diffから再試行の値を作るため、属性の有無だけでなく前後の値まで比べる。
            let expected =
                PROPERTIES.map(|property| send[property].filter(|_| conflicts[property]));
            prop_assert_eq!(conflict_diffs.len(), expected.iter().flatten().count());
            prop_assert_eq!(sent_edits(conflict_diffs)?, expected);
        }
        _ => prop_assert!(store.try_get_issue_upload_conflict(id).is_none()),
    }
    let confirm_failed = matches!(
        client.phase,
        Phase::Idle {
            confirm_failed: true
        }
    );
    prop_assert_eq!(
        store.try_get_issue_confirmation_failure(id),
        confirm_failed.then_some(CONFIRM_FAILURE)
    );
    Ok(())
}

fn check_journals(store: &Store, id: IssueId, client: &Client) -> Result<(), TestCaseError> {
    match (&client.local, store.try_get_local_journal(id)) {
        (None, None) => {}
        (Some(local), Some(entry)) => {
            prop_assert_eq!(&entry.journal.notes, &local.notes);
            match &entry.state {
                LocalJournalState::Uploading => prop_assert!(local.uploading),
                LocalJournalState::LocalOnly { failure } => {
                    prop_assert!(!local.uploading);
                    prop_assert_eq!(failure.is_some(), local.failed);
                }
            }
        }
        (expected, actual) => prop_assert!(
            false,
            "local journal: expected {:?}, got {:?}",
            expected,
            actual
        ),
    }

    let remotes = store.get_remote_journals(id);
    let ids: Vec<u32> = remotes.iter().map(|view| view.journal.id.get()).collect();
    let expected_ids: Vec<u32> = client.remotes.iter().map(|remote| remote.id).collect();
    prop_assert_eq!(ids, expected_ids);
    for (view, remote) in remotes.iter().zip(&client.remotes) {
        prop_assert_eq!(&view.journal.notes, &remote.body);
        match (view.state, &remote.edit, &remote.stage) {
            (RemoteJournalState::Synced, None, RemoteStage::Idle { .. }) => {}
            (
                RemoteJournalState::Edited { diff, failure },
                Some(edit),
                RemoteStage::Idle { failed },
            ) => {
                prop_assert_eq!(&diff.before, &edit.before);
                prop_assert_eq!(&diff.after, &edit.after);
                prop_assert_eq!(failure.is_some(), *failed);
            }
            (RemoteJournalState::Uploading { diff }, Some(edit), RemoteStage::Uploading { .. }) => {
                prop_assert_eq!(&diff.after, &edit.after);
            }
            (
                RemoteJournalState::Conflicted { diff, conflict },
                Some(edit),
                RemoteStage::Conflicted { server_notes },
            ) => {
                prop_assert_eq!(&diff.after, &edit.after);
                prop_assert_eq!(&conflict.server_notes, server_notes);
            }
            (RemoteJournalState::Deleting, None, RemoteStage::Deleting) => {}
            (actual, edit, stage) => prop_assert!(
                false,
                "remote journal {}: expected {:?} {:?}, got {:?}",
                remote.id,
                edit,
                stage,
                actual
            ),
        }
    }

    let deleted = store.get_deleted_journals(id);
    prop_assert_eq!(deleted.len(), client.deleted.len());
    for (entry, expected) in deleted.iter().zip(&client.deleted) {
        prop_assert_eq!(entry.original_id, JournalId::new(expected.original_id));
        prop_assert_eq!(&entry.notes, &expected.notes);
        match &entry.state {
            DeletedJournalState::Uploading => prop_assert!(expected.uploading),
            DeletedJournalState::Pending { failure } => {
                prop_assert!(!expected.uploading);
                prop_assert_eq!(failure.is_some(), expected.failed);
            }
        }
    }
    Ok(())
}

/// diffを属性ごとに最初の編集前と最後の編集後へまとめ、差し引きで変更のない属性を除く。
fn sent_edits(diffs: &[IssuePropertyDiff]) -> Result<Edits, TestCaseError> {
    let mut edits: Edits = [None, None];
    for diff in diffs {
        let (property, before, after) = match diff {
            IssuePropertyDiff::Description(diff) => (
                DESCRIPTION,
                description_index(&diff.before),
                description_index(&diff.after),
            ),
            IssuePropertyDiff::StatusId(diff) => {
                (STATUS, status_index(diff.before), status_index(diff.after))
            }
            diff => return Err(TestCaseError::fail(format!("unexpected diff {diff:?}"))),
        };
        let (Some(before), Some(after)) = (before, after) else {
            return Err(TestCaseError::fail(format!(
                "diff {diff:?} has a value the model never sets"
            )));
        };
        let before = edits[property].map_or(before, |edit| edit.before);
        edits[property] = Some(Edit { before, after });
    }
    Ok(edits.map(|edit| edit.filter(|edit| edit.changes())))
}

fn id(issue: usize) -> IssueId {
    IssueId::new(ISSUE_IDS[issue])
}

fn description_index(description: &str) -> Option<usize> {
    DESCRIPTIONS.iter().position(|value| *value == description)
}

fn status_index(status_id: IssueStatusId) -> Option<usize> {
    STATUSES
        .iter()
        .position(|value| IssueStatusId::new(*value) == status_id)
}

fn edit_action(issue: usize, property: usize, value: usize) -> Action {
    match property {
        DESCRIPTION => IssueAction::UpdateDescription {
            id: id(issue),
            body: DESCRIPTIONS[value].to_string(),
        },
        _ => IssueAction::UpdateStatus {
            id: id(issue),
            status_id: IssueStatusId::new(STATUSES[value]),
        },
    }
    .into()
}

fn diffs(edits: &Edits) -> Vec<IssuePropertyDiff> {
    let mut diffs = Vec::new();
    if let Some(edit) = edits[DESCRIPTION] {
        diffs.push(IssuePropertyDiff::Description(IssueDescriptionDiff {
            before: DESCRIPTIONS[edit.before].to_string(),
            after: DESCRIPTIONS[edit.after].to_string(),
        }));
    }
    if let Some(edit) = edits[STATUS] {
        diffs.push(IssuePropertyDiff::StatusId(IssueStatusIdDiff {
            before: IssueStatusId::new(STATUSES[edit.before]),
            after: IssueStatusId::new(STATUSES[edit.after]),
        }));
    }
    diffs
}

/// 生成時の状態で発行できる操作を並べる。縮小では操作を1つずつ取り除き、残る操作の意味は変えない。
#[derive(Debug)]
struct OpSequence;

impl Strategy for OpSequence {
    type Tree = OpSequenceTree;
    type Value = Vec<Op>;

    fn new_tree(&self, runner: &mut TestRunner) -> NewTree<Self> {
        let seeds = vec(any::<u32>(), 1..80).new_tree(runner)?.current();
        let mut world = World::new();
        let ops: Vec<Op> = seeds
            .into_iter()
            .map(|seed| {
                let op = world.pick(seed);
                world.apply(&op);
                op
            })
            .collect();
        Ok(OpSequenceTree {
            included: vec![true; ops.len()],
            ops,
            next: 0,
            removed: None,
            removed_in_pass: false,
        })
    }
}

#[derive(Debug)]
struct OpSequenceTree {
    ops: Vec<Op>,
    included: Vec<bool>,
    next: usize,
    removed: Option<usize>,
    removed_in_pass: bool,
}

impl ValueTree for OpSequenceTree {
    type Value = Vec<Op>;

    fn current(&self) -> Vec<Op> {
        self.ops
            .iter()
            .zip(&self.included)
            .filter(|(_, included)| **included)
            .map(|(op, _)| op.clone())
            .collect()
    }

    fn simplify(&mut self) -> bool {
        // 直前に取り除いた操作は、取り除いても失敗したので戻さない。
        if self.removed.take().is_some() {
            self.removed_in_pass = true;
        }
        loop {
            if let Some(index) = (self.next..self.ops.len()).find(|index| self.included[*index]) {
                self.included[index] = false;
                self.removed = Some(index);
                self.next = index + 1;
                return true;
            }
            if !self.removed_in_pass {
                return false;
            }
            // 後ろの操作を除いたことで不要になった前の操作を除けるよう、先頭からやり直す。
            self.removed_in_pass = false;
            self.next = 0;
        }
    }

    fn complicate(&mut self) -> bool {
        match self.removed.take() {
            Some(index) => {
                self.included[index] = true;
                true
            }
            None => false,
        }
    }
}

proptest! {
    // 1件は最大80操作で約0.6ms。通常のcargo testで1秒未満に収まる件数にする。
    #![proptest_config(ProptestConfig::with_cases(1024))]

    #[test]
    fn local_changes_survive_fetch_edit_upload_failure_and_retry(
        ops in OpSequence
    ) {
        let mut world = World::new();
        let mut store = Store::new();
        let mut history = Vec::new();
        for op in ops {
            // 縮小で前の操作が除かれ、この状態では発行できなくなった操作は飛ばす。
            if !world.can_apply(&op) {
                continue;
            }
            history.push(op.clone());
            for action in world.apply(&op) {
                store.consume_action(action);
            }
            world
                .check(&store)
                .map_err(|error| TestCaseError::fail(format!("{error}\nops: {history:#?}")))?;
        }
    }
}
