mod image_store;
mod issue_attachments;
mod issue_journals;
mod issue_store;
mod journal_state;
mod project_issues_store;
mod settings_store;
mod store;
mod terminal_image;

pub use image_store::{ImageAction, ImageKey, ImageState};
pub use issue_attachments::{
    AttachmentAction, AttachmentImageAction, AttachmentUpload, AttachmentUploadStage,
};
pub use issue_journals::{JournalAction, JournalFetchedAction};
pub use issue_store::{IssueAction, IssueFetchState, IssueState};
pub use journal_state::{
    DeletedJournalEntry, DeletedJournalState, JournalUploadFailure, LocalJournalEntry,
    LocalJournalState, RemoteJournalState, RemoteJournalUploadConflict, RemoteJournalView,
};
pub use project_issues_store::{
    ProjectIssuesAction, ProjectIssuesPageState, ProjectIssuesRequestId,
};
pub use settings_store::{ImageDisplay, SettingsAction};
pub use store::{Action, Dispatcher, Store};
pub use terminal_image::{PreparedImage, TerminalImageEncoder};

#[cfg(test)]
mod image_store_tests;
#[cfg(test)]
mod issue_attachments_tests;
#[cfg(test)]
mod issue_journals_tests;
#[cfg(test)]
mod issue_store_tests;
#[cfg(test)]
mod project_issues_store_tests;
#[cfg(test)]
mod settings_store_tests;

#[cfg(test)]
mod tests {
    use super::{
        Action, Dispatcher, IssueAction, IssueState, JournalAction, ProjectIssuesRequestId, Store,
    };

    #[test]
    fn store_types_are_available_from_the_stores_module() {
        let _ = Dispatcher::new();
        let _ = Store::new();
        let _: Option<Action> = None;
        let _: Option<IssueAction> = None;
        let _: Option<IssueState> = None;
        let _: Option<JournalAction> = None;
        let _: Option<ProjectIssuesRequestId> = None;
    }
}
