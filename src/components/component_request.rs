//! 子Componentが`AppComponent`へ返す要求。`AppComponent`が持つpopup stack、editor、画面の差し替え、
//! toast、`RequestSink`への書き込みで実現するものだけを表す。
//!
//! 要求を作る側がStoreを読んで判断と組み立てを済ませ、`AppComponent`は要求の種類だけを見て実行する。

import_guard::architecture! {
    outgoing { deny(crate::components); }
}

use std::fmt;

use chrono::{DateTime, Local};

use crate::usecases::{DraftAttachment, IssueCreationId, UsecaseRequest};
use crate::vos::{CustomFieldId, IssueId, JournalId, ProjectId};

#[derive(Debug)]
pub enum ComponentRequest {
    /// 入力を使い、`AppComponent`への要求はない。
    Handled,
    Usecase(UsecaseRequest),
    Editor(EditorIntent),
    Popup(PopupRequest),
    Navigation(NavigationRequest),
    Toast(ToastRequest),
}

/// popupが入力を使ったときに`AppComponent`へ返す応答。
#[derive(Debug)]
pub struct PopupResponse {
    pub request: ComponentRequest,
    /// `false`なら、`AppComponent`は`request`を処理する前に応答したpopupを下ろす。
    pub keep: bool,
}

impl PopupResponse {
    pub fn keep(request: ComponentRequest) -> Self {
        Self {
            request,
            keep: true,
        }
    }

    pub fn close(request: ComponentRequest) -> Self {
        Self {
            request,
            keep: false,
        }
    }

    /// 値を確定して閉じる。書き戻し先が値を受け付けなければ、その理由を通知する。
    pub fn confirmed(result: Result<(), ToastRequest>) -> Self {
        Self::close(match result {
            Ok(()) => ComponentRequest::Handled,
            Err(toast) => ComponentRequest::Toast(toast),
        })
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum EditorIntent {
    /// `target`を`initial_text`から編集する。起動できる状態かは`AppComponent`が最後に確かめる。
    Edit {
        target: EditorTarget,
        initial_text: String,
    },
    /// Local Journalを作り、空の本文でeditorを開く。
    CreateLocalJournal { issue_id: IssueId },
}

/// editorで編集した本文の書き戻し先。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditorTarget {
    IssueBody {
        id: IssueId,
    },
    CustomField {
        issue_id: IssueId,
        id: CustomFieldId,
        /// 編集した本文を1行にまとめる。
        is_single_line: bool,
    },
    RemoteJournal {
        issue_id: IssueId,
        journal_id: JournalId,
    },
    LocalJournal {
        issue_id: IssueId,
    },
    DeletedJournal {
        issue_id: IssueId,
        original_id: JournalId,
    },
    NewIssueSubject {
        creation_id: IssueCreationId,
    },
    NewIssueDescription {
        creation_id: IssueCreationId,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IssueSelection {
    IssueStatus,
    Tracker,
    Priority,
    Project,
    AssignedTo,
    TargetVersion,
    DoneRatio,
    Category,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DraftSelection {
    Status,
    Tracker,
    Priority,
    AssignedTo,
    TargetVersion,
    DoneRatio,
    Category,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SelectionTarget {
    Issue {
        id: IssueId,
        field: IssueSelection,
    },
    CustomField {
        issue_id: IssueId,
        id: CustomFieldId,
        /// popupの枠に出すフィールド名。
        name: String,
        /// 選択肢ごとの保存する値。選択肢のIDは、この並びでの位置にする。
        candidates: Vec<String>,
    },
    Draft(DraftSelection),
    Activity,
}

/// 確認popupで削除するJournalと、確認の文言に使う状態。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JournalDeleteTarget {
    Remote {
        issue_id: IssueId,
        journal_id: JournalId,
        has_details: bool,
        has_unsaved_edit: bool,
    },
    /// 未投稿の下書き。
    Local { issue_id: IssueId },
}

/// popupで確定した値を受け取る。空にした場合は`None`を受け取り、値を受け付けなければその理由を返す。
pub type PopupObserver<'a, T> = Box<dyn FnMut(Option<T>) -> Result<(), ToastRequest> + 'a>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NumberTextKind {
    Integer,
    Decimal,
}

/// 開くpopupの種類と、その初期値・確定値の書き戻し先。
pub enum PopupRequest {
    SelectBox {
        items: Vec<(u32, String)>,
        focused_index: Option<usize>,
        /// 先頭に「選択なし」を加える。
        include_none: bool,
        target: SelectionTarget,
    },
    DatePicker {
        selected_date: Option<DateTime<Local>>,
        observer: PopupObserver<'static, DateTime<Local>>,
    },
    NumberInput {
        title: String,
        value: Option<f64>,
        observer: Box<dyn FnMut(Option<f64>)>,
    },
    /// 負の数も受け付け、数を入力した文字列のまま渡す。
    NumberTextInput {
        title: String,
        kind: NumberTextKind,
        initial_text: String,
        observer: PopupObserver<'static, String>,
    },
    SpentTimeInput,
    /// 入力したファイルを取得済みのIssueへすぐに添付する。
    AttachmentInput {
        issue_id: IssueId,
    },
    /// 入力したファイルを`observer`で下書きへ積む。
    DraftAttachmentInput {
        observer: Box<dyn FnMut(DraftAttachment)>,
    },
    JournalDelete(JournalDeleteTarget),
}

impl fmt::Debug for PopupRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SelectBox {
                items,
                focused_index,
                include_none,
                target,
            } => f
                .debug_struct("SelectBox")
                .field("items", items)
                .field("focused_index", focused_index)
                .field("include_none", include_none)
                .field("target", target)
                .finish(),
            Self::DatePicker { selected_date, .. } => f
                .debug_struct("DatePicker")
                .field("selected_date", selected_date)
                .finish_non_exhaustive(),
            Self::NumberInput { title, value, .. } => f
                .debug_struct("NumberInput")
                .field("title", title)
                .field("value", value)
                .finish_non_exhaustive(),
            Self::NumberTextInput {
                title,
                kind,
                initial_text,
                ..
            } => f
                .debug_struct("NumberTextInput")
                .field("title", title)
                .field("kind", kind)
                .field("initial_text", initial_text)
                .finish_non_exhaustive(),
            Self::SpentTimeInput => f.write_str("SpentTimeInput"),
            Self::AttachmentInput { issue_id } => f
                .debug_struct("AttachmentInput")
                .field("issue_id", issue_id)
                .finish(),
            Self::DraftAttachmentInput { .. } => f.debug_struct("DraftAttachmentInput").finish(),
            Self::JournalDelete(target) => f.debug_tuple("JournalDelete").field(target).finish(),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum NavigationRequest {
    /// Issueを開き、Issue自身と、分かっていれば親の取得を要求する。
    OpenIssue {
        id: IssueId,
    },
    OpenIssueSelect {
        focused_issue_id: Option<IssueId>,
    },
    /// 表示中の画面を、新しいIssueの下書きに差し替える。
    NewIssue {
        project_id: ProjectId,
        parent_issue_id: Option<IssueId>,
    },
}

#[derive(Debug, PartialEq, Eq)]
pub enum ToastRequest {
    ComputedPropertyNotEditable {
        issue_id: IssueId,
        property: String,
    },
    NewIssueSubjectRequired,
    /// 必須のフィールドを空にしようとした。
    CustomFieldRequired {
        field: String,
    },
    CustomFieldNotEditable {
        field: String,
    },
}
