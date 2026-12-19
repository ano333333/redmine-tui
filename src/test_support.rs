use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::Arc;

use chrono::{DateTime, Local, NaiveDate, TimeZone};
use insta::assert_snapshot;
use ratatui::{Frame, Terminal, backend::TestBackend, buffer::Buffer, widgets::Widget};

use crate::clients::local_file::{LocalFileClient, LocalFileError};
use crate::clients::redmine::base::FetchedIssue;
use crate::clients::redmine::{IssueUpdate, NewIssue, RedmineClient, RedmineClientError};
use crate::entities::{
    Attachment, Category, CustomField, Issue, IssueAggregate, IssueChild, IssueStatus, Journal,
    Priority, Project, ProjectIssuesPage, TargetVersion, TimeEntityActivity, Tracker, User,
};
use crate::stores::{Action, Dispatcher, PreparedImage, Store, TerminalImageEncoder};
use crate::usecases::{UsecaseClients, UsecaseRequest, UsecaseTask, start_usecase};
use crate::vos::{
    AttachmentId, CategoryId, IssueId, IssueStatusId, JournalDetail, JournalDetailAttr, JournalId,
    PriorityId, ProjectId, TargetVersionId, TimeEntityActivityId, TrackerId, UploadToken, UserId,
};

/// ローカルファイルを読まないUsecaseのテストで、`UsecaseClients`を埋めるためのclient。
pub struct UnusedLocalFileClient;

impl LocalFileClient for UnusedLocalFileClient {
    async fn read_file(&self, _: &std::path::Path, _: u64) -> Result<Vec<u8>, LocalFileError> {
        unreachable!("this test does not read local files")
    }

    async fn write_temp_file(
        &self,
        _: &str,
        _: Vec<u8>,
    ) -> Result<std::path::PathBuf, LocalFileError> {
        unreachable!("this test does not write local files")
    }
}

/// 透明な`width`x`height`pxのPNG。
pub fn sample_png(width: u32, height: u32) -> Vec<u8> {
    let mut content = Vec::new();
    image::DynamicImage::new_rgba8(width, height)
        .write_to(
            &mut std::io::Cursor::new(&mut content),
            image::ImageFormat::Png,
        )
        .unwrap();
    content
}

/// [`test_image_encoder`]で前処理した、透明な`width`x`height`pxの画像。
pub fn sample_prepared_image(width: u32, height: u32) -> PreparedImage {
    test_image_encoder()
        .prepare(&sample_png(width, height), u32::MAX)
        .unwrap()
}

/// テスト用に、フォントを10x20pxとして画像を変換するencoder。
///
/// アプリはKittyで描くが、テストではratatui-imageのhalfblocksを便宜的に使う。halfblocksなら
/// terminalへ問い合わせずにフォントサイズが決まるため、画像のセル数を期待値として固定できる。
/// Kittyで変換すると、乱数で決まる画像IDが文字色に入り、セルは見えない文字になる。そのため
/// snapshotが毎回変わり、画像を描いた位置も読み取れない。
pub fn test_image_encoder() -> TerminalImageEncoder {
    TerminalImageEncoder::new(ratatui_image::picker::Picker::halfblocks())
}

/// [`test_image_encoder`]と同じフォントで、Kitty graphics protocolへ変換するencoder。
///
/// 画像IDが乱数で決まるため、snapshotではなく、セルに入る制御シーケンスを確かめるテストで使う。
pub fn test_kitty_image_encoder() -> TerminalImageEncoder {
    let mut picker = ratatui_image::picker::Picker::halfblocks();
    picker.set_protocol_type(ratatui_image::picker::ProtocolType::Kitty);
    TerminalImageEncoder::new(picker)
}

/// `id`の添付ファイルを、指定したContent-Typeとサムネイルの可否で組み立てる。
pub fn sample_attachment(id: u32, content_type: Option<&str>, thumbnailable: bool) -> Attachment {
    Attachment {
        id: AttachmentId::new(id),
        filename: format!("file{id}"),
        filesize: 1,
        content_type: content_type.map(str::to_string),
        description: String::new(),
        content_url: format!("/attachments/download/{id}/file{id}"),
        thumbnailable,
        author: "admin".to_string(),
        created_on: local_datetime("2026-09-11T00:00:00+09:00"),
    }
}

/// テストで使うAPIだけを実装すれば[`RedmineClient`]になるstub用のtrait。
///
/// 実装しなかったメソッドは、テストが想定しないRedmine通信として呼ばれた時点でpanicする。
pub trait RedmineClientStub {
    fn get_categories(
        &self,
    ) -> impl Future<Output = Result<Vec<Category>, RedmineClientError>> + Send {
        async { unreachable!("unexpected get_categories") }
    }

    fn get_custom_fields(
        &self,
    ) -> impl Future<Output = Result<Vec<CustomField>, RedmineClientError>> + Send {
        async { unreachable!("unexpected get_custom_fields") }
    }

    fn get_issue(
        &self,
        _: IssueId,
    ) -> impl Future<Output = Result<FetchedIssue, RedmineClientError>> + Send {
        async { unreachable!("unexpected get_issue") }
    }

    fn update_issue(
        &self,
        _: IssueId,
        _: &IssueUpdate,
    ) -> impl Future<Output = Result<(), RedmineClientError>> + Send {
        async { unreachable!("unexpected update_issue") }
    }

    fn create_issue(
        &self,
        _: &NewIssue,
    ) -> impl Future<Output = Result<IssueId, RedmineClientError>> + Send {
        async { unreachable!("unexpected create_issue") }
    }

    fn update_journal_notes(
        &self,
        _: JournalId,
        _: &str,
    ) -> impl Future<Output = Result<(), RedmineClientError>> + Send {
        async { unreachable!("unexpected update_journal_notes") }
    }

    fn update_issue_notes(
        &self,
        _: IssueId,
        _: &str,
    ) -> impl Future<Output = Result<(), RedmineClientError>> + Send {
        async { unreachable!("unexpected update_issue_notes") }
    }

    fn upload_file(
        &self,
        _: &str,
        _: Vec<u8>,
    ) -> impl Future<Output = Result<UploadToken, RedmineClientError>> + Send {
        async { unreachable!("unexpected upload_file") }
    }

    fn attach_upload(
        &self,
        _: IssueId,
        _: &UploadToken,
        _: &str,
    ) -> impl Future<Output = Result<(), RedmineClientError>> + Send {
        async { unreachable!("unexpected attach_upload") }
    }

    fn get_attachment_thumbnail(
        &self,
        _: AttachmentId,
        _: u32,
        _: u64,
    ) -> impl Future<Output = Result<Vec<u8>, RedmineClientError>> + Send {
        async { unreachable!("unexpected get_attachment_thumbnail") }
    }

    fn get_attachment_content(
        &self,
        _: AttachmentId,
        _: u64,
    ) -> impl Future<Output = Result<Vec<u8>, RedmineClientError>> + Send {
        async { unreachable!("unexpected get_attachment_content") }
    }

    fn get_issue_statuses(
        &self,
    ) -> impl Future<Output = Result<Vec<IssueStatus>, RedmineClientError>> + Send {
        async { unreachable!("unexpected get_issue_statuses") }
    }

    fn get_priorities(
        &self,
    ) -> impl Future<Output = Result<Vec<Priority>, RedmineClientError>> + Send {
        async { unreachable!("unexpected get_priorities") }
    }

    fn get_projects(
        &self,
    ) -> impl Future<Output = Result<Vec<Project>, RedmineClientError>> + Send {
        async { unreachable!("unexpected get_projects") }
    }

    fn get_project_issues(
        &self,
        _: ProjectId,
        _: std::num::NonZeroUsize,
    ) -> impl Future<Output = Result<ProjectIssuesPage, RedmineClientError>> + Send {
        async { unreachable!("unexpected get_project_issues") }
    }

    fn get_target_versions(
        &self,
    ) -> impl Future<Output = Result<Vec<TargetVersion>, RedmineClientError>> + Send {
        async { unreachable!("unexpected get_target_versions") }
    }

    fn get_time_entity_activities(
        &self,
    ) -> impl Future<Output = Result<Vec<TimeEntityActivity>, RedmineClientError>> + Send {
        async { unreachable!("unexpected get_time_entity_activities") }
    }

    fn get_trackers(
        &self,
    ) -> impl Future<Output = Result<Vec<Tracker>, RedmineClientError>> + Send {
        async { unreachable!("unexpected get_trackers") }
    }

    fn get_users(&self) -> impl Future<Output = Result<Vec<User>, RedmineClientError>> + Send {
        async { unreachable!("unexpected get_users") }
    }
}

impl<T: RedmineClientStub> RedmineClient for T {
    fn get_categories(
        &self,
    ) -> impl Future<Output = Result<Vec<Category>, RedmineClientError>> + Send {
        RedmineClientStub::get_categories(self)
    }

    fn get_custom_fields(
        &self,
    ) -> impl Future<Output = Result<Vec<CustomField>, RedmineClientError>> + Send {
        RedmineClientStub::get_custom_fields(self)
    }

    fn get_issue(
        &self,
        id: IssueId,
    ) -> impl Future<Output = Result<FetchedIssue, RedmineClientError>> + Send {
        RedmineClientStub::get_issue(self, id)
    }

    fn update_issue(
        &self,
        issue_id: IssueId,
        update: &IssueUpdate,
    ) -> impl Future<Output = Result<(), RedmineClientError>> + Send {
        RedmineClientStub::update_issue(self, issue_id, update)
    }

    fn create_issue(
        &self,
        issue: &NewIssue,
    ) -> impl Future<Output = Result<IssueId, RedmineClientError>> + Send {
        RedmineClientStub::create_issue(self, issue)
    }

    fn update_journal_notes(
        &self,
        journal_id: JournalId,
        notes: &str,
    ) -> impl Future<Output = Result<(), RedmineClientError>> + Send {
        RedmineClientStub::update_journal_notes(self, journal_id, notes)
    }

    fn update_issue_notes(
        &self,
        issue_id: IssueId,
        notes: &str,
    ) -> impl Future<Output = Result<(), RedmineClientError>> + Send {
        RedmineClientStub::update_issue_notes(self, issue_id, notes)
    }

    fn upload_file(
        &self,
        filename: &str,
        content: Vec<u8>,
    ) -> impl Future<Output = Result<UploadToken, RedmineClientError>> + Send {
        RedmineClientStub::upload_file(self, filename, content)
    }

    fn attach_upload(
        &self,
        issue_id: IssueId,
        token: &UploadToken,
        filename: &str,
    ) -> impl Future<Output = Result<(), RedmineClientError>> + Send {
        RedmineClientStub::attach_upload(self, issue_id, token, filename)
    }

    fn get_attachment_thumbnail(
        &self,
        id: AttachmentId,
        size: u32,
        max_len: u64,
    ) -> impl Future<Output = Result<Vec<u8>, RedmineClientError>> + Send {
        RedmineClientStub::get_attachment_thumbnail(self, id, size, max_len)
    }

    fn get_attachment_content(
        &self,
        id: AttachmentId,
        max_len: u64,
    ) -> impl Future<Output = Result<Vec<u8>, RedmineClientError>> + Send {
        RedmineClientStub::get_attachment_content(self, id, max_len)
    }

    fn get_issue_statuses(
        &self,
    ) -> impl Future<Output = Result<Vec<IssueStatus>, RedmineClientError>> + Send {
        RedmineClientStub::get_issue_statuses(self)
    }

    fn get_priorities(
        &self,
    ) -> impl Future<Output = Result<Vec<Priority>, RedmineClientError>> + Send {
        RedmineClientStub::get_priorities(self)
    }

    fn get_projects(
        &self,
    ) -> impl Future<Output = Result<Vec<Project>, RedmineClientError>> + Send {
        RedmineClientStub::get_projects(self)
    }

    fn get_project_issues(
        &self,
        project_id: ProjectId,
        page: std::num::NonZeroUsize,
    ) -> impl Future<Output = Result<ProjectIssuesPage, RedmineClientError>> + Send {
        RedmineClientStub::get_project_issues(self, project_id, page)
    }

    fn get_target_versions(
        &self,
    ) -> impl Future<Output = Result<Vec<TargetVersion>, RedmineClientError>> + Send {
        RedmineClientStub::get_target_versions(self)
    }

    fn get_time_entity_activities(
        &self,
    ) -> impl Future<Output = Result<Vec<TimeEntityActivity>, RedmineClientError>> + Send {
        RedmineClientStub::get_time_entity_activities(self)
    }

    fn get_trackers(
        &self,
    ) -> impl Future<Output = Result<Vec<Tracker>, RedmineClientError>> + Send {
        RedmineClientStub::get_trackers(self)
    }

    fn get_users(&self) -> impl Future<Output = Result<Vec<User>, RedmineClientError>> + Send {
        RedmineClientStub::get_users(self)
    }
}

/// Redmineへ接続しないUsecaseのテストで、`UsecaseClients`を埋めるためのclient。
pub struct UnusedRedmineClient;

impl RedmineClientStub for UnusedRedmineClient {}

pub fn usecase_clients<C>(redmine: Arc<C>) -> UsecaseClients<C, UnusedLocalFileClient> {
    UsecaseClients {
        redmine,
        local_file: Arc::new(UnusedLocalFileClient),
    }
}

/// 起動したUsecaseを完了まで進め、完了Actionを返す。起動しなかった場合はpanicする。
pub async fn complete_usecase(task: Option<UsecaseTask>) -> Vec<Action> {
    task.expect("usecase should start").await.actions
}

/// `request`と、その後続要求を完了まで順に進める。
///
/// runnerと同じく、起動時のActionと完了Actionを消費してから次の要求を起動する。
pub async fn run_usecases<C, F>(
    request: UsecaseRequest,
    dispatcher: Rc<RefCell<Dispatcher>>,
    clients: UsecaseClients<C, F>,
) where
    C: RedmineClient + Send + Sync + 'static,
    F: LocalFileClient + Send + Sync + 'static,
{
    let mut requests = VecDeque::from([request]);
    while let Some(request) = requests.pop_front() {
        let task = start_usecase(request, dispatcher.clone(), clients.clone());
        consume_all(&dispatcher);
        let Some(task) = task else {
            continue;
        };
        let output = task.await;
        for action in output.actions {
            dispatcher.borrow_mut().dispatch(action);
        }
        consume_all(&dispatcher);
        requests.extend(output.requests);
    }
}

fn consume_all(dispatcher: &Rc<RefCell<Dispatcher>>) {
    while dispatcher.borrow().pending_action_count() > 0 {
        dispatcher.borrow_mut().consume_action();
    }
}

pub fn local_datetime(input: &str) -> DateTime<Local> {
    DateTime::parse_from_rfc3339(input)
        .unwrap()
        .with_timezone(&Local)
}

/// `text`が最初に現れるセルの位置。全角文字を含む行では位置がずれる。
pub fn find_text(buffer: &Buffer, text: &str) -> Option<(u16, u16)> {
    let area = buffer.area;
    (area.y..area.y + area.height).find_map(|y| {
        let row = (area.x..area.x + area.width)
            .map(|x| buffer[(x, y)].symbol())
            .collect::<String>();
        row.find(text)
            .map(|byte| (row[..byte].chars().count() as u16 + area.x, y))
    })
}

pub fn render_snapshot<W>(name: &str, width: u16, height: u16, widget: W)
where
    W: Widget,
{
    render_frame_snapshot(name, width, height, |frame| {
        frame.render_widget(widget, frame.area())
    });
}

/// Widgetを直接渡せないComponent(Frame越しに描画するもの)向けのスナップショット
pub fn render_frame_snapshot<F>(name: &str, width: u16, height: u16, render: F)
where
    F: FnOnce(&mut Frame<'_>),
{
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal.draw(render).unwrap();
    assert_snapshot!(name, describe_buffer(terminal.backend().buffer()));
}

fn describe_buffer(buffer: &Buffer) -> String {
    let mut lines = Vec::with_capacity(buffer.area.height as usize + 1);
    lines.push(format!("area={:?}", buffer.area));

    for y in 0..buffer.area.height {
        let mut text = String::with_capacity(buffer.area.width as usize);
        let mut styled_cells = Vec::new();

        for x in 0..buffer.area.width {
            let cell = &buffer[(x, y)];
            text.push_str(cell.symbol());

            if cell != &ratatui::buffer::Cell::EMPTY {
                styled_cells.push(format!(
                    "{x}:\"{}\" fg={:?} bg={:?} mod={:?}",
                    cell.symbol(),
                    cell.fg,
                    cell.bg,
                    cell.modifier
                ));
            }
        }

        if styled_cells.is_empty() {
            lines.push(format!("{y:02}: \"{text}\""));
        } else {
            lines.push(format!("{y:02}: \"{text}\" | {}", styled_cells.join(", ")));
        }
    }

    lines.join("\n")
}

pub fn sync_sample_masters(store: &mut Store) {
    for action in sample_master_actions() {
        store.consume_action(action);
    }
}

pub fn dispatch_sample_masters(dispatcher: &mut Dispatcher) {
    for action in sample_master_actions() {
        dispatcher.dispatch(action);
    }
}

fn sample_master_actions() -> Vec<Action> {
    vec![
        Action::SyncUsers {
            users: sample_users(),
        },
        Action::SyncIssueStatuses {
            issue_statuses: sample_issue_statuses(),
        },
        Action::SyncPriorities {
            priorities: sample_priorities(),
        },
        Action::SyncProjects {
            projects: sample_projects(),
        },
        Action::SyncTrackers {
            trackers: sample_trackers(),
        },
        Action::SyncTargetVersions {
            target_versions: sample_target_versions(),
        },
        Action::SyncCategories {
            categories: sample_categories(),
        },
        Action::SyncTimeEntityActivities {
            time_entity_activities: sample_time_entity_activities(),
        },
    ]
}

pub fn sample_users() -> Vec<User> {
    [(1001, "user1"), (1002, "user2")]
        .map(|(id, name)| User {
            id: UserId::new(id),
            name: name.to_string(),
        })
        .into()
}

pub fn sample_issue_statuses() -> Vec<IssueStatus> {
    [
        (1, "新規(new)", false),
        (2, "割り当て(assigned)", false),
        (3, "進行中(accepted)", false),
        (4, "レビュー(review)", false),
        (5, "完了(closed)", true),
        (6, "改修確認待ち", false),
    ]
    .map(|(id, name, is_closed)| IssueStatus {
        id: IssueStatusId::new(id),
        name: name.to_string(),
        is_closed,
    })
    .into()
}

pub fn sample_priorities() -> Vec<Priority> {
    [(1, "major"), (2, "minor"), (3, "critical"), (4, "blocker")]
        .map(|(id, name)| Priority {
            id: PriorityId::new(id),
            name: name.to_string(),
        })
        .into()
}

pub fn sample_projects() -> Vec<Project> {
    [(1, "Sample Project"), (2, "Sample Project 2")]
        .map(|(id, name)| Project {
            id: ProjectId::new(id),
            name: name.to_string(),
        })
        .into()
}

pub fn sample_trackers() -> Vec<Tracker> {
    [(1, "Bug"), (2, "Feature"), (3, "Support")]
        .map(|(id, name)| Tracker {
            id: TrackerId::new(id),
            name: name.to_string(),
        })
        .into()
}

pub fn sample_target_versions() -> Vec<TargetVersion> {
    vec![TargetVersion {
        id: TargetVersionId::new(1),
        name: "v1.2.3".to_string(),
        project_id: ProjectId::new(1),
    }]
}

pub fn sample_categories() -> Vec<Category> {
    vec![Category {
        id: CategoryId::new(1),
        name: "category1".to_string(),
        project_id: ProjectId::new(1),
    }]
}

pub fn sample_time_entity_activities() -> Vec<TimeEntityActivity> {
    [(1, "設計", true), (2, "実装", false), (3, "検証", false)]
        .map(|(id, name, is_default)| TimeEntityActivity {
            id: TimeEntityActivityId::new(id),
            name: name.to_string(),
            is_default,
        })
        .into()
}

pub fn sample_issue_aggregate(
    id: u32,
    title: &str,
    issue_status_id: IssueStatusId,
    person_in_charge_id: Option<u32>,
    start_date: Option<&str>,
    due: Option<&str>,
    progress: u16,
) -> IssueAggregate {
    IssueAggregate {
        issue: Issue {
            id: IssueId::new(id),
            project_id: ProjectId::new(1),
            subject: title.to_string(),
            description: "body".to_string(),
            status_id: issue_status_id,
        },
        author_id: UserId::new(1),
        created_on: local_datetime("2026-01-10T00:00:00+09:00"),
        updated_on: local_datetime("2026-01-15T00:00:00+09:00"),
        tracker_id: 1.into(),
        priority_id: PriorityId::new(1),
        assigned_to_id: person_in_charge_id.map(UserId::new),
        target_version_id: Some(TargetVersionId::new(1)),
        start_date: start_date.map(local_datetime),
        due_date: due.map(local_datetime),
        done_ratio: progress,
        estimated_hours: Some(8.0),
        total_spent_hours: Some(3.5),
        category_id: Some(CategoryId::new(1)),
        parent_id: None,
        journals: vec![],
        attachments: vec![],
        custom_values: vec![],
    }
}

pub fn local_date(year: i32, month: u32, day: u32) -> DateTime<Local> {
    let date = NaiveDate::from_ymd_opt(year, month, day).unwrap();
    Local
        .from_local_datetime(&date.and_hms_opt(0, 0, 0).unwrap())
        .single()
        .unwrap()
}

pub const SAMPLE_MARKDOWN: &str = r#"### h3

#### h4

##### h5

normal text

*italic text*

**bold text**

1. numbered list 1
1. numbered list 2
1. numbered list 3
  1. inner numbered list 1
  1. inner numbered list 2
  1. inner numbered list 3

- itemized list 1
- itemized list 2
- itemized list 3
  - itemized list 1
  - itemized list 2
  - itemized list 3

~~canceled text~~

`code`

```
code block
```

> citation"#;

pub fn sample_open_child_issue() -> IssueAggregate {
    IssueAggregate {
        issue: Issue {
            id: IssueId::new(1),
            project_id: ProjectId::new(1),
            subject: "issue1".to_string(),
            description: String::new(),
            status_id: IssueStatusId::new(3),
        },
        author_id: UserId::new(1001),
        created_on: local_date(2026, 1, 1),
        updated_on: local_date(2026, 1, 4),
        tracker_id: TrackerId::new(1),
        priority_id: PriorityId::new(1),
        assigned_to_id: Some(UserId::new(1001)),
        target_version_id: Some(TargetVersionId::new(1)),
        start_date: Some(local_date(2025, 12, 9)),
        due_date: Some(local_date(2025, 12, 19)),
        done_ratio: 100,
        estimated_hours: None,
        total_spent_hours: None,
        category_id: Some(CategoryId::new(1)),
        parent_id: Some(IssueId::new(3)),
        journals: vec![],
        attachments: vec![],
        custom_values: vec![],
    }
}

pub fn sample_closed_child_issue() -> IssueAggregate {
    IssueAggregate {
        issue: Issue {
            id: IssueId::new(2),
            project_id: ProjectId::new(1),
            subject: "issue2".to_string(),
            description: String::new(),
            status_id: IssueStatusId::new(5),
        },
        author_id: UserId::new(1001),
        created_on: local_date(2026, 2, 1),
        updated_on: local_date(2026, 2, 4),
        tracker_id: TrackerId::new(2),
        priority_id: PriorityId::new(1),
        assigned_to_id: Some(UserId::new(1001)),
        target_version_id: None,
        start_date: Some(local_date(2025, 12, 9)),
        due_date: Some(local_date(2025, 12, 19)),
        done_ratio: 100,
        estimated_hours: None,
        total_spent_hours: None,
        category_id: Some(CategoryId::new(1)),
        parent_id: Some(IssueId::new(3)),
        journals: vec![],
        attachments: vec![],
        custom_values: vec![],
    }
}

/// 長いsubject、Markdown本文、子Issue 1・2を持つ。
pub fn sample_parent_issue() -> IssueAggregate {
    IssueAggregate {
        issue: Issue {
            id: IssueId::new(3),
            project_id: ProjectId::new(1),
            subject: "issue1(長ああああああああああああああああああああああああああああああああああああいタイトル)"
                .to_string(),
            description: SAMPLE_MARKDOWN.to_string(),
            status_id: IssueStatusId::new(3),
        },
        author_id: UserId::new(1001),
        created_on: local_date(2026, 2, 4),
        updated_on: local_date(2026, 2, 16),
        tracker_id: TrackerId::new(3),
        priority_id: PriorityId::new(1),
        assigned_to_id: Some(UserId::new(1001)),
        target_version_id: None,
        start_date: Some(local_date(2026, 2, 16)),
        due_date: Some(local_date(2026, 2, 17)),
        done_ratio: 0,
        estimated_hours: None,
        total_spent_hours: None,
        category_id: Some(CategoryId::new(1)),
        parent_id: None,
        journals: vec![],
        attachments: vec![],
        custom_values: vec![],
    }
}

/// `sample_parent_issue`の詳細取得で得られる子一覧。子Issue 1・2のID・トラッカー・題名を持つ。
pub fn sample_parent_issue_children() -> Vec<IssueChild> {
    vec![
        IssueChild {
            id: IssueId::new(1),
            tracker_id: TrackerId::new(1),
            subject: "issue1".to_string(),
            children: vec![],
        },
        IssueChild {
            id: IssueId::new(2),
            tracker_id: TrackerId::new(2),
            subject: "issue2".to_string(),
            children: vec![],
        },
    ]
}

/// `sample_parent_issue`を、子一覧とともに詳細取得した状態にするAction。
pub fn fetch_sample_parent_issue_actions(journals: Vec<Journal>) -> [Action; 2] {
    let mut issue = sample_parent_issue();
    issue.journals = journals;
    fetch_issue_actions_with_children(issue, sample_parent_issue_children())
}

/// `issue`を、子一覧なしで詳細取得した状態にするAction。
pub fn fetch_issue_actions(issue: IssueAggregate) -> [Action; 2] {
    fetch_issue_actions_with_children(issue, vec![])
}

fn fetch_issue_actions_with_children(
    issue: IssueAggregate,
    children: Vec<IssueChild>,
) -> [Action; 2] {
    let id = issue.issue.id;
    [
        crate::stores::IssueAction::StartFetching { id }.into(),
        Action::IssueFetchSucceeded {
            id,
            issue,
            children,
        },
    ]
}

/// `fetch_issue_actions`をStoreへ順に適用する。
pub fn load_issue(store: &mut Store, issue: IssueAggregate) {
    for action in fetch_issue_actions(issue) {
        store.consume_action(action);
    }
}

/// `fetch_issue_actions`をDispatcherで順に適用する。
pub fn dispatch_loaded_issue(dispatcher: &mut Dispatcher, issue: IssueAggregate) {
    for action in fetch_issue_actions(issue) {
        dispatcher.dispatch(action);
        dispatcher.consume_action();
    }
}

/// 編集済みのIssueのuploadを開始し、保存前の取得とPUTを成功させて、確認の取得を待つ状態にする。
///
/// `preflight`は保存前の取得で返すIssueで、Storeのdiffの`before`と同じ値を持たせる。
pub fn upload_issue_until_confirming(store: &mut Store, preflight: IssueAggregate) {
    let id = preflight.issue.id;
    store.consume_action(crate::stores::IssueAction::StartUpload { id }.into());
    let diffs = store.get_issue_property_diffs(id).to_vec();
    store.consume_action(
        crate::stores::IssueAction::UploadPreflightSucceeded {
            server_issue: preflight,
            children: vec![],
            diffs: diffs.clone(),
        }
        .into(),
    );
    store.consume_action(crate::stores::IssueAction::UploadPutSucceeded { id, diffs }.into());
}

/// `upload_issue_until_confirming`と同じ遷移をDispatcherで順に適用する。
pub fn dispatch_issue_upload_until_confirming(
    dispatcher: &mut Dispatcher,
    preflight: IssueAggregate,
) {
    let id = preflight.issue.id;
    dispatcher.dispatch(crate::stores::IssueAction::StartUpload { id });
    dispatcher.consume_action();
    let diffs = dispatcher.store().get_issue_property_diffs(id).to_vec();
    dispatcher.dispatch(crate::stores::IssueAction::UploadPreflightSucceeded {
        server_issue: preflight,
        children: vec![],
        diffs: diffs.clone(),
    });
    dispatcher.consume_action();
    dispatcher.dispatch(crate::stores::IssueAction::UploadPutSucceeded { id, diffs });
    dispatcher.consume_action();
}

pub fn sample_parent_issue_journals() -> Vec<Journal> {
    let journal = |id: u32, updated_on, details, notes: &str| Journal {
        id: JournalId::new(id),
        issue_id: IssueId::new(3),
        user: "user1".to_string(),
        updated_on: Some(updated_on),
        details,
        notes: notes.to_string(),
    };
    vec![
        journal(
            1,
            local_date(2026, 2, 10),
            vec![JournalDetail::Attr(JournalDetailAttr::StatusId {
                old: IssueStatusId::new(1),
                new: IssueStatusId::new(2),
            })],
            "",
        ),
        journal(
            2,
            local_date(2026, 2, 16),
            vec![JournalDetail::Attr(JournalDetailAttr::DueDate {
                old: Some(local_date(2026, 2, 16)),
                new: Some(local_date(2026, 2, 17)),
            })],
            "",
        ),
        journal(3, local_date(2026, 2, 16), vec![], SAMPLE_MARKDOWN),
    ]
}
