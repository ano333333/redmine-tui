import_guard::architecture! {
    outgoing {
        default(local, deny);
        deny(
            ::{
                crossterm, ratatui_crossterm, ratzilla, web_sys, js_sys, wasm_bindgen,
                wasm_bindgen_futures, tokio, reqwest, directories,
            },
            ::ratatui,
            ::std::{env, fs, net, os, process},
            reason = "共通層はplatformの実装に直接依存しない",
        );
        deny(
            ::{ratatui_image, image},
            reason = "wasm32でbuildできない画像crate。stores::terminal_imageだけが例外を持つ",
        );
    }
}

pub mod id;
pub mod issue_property_diff;
pub mod journal_detail;
pub mod journal_notes_diff;
pub mod upload_token;

pub use id::{
    AttachmentId, CategoryId, CustomFieldId, EntityIdValue, IssueId, IssueStatusId, JournalId,
    PriorityId, ProjectId, TargetVersionId, TimeEntityActivityId, TrackerId, UserId,
};
pub use issue_property_diff::IssuePropertyDiff;
pub use journal_detail::{
    JournalDetail, JournalDetailAttachment, JournalDetailAttachmentChange, JournalDetailAttr,
    JournalDetailCustomField,
};
pub use journal_notes_diff::JournalNotesDiff;
pub use upload_token::UploadToken;
