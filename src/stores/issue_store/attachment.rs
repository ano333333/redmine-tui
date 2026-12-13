//! IssueStoreのうち、Issueへの添付ファイルの追加と、添付ファイルの表示に使う画像。

use super::{IssueEntry, IssueEntryEdited, IssueEntrySynced, IssueStore};
use crate::stores::image_store::ImageKey;
use crate::stores::issue_attachments::{AttachmentAction, AttachmentUpload, AttachmentUploadStage};
use crate::vos::{AttachmentId, IssueId};

impl IssueStore {
    pub(in crate::stores) fn try_get_attachment_image_key(
        &self,
        id: AttachmentId,
    ) -> Option<ImageKey> {
        self.attachment_images.get(&id).copied()
    }

    pub(in crate::stores) fn set_attachment_image_key(&mut self, id: AttachmentId, key: ImageKey) {
        self.attachment_images.insert(id, key);
    }

    pub(in crate::stores) fn consume_attachment_action(&mut self, action: AttachmentAction) {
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

    pub(in crate::stores) fn try_get_attachment_upload(
        &self,
        issue_id: impl Into<IssueId>,
    ) -> Option<&AttachmentUpload> {
        self.attachment_uploads.get(&issue_id.into())
    }
}
