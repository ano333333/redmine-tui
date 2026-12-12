//! Webデモの埋め込みfixtureから、memory serverの初期状態を構築する。

use std::collections::BTreeMap;

use fixture_data::Fixtures;

use crate::clients::local_file::demo::SAMPLE_IMAGE;
use crate::entities::{
    Attachment, Category, CustomField, IssueAggregate, IssueStatus, Journal, Priority, Project,
    TargetVersion, TimeEntityActivity, Tracker, User,
};
use crate::libs::yaml;
use crate::vos::{
    AttachmentId, CategoryId, CustomFieldId, IssueId, IssueStatusId, PriorityId, ProjectId,
    TargetVersionId, TimeEntityActivityId, TrackerId, UserId,
};

macro_rules! embedded_fixtures {
    (
        masters: [$($master:literal),*],
        issues: [$($issue:literal),*],
        journals: [$($journal:literal),*],
        attachments: [$($attachment:literal),*]
    ) => {{
        macro_rules! source {
            ($file:expr) => {
                include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/datas/", $file)).to_owned()
            };
        }
        Fixtures::parse(
            |path| Ok(match path {
                $($master => source!($master),)*
                $(concat!("issues/", $issue, ".yml") => source!(concat!("issues/", $issue, ".yml")),)*
                $(concat!("journals/", $journal, ".yml") => source!(concat!("journals/", $journal, ".yml")),)*
                $(concat!("attachments/", $attachment, ".yml") => source!(concat!("attachments/", $attachment, ".yml")),)*
                _ => return Err(format!("missing embedded fixture: {path}")),
            }),
            &[$($issue),*],
            &[$($journal),*],
            &[$($attachment),*],
        )
    }};
}

pub struct DemoFixtureState {
    pub users: Vec<User>,
    pub issue_statuses: Vec<IssueStatus>,
    pub priorities: Vec<Priority>,
    pub projects: Vec<Project>,
    pub trackers: Vec<Tracker>,
    pub target_versions: Vec<TargetVersion>,
    pub categories: Vec<Category>,
    pub time_entity_activities: Vec<TimeEntityActivity>,
    pub custom_fields: Vec<CustomField>,
    pub custom_field_trackers: BTreeMap<CustomFieldId, Vec<TrackerId>>,
    pub issues: BTreeMap<IssueId, IssueAggregate>,
    pub journals: BTreeMap<IssueId, Vec<Journal>>,
    pub attachments: BTreeMap<IssueId, Vec<Attachment>>,
    /// uploadしたがIssueへ紐付けていないファイル。キーはtoken。
    pub pending_uploads: BTreeMap<String, PendingUpload>,
}

pub struct PendingUpload {
    /// Redmineと同じく、upload時点で添付ファイルIDを確保する。
    pub id: AttachmentId,
    pub filesize: u64,
}

impl DemoFixtureState {
    /// 呼び出すたびにfixtureを再解析し、デモの変更を引き継がない初期状態を返す。
    pub fn initial() -> Self {
        // FIXME: fixtureを追加・削除したときは、埋め込み対象の一覧も更新する。
        let data = embedded_fixtures!(
            masters: [
                "users.yml", "issue_statuses.yml", "priorities.yml", "projects.yml",
                "trackers.yml", "target_versions.yml", "categories.yml",
                "time_entity_activities.yml", "custom_fields.yml"
            ],
            issues: [1, 2, 3, 4],
            journals: [1, 2, 3, 4],
            attachments: [1]
        )
        .expect("embedded fixtures must be valid");

        let issues = data
            .issues
            .into_iter()
            .map(|issue| (IssueId::new(issue.id), issue.into()))
            .collect();
        let mut journals = BTreeMap::<IssueId, Vec<Journal>>::new();
        for record in data.journals {
            journals
                .entry(IssueId::new(record.issue_id))
                .or_default()
                .push(record.into());
        }
        let mut attachments = BTreeMap::<IssueId, Vec<Attachment>>::new();
        for record in data.attachments {
            // Webデモでダウンロードできる縮小版のサイズを使う。
            attachments
                .entry(IssueId::new(record.issue_id))
                .or_default()
                .push(yaml::attachment(record, SAMPLE_IMAGE.len() as u64));
        }
        let (custom_fields, custom_field_trackers) = yaml::issue_custom_fields(data.custom_fields);
        Self {
            users: data
                .users
                .into_iter()
                .map(|entry| User {
                    id: UserId::new(entry.id),
                    name: entry.name,
                })
                .collect(),
            issue_statuses: data
                .statuses
                .into_iter()
                .map(|entry| IssueStatus {
                    id: IssueStatusId::new(entry.id),
                    name: entry.name,
                    is_closed: entry.is_closed,
                })
                .collect(),
            priorities: data
                .priorities
                .into_iter()
                .map(|entry| Priority {
                    id: PriorityId::new(entry.id),
                    name: entry.name,
                })
                .collect(),
            projects: data
                .projects
                .into_iter()
                .map(|entry| Project {
                    id: ProjectId::new(entry.id),
                    name: entry.name,
                })
                .collect(),
            trackers: data
                .trackers
                .into_iter()
                .map(|entry| Tracker {
                    id: TrackerId::new(entry.id),
                    name: entry.name,
                })
                .collect(),
            target_versions: data
                .versions
                .into_iter()
                .map(|entry| TargetVersion {
                    id: TargetVersionId::new(entry.id),
                    name: entry.name,
                    project_id: ProjectId::new(entry.project_id),
                })
                .collect(),
            categories: data
                .categories
                .into_iter()
                .map(|entry| Category {
                    id: CategoryId::new(entry.id),
                    name: entry.name,
                    project_id: ProjectId::new(entry.project_id),
                })
                .collect(),
            time_entity_activities: data
                .activities
                .into_iter()
                .map(|entry| TimeEntityActivity {
                    id: TimeEntityActivityId::new(entry.id),
                    name: entry.name,
                    is_default: entry.is_default,
                })
                .collect(),
            custom_fields,
            custom_field_trackers,
            issues,
            journals,
            attachments,
            pending_uploads: BTreeMap::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::DemoFixtureState;
    use crate::vos::EntityIdValue;
    use std::collections::BTreeSet;

    #[test]
    #[ignore = "fixture consistency"]
    fn embedded_fixtures_parse_and_match_seed_files() {
        let state = DemoFixtureState::initial();
        assert_eq!(state.users.len(), 2);
        assert_eq!(state.issue_statuses.len(), 6);
        assert_eq!(state.priorities.len(), 4);
        assert_eq!(state.projects.len(), 2);
        assert_eq!(state.trackers.len(), 3);
        assert_eq!(state.target_versions.len(), 3);
        assert_eq!(state.categories.len(), 3);
        assert_eq!(state.time_entity_activities.len(), 3);
        assert_eq!(state.users[0].name, "user1");
        assert_eq!(state.issue_statuses[4].name, "完了(closed)");
        assert!(state.issue_statuses[4].is_closed);
        assert_eq!(state.priorities[0].name, "major");
        assert_eq!(state.projects[0].name, "Sample Project");
        assert_eq!(state.trackers[1].name, "Feature");
        assert_eq!(state.target_versions[0].name, "v1.2.3");
        assert_eq!(state.target_versions[2].project_id.get(), 2);
        assert_eq!(state.categories[0].name, "category1");
        assert_eq!(state.categories[2].project_id.get(), 2);
        assert_eq!(state.time_entity_activities[0].name, "設計");
        assert!(state.time_entity_activities[0].is_default);
        // custom_fields.ymlの11件から、user用の1件を除く。
        assert_eq!(state.custom_fields.len(), 10);
        let issue_ids: BTreeSet<_> = state.issues.keys().map(|id| id.get()).collect();
        assert_eq!(issue_ids, BTreeSet::from([1, 2, 3, 4]));

        let journals = |issue_id| {
            state
                .journals
                .get(&crate::vos::IssueId::new(issue_id))
                .into_iter()
                .flatten()
                .map(|journal| journal.id.get())
                .collect::<Vec<_>>()
        };
        assert_eq!(journals(1), vec![4]);
        assert!(journals(2).is_empty());
        assert_eq!(journals(3), vec![1, 2, 3]);
        assert!(journals(4).is_empty());
        let files = |directory: &str| {
            std::fs::read_dir(directory)
                .unwrap()
                .map(|entry| {
                    entry
                        .unwrap()
                        .path()
                        .file_stem()
                        .unwrap()
                        .to_str()
                        .unwrap()
                        .parse::<u32>()
                        .unwrap()
                })
                .collect::<BTreeSet<_>>()
        };

        assert_eq!(issue_ids, files("datas/issues"));
        let embedded_journals = state
            .journals
            .values()
            .flatten()
            .map(|journal| journal.id.get())
            .collect::<BTreeSet<_>>();
        assert_eq!(embedded_journals, files("datas/journals"));
        let embedded_attachments = state
            .attachments
            .values()
            .flatten()
            .map(|attachment| attachment.id.get())
            .collect::<BTreeSet<_>>();
        assert_eq!(embedded_attachments, files("datas/attachments"));
        let issue_3_attachments = &state.attachments[&crate::vos::IssueId::new(3)];
        assert_eq!(
            issue_3_attachments
                .iter()
                .map(|attachment| attachment.filename.as_str())
                .collect::<Vec<_>>(),
            vec!["sample.png"]
        );
    }
}
