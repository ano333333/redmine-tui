use std::collections::BTreeMap;
use std::num::NonZeroUsize;
use std::sync::{Arc, Mutex};

use crate::clients::redmine::base::{FetchedIssue, PROJECT_ISSUES_PAGE_LIMIT, RedmineHttpError};
use crate::clients::redmine::{IssueUpdate, NewIssue, RedmineClient, RedmineClientError};
use crate::entities::{
    Attachment, Category, CustomField, Issue, IssueAggregate, IssueChild, IssueCustomValue,
    IssueStatus, Journal, Priority, Project, ProjectIssuesPage, TargetVersion, TimeEntityActivity,
    Tracker, User,
};
use crate::vos::{
    AttachmentId, CustomFieldId, EntityIdValue, IssueId, JournalDetail, JournalDetailAttachment,
    JournalDetailAttachmentChange, JournalId, ProjectId, TrackerId, UploadToken,
};

use super::fixture::{DemoFixtureState, PendingUpload};

#[derive(Clone)]
pub struct DemoRedmineClient {
    state: Arc<Mutex<DemoFixtureState>>,
}

impl DemoRedmineClient {
    // 呼び出し側のエラー処理を実HTTPクライアントと揃えるため、404のcontextを付ける。
    fn not_found(method: &str, url: String) -> RedmineClientError {
        RedmineClientError::NotFound {
            context: RedmineHttpError {
                method: method.to_string(),
                url,
                status_code: 404,
                response_body: String::new(),
            },
        }
    }

    fn apply_update(issue: &mut IssueAggregate, update: IssueUpdate) {
        let IssueUpdate {
            subject,
            description,
            project_id,
            tracker_id,
            status_id,
            priority_id,
            assigned_to_id,
            target_version_id,
            start_date,
            due_date,
            done_ratio,
            estimated_hours,
            category_id,
            custom_fields,
        } = update;
        if let Some(subject) = subject {
            issue.issue.subject = subject;
        }
        if let Some(description) = description {
            issue.issue.description = description;
        }
        if let Some(project_id) = project_id {
            issue.issue.project_id = project_id;
        }
        if let Some(tracker_id) = tracker_id {
            issue.tracker_id = tracker_id;
        }
        if let Some(status_id) = status_id {
            issue.issue.status_id = status_id;
        }
        if let Some(priority_id) = priority_id {
            issue.priority_id = priority_id;
        }
        if let Some(assigned_to_id) = assigned_to_id {
            issue.assigned_to_id = assigned_to_id;
        }
        if let Some(target_version_id) = target_version_id {
            issue.target_version_id = target_version_id;
        }
        if let Some(start_date) = start_date {
            issue.start_date = start_date;
        }
        if let Some(due_date) = due_date {
            issue.due_date = due_date;
        }
        if let Some(done_ratio) = done_ratio {
            issue.done_ratio = done_ratio;
        }
        if let Some(estimated_hours) = estimated_hours {
            issue.estimated_hours = estimated_hours;
        }
        if let Some(category_id) = category_id {
            issue.category_id = category_id;
        }
        for updated in custom_fields {
            match issue
                .custom_values
                .iter_mut()
                .find(|value| value.id == updated.id)
            {
                Some(value) => *value = updated,
                None => issue.custom_values.push(updated),
            }
        }
    }

    fn create_issue_in(
        state: &mut DemoFixtureState,
        issue: &NewIssue,
    ) -> Result<IssueId, RedmineClientError> {
        // Redmineは題名の欠落、存在しない親、未知のtokenを422で返す。
        let unprocessable = || RedmineClientError::UnprocessableEntity {
            context: RedmineHttpError {
                method: "POST".to_string(),
                url: "/issues.json".to_string(),
                status_code: 422,
                response_body: String::new(),
            },
        };
        if issue.subject.trim().is_empty()
            || issue
                .parent_issue_id
                .is_some_and(|parent_id| !state.issues.contains_key(&parent_id))
            || issue
                .uploads
                .iter()
                .any(|upload| !state.pending_uploads.contains_key(upload.token.as_str()))
        {
            return Err(unprocessable());
        }
        let id = IssueId::new(state.issues.keys().map(|id| id.get()).max().unwrap_or(0) + 1);
        let author = state.users.first().expect("demo fixture has no users");
        let (author_id, author_name) = (author.id, author.name.clone());
        let now = chrono::Local::now();
        let attachments = issue
            .uploads
            .iter()
            .map(|upload| {
                let pending = state
                    .pending_uploads
                    .remove(upload.token.as_str())
                    .expect("tokens were checked above");
                Self::attachment(&pending, &upload.filename, author_name.clone(), now)
            })
            .collect();
        let aggregate = IssueAggregate {
            issue: Issue {
                id,
                project_id: issue.project_id,
                subject: issue.subject.clone(),
                description: issue.description.clone().unwrap_or_default(),
                status_id: issue
                    .status_id
                    .unwrap_or_else(|| state.issue_statuses.first().expect("no statuses").id),
            },
            author_id,
            created_on: now,
            updated_on: now,
            tracker_id: issue
                .tracker_id
                .unwrap_or_else(|| state.trackers.first().expect("no trackers").id),
            priority_id: issue
                .priority_id
                .unwrap_or_else(|| state.priorities.first().expect("no priorities").id),
            assigned_to_id: issue.assigned_to_id,
            target_version_id: issue.target_version_id,
            start_date: issue.start_date,
            due_date: issue.due_date,
            done_ratio: issue.done_ratio.unwrap_or(0),
            estimated_hours: issue.estimated_hours,
            total_spent_hours: None,
            category_id: issue.category_id,
            parent_id: issue.parent_issue_id,
            journals: Vec::new(),
            attachments: Vec::new(),
            custom_values: Vec::new(),
        };
        state.issues.insert(id, aggregate);
        state.attachments.insert(id, attachments);
        Ok(id)
    }

    /// uploadしたファイルを紐付けたときにRedmineが作る添付ファイルを再現する。
    ///
    /// Content-Typeとダウンロード先は固定のモック値とする。
    fn attachment(
        upload: &PendingUpload,
        filename: &str,
        author: String,
        created_on: chrono::DateTime<chrono::Local>,
    ) -> Attachment {
        Attachment {
            id: upload.id,
            filename: filename.to_string(),
            filesize: upload.filesize,
            content_type: Some("image/png".to_string()),
            description: String::new(),
            content_url: format!("/attachments/download/{}/{filename}", upload.id.get()),
            thumbnailable: false,
            author,
            created_on,
        }
    }

    /// Redmineは、Issueのトラッカーで有効なフィールドを、値がなくても定義の順にすべて返す。
    fn available_custom_values(
        custom_fields: &[CustomField],
        custom_field_trackers: &BTreeMap<CustomFieldId, Vec<TrackerId>>,
        tracker_id: TrackerId,
        values: &[IssueCustomValue],
    ) -> Vec<IssueCustomValue> {
        custom_fields
            .iter()
            .filter(|field| {
                custom_field_trackers
                    .get(&field.id)
                    .is_some_and(|tracker_ids| tracker_ids.contains(&tracker_id))
            })
            .map(|field| {
                values
                    .iter()
                    .find(|value| value.id == field.id)
                    .cloned()
                    .unwrap_or_else(|| {
                        if field.multiple {
                            IssueCustomValue::multiple(field.id, [])
                        } else {
                            IssueCustomValue::single(field.id, None)
                        }
                    })
            })
            .collect()
    }

    /// 実Redmineの`include=children`と同じく、子孫を再帰的に含む子一覧をID順で返す。
    fn children_of(
        issues: &std::collections::BTreeMap<IssueId, IssueAggregate>,
        parent_id: IssueId,
    ) -> Vec<IssueChild> {
        issues
            .values()
            .filter(|issue| issue.parent_id == Some(parent_id))
            .map(|issue| IssueChild {
                id: issue.issue.id,
                tracker_id: issue.tracker_id,
                subject: issue.issue.subject.clone(),
                children: Self::children_of(issues, issue.issue.id),
            })
            .collect()
    }

    pub fn new() -> Self {
        Self {
            state: Arc::new(Mutex::new(DemoFixtureState::initial())),
        }
    }

    fn read<T: Clone>(&self, select: fn(&DemoFixtureState) -> &Vec<T>) -> Vec<T> {
        // Futureを返す前に値を複製し、非同期処理中にlockを保持しない。
        let state = self.state.lock().expect("demo fixture state lock poisoned");
        select(&state).clone()
    }
}

impl Default for DemoRedmineClient {
    fn default() -> Self {
        Self::new()
    }
}

impl RedmineClient for DemoRedmineClient {
    fn get_categories(
        &self,
    ) -> impl std::future::Future<Output = Result<Vec<Category>, RedmineClientError>> + Send {
        let value = self.read(|state| &state.categories);
        async move { Ok(value) }
    }

    fn get_custom_fields(
        &self,
    ) -> impl std::future::Future<Output = Result<Vec<CustomField>, RedmineClientError>> + Send
    {
        let value = self.read(|state| &state.custom_fields);
        async move { Ok(value) }
    }

    fn get_issue(
        &self,
        id: IssueId,
    ) -> impl std::future::Future<Output = Result<FetchedIssue, RedmineClientError>> + Send {
        let snapshot = {
            let state = self.state.lock().expect("demo fixture state lock poisoned");
            state.issues.get(&id).cloned().map(|mut aggregate| {
                // デモのJournalと添付ファイルはサーバー側の保存単位として別に持ち、取得時にIssueへ含める。
                aggregate.journals = state.journals.get(&id).cloned().unwrap_or_default();
                aggregate.attachments = state.attachments.get(&id).cloned().unwrap_or_default();
                aggregate.custom_values = Self::available_custom_values(
                    &state.custom_fields,
                    &state.custom_field_trackers,
                    aggregate.tracker_id,
                    &aggregate.custom_values,
                );
                (aggregate, Self::children_of(&state.issues, id))
            })
        };
        async move {
            let Some((aggregate, children)) = snapshot else {
                return Err(Self::not_found("GET", format!("/issues/{}.json", id.get())));
            };
            Ok(FetchedIssue {
                aggregate,
                children,
            })
        }
    }

    fn update_issue(
        &self,
        issue_id: IssueId,
        update: &IssueUpdate,
    ) -> impl std::future::Future<Output = Result<(), RedmineClientError>> + Send {
        // デモでは送信された属性だけを反映し、実Redmineの更新時に付く履歴や更新日時は生成しない。
        let result = {
            let mut state = self.state.lock().expect("demo fixture state lock poisoned");
            match state.issues.get_mut(&issue_id) {
                Some(stored) => {
                    Self::apply_update(stored, update.clone());
                    Ok(())
                }
                None => Err(Self::not_found(
                    "PUT",
                    format!("/issues/{}.json", issue_id.get()),
                )),
            }
        };
        async move { result }
    }

    fn create_issue(
        &self,
        issue: &NewIssue,
    ) -> impl std::future::Future<Output = Result<IssueId, RedmineClientError>> + Send {
        // デモでは、省略した属性にRedmineの既定値の代わりにfixtureの先頭の値を使う。
        let result = {
            let mut state = self.state.lock().expect("demo fixture state lock poisoned");
            Self::create_issue_in(&mut state, issue)
        };
        async move { result }
    }

    fn update_journal_notes(
        &self,
        journal_id: JournalId,
        notes: &str,
    ) -> impl std::future::Future<Output = Result<(), RedmineClientError>> + Send {
        let result = {
            let mut state = self.state.lock().expect("demo fixture state lock poisoned");
            state
                .journals
                .values_mut()
                .find_map(|journals| {
                    let index = journals
                        .iter()
                        .position(|journal| journal.id == journal_id)?;
                    // Redmineは、detailがなくnotesが空白だけになったJournalを削除する。
                    if journals[index].details.is_empty() && notes.trim().is_empty() {
                        journals.remove(index);
                    } else {
                        journals[index].notes = notes.to_string();
                    }
                    Some(())
                })
                .ok_or_else(|| {
                    Self::not_found("PUT", format!("/journals/{}.json", journal_id.get()))
                })
        };
        async move { result }
    }

    fn update_issue_notes(
        &self,
        issue_id: IssueId,
        notes: &str,
    ) -> impl std::future::Future<Output = Result<(), RedmineClientError>> + Send {
        let result = {
            let mut state = self.state.lock().expect("demo fixture state lock poisoned");
            if !state.issues.contains_key(&issue_id) {
                Err(Self::not_found(
                    "PUT",
                    format!("/issues/{}.json", issue_id.get()),
                ))
            } else {
                let next_id = state
                    .journals
                    .values()
                    .flatten()
                    .map(|journal| journal.id.get())
                    .max()
                    .unwrap_or(0)
                    + 1;
                let user = state
                    .users
                    .first()
                    .expect("demo fixture has no users")
                    .name
                    .clone();
                state.journals.entry(issue_id).or_default().push(Journal {
                    id: JournalId::new(next_id),
                    issue_id,
                    user,
                    updated_on: Some(chrono::Local::now()),
                    details: Vec::new(),
                    notes: notes.to_string(),
                });
                Ok(())
            }
        };
        async move { result }
    }

    fn upload_file(
        &self,
        _: &str,
        content: Vec<u8>,
    ) -> impl std::future::Future<Output = Result<UploadToken, RedmineClientError>> + Send {
        let token = {
            let mut state = self.state.lock().expect("demo fixture state lock poisoned");
            let next_id = state
                .attachments
                .values()
                .flatten()
                .map(|attachment| attachment.id)
                .chain(state.pending_uploads.values().map(|upload| upload.id))
                .map(|id| id.get())
                .max()
                .unwrap_or(0)
                + 1;
            let token = format!("{next_id}.demo");
            state.pending_uploads.insert(
                token.clone(),
                PendingUpload {
                    id: AttachmentId::new(next_id),
                    filesize: content.len() as u64,
                },
            );
            token
        };
        async move { Ok(UploadToken::new(token)) }
    }

    fn attach_upload(
        &self,
        issue_id: IssueId,
        token: &UploadToken,
        filename: &str,
    ) -> impl std::future::Future<Output = Result<(), RedmineClientError>> + Send {
        // デモでは、Redmineが紐付け時に作る添付ファイルと、その追加を記録したJournalを再現する。
        let result = {
            let mut state = self.state.lock().expect("demo fixture state lock poisoned");
            let url = format!("/issues/{}.json", issue_id.get());
            if !state.issues.contains_key(&issue_id) {
                Err(Self::not_found("PUT", url))
            } else if let Some(upload) = state.pending_uploads.remove(token.as_str()) {
                let user = state
                    .users
                    .first()
                    .expect("demo fixture has no users")
                    .name
                    .clone();
                let now = chrono::Local::now();
                state
                    .attachments
                    .entry(issue_id)
                    .or_default()
                    .push(Self::attachment(&upload, filename, user.clone(), now));
                let next_journal_id = state
                    .journals
                    .values()
                    .flatten()
                    .map(|journal| journal.id.get())
                    .max()
                    .unwrap_or(0)
                    + 1;
                state.journals.entry(issue_id).or_default().push(Journal {
                    id: JournalId::new(next_journal_id),
                    issue_id,
                    user,
                    updated_on: Some(now),
                    details: vec![JournalDetail::Attachment(JournalDetailAttachment {
                        change: JournalDetailAttachmentChange::Added {
                            filename: filename.to_string(),
                        },
                    })],
                    notes: String::new(),
                });
                Ok(())
            } else {
                // Redmineは未知のtokenを、属性の検証エラーと同じ422で返す。
                Err(RedmineClientError::UnprocessableEntity {
                    context: RedmineHttpError {
                        method: "PUT".to_string(),
                        url,
                        status_code: 422,
                        response_body: String::new(),
                    },
                })
            }
        };
        async move { result }
    }

    // Webデモは画像を表示しないため、添付ファイルの中身は返さない。
    fn get_attachment_thumbnail(
        &self,
        id: AttachmentId,
        size: u32,
        _: u64,
    ) -> impl std::future::Future<Output = Result<Vec<u8>, RedmineClientError>> + Send {
        let error = Self::not_found("GET", format!("/attachments/thumbnail/{}/{size}", id.get()));
        async move { Err(error) }
    }

    fn get_attachment_content(
        &self,
        id: AttachmentId,
        _: u64,
    ) -> impl std::future::Future<Output = Result<Vec<u8>, RedmineClientError>> + Send {
        let error = Self::not_found("GET", format!("/attachments/download/{}", id.get()));
        async move { Err(error) }
    }

    fn get_issue_statuses(
        &self,
    ) -> impl std::future::Future<Output = Result<Vec<IssueStatus>, RedmineClientError>> + Send
    {
        let value = self.read(|state| &state.issue_statuses);
        async move { Ok(value) }
    }

    fn get_priorities(
        &self,
    ) -> impl std::future::Future<Output = Result<Vec<Priority>, RedmineClientError>> + Send {
        let value = self.read(|state| &state.priorities);
        async move { Ok(value) }
    }

    fn get_projects(
        &self,
    ) -> impl std::future::Future<Output = Result<Vec<Project>, RedmineClientError>> + Send {
        let value = self.read(|state| &state.projects);
        async move { Ok(value) }
    }

    fn get_project_issues(
        &self,
        project_id: ProjectId,
        page: NonZeroUsize,
    ) -> impl std::future::Future<Output = Result<ProjectIssuesPage, RedmineClientError>> + Send
    {
        let offset = page
            .get()
            .checked_sub(1)
            .and_then(|value| value.checked_mul(PROJECT_ISSUES_PAGE_LIMIT))
            .ok_or_else(|| RedmineClientError::Client {
                reason: format!("project issue page {} has an invalid offset", page.get()),
            });
        let result = offset.map(|offset| {
            let mut issues: Vec<_> = {
                let state = self.state.lock().expect("demo fixture state lock poisoned");
                state
                    .issues
                    .values()
                    .filter(|aggregate| aggregate.issue.project_id == project_id)
                    .map(|aggregate| aggregate.issue.clone())
                    .collect()
            };
            issues.sort_by_key(|issue| std::cmp::Reverse(issue.id));
            let total_count = issues.len();
            let issues = issues
                .into_iter()
                .skip(offset)
                .take(PROJECT_ISSUES_PAGE_LIMIT)
                .collect();
            ProjectIssuesPage {
                issues,
                total_count,
                offset,
                limit: PROJECT_ISSUES_PAGE_LIMIT,
            }
        });
        async move { result }
    }

    fn get_target_versions(
        &self,
    ) -> impl std::future::Future<Output = Result<Vec<TargetVersion>, RedmineClientError>> + Send
    {
        let value = self.read(|state| &state.target_versions);
        async move { Ok(value) }
    }

    fn get_time_entity_activities(
        &self,
    ) -> impl std::future::Future<Output = Result<Vec<TimeEntityActivity>, RedmineClientError>> + Send
    {
        let value = self.read(|state| &state.time_entity_activities);
        async move { Ok(value) }
    }

    fn get_trackers(
        &self,
    ) -> impl std::future::Future<Output = Result<Vec<Tracker>, RedmineClientError>> + Send {
        let value = self.read(|state| &state.trackers);
        async move { Ok(value) }
    }

    fn get_users(
        &self,
    ) -> impl std::future::Future<Output = Result<Vec<User>, RedmineClientError>> + Send {
        let value = self.read(|state| &state.users);
        async move { Ok(value) }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::num::NonZeroUsize;
    use std::path::PathBuf;
    use std::rc::Rc;
    use std::sync::{Arc, Mutex};

    use crate::clients::local_file::demo::DemoLocalFileClient;
    use crate::clients::redmine::base::NewIssueUpload;
    use crate::clients::redmine::demo::DemoRedmineClient;
    use crate::clients::redmine::demo::fixture::DemoFixtureState;
    use crate::clients::redmine::{IssueUpdate, NewIssue};
    use crate::clients::redmine::{RedmineClient, RedmineClientError};
    use crate::entities::IssueCustomValue;
    use crate::libs::yaml;
    use crate::stores::{
        Action, Dispatcher, IssueAction, IssueState, JournalAction, JournalFetchedAction,
    };
    use crate::test_support::{self, complete_usecase, run_usecases, usecase_clients};
    use crate::usecases::redmine::{start_local_journal_upload, start_remote_journal_upload};
    use crate::usecases::{UsecaseClients, UsecaseRequest};
    use crate::vos::{
        AttachmentId, CustomFieldId, EntityIdValue, IssueId, JournalDetail,
        JournalDetailAttachmentChange, JournalId, ProjectId, TrackerId,
    };
    use tokio::runtime::Builder;

    fn sample_client() -> DemoRedmineClient {
        let issues = [
            test_support::sample_open_child_issue(),
            test_support::sample_closed_child_issue(),
            test_support::sample_parent_issue(),
        ]
        .into_iter()
        .map(|issue| (issue.issue.id, issue))
        .collect();
        let state = DemoFixtureState {
            users: test_support::sample_users(),
            issue_statuses: test_support::sample_issue_statuses(),
            priorities: test_support::sample_priorities(),
            projects: test_support::sample_projects(),
            trackers: test_support::sample_trackers(),
            target_versions: test_support::sample_target_versions(),
            categories: test_support::sample_categories(),
            time_entity_activities: test_support::sample_time_entity_activities(),
            issues,
            journals: [(
                IssueId::new(3),
                test_support::sample_parent_issue_journals(),
            )]
            .into(),
            attachments: [(
                IssueId::new(3),
                vec![test_support::sample_attachment(1, Some("image/png"), false)],
            )]
            .into(),
            custom_fields: vec![],
            custom_field_trackers: Default::default(),
            pending_uploads: Default::default(),
        };
        DemoRedmineClient {
            state: Arc::new(Mutex::new(state)),
        }
    }

    #[test]
    fn project_issue_pages_filter_sort_and_report_metadata() {
        let client = sample_client();
        let runtime = Builder::new_current_thread().build().unwrap();
        let first_page = runtime
            .block_on(client.get_project_issues(ProjectId::new(1), NonZeroUsize::new(1).unwrap()))
            .unwrap();
        assert_eq!(
            first_page
                .issues
                .iter()
                .map(|issue| issue.id.get())
                .collect::<Vec<_>>(),
            vec![3, 2, 1]
        );
        assert!(
            first_page
                .issues
                .iter()
                .all(|issue| issue.project_id == ProjectId::new(1))
        );
        assert_eq!(first_page.total_count, 3);
        assert_eq!(first_page.offset, 0);
        assert_eq!(first_page.limit, 50);

        let other_project = runtime
            .block_on(client.get_project_issues(ProjectId::new(2), NonZeroUsize::new(1).unwrap()))
            .unwrap();
        assert!(other_project.issues.is_empty());
        assert_eq!(other_project.total_count, 0);

        let outside_range = runtime
            .block_on(client.get_project_issues(ProjectId::new(1), NonZeroUsize::new(2).unwrap()))
            .unwrap();
        assert!(outside_range.issues.is_empty());
        assert_eq!(outside_range.total_count, 3);
        assert_eq!(outside_range.offset, 50);
    }

    #[test]
    fn master_getters_return_sample_values() {
        let client = sample_client();
        let runtime = Builder::new_current_thread().build().unwrap();

        macro_rules! names {
            ($values:expr) => {
                $values
                    .into_iter()
                    .map(|value| value.name)
                    .collect::<Vec<_>>()
            };
        }

        let categories = names!(runtime.block_on(client.get_categories()).unwrap());
        assert_eq!(categories.len(), 1);
        assert!(categories.contains(&String::from("category1")));

        let statuses = names!(runtime.block_on(client.get_issue_statuses()).unwrap());
        assert_eq!(statuses.len(), 6);
        assert!(statuses.contains(&String::from("新規(new)")));

        let priorities = names!(runtime.block_on(client.get_priorities()).unwrap());
        assert_eq!(priorities.len(), 4);
        assert!(priorities.contains(&String::from("major")));

        let projects = names!(runtime.block_on(client.get_projects()).unwrap());
        assert_eq!(projects.len(), 2);
        assert!(projects.contains(&String::from("Sample Project")));

        let versions = names!(runtime.block_on(client.get_target_versions()).unwrap());
        assert_eq!(versions.len(), 1);
        assert!(versions.contains(&String::from("v1.2.3")));

        let activities = names!(
            runtime
                .block_on(client.get_time_entity_activities())
                .unwrap()
        );
        assert_eq!(activities.len(), 3);
        assert!(activities.contains(&String::from("設計")));

        let trackers = names!(runtime.block_on(client.get_trackers()).unwrap());
        assert_eq!(trackers.len(), 3);
        assert!(trackers.contains(&String::from("Bug")));

        let users = names!(runtime.block_on(client.get_users()).unwrap());
        assert_eq!(users.len(), 2);
        assert!(users.contains(&String::from("user1")));
    }

    #[test]
    fn issue_getter_returns_matching_snapshot_and_not_found() {
        let client = sample_client();
        let runtime = Builder::new_current_thread().build().unwrap();

        let fetched = runtime.block_on(client.get_issue(IssueId::new(3))).unwrap();
        assert_eq!(fetched.aggregate.issue.id.get(), 3);
        assert_eq!(
            fetched
                .aggregate
                .journals
                .iter()
                .map(|journal| journal.id.get())
                .collect::<Vec<_>>(),
            vec![1, 2, 3]
        );
        let journal_free = runtime.block_on(client.get_issue(IssueId::new(2))).unwrap();
        assert_eq!(journal_free.aggregate.issue.id.get(), 2);
        assert!(journal_free.aggregate.journals.is_empty());

        assert!(matches!(
            runtime.block_on(client.get_issue(IssueId::new(999))),
            Err(RedmineClientError::NotFound { .. })
        ));
    }

    #[test]
    fn updates_are_visible_to_subsequent_gets() {
        let client = sample_client();
        let runtime = Builder::new_current_thread().build().unwrap();
        let update = IssueUpdate {
            subject: Some("changed subject".into()),
            assigned_to_id: Some(None),
            ..IssueUpdate::default()
        };
        runtime
            .block_on(client.update_issue(IssueId::new(3), &update))
            .unwrap();
        let fetched = runtime.block_on(client.get_issue(IssueId::new(3))).unwrap();
        assert_eq!(fetched.aggregate.issue.subject, "changed subject");
        assert_eq!(fetched.aggregate.assigned_to_id, None);
        assert_eq!(fetched.aggregate.tracker_id.get(), 3);
        assert_eq!(
            fetched.aggregate.updated_on,
            crate::test_support::local_date(2026, 2, 16)
        );
        assert_eq!(fetched.aggregate.journals.len(), 3);

        runtime
            .block_on(client.update_journal_notes(JournalId::new(2), "remote replacement"))
            .unwrap();
        let fetched = runtime.block_on(client.get_issue(IssueId::new(3))).unwrap();
        assert_eq!(fetched.aggregate.journals[1].notes, "remote replacement");

        runtime
            .block_on(client.update_issue_notes(IssueId::new(3), "local addition"))
            .unwrap();
        let fetched = runtime.block_on(client.get_issue(IssueId::new(3))).unwrap();
        assert_eq!(fetched.aggregate.journals.len(), 4);
        let added = fetched.aggregate.journals.last().unwrap();
        assert_eq!(added.id.get(), 4);
        assert_eq!(added.issue_id, IssueId::new(3));
        assert_eq!(added.user, "user1");
        assert_eq!(added.notes, "local addition");
    }

    #[test]
    fn emptied_notes_delete_only_the_journal_without_details() {
        let client = sample_client();
        let runtime = Builder::new_current_thread().build().unwrap();

        for id in [2, 3] {
            runtime
                .block_on(client.update_journal_notes(JournalId::new(id), ""))
                .unwrap();
        }

        let fetched = runtime.block_on(client.get_issue(IssueId::new(3))).unwrap();
        let ids: Vec<_> = fetched
            .aggregate
            .journals
            .iter()
            .map(|journal| journal.id.get())
            .collect();
        assert_eq!(ids, [1, 2]);
    }

    #[test]
    fn editing_existing_journals_after_an_upload_leaves_the_attachment_journal_unchanged() {
        let client = sample_client();
        let runtime = Builder::new_current_thread().build().unwrap();

        runtime.block_on(async {
            let token = client.upload_file("note.png", vec![0; 10]).await.unwrap();
            client
                .attach_upload(IssueId::new(2), &token, "note.png")
                .await
                .unwrap();

            for id in [1, 2, 3] {
                client
                    .update_journal_notes(JournalId::new(id), "edited")
                    .await
                    .unwrap();
            }

            let original = client.get_issue(IssueId::new(3)).await.unwrap();
            let notes: Vec<_> = original
                .aggregate
                .journals
                .iter()
                .map(|j| j.notes.as_str())
                .collect();
            assert_eq!(notes, ["edited", "edited", "edited"]);

            let uploaded = client.get_issue(IssueId::new(2)).await.unwrap();
            assert_eq!(uploaded.aggregate.journals[0].notes, "");
        });
    }

    #[test]
    fn attached_upload_appears_with_an_added_journal() {
        let client = sample_client();
        let runtime = Builder::new_current_thread().build().unwrap();

        let token = runtime
            .block_on(client.upload_file("ignored.png", vec![0; 10]))
            .unwrap();
        runtime
            .block_on(client.attach_upload(IssueId::new(2), &token, "note.png"))
            .unwrap();
        let issue = runtime.block_on(client.get_issue(IssueId::new(2))).unwrap();

        let [attachment] = issue.aggregate.attachments.as_slice() else {
            panic!("expected one attachment");
        };
        assert_eq!(attachment.id, AttachmentId::new(2));
        assert_eq!(attachment.filename, "note.png");
        assert_eq!(attachment.filesize, 10);
        let [journal] = issue.aggregate.journals.as_slice() else {
            panic!("expected one journal");
        };
        assert!(matches!(
            journal.details.as_slice(),
            [JournalDetail::Attachment(detail)]
                if detail.change
                    == JournalDetailAttachmentChange::Added {
                        filename: "note.png".to_string()
                    }
        ));
    }

    #[test]
    fn created_issue_appears_as_a_child_with_its_uploads() {
        let client = sample_client();
        let runtime = Builder::new_current_thread().build().unwrap();
        let token = runtime
            .block_on(client.upload_file("ignored.png", vec![0; 10]))
            .unwrap();

        let id = runtime
            .block_on(client.create_issue(&NewIssue {
                parent_issue_id: Some(IssueId::new(2)),
                uploads: vec![NewIssueUpload {
                    token,
                    filename: "screen.png".to_string(),
                }],
                ..new_issue("子Issue")
            }))
            .unwrap();

        let created = runtime.block_on(client.get_issue(id)).unwrap();
        assert_eq!(created.aggregate.issue.subject, "子Issue");
        assert_eq!(created.aggregate.parent_id, Some(IssueId::new(2)));
        let [attachment] = created.aggregate.attachments.as_slice() else {
            panic!("expected one attachment");
        };
        assert_eq!(attachment.filename, "screen.png");
        let parent = runtime.block_on(client.get_issue(IssueId::new(2))).unwrap();
        assert_eq!(parent.children.len(), 1);
        assert_eq!(parent.children[0].id, IssueId::new(4));
    }

    const CUSTOM_FIELDS_YAML: &str = r#"
custom_fields:
  - id: 1
    name: Severity
    field_format: list
    possible_values: [Low, High]
    tracker_ids: [1, 2]
  - id: 2
    name: Labels
    field_format: list
    multiple: true
    possible_values: [ui, api]
    tracker_ids: [1]
  - id: 3
    name: Build
    field_format: string
    tracker_ids: [2]
"#;

    fn single(id: u32, value: &str) -> IssueCustomValue {
        IssueCustomValue::single(CustomFieldId::new(id), Some(value.to_string()))
    }

    fn multiple(id: u32, values: &[&str]) -> IssueCustomValue {
        IssueCustomValue::multiple(
            CustomFieldId::new(id),
            values.iter().map(|value| value.to_string()),
        )
    }

    fn available_custom_values_for_tracker_1(values: &[IssueCustomValue]) -> Vec<IssueCustomValue> {
        let (fields, trackers) = yaml::issue_custom_fields(
            fixture_data::parse_custom_fields(CUSTOM_FIELDS_YAML).unwrap(),
        );
        DemoRedmineClient::available_custom_values(&fields, &trackers, TrackerId::new(1), values)
    }

    #[test]
    fn custom_values_contain_only_fields_of_the_tracker_in_definition_order() {
        assert_eq!(
            available_custom_values_for_tracker_1(&[
                single(3, "1.0"),
                multiple(2, &["api"]),
                single(1, "High"),
            ]),
            vec![single(1, "High"), multiple(2, &["api"])]
        );
    }

    #[test]
    fn custom_values_fill_fields_without_values_by_multiple() {
        assert_eq!(
            available_custom_values_for_tracker_1(&[]),
            vec![single(1, ""), multiple(2, &[])]
        );
    }

    #[test]
    fn created_issue_has_empty_values_for_fields_of_its_tracker() {
        let client = sample_client();
        {
            let mut state = client.state.lock().unwrap();
            (state.custom_fields, state.custom_field_trackers) = yaml::issue_custom_fields(
                fixture_data::parse_custom_fields(CUSTOM_FIELDS_YAML).unwrap(),
            );
        }
        let runtime = Builder::new_current_thread().build().unwrap();

        let id = runtime
            .block_on(client.create_issue(&NewIssue {
                tracker_id: Some(TrackerId::new(2)),
                ..new_issue("新しいIssue")
            }))
            .unwrap();

        let created = runtime.block_on(client.get_issue(id)).unwrap();
        assert_eq!(
            created.aggregate.custom_values,
            vec![single(1, ""), single(3, "")]
        );
    }

    #[test]
    fn updated_custom_fields_replace_only_the_sent_fields() {
        let client = sample_client();
        {
            let mut state = client.state.lock().unwrap();
            (state.custom_fields, state.custom_field_trackers) = yaml::issue_custom_fields(
                fixture_data::parse_custom_fields(CUSTOM_FIELDS_YAML).unwrap(),
            );
            let issue = state.issues.get_mut(&IssueId::new(1)).unwrap();
            issue.tracker_id = TrackerId::new(1);
            issue.custom_values = vec![single(1, "High")];
        }
        let runtime = Builder::new_current_thread().build().unwrap();
        let update = |custom_fields| {
            runtime
                .block_on(client.update_issue(
                    IssueId::new(1),
                    &IssueUpdate {
                        custom_fields,
                        ..IssueUpdate::default()
                    },
                ))
                .unwrap();
            runtime
                .block_on(client.get_issue(IssueId::new(1)))
                .unwrap()
                .aggregate
                .custom_values
        };

        assert_eq!(
            update(vec![multiple(2, &["api", "ui"])]),
            vec![single(1, "High"), multiple(2, &["api", "ui"])]
        );
        assert_eq!(
            update(vec![single(1, "")]),
            vec![single(1, ""), multiple(2, &["api", "ui"])]
        );
    }

    #[test]
    fn creating_an_issue_without_a_subject_or_with_an_unknown_parent_is_rejected() {
        let client = sample_client();
        let runtime = Builder::new_current_thread().build().unwrap();

        let blank = runtime.block_on(client.create_issue(&new_issue(" ")));
        let orphan = runtime.block_on(client.create_issue(&NewIssue {
            parent_issue_id: Some(IssueId::new(999)),
            ..new_issue("子Issue")
        }));

        assert!(matches!(
            blank,
            Err(RedmineClientError::UnprocessableEntity { .. })
        ));
        assert!(matches!(
            orphan,
            Err(RedmineClientError::UnprocessableEntity { .. })
        ));
    }

    fn new_issue(subject: &str) -> NewIssue {
        NewIssue {
            project_id: ProjectId::new(1),
            subject: subject.to_string(),
            parent_issue_id: None,
            description: None,
            tracker_id: None,
            status_id: None,
            priority_id: None,
            assigned_to_id: None,
            target_version_id: None,
            start_date: None,
            due_date: None,
            done_ratio: None,
            estimated_hours: None,
            category_id: None,
            uploads: Vec::new(),
        }
    }

    #[test]
    fn attaching_an_unknown_or_used_token_is_rejected() {
        let client = sample_client();
        let runtime = Builder::new_current_thread().build().unwrap();
        let token = runtime
            .block_on(client.upload_file("a.png", vec![0; 1]))
            .unwrap();
        runtime
            .block_on(client.attach_upload(IssueId::new(2), &token, "a.png"))
            .unwrap();

        let reused = runtime.block_on(client.attach_upload(IssueId::new(2), &token, "a.png"));

        assert!(matches!(
            reused,
            Err(RedmineClientError::UnprocessableEntity { .. })
        ));
    }

    #[test]
    fn updates_report_not_found() {
        let client = sample_client();
        let runtime = Builder::new_current_thread().build().unwrap();
        let update = IssueUpdate {
            subject: Some("missing".into()),
            ..IssueUpdate::default()
        };
        for result in [
            runtime.block_on(client.update_issue(IssueId::new(999), &update)),
            runtime.block_on(client.update_journal_notes(JournalId::new(999), "missing")),
            runtime.block_on(client.update_issue_notes(IssueId::new(999), "missing")),
        ] {
            assert!(matches!(result, Err(RedmineClientError::NotFound { .. })));
        }
    }

    #[test]
    fn issue_upload_succeeds_and_detects_conflicts() {
        let runtime = Builder::new_current_thread().build().unwrap();
        let client = Arc::new(sample_client());
        let dispatcher = journal_dispatcher(&client, &runtime);
        edit_description(&dispatcher, "local edit");
        runtime.block_on(run_usecases(
            UsecaseRequest::StartIssueUpload {
                id: IssueId::new(3),
            },
            dispatcher.clone(),
            usecase_clients(client.clone()),
        ));
        assert_eq!(
            dispatcher.borrow().store().try_get_issue_state(3),
            Some(IssueState::Synced)
        );
        assert_eq!(
            runtime
                .block_on(client.get_issue(IssueId::new(3)))
                .unwrap()
                .aggregate
                .issue
                .description,
            "local edit"
        );

        let client = Arc::new(sample_client());
        let dispatcher = journal_dispatcher(&client, &runtime);
        edit_description(&dispatcher, "local edit");
        let server_edit = IssueUpdate {
            description: Some("server edit".into()),
            ..IssueUpdate::default()
        };
        runtime
            .block_on(client.update_issue(IssueId::new(3), &server_edit))
            .unwrap();
        runtime.block_on(run_usecases(
            UsecaseRequest::StartIssueUpload {
                id: IssueId::new(3),
            },
            dispatcher.clone(),
            usecase_clients(client),
        ));
        assert!(
            dispatcher
                .borrow()
                .store()
                .try_get_issue_upload_conflict(IssueId::new(3))
                .is_some()
        );
    }

    fn edit_description(dispatcher: &Rc<RefCell<Dispatcher>>, body: &str) {
        dispatcher
            .borrow_mut()
            .dispatch(IssueAction::UpdateDescription {
                id: IssueId::new(3),
                body: body.to_string(),
            });
        dispatcher.borrow_mut().consume_action();
    }

    fn journal_dispatcher(
        client: &DemoRedmineClient,
        runtime: &tokio::runtime::Runtime,
    ) -> Rc<RefCell<Dispatcher>> {
        let fetched = runtime.block_on(client.get_issue(IssueId::new(3))).unwrap();
        let mut dispatcher = Dispatcher::new();
        crate::test_support::dispatch_loaded_issue(&mut dispatcher, fetched.aggregate);
        Rc::new(RefCell::new(dispatcher))
    }

    #[test]
    #[ignore = "fixture consistency"]
    fn embedded_fixtures_upload_the_sample_image() {
        let runtime = Builder::new_current_thread().build().unwrap();
        let client = Arc::new(DemoRedmineClient::new());
        let dispatcher = journal_dispatcher(&client, &runtime);

        runtime.block_on(run_usecases(
            UsecaseRequest::StartAttachmentUpload {
                issue_id: IssueId::new(3),
                filename: "picked.png".to_string(),
                path: PathBuf::from("ignored/by/the/demo.png"),
            },
            dispatcher.clone(),
            UsecaseClients {
                redmine: client,
                local_file: Arc::new(DemoLocalFileClient),
            },
        ));

        let dispatcher = dispatcher.borrow();
        let store = dispatcher.store();
        assert_eq!(store.try_get_attachment_upload(3), None);
        let (issue, _) = store.get_issue(3);
        assert_eq!(
            issue
                .attachments()
                .iter()
                .map(|attachment| (attachment.filename.as_str(), attachment.filesize))
                .collect::<Vec<_>>(),
            // seedのIssue 3は添付ファイル1を持つため、追加した添付ファイルはその後ろに並ぶ。
            vec![("sample.png", 428_397), ("picked.png", 428_397)]
        );
    }

    #[test]
    fn local_journal_upload_adds_a_journal() {
        let client = Arc::new(sample_client());
        let runtime = Builder::new_current_thread().build().unwrap();
        let dispatcher = journal_dispatcher(&client, &runtime);
        dispatcher
            .borrow_mut()
            .dispatch(JournalAction::CreateLocal {
                issue_id: IssueId::new(3),
            });
        dispatcher.borrow_mut().consume_action();
        dispatcher
            .borrow_mut()
            .dispatch(JournalAction::EditLocalNotes {
                issue_id: IssueId::new(3),
                notes: "uploaded local".into(),
            });
        dispatcher.borrow_mut().consume_action();
        let actions = runtime.block_on(complete_usecase(start_local_journal_upload(
            dispatcher.clone(),
            client.clone(),
            IssueId::new(3),
        )));
        assert!(matches!(
            actions.as_slice(),
            [Action::JournalFetched(
                JournalFetchedAction::CompleteLocalUploadWithFetched { .. }
            )]
        ));
        let fetched = runtime.block_on(client.get_issue(IssueId::new(3))).unwrap();
        assert_eq!(
            fetched.aggregate.journals.last().unwrap().notes,
            "uploaded local"
        );
    }

    #[test]
    fn remote_journal_upload_succeeds_and_detects_conflict() {
        let runtime = Builder::new_current_thread().build().unwrap();
        let client = Arc::new(sample_client());
        let dispatcher = journal_dispatcher(&client, &runtime);
        dispatcher
            .borrow_mut()
            .dispatch(JournalAction::EditRemoteNotes {
                issue_id: IssueId::new(3),
                journal_id: JournalId::new(2),
                notes: "uploaded remote".into(),
            });
        dispatcher.borrow_mut().consume_action();
        let actions = runtime.block_on(complete_usecase(start_remote_journal_upload(
            dispatcher,
            client.clone(),
            IssueId::new(3),
            JournalId::new(2),
        )));
        assert!(matches!(
            actions.as_slice(),
            [Action::JournalFetched(
                JournalFetchedAction::CompleteRemoteUpload { .. }
            )]
        ));
        let fetched = runtime.block_on(client.get_issue(IssueId::new(3))).unwrap();
        assert_eq!(fetched.aggregate.journals[1].notes, "uploaded remote");

        let client = Arc::new(sample_client());
        let dispatcher = journal_dispatcher(&client, &runtime);
        dispatcher
            .borrow_mut()
            .dispatch(JournalAction::EditRemoteNotes {
                issue_id: IssueId::new(3),
                journal_id: JournalId::new(2),
                notes: "uploaded remote".into(),
            });
        dispatcher.borrow_mut().consume_action();
        runtime
            .block_on(client.update_journal_notes(JournalId::new(2), "server edit"))
            .unwrap();
        let actions = runtime.block_on(complete_usecase(start_remote_journal_upload(
            dispatcher,
            client,
            IssueId::new(3),
            JournalId::new(2),
        )));
        assert!(matches!(
            actions.as_slice(),
            [Action::JournalFetched(
                JournalFetchedAction::DetectRemoteUploadConflict { .. }
            )]
        ));
    }
}
