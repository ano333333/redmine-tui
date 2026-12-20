import_guard::architecture! {
    incoming {
        allow_only(crate::{components, widgets, platform, i18n, usecases, stores, clients, libs});
    }
    outgoing {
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

pub mod attachment;
pub mod category;
pub mod custom_field;
pub mod issue;
pub mod issue_aggregate;
pub mod issue_child;
pub mod issue_status;
pub mod issue_view;
pub mod journal;
pub mod priority;
pub mod project;
pub mod target_version;
pub mod time_entity_activity;
pub mod tracker;
pub mod user;

pub use attachment::Attachment;
pub use category::Category;
pub use custom_field::{
    CustomField, CustomFieldFormat, CustomFieldPossibleValue, IssueCustomValue,
};
pub use issue::{Issue, ProjectIssuesPage};
pub use issue_aggregate::IssueAggregate;
pub use issue_child::IssueChild;
pub use issue_status::{IssueStatus, IssueStatusExt};
pub use issue_view::IssueView;
pub use journal::{Journal, LocalJournal};
pub use priority::Priority;
pub use project::Project;
pub use target_version::TargetVersion;
pub use time_entity_activity::TimeEntityActivity;
pub use tracker::Tracker;
pub use user::User;

#[cfg(test)]
mod issue_aggregate_export_tests {
    use super::IssueAggregate;

    #[test]
    // 意図的に最小。entitiesルートからIssueAggregateがexportされていることを確認するだけ。
    fn exports_issue_aggregate() {
        fn accepts_issue_aggregate(_: IssueAggregate) {}
        let _ = accepts_issue_aggregate;
    }
}

#[cfg(test)]
mod issue_export_tests {
    use super::Issue;
    use crate::vos::{IssueId, IssueStatusId, ProjectId};

    #[test]
    fn exports_lightweight_issue_with_id() {
        let issue = Issue {
            id: IssueId::new(1),
            project_id: ProjectId::new(2),
            subject: "subject".to_string(),
            description: "description".to_string(),
            status_id: IssueStatusId::new(3),
        };

        assert_eq!(issue.id, IssueId::new(1));
    }
}
