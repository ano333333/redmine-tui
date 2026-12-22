//! Remote JournalとLocal Journalそれぞれのentityと保存状態を結び付ける型。

use crate::entities::{Journal, LocalJournal};
use crate::vos::{JournalId, JournalNotesDiff};

/// Journalの保存処理で発生した、ユーザーへ通知する復帰可能な失敗。
///
/// 失敗した処理段階は状態分岐には使わず、必要な違いは`message`で表す。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JournalUploadFailure {
    pub message: String,
}

/// Remote Journalの保存前確認で検出した競合。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteJournalUploadConflict {
    pub server_notes: String,
}

/// Redmineに存在するJournalの編集・保存状態。
#[derive(Clone, Debug, PartialEq)]
pub enum RemoteJournalState {
    Synced,
    Edited {
        diff: JournalNotesDiff,
        failure: Option<JournalUploadFailure>,
    },
    Uploading {
        diff: JournalNotesDiff,
    },
    /// 保存前の取得で検出した競合の解決を待っている。
    Conflicted {
        diff: JournalNotesDiff,
        conflict: RemoteJournalUploadConflict,
    },
    /// サーバーからの削除を待っている。編集や保存の可否では、upload中と同じに扱う。
    Deleting,
}

/// Issueが保持するRemote Journal本体と、そのJournalに固有の編集・保存状態への参照。
#[derive(Clone, Copy)]
pub struct RemoteJournalView<'a> {
    pub journal: &'a Journal,
    pub state: &'a RemoteJournalState,
}

/// Redmine由来のIDをまだ確認できていないJournalの保存状態。
#[derive(Clone, Debug, PartialEq)]
pub enum LocalJournalState {
    /// 投稿していない、または投稿のPUTが失敗した状態。
    ///
    /// 通信切断などでPUTの応答を受け取れずに失敗した場合は、サーバーに保存済みのことがある。
    LocalOnly {
        failure: Option<JournalUploadFailure>,
    },
    Uploading,
}

/// Local Journal本体と、そのJournalに固有の保存状態。
#[derive(Clone, Debug)]
pub struct LocalJournalEntry {
    pub journal: LocalJournal,
    pub state: LocalJournalState,
}

/// 取得結果から消えた編集中のJournalを、新規Journalとして投稿するまでの保存状態。
#[derive(Clone, Debug, PartialEq)]
pub enum DeletedJournalState {
    /// 投稿していない、または投稿のPUTが失敗した状態。
    Pending {
        failure: Option<JournalUploadFailure>,
    },
    Uploading,
}

/// 取得結果から消えた編集中のJournalを、元のIDと編集後のnotesで退避したもの。
///
/// 元のIDは退避の識別と、同じIDが取得結果に再び現れたときの復帰にだけ使う。
/// 投稿すると新しいIDのJournalとして作られる。
#[derive(Clone, Debug, PartialEq)]
pub struct DeletedJournalEntry {
    pub original_id: JournalId,
    pub notes: String,
    pub state: DeletedJournalState,
}
