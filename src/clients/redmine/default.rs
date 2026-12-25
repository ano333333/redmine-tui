use std::num::NonZeroUsize;

use reqwest::StatusCode;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::clients::redmine::base::{FetchedIssue, PROJECT_ISSUES_PAGE_LIMIT};
use crate::clients::redmine::{
    IssueUpdate, NewIssue, RedmineClient, RedmineClientError, RedmineHttpError,
};
use crate::entities::{
    Category, CustomField, CustomFieldPossibleValue, Issue, IssueAggregate, IssueChild,
    IssueStatus, Priority, Project, ProjectIssuesPage, TargetVersion, TimeEntityActivity, Tracker,
    User,
};
use crate::vos::{
    AttachmentId, CategoryId, CustomFieldId, EntityIdValue, IssueId, IssueStatusId, JournalId,
    PriorityId, ProjectId, TargetVersionId, TimeEntityActivityId, TrackerId, UploadToken, UserId,
};

use super::{journal_detail_conversion, value_conversion};

mod attachment_conversion;
mod custom_value_conversion;
mod journal_conversion;
mod named_entity;

// FIXME: ユーザーを全列挙しないことを前提としたStore管理
const PAGE_LIMIT: usize = 100;

pub struct DefaultRedmineClient {
    host_url: String,
    access_token: String,
    http_client: reqwest::Client,
}

impl DefaultRedmineClient {
    pub fn new(host_url: impl Into<String>, access_token: impl Into<String>) -> Self {
        Self {
            host_url: host_url.into().trim_end_matches('/').to_string(),
            access_token: access_token.into(),
            http_client: reqwest::Client::new(),
        }
    }

    async fn get_json<T: DeserializeOwned>(&self, path: &str) -> Result<T, RedmineClientError> {
        let method = "GET";
        let url = format!("{}{}", self.host_url, path);
        let response = self
            .http_client
            .get(&url)
            .header("X-Redmine-API-Key", &self.access_token)
            .send()
            .await
            .map_err(map_request_error)?;

        let status = response.status();
        if !status.is_success() {
            let response_body = response.text().await.unwrap_or_else(|error| {
                format!("failed to read Redmine error response body: {error}")
            });
            return map_response_status(
                status,
                RedmineHttpError {
                    method: method.to_string(),
                    url,
                    status_code: status.as_u16(),
                    response_body,
                },
            );
        }

        response.json().await.map_err(map_response_body_error)
    }

    async fn put_empty<T: Serialize>(
        &self,
        path: &str,
        body: &T,
    ) -> Result<(), RedmineClientError> {
        let method = "PUT";
        let url = format!("{}{}", self.host_url, path);
        let response = self
            .http_client
            .put(&url)
            .header("X-Redmine-API-Key", &self.access_token)
            .json(body)
            .send()
            .await
            .map_err(map_request_error)?;

        let status = response.status();
        if !status.is_success() {
            let response_body = response.text().await.unwrap_or_else(|error| {
                format!("failed to read Redmine error response body: {error}")
            });
            return map_response_status(
                status,
                RedmineHttpError {
                    method: method.to_string(),
                    url,
                    status_code: status.as_u16(),
                    response_body,
                },
            );
        }

        Ok(())
    }

    async fn post_json<B: Serialize, T: DeserializeOwned>(
        &self,
        path: &str,
        body: &B,
    ) -> Result<T, RedmineClientError> {
        let method = "POST";
        let url = format!("{}{}", self.host_url, path);
        let response = self
            .http_client
            .post(&url)
            .header("X-Redmine-API-Key", &self.access_token)
            .json(body)
            .send()
            .await
            .map_err(map_request_error)?;

        let status = response.status();
        if !status.is_success() {
            let response_body = response.text().await.unwrap_or_else(|error| {
                format!("failed to read Redmine error response body: {error}")
            });
            return map_response_status(
                status,
                RedmineHttpError {
                    method: method.to_string(),
                    url,
                    status_code: status.as_u16(),
                    response_body,
                },
            );
        }

        response.json().await.map_err(map_response_body_error)
    }

    async fn post_bytes_json<T: DeserializeOwned>(
        &self,
        path: &str,
        query: &[(&str, &str)],
        content: Vec<u8>,
    ) -> Result<T, RedmineClientError> {
        let method = "POST";
        let url = format!("{}{}", self.host_url, path);
        let response = self
            .http_client
            .post(&url)
            .query(query)
            .header("X-Redmine-API-Key", &self.access_token)
            .header(reqwest::header::CONTENT_TYPE, "application/octet-stream")
            .body(content)
            .send()
            .await
            .map_err(map_request_error)?;

        let status = response.status();
        if !status.is_success() {
            let response_body = response.text().await.unwrap_or_else(|error| {
                format!("failed to read Redmine error response body: {error}")
            });
            return map_response_status(
                status,
                RedmineHttpError {
                    method: method.to_string(),
                    url,
                    status_code: status.as_u16(),
                    response_body,
                },
            );
        }

        response.json().await.map_err(map_response_body_error)
    }

    async fn get_bytes(&self, path: &str, max_len: u64) -> Result<Vec<u8>, RedmineClientError> {
        let method = "GET";
        let url = format!("{}{}", self.host_url, path);
        let mut response = self
            .http_client
            .get(&url)
            .header("X-Redmine-API-Key", &self.access_token)
            .send()
            .await
            .map_err(map_request_error)?;

        let status = response.status();
        if !status.is_success() {
            let response_body = response.text().await.unwrap_or_else(|error| {
                format!("failed to read Redmine error response body: {error}")
            });
            return map_response_status(
                status,
                RedmineHttpError {
                    method: method.to_string(),
                    url,
                    status_code: status.as_u16(),
                    response_body,
                },
            );
        }

        // Content-Lengthがない応答もあるため、読みながら上限を確かめる。
        if response
            .content_length()
            .is_some_and(|length| length > max_len)
        {
            return Err(too_large(&url, max_len));
        }
        let mut content = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(map_response_body_error)? {
            if content.len() as u64 + chunk.len() as u64 > max_len {
                return Err(too_large(&url, max_len));
            }
            content.extend_from_slice(&chunk);
        }
        Ok(content)
    }

    async fn get_paginated<R>(&self, path: &str) -> Result<Vec<R::Item>, RedmineClientError>
    where
        R: DeserializeOwned + PaginatedResponse,
    {
        let mut offset = 0;
        let mut items = Vec::new();

        loop {
            let separator = if path.contains('?') { '&' } else { '?' };
            let page_path = format!("{path}{separator}limit={PAGE_LIMIT}&offset={offset}");
            let response: R = self.get_json(&page_path).await?;
            let (mut page_items, page_info) = response.into_parts();
            let page_item_count = page_items.len();

            items.append(&mut page_items);

            if page_info.is_last_page(offset, page_item_count) {
                break;
            }

            offset += page_item_count;
        }

        Ok(items)
    }
}

impl RedmineClient for DefaultRedmineClient {
    async fn get_categories(&self) -> Result<Vec<Category>, RedmineClientError> {
        let mut categories = Vec::new();

        for project in self.get_projects().await? {
            let path = format!("/projects/{}/issue_categories.json", project.id.get());
            categories.extend(self.get_paginated::<IssueCategoriesResponse>(&path).await?);
        }

        Ok(categories)
    }

    async fn get_custom_fields(&self) -> Result<Vec<CustomField>, RedmineClientError> {
        // Redmineはこの一覧をページングせず、`limit`と`offset`を無視して全件を返す。
        Ok(self
            .get_json::<CustomFieldsResponse>("/custom_fields.json")
            .await?
            .custom_fields
            .into_iter()
            .filter(|field| field.customized_type == "issue")
            .map(Into::into)
            .collect())
    }

    async fn get_issue(&self, id: IssueId) -> Result<FetchedIssue, RedmineClientError> {
        let mut response: IssueResponse = self
            .get_json(&format!(
                "/issues/{id}.json?include=children,journals,attachments"
            ))
            .await?;

        // Issue変換でresponse.issue全体を消費するため、子一覧を先に分離する。
        let children = std::mem::take(&mut response.issue.children)
            .into_iter()
            .map(IssueChild::from)
            .collect();
        Ok(FetchedIssue {
            aggregate: response.issue.try_into()?,
            children,
        })
    }

    async fn update_issue(
        &self,
        issue_id: IssueId,
        update: &IssueUpdate,
    ) -> Result<(), RedmineClientError> {
        self.put_empty(
            &format!("/issues/{}.json", issue_id.get()),
            &UpdateIssueRequest::from(update),
        )
        .await
    }

    async fn create_issue(&self, issue: &NewIssue) -> Result<IssueId, RedmineClientError> {
        let response: CreateIssueResponse = self
            .post_json("/issues.json", &CreateIssueRequest::from(issue))
            .await?;
        Ok(IssueId::new(response.issue.id))
    }

    async fn update_journal_notes(
        &self,
        journal_id: JournalId,
        notes: &str,
    ) -> Result<(), RedmineClientError> {
        self.put_empty(
            &format!("/journals/{}.json", journal_id.get()),
            &UpdateJournalRequest {
                journal: UpdateJournal {
                    notes: notes.to_string(),
                },
            },
        )
        .await
    }

    async fn update_issue_notes(
        &self,
        issue_id: IssueId,
        notes: &str,
    ) -> Result<(), RedmineClientError> {
        self.put_empty(
            &format!("/issues/{}.json", issue_id.get()),
            &UpdateIssueNotesRequest {
                issue: UpdateIssueNotes {
                    notes: notes.to_string(),
                },
            },
        )
        .await
    }

    async fn upload_file(
        &self,
        filename: &str,
        content: Vec<u8>,
    ) -> Result<UploadToken, RedmineClientError> {
        let response: UploadResponse = self
            .post_bytes_json("/uploads.json", &[("filename", filename)], content)
            .await?;
        Ok(UploadToken::new(response.upload.token))
    }

    async fn attach_upload(
        &self,
        issue_id: IssueId,
        token: &UploadToken,
        filename: &str,
    ) -> Result<(), RedmineClientError> {
        self.put_empty(
            &format!("/issues/{}.json", issue_id.get()),
            &AttachUploadRequest {
                issue: AttachUpload {
                    uploads: vec![IssueUpload {
                        token: token.as_str().to_string(),
                        filename: filename.to_string(),
                    }],
                },
            },
        )
        .await
    }

    async fn get_attachment_thumbnail(
        &self,
        id: AttachmentId,
        size: u32,
        max_len: u64,
    ) -> Result<Vec<u8>, RedmineClientError> {
        self.get_bytes(
            &format!("/attachments/thumbnail/{}/{size}", id.get()),
            max_len,
        )
        .await
    }

    async fn get_attachment_content(
        &self,
        id: AttachmentId,
        max_len: u64,
    ) -> Result<Vec<u8>, RedmineClientError> {
        self.get_bytes(&format!("/attachments/download/{}", id.get()), max_len)
            .await
    }

    async fn get_issue_statuses(&self) -> Result<Vec<IssueStatus>, RedmineClientError> {
        Ok(self
            .get_json::<IssueStatusesResponse>("/issue_statuses.json")
            .await?
            .issue_statuses
            .into_iter()
            .map(Into::into)
            .collect())
    }

    async fn get_priorities(&self) -> Result<Vec<Priority>, RedmineClientError> {
        Ok(self
            .get_json::<PrioritiesResponse>("/enumerations/issue_priorities.json")
            .await?
            .issue_priorities
            .into_iter()
            .map(Into::into)
            .collect())
    }

    async fn get_projects(&self) -> Result<Vec<Project>, RedmineClientError> {
        self.get_paginated::<ProjectsResponse>("/projects.json")
            .await
    }

    async fn get_project_issues(
        &self,
        project_id: ProjectId,
        page: NonZeroUsize,
    ) -> Result<ProjectIssuesPage, RedmineClientError> {
        let expected_offset = page
            .get()
            .checked_sub(1)
            .and_then(|value| value.checked_mul(PROJECT_ISSUES_PAGE_LIMIT))
            .ok_or_else(|| RedmineClientError::Client {
                reason: format!("project issue page {} has an invalid offset", page.get()),
            })?;
        let response: ProjectIssuesResponse = self
            .get_json(&format!(
                "/issues.json?project_id={}&status_id=*&sort=id:desc&limit={PROJECT_ISSUES_PAGE_LIMIT}&page={}",
                project_id.get(),
                page.get(),
            ))
            .await?;

        if response.limit != PROJECT_ISSUES_PAGE_LIMIT {
            return Err(RedmineClientError::Client {
                reason: format!(
                    "project issues response limit {} does not match requested limit {PROJECT_ISSUES_PAGE_LIMIT}",
                    response.limit
                ),
            });
        }
        if response.offset != expected_offset {
            return Err(RedmineClientError::Client {
                reason: format!(
                    "project issues response offset {} does not match requested offset {expected_offset}",
                    response.offset
                ),
            });
        }

        let issues: Vec<Issue> = response.issues.into_iter().map(Into::into).collect();
        if issues.iter().any(|issue| issue.project_id != project_id) {
            return Err(RedmineClientError::Client {
                reason: format!(
                    "project issues response contains an issue outside requested project {}",
                    project_id.get()
                ),
            });
        }

        Ok(ProjectIssuesPage {
            issues,
            total_count: response.total_count,
            offset: response.offset,
            limit: response.limit,
        })
    }

    async fn get_target_versions(&self) -> Result<Vec<TargetVersion>, RedmineClientError> {
        let mut versions = Vec::new();

        for project in self.get_projects().await? {
            let path = format!("/projects/{}/versions.json", project.id.get());
            versions.extend(self.get_paginated::<VersionsResponse>(&path).await?);
        }

        Ok(versions)
    }

    async fn get_time_entity_activities(
        &self,
    ) -> Result<Vec<TimeEntityActivity>, RedmineClientError> {
        Ok(self
            .get_json::<TimeEntryActivitiesResponse>("/enumerations/time_entry_activities.json")
            .await?
            .time_entry_activities
            .into_iter()
            .map(Into::into)
            .collect())
    }

    async fn get_trackers(&self) -> Result<Vec<Tracker>, RedmineClientError> {
        Ok(self
            .get_json::<TrackersResponse>("/trackers.json")
            .await?
            .trackers
            .into_iter()
            .map(Into::into)
            .collect())
    }

    async fn get_users(&self) -> Result<Vec<User>, RedmineClientError> {
        self.get_paginated::<UsersResponse>("/users.json").await
    }
}

fn map_response_status<T>(
    status: StatusCode,
    context: RedmineHttpError,
) -> Result<T, RedmineClientError> {
    match status.as_u16() {
        400 => Err(RedmineClientError::BadRequest { context }),
        401 => Err(RedmineClientError::Unauthorized { context }),
        403 | 404 => Err(RedmineClientError::NotFound { context }),
        // ファイル送信では、Redmineの前段のproxyがサイズや形式を413・415で拒否することがある。
        413 | 415 | 422 => Err(RedmineClientError::UnprocessableEntity { context }),
        500..=599 => Err(RedmineClientError::InternalServerError { context }),
        // TODO: 想定外のステータスでpanicせず、`RedmineClientError::Client`を返す。proxyが429や408を返すと、
        // 画像1枚の取得のような任意の処理でもworkerがpanicし、アプリが終了する。
        _ => panic!(
            "unexpected Redmine response status: {} for {} {} with body: {}",
            status.as_u16(),
            context.method,
            context.url,
            context.response_body
        ),
    }
}

fn too_large(url: &str, max_len: u64) -> RedmineClientError {
    RedmineClientError::Client {
        reason: format!("GET {url} returned more than {max_len} bytes"),
    }
}

fn map_request_error(error: reqwest::Error) -> RedmineClientError {
    if error.is_builder() {
        RedmineClientError::Client {
            reason: error.to_string(),
        }
    } else {
        RedmineClientError::Network {
            reason: error.to_string(),
        }
    }
}

fn map_response_body_error(error: reqwest::Error) -> RedmineClientError {
    if error.is_decode() {
        RedmineClientError::Client {
            reason: error.to_string(),
        }
    } else {
        RedmineClientError::Network {
            reason: error.to_string(),
        }
    }
}

#[derive(Debug, Clone, Copy, Deserialize)]
struct PageInfo {
    #[serde(default)]
    total_count: Option<usize>,
    #[serde(default)]
    limit: Option<usize>,
}

impl PageInfo {
    fn is_last_page(self, offset: usize, page_item_count: usize) -> bool {
        if page_item_count == 0 {
            return true;
        }

        let limit = self.limit.unwrap_or(PAGE_LIMIT);
        if page_item_count < limit {
            return true;
        }

        self.total_count
            .map(|total_count| offset + page_item_count >= total_count)
            .unwrap_or(true)
    }
}

trait PaginatedResponse {
    type Item;

    fn into_parts(self) -> (Vec<Self::Item>, PageInfo);
}

#[derive(Deserialize)]
struct RedmineIssueStatus {
    id: u32,
    name: String,
    is_closed: bool,
}

impl From<RedmineIssueStatus> for IssueStatus {
    fn from(value: RedmineIssueStatus) -> Self {
        Self {
            id: IssueStatusId::new(value.id),
            name: value.name,
            is_closed: value.is_closed,
        }
    }
}

#[derive(Deserialize)]
struct RedmineTimeEntryActivity {
    id: u32,
    name: String,
    is_default: bool,
}

impl From<RedmineTimeEntryActivity> for TimeEntityActivity {
    fn from(value: RedmineTimeEntryActivity) -> Self {
        Self {
            id: TimeEntityActivityId::new(value.id),
            name: value.name,
            is_default: value.is_default,
        }
    }
}

#[derive(Deserialize)]
struct RedmineUser {
    id: u32,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    firstname: Option<String>,
    #[serde(default)]
    lastname: Option<String>,
}

impl RedmineUser {
    fn display_name(self) -> String {
        if let Some(name) = self.name {
            return name;
        }

        match (self.firstname, self.lastname) {
            (Some(firstname), Some(lastname)) if !lastname.is_empty() => {
                format!("{firstname} {lastname}")
            }
            (Some(firstname), _) => firstname,
            (_, Some(lastname)) => lastname,
            _ => String::new(),
        }
    }
}

impl From<RedmineUser> for User {
    fn from(value: RedmineUser) -> Self {
        Self {
            id: UserId::new(value.id),
            name: value.display_name(),
        }
    }
}

#[derive(Deserialize)]
struct UsersResponse {
    users: Vec<RedmineUser>,
    #[serde(flatten)]
    page_info: PageInfo,
}

impl PaginatedResponse for UsersResponse {
    type Item = User;

    fn into_parts(self) -> (Vec<Self::Item>, PageInfo) {
        (
            self.users.into_iter().map(Into::into).collect(),
            self.page_info,
        )
    }
}

#[derive(Deserialize)]
struct ProjectsResponse {
    projects: Vec<named_entity::NamedRedmineEntity>,
    #[serde(flatten)]
    page_info: PageInfo,
}

impl PaginatedResponse for ProjectsResponse {
    type Item = Project;

    fn into_parts(self) -> (Vec<Self::Item>, PageInfo) {
        (
            self.projects.into_iter().map(Into::into).collect(),
            self.page_info,
        )
    }
}

#[derive(Deserialize)]
struct RedmineIssueCategory {
    id: u32,
    name: String,
    project: RedmineIssueCategoryProject,
}

#[derive(Deserialize)]
struct RedmineIssueCategoryProject {
    id: u32,
}

impl From<RedmineIssueCategory> for Category {
    fn from(value: RedmineIssueCategory) -> Self {
        Self {
            id: CategoryId::new(value.id),
            name: value.name,
            project_id: ProjectId::new(value.project.id),
        }
    }
}

#[derive(Deserialize)]
struct IssueCategoriesResponse {
    issue_categories: Vec<RedmineIssueCategory>,
    #[serde(flatten)]
    page_info: PageInfo,
}

impl PaginatedResponse for IssueCategoriesResponse {
    type Item = Category;

    fn into_parts(self) -> (Vec<Self::Item>, PageInfo) {
        (
            self.issue_categories.into_iter().map(Into::into).collect(),
            self.page_info,
        )
    }
}

#[derive(Deserialize)]
struct RedmineVersion {
    id: u32,
    name: String,
    project: RedmineVersionProject,
}

#[derive(Deserialize)]
struct RedmineVersionProject {
    id: u32,
}

impl From<RedmineVersion> for TargetVersion {
    fn from(value: RedmineVersion) -> Self {
        Self {
            id: TargetVersionId::new(value.id),
            name: value.name,
            project_id: ProjectId::new(value.project.id),
        }
    }
}

#[derive(Deserialize)]
struct VersionsResponse {
    versions: Vec<RedmineVersion>,
    #[serde(flatten)]
    page_info: PageInfo,
}

impl PaginatedResponse for VersionsResponse {
    type Item = TargetVersion;

    fn into_parts(self) -> (Vec<Self::Item>, PageInfo) {
        (
            self.versions.into_iter().map(Into::into).collect(),
            self.page_info,
        )
    }
}

#[derive(Deserialize)]
struct CustomFieldsResponse {
    custom_fields: Vec<RedmineCustomField>,
}

#[derive(Deserialize)]
struct RedmineCustomField {
    id: u32,
    name: String,
    customized_type: String,
    field_format: String,
    multiple: bool,
    is_required: bool,
    #[serde(default)]
    possible_values: Vec<RedmineCustomFieldPossibleValue>,
}

#[derive(Deserialize)]
struct RedmineCustomFieldPossibleValue {
    value: String,
    label: String,
}

impl From<RedmineCustomField> for CustomField {
    fn from(value: RedmineCustomField) -> Self {
        Self {
            id: CustomFieldId::new(value.id),
            name: value.name,
            format: value.field_format.as_str().into(),
            multiple: value.multiple,
            is_required: value.is_required,
            possible_values: value
                .possible_values
                .into_iter()
                .map(|possible_value| CustomFieldPossibleValue {
                    value: possible_value.value,
                    label: possible_value.label,
                })
                .collect(),
        }
    }
}

#[derive(Deserialize)]
struct IssueStatusesResponse {
    issue_statuses: Vec<RedmineIssueStatus>,
}

#[derive(Deserialize)]
struct PrioritiesResponse {
    issue_priorities: Vec<named_entity::NamedRedmineEntity>,
}

#[derive(Deserialize)]
struct TimeEntryActivitiesResponse {
    time_entry_activities: Vec<RedmineTimeEntryActivity>,
}

#[derive(Deserialize)]
struct TrackersResponse {
    trackers: Vec<named_entity::NamedRedmineEntity>,
}

#[derive(Deserialize)]
struct IssueResponse {
    issue: RedmineIssue,
}

#[derive(Deserialize)]
struct ProjectIssuesResponse {
    issues: Vec<RedmineProjectIssue>,
    total_count: usize,
    offset: usize,
    limit: usize,
}

#[derive(Deserialize)]
struct RedmineProjectIssue {
    id: u32,
    project: RedmineIdRef,
    subject: String,
    #[serde(default)]
    description: Option<String>,
    status: RedmineIdRef,
}

impl From<RedmineProjectIssue> for Issue {
    fn from(value: RedmineProjectIssue) -> Self {
        Self {
            id: IssueId::new(value.id),
            project_id: ProjectId::new(value.project.id),
            subject: value.subject,
            description: value.description.unwrap_or_default(),
            status_id: IssueStatusId::new(value.status.id),
        }
    }
}

#[derive(Deserialize)]
struct UploadResponse {
    upload: RedmineUpload,
}

#[derive(Deserialize)]
struct RedmineUpload {
    token: String,
}

#[derive(Serialize)]
struct AttachUploadRequest {
    issue: AttachUpload,
}

#[derive(Serialize)]
struct AttachUpload {
    uploads: Vec<IssueUpload>,
}

#[derive(Serialize)]
struct IssueUpload {
    token: String,
    filename: String,
}

#[derive(Serialize)]
struct UpdateJournalRequest {
    journal: UpdateJournal,
}

#[derive(Serialize)]
struct UpdateJournal {
    notes: String,
}

#[derive(Serialize)]
struct UpdateIssueNotesRequest {
    issue: UpdateIssueNotes,
}

#[derive(Serialize)]
struct UpdateIssueNotes {
    notes: String,
}

#[derive(Serialize)]
struct CreateIssueRequest {
    issue: CreateIssue,
}

impl From<&NewIssue> for CreateIssueRequest {
    fn from(issue: &NewIssue) -> Self {
        let format_date = |date: DateTimeLocal| date.format("%Y-%m-%d").to_string();
        Self {
            issue: CreateIssue {
                project_id: issue.project_id.get(),
                subject: issue.subject.clone(),
                parent_issue_id: issue.parent_issue_id.map(|id| id.get()),
                description: issue.description.clone(),
                tracker_id: issue.tracker_id.map(|id| id.get()),
                status_id: issue.status_id.map(|id| id.get()),
                priority_id: issue.priority_id.map(|id| id.get()),
                assigned_to_id: issue.assigned_to_id.map(|id| id.get()),
                fixed_version_id: issue.target_version_id.map(|id| id.get()),
                start_date: issue.start_date.map(format_date).unwrap_or_default(),
                due_date: issue.due_date.map(format_date).unwrap_or_default(),
                done_ratio: issue.done_ratio,
                estimated_hours: issue.estimated_hours,
                category_id: issue.category_id.map(|id| id.get()),
                uploads: issue
                    .uploads
                    .iter()
                    .map(|upload| IssueUpload {
                        token: upload.token.as_str().to_string(),
                        filename: upload.filename.clone(),
                    })
                    .collect(),
            },
        }
    }
}

/// 日付以外の`None`の属性は省略し、Redmineの既定値にする。
#[derive(Serialize)]
struct CreateIssue {
    project_id: u32,
    subject: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    parent_issue_id: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tracker_id: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    status_id: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    priority_id: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    assigned_to_id: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    fixed_version_id: Option<u32>,
    // 省くと設定「現在の日付を新しいチケットの開始日とする」が有効なRedmineは開始日を今日にするため、日付なしは空文字で送る。期日もそろえる。
    start_date: String,
    due_date: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    done_ratio: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    estimated_hours: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    category_id: Option<u32>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    uploads: Vec<IssueUpload>,
}

#[derive(Deserialize)]
struct CreateIssueResponse {
    issue: CreatedIssue,
}

#[derive(Deserialize)]
struct CreatedIssue {
    id: u32,
}

#[derive(Serialize)]
struct UpdateIssueRequest {
    issue: UpdateIssue,
}

impl From<&IssueUpdate> for UpdateIssueRequest {
    fn from(update: &IssueUpdate) -> Self {
        Self {
            issue: UpdateIssue::from(update),
        }
    }
}

/// `None`の属性は省略し、送信対象だけをPUTする。
#[derive(Serialize)]
struct UpdateIssue {
    #[serde(skip_serializing_if = "Option::is_none")]
    subject: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    project_id: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tracker_id: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    status_id: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    priority_id: Option<u32>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "serialize_clearable"
    )]
    assigned_to_id: Option<Option<u32>>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "serialize_clearable"
    )]
    fixed_version_id: Option<Option<u32>>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "serialize_clearable"
    )]
    start_date: Option<Option<String>>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "serialize_clearable"
    )]
    due_date: Option<Option<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    done_ratio: Option<u16>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "serialize_clearable"
    )]
    estimated_hours: Option<Option<f64>>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "serialize_clearable"
    )]
    category_id: Option<Option<u32>>,
    // 空の配列でも送ると、Redmineは変更していない必須のフィールドまで検査して422を返す。
    #[serde(skip_serializing_if = "Vec::is_empty")]
    custom_fields: Vec<custom_value_conversion::UpdateCustomField>,
}

impl From<&IssueUpdate> for UpdateIssue {
    fn from(update: &IssueUpdate) -> Self {
        let format_date =
            |date: Option<DateTimeLocal>| date.map(|date| date.format("%Y-%m-%d").to_string());
        Self {
            subject: update.subject.clone(),
            description: update.description.clone(),
            project_id: update.project_id.map(|id| id.get()),
            tracker_id: update.tracker_id.map(|id| id.get()),
            status_id: update.status_id.map(|id| id.get()),
            priority_id: update.priority_id.map(|id| id.get()),
            assigned_to_id: update.assigned_to_id.map(|id| id.map(|id| id.get())),
            fixed_version_id: update.target_version_id.map(|id| id.map(|id| id.get())),
            start_date: update.start_date.map(format_date),
            due_date: update.due_date.map(format_date),
            done_ratio: update.done_ratio,
            estimated_hours: update.estimated_hours,
            category_id: update.category_id.map(|id| id.map(|id| id.get())),
            custom_fields: update.custom_fields.iter().map(Into::into).collect(),
        }
    }
}

type DateTimeLocal = chrono::DateTime<chrono::Local>;

// RedmineはJSONのnullを属性の解除として扱わず無視するため、解除は空文字で送る。
fn serialize_clearable<T, S>(value: &Option<Option<T>>, serializer: S) -> Result<S::Ok, S::Error>
where
    T: Serialize,
    S: serde::Serializer,
{
    match value {
        Some(Some(value)) => value.serialize(serializer),
        Some(None) => serializer.serialize_str(""),
        // 空文字で送ると解除になりサーバーの値が消えるため、送らない値は`skip_serializing_if`で省く。
        None => unreachable!("unsent fields must be skipped before serialization"),
    }
}

#[derive(Deserialize)]
struct RedmineIssue {
    id: u32,
    subject: String,
    author: RedmineIdRef,
    created_on: String,
    updated_on: String,
    project: RedmineIdRef,
    tracker: RedmineIdRef,
    status: RedmineIdRef,
    priority: RedmineIdRef,
    #[serde(default)]
    assigned_to: Option<RedmineIdRef>,
    #[serde(default)]
    fixed_version: Option<RedmineIdRef>,
    #[serde(default)]
    start_date: Option<String>,
    #[serde(default)]
    due_date: Option<String>,
    done_ratio: u16,
    #[serde(default)]
    estimated_hours: Option<f64>,
    #[serde(default)]
    total_spent_hours: Option<f64>,
    #[serde(default)]
    category: Option<RedmineIdRef>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    parent: Option<RedmineIdRef>,
    #[serde(default)]
    children: Vec<RedmineChild>,
    #[serde(default)]
    journals: Vec<journal_conversion::RedmineJournal>,
    #[serde(default)]
    attachments: Vec<attachment_conversion::RedmineAttachment>,
    #[serde(default)]
    custom_fields: Vec<custom_value_conversion::RedmineIssueCustomField>,
}

impl TryFrom<RedmineIssue> for IssueAggregate {
    type Error = RedmineClientError;

    fn try_from(value: RedmineIssue) -> Result<Self, Self::Error> {
        let issue_id = IssueId::new(value.id);
        let journals = value
            .journals
            .into_iter()
            .map(|journal| journal_conversion::convert_journal(issue_id, journal))
            .collect::<Result<Vec<_>, RedmineClientError>>()?;
        let attachments = value
            .attachments
            .into_iter()
            .map(attachment_conversion::convert_attachment)
            .collect::<Result<Vec<_>, RedmineClientError>>()?;
        let custom_values = value
            .custom_fields
            .into_iter()
            .map(custom_value_conversion::convert_custom_value)
            .collect::<Result<Vec<_>, RedmineClientError>>()?;
        let issue = Issue {
            id: issue_id,
            project_id: ProjectId::new(value.project.id),
            subject: value.subject.clone(),
            description: value.description.clone().unwrap_or_default(),
            status_id: IssueStatusId::new(value.status.id),
        };

        Ok(Self {
            author_id: UserId::new(value.author.id),
            created_on: value_conversion::parse_datetime(&value.created_on)?,
            updated_on: value_conversion::parse_datetime(&value.updated_on)?,
            tracker_id: TrackerId::new(value.tracker.id),
            priority_id: PriorityId::new(value.priority.id),
            assigned_to_id: value
                .assigned_to
                .map(|assigned_to| UserId::new(assigned_to.id)),
            target_version_id: value
                .fixed_version
                .map(|fixed_version| TargetVersionId::new(fixed_version.id)),
            start_date: value_conversion::parse_optional_date(value.start_date)?,
            due_date: value_conversion::parse_optional_date(value.due_date)?,
            done_ratio: value.done_ratio,
            estimated_hours: value.estimated_hours,
            total_spent_hours: value.total_spent_hours,
            category_id: value.category.map(|category| CategoryId::new(category.id)),
            parent_id: value.parent.map(|parent| IssueId::new(parent.id)),
            journals,
            attachments,
            custom_values,
            issue,
        })
    }
}

#[derive(Deserialize)]
struct RedmineIdRef {
    id: u32,
}

#[derive(Deserialize)]
struct RedmineChild {
    id: u32,
    tracker: RedmineIdRef,
    subject: String,
    #[serde(default)]
    children: Vec<RedmineChild>,
}

impl From<RedmineChild> for IssueChild {
    fn from(value: RedmineChild) -> Self {
        Self {
            id: IssueId::new(value.id),
            tracker_id: TrackerId::new(value.tracker.id),
            subject: value.subject,
            children: value.children.into_iter().map(IssueChild::from).collect(),
        }
    }
}

#[cfg(test)]
#[path = "default_tests/mod.rs"]
mod tests;
