use chrono::{DateTime, Local};

use crate::vos::id::{
    AttachmentId, CategoryId, CustomFieldId, IssueId, IssueStatusId, PriorityId, ProjectId,
    TargetVersionId, TrackerId, UserId,
};

#[derive(Clone, Debug)]
pub enum JournalDetailAttr {
    StatusId {
        old: IssueStatusId,
        new: IssueStatusId,
    },
    TrackerId {
        old: TrackerId,
        new: TrackerId,
    },
    ProjectId {
        old: ProjectId,
        new: ProjectId,
    },
    Subject {
        old: String,
        new: String,
    },
    Description {
        old: String,
        new: String,
    },
    CategoryId {
        old: Option<CategoryId>,
        new: Option<CategoryId>,
    },
    AssignedToId {
        old: Option<UserId>,
        new: Option<UserId>,
    },
    PriorityId {
        old: PriorityId,
        new: PriorityId,
    },
    // Redmineの属性名はfixed_version_idだが、対応するIssueのフィールド・型はtarget_version_id/TargetVersionId
    FixedVersionId {
        old: Option<TargetVersionId>,
        new: Option<TargetVersionId>,
    },
    AuthorId {
        old: UserId,
        new: UserId,
    },
    StartDate {
        old: Option<DateTime<Local>>,
        new: Option<DateTime<Local>>,
    },
    DueDate {
        old: Option<DateTime<Local>>,
        new: Option<DateTime<Local>>,
    },
    DoneRatio {
        old: u16,
        new: u16,
    },
    EstimatedHours {
        old: Option<f64>,
        new: Option<f64>,
    },
    ParentId {
        old: Option<IssueId>,
        new: Option<IssueId>,
    },
    /// 子Issueの追加・解除。Redmineは子側の親変更に合わせて、親側のJournalにも記録する。
    ChildId {
        old: Option<IssueId>,
        new: Option<IssueId>,
    },
    IsPrivate {
        old: bool,
        new: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JournalDetailAttachmentChange {
    Added { filename: String },
    Deleted { filename: String },
}

#[derive(Clone, Debug)]
pub struct JournalDetailAttachment {
    pub id: AttachmentId,
    pub change: JournalDetailAttachmentChange,
}

/// Redmineは値がないことを`null`・欠落・空文字のどれでも表すため、どれも`None`にまとめる。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JournalDetailCustomField {
    pub id: CustomFieldId,
    pub old: Option<String>,
    pub new: Option<String>,
}

#[derive(Clone, Debug)]
pub enum JournalDetail {
    Attr(JournalDetailAttr),
    Attachment(JournalDetailAttachment),
    CustomField(JournalDetailCustomField),
    // FIXME: リレーション(relation)のvariantを追加する。
}
