import_guard::architecture! {
    incoming { allow_only(crate::{components, widgets, platform, i18n, usecases, entry, runner}); }
    outgoing {
        deny(
            ::{
                crossterm, ratatui_crossterm, ratzilla, web_sys, js_sys, wasm_bindgen,
                wasm_bindgen_futures, tokio, reqwest, directories,
            },
            ::ratatui::{crossterm, backend},
            ::std::{env, fs, net, os, process},
            reason = "共通層はplatformの実装に直接依存しない",
        );
        deny(
            ::{ratatui_image, image},
            reason = "wasm32でbuildできない画像crate。stores::terminal_imageだけが例外を持つ",
        );
    }
}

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
pub use issue_attachments::{AttachmentAction, AttachmentImageAction, AttachmentUploadStage};
pub use issue_journals::{JournalAction, JournalFetchedAction};
pub use issue_store::{IssueAction, IssueFetchState, IssueState};
pub use journal_state::{
    DeletedJournalEntry, DeletedJournalState, LocalJournalEntry, LocalJournalState,
    RemoteJournalState, RemoteJournalView,
};
pub use project_issues_store::{
    ProjectIssuesAction, ProjectIssuesPageState, ProjectIssuesRequestId,
};
pub use settings_store::{ImageDisplay, SettingsAction};
pub use store::{Action, Dispatcher, Store};
pub use terminal_image::{PreparedImage, TerminalImageEncoder};

// 状態の中に入っている型で、アプリ側のコードは名前で参照しない。テストは期待値を組み立てるために参照する。
#[cfg(test)]
pub use issue_attachments::AttachmentUpload;
#[cfg(test)]
pub use journal_state::{JournalUploadFailure, RemoteJournalUploadConflict};

#[cfg(test)]
mod image_store_tests;
#[cfg(test)]
mod issue_attachments_tests;
#[cfg(test)]
mod issue_journals_tests;
#[cfg(test)]
mod issue_store_property_tests;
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
