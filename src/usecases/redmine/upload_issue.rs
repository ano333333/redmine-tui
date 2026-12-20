use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use super::attachment_image_requests;
use crate::clients::redmine::base::FetchedIssue;
use crate::clients::redmine::{IssueUpdate, RedmineClient};
use crate::entities::IssueCustomValue;
use crate::stores::{Dispatcher, IssueAction, IssueState};
use crate::usecases::{UsecaseEvent, UsecaseFailure, UsecaseOutput, UsecaseRequest, UsecaseTask};
use crate::vos::issue_property_diff::fold_property_diffs;
use crate::vos::{EntityIdValue, IssueId, IssuePropertyDiff};

/// 編集済みのIssueのuploadを開始する。
///
/// 呼び出し時に状態を検証し、`StartUpload`を同期的にqueueへ追加してproperty diffをsnapshotする。
/// 返却したtaskは保存前の取得を行う。PUTと確認の取得は、それぞれ前の段階の完了Actionを
/// 適用した後に後続要求として起動する。
///
/// # Panics
///
/// Issueが未登録、またはEdited以外の場合にpanicする。
///
/// FIXME: trackerを変更するとステータスが自動でデフォルトに戻る？Issueの読み直しが必要な可能性
pub fn start_issue_upload<C>(
    dispatcher: Rc<RefCell<Dispatcher>>,
    client: Arc<C>,
    id: IssueId,
) -> Option<UsecaseTask>
where
    C: RedmineClient + Send + Sync + 'static,
{
    {
        let dispatcher = dispatcher.borrow();
        let (_, state) = dispatcher.store().get_issue(id);
        if state != IssueState::Edited {
            panic!("uploading issue is not edited");
        }
    }
    dispatcher
        .borrow_mut()
        .dispatch(IssueAction::StartUpload { id });
    let diffs = dispatcher
        .borrow()
        .store()
        .get_issue_property_diffs(id)
        .to_vec();

    Some(Box::pin(preflight_issue_upload(client, id, diffs)))
}

/// 保存前の取得で`diffs`がサーバーの値と競合しないかを確かめる。
///
/// 競合した場合は、取得したJournalと子一覧とともに競合を返し、PUTしない。競合しなければ、
/// 取得結果を基準値にする完了Actionと、`diffs`をPUTする後続要求を返す。`diffs`は
/// 競合の続行で作った再試行用のdiffの場合があり、Storeのdiffとは限らないため、要求に載せて運ぶ。
pub(super) async fn preflight_issue_upload<C>(
    client: Arc<C>,
    id: IssueId,
    diffs: Vec<IssuePropertyDiff>,
) -> UsecaseOutput
where
    C: RedmineClient,
{
    let preflight = match fetch_issue_for_upload(client.as_ref(), id).await {
        Ok(fetched) => fetched,
        Err(message) => return issue_upload_failure_output(id, message),
    };
    let image_requests = attachment_image_requests(&preflight.aggregate);
    if let Err(conflicts) = preflight.aggregate.with_property_diffs(&diffs) {
        return UsecaseOutput {
            actions: vec![
                IssueAction::UploadConflictsDetected {
                    server_issue: preflight.aggregate,
                    conflicts,
                    children: preflight.children,
                }
                .into(),
            ],
            requests: image_requests,
            events: Vec::new(),
        };
    }
    UsecaseOutput {
        actions: vec![
            IssueAction::UploadPreflightSucceeded {
                server_issue: preflight.aggregate,
                children: preflight.children,
                diffs: diffs.clone(),
            }
            .into(),
        ],
        requests: [UsecaseRequest::PutIssueUpload { id, diffs }]
            .into_iter()
            .chain(image_requests)
            .collect(),
        events: Vec::new(),
    }
}

/// 保存前の取得を終えたIssueの属性`diffs`をPUTする。
///
/// 成功したら、送信したdiffを基準値へ確定する完了Actionと、確認の取得の後続要求を返す。
///
/// # Panics
///
/// Issueが競合情報のないUploadingでない場合にpanicする。
pub fn put_issue_upload<C>(
    dispatcher: Rc<RefCell<Dispatcher>>,
    client: Arc<C>,
    id: IssueId,
    diffs: Vec<IssuePropertyDiff>,
) -> Option<UsecaseTask>
where
    C: RedmineClient + Send + Sync + 'static,
{
    let update = {
        let dispatcher = dispatcher.borrow();
        assert_uploading_without_conflict(&dispatcher, id);
        let (issue, _) = dispatcher.store().get_issue(id);
        issue_update_from_diffs(&diffs, &issue.custom_values())
    };
    Some(Box::pin(async move {
        if let Err(error) = client.update_issue(id, &update).await {
            return issue_upload_failure_output(id, error.to_string());
        }
        UsecaseOutput {
            actions: vec![IssueAction::UploadPutSucceeded { id, diffs }.into()],
            requests: vec![UsecaseRequest::ConfirmIssueUpload { id }],
            events: Vec::new(),
        }
    }))
}

/// PUTを終えたIssueを取得し直し、更新日時やRedmineが追加したJournalを取り込む。
///
/// 取得に失敗しても、PUTの成功は取り消さず、PUTで確定した基準値のまま保存を終える。
/// 失敗の理由はIssueに残り、確認の取得だけを`retry_issue_upload_confirmation`でやり直せる。
///
/// # Panics
///
/// Issueが競合情報のないUploadingでない場合にpanicする。
pub fn confirm_issue_upload<C>(
    dispatcher: Rc<RefCell<Dispatcher>>,
    client: Arc<C>,
    id: IssueId,
) -> Option<UsecaseTask>
where
    C: RedmineClient + Send + Sync + 'static,
{
    assert_uploading_without_conflict(&dispatcher.borrow(), id);
    Some(confirmation_task(client, id))
}

/// 確認の取得に失敗したIssueについて、PUTを繰り返さずに確認の取得だけをやり直す。
///
/// # Panics
///
/// Issueが確認の取得に失敗したSyncedでない場合にpanicする。
pub fn retry_issue_upload_confirmation<C>(
    dispatcher: Rc<RefCell<Dispatcher>>,
    client: Arc<C>,
    id: IssueId,
) -> Option<UsecaseTask>
where
    C: RedmineClient + Send + Sync + 'static,
{
    dispatcher
        .borrow_mut()
        .dispatch(IssueAction::RetryUploadConfirmation { id });
    Some(confirmation_task(client, id))
}

fn confirmation_task<C>(client: Arc<C>, id: IssueId) -> UsecaseTask
where
    C: RedmineClient + Send + Sync + 'static,
{
    Box::pin(async move {
        match fetch_issue_for_upload(client.as_ref(), id).await {
            Ok(confirmed) => UsecaseOutput {
                requests: attachment_image_requests(&confirmed.aggregate),
                actions: vec![
                    IssueAction::UploadSucceeded {
                        issue: confirmed.aggregate,
                        children: confirmed.children,
                    }
                    .into(),
                ],
                events: Vec::new(),
            },
            Err(message) => UsecaseOutput {
                actions: vec![
                    IssueAction::UploadConfirmFailed {
                        id,
                        message: message.clone(),
                    }
                    .into(),
                ],
                requests: Vec::new(),
                events: vec![UsecaseEvent::Failure(UsecaseFailure::IssueUploadConfirm {
                    id,
                    reason: message,
                })],
            },
        }
    })
}

fn assert_uploading_without_conflict(dispatcher: &Dispatcher, id: IssueId) {
    let store = dispatcher.store();
    assert!(
        store.try_get_issue_state(id) == Some(IssueState::Uploading)
            && store.try_get_issue_upload_conflict(id).is_none(),
        "issue {id} is not uploading without conflicts"
    );
}

/// 応答IDの不一致はサーバー側の外部データ異常として、取得失敗と同じく扱う。
pub(super) async fn fetch_issue_for_upload(
    client: &impl RedmineClient,
    id: IssueId,
) -> Result<FetchedIssue, String> {
    match client.get_issue(id).await {
        Ok(fetched) if fetched.aggregate.issue.id == id => Ok(fetched),
        Ok(fetched) => Err(format!(
            "requested issue {} but Redmine returned issue {}",
            id.get(),
            fetched.aggregate.issue.id.get()
        )),
        Err(error) => Err(error.to_string()),
    }
}

fn issue_upload_failure_output(id: IssueId, message: String) -> UsecaseOutput {
    UsecaseOutput {
        actions: vec![IssueAction::FailUpload { id }.into()],
        requests: Vec::new(),
        events: vec![UsecaseEvent::Failure(UsecaseFailure::IssueUpload {
            id,
            reason: message,
        })],
    }
}

/// 属性ごとに集約したdiffの`after`を送信する更新要求を作る。
///
/// 元の値に戻して差分がなくなった属性と、更新するIssueの`custom_values`にないカスタムフィールドは
/// 送信しない。
///
/// # Panics
///
/// `custom_values`で単一の値のフィールドに、2つ以上の値を入れるdiffがある場合にpanicする。
fn issue_update_from_diffs(
    diffs: &[IssuePropertyDiff],
    custom_values: &[IssueCustomValue],
) -> IssueUpdate {
    let mut update = IssueUpdate::default();
    for diff in fold_property_diffs(diffs) {
        match diff {
            IssuePropertyDiff::Description(diff) => update.description = Some(diff.after),
            IssuePropertyDiff::ProjectId(diff) => update.project_id = Some(diff.after),
            IssuePropertyDiff::TrackerId(diff) => update.tracker_id = Some(diff.after),
            IssuePropertyDiff::StatusId(diff) => update.status_id = Some(diff.after),
            IssuePropertyDiff::PriorityId(diff) => update.priority_id = Some(diff.after),
            IssuePropertyDiff::AssignedToId(diff) => update.assigned_to_id = Some(diff.after),
            IssuePropertyDiff::TargetVersionId(diff) => update.target_version_id = Some(diff.after),
            IssuePropertyDiff::StartDate(diff) => update.start_date = Some(diff.after),
            IssuePropertyDiff::DueDate(diff) => update.due_date = Some(diff.after),
            IssuePropertyDiff::DoneRatio(diff) => update.done_ratio = Some(diff.after),
            IssuePropertyDiff::EstimatedHours(diff) => update.estimated_hours = Some(diff.after),
            IssuePropertyDiff::CategoryId(diff) => update.category_id = Some(diff.after),
            IssuePropertyDiff::CustomField(diff) => {
                if let Some(value) = custom_values.iter().find(|value| value.id == diff.id) {
                    update.custom_fields.push(
                        value
                            .with_values(diff.after)
                            .expect("単一の値のカスタムフィールドに複数の値は送れません"),
                    );
                }
            }
        }
    }
    update
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::sync::Mutex;

    use crate::clients::redmine::RedmineClientError;
    use crate::clients::redmine::base::FetchedIssue;
    use crate::entities::{IssueAggregate, IssueChild, IssueCustomValue};
    use crate::stores::Action;
    use crate::test_support::{RedmineClientStub, sample_attachment, sample_issue_aggregate};
    use crate::vos::issue_property_diff::{IssueCustomFieldDiff, IssueDescriptionDiff};
    use crate::vos::{AttachmentId, CustomFieldId, IssueStatusId, TrackerId};

    use super::*;

    const ISSUE_ID: IssueId = IssueId::new(1);

    fn issue(description: &str) -> IssueAggregate {
        let mut issue =
            sample_issue_aggregate(1, "subject", IssueStatusId::new(1), None, None, None, 0);
        issue.issue.description = description.to_string();
        issue
    }

    fn fetched(description: &str, child_subject: &str) -> FetchedIssue {
        FetchedIssue {
            aggregate: issue(description),
            children: vec![IssueChild {
                id: IssueId::new(2),
                tracker_id: TrackerId::new(1),
                subject: child_subject.to_string(),
                children: vec![],
            }],
        }
    }

    fn description_diff() -> Vec<IssuePropertyDiff> {
        vec![IssuePropertyDiff::Description(IssueDescriptionDiff {
            before: "server".to_string(),
            after: "local".to_string(),
        })]
    }

    fn offline() -> RedmineClientError {
        RedmineClientError::Network {
            reason: "offline".to_string(),
        }
    }

    /// GETの結果を呼び出し順に返し、PUTした更新要求を記録する。
    struct StubClient {
        get_results: Mutex<VecDeque<Result<FetchedIssue, RedmineClientError>>>,
        put_result: Result<(), RedmineClientError>,
        updates: Mutex<Vec<IssueUpdate>>,
    }

    impl StubClient {
        fn new(
            get_results: Vec<Result<FetchedIssue, RedmineClientError>>,
            put_result: Result<(), RedmineClientError>,
        ) -> Self {
            Self {
                get_results: Mutex::new(get_results.into()),
                put_result,
                updates: Mutex::new(Vec::new()),
            }
        }
    }

    impl RedmineClientStub for StubClient {
        async fn get_issue(&self, _: IssueId) -> Result<FetchedIssue, RedmineClientError> {
            self.get_results
                .lock()
                .unwrap()
                .pop_front()
                .expect("unexpected GET")
        }

        async fn update_issue(
            &self,
            _: IssueId,
            update: &IssueUpdate,
        ) -> Result<(), RedmineClientError> {
            self.updates.lock().unwrap().push(update.clone());
            self.put_result.clone()
        }
    }

    fn subjects(children: &[IssueChild]) -> Vec<&str> {
        children
            .iter()
            .map(|child| child.subject.as_str())
            .collect()
    }

    /// 説明を"server"から"local"へ編集した状態。
    fn edited_dispatcher() -> Dispatcher {
        let mut dispatcher = Dispatcher::new();
        crate::test_support::dispatch_loaded_issue(&mut dispatcher, issue("server"));
        dispatcher.dispatch(IssueAction::UpdateDescription {
            id: ISSUE_ID,
            body: "local".to_string(),
        });
        dispatcher.consume_action();
        dispatcher
    }

    /// 編集した説明の保存前の取得を終え、PUTを待っている状態。
    fn putting_dispatcher() -> Rc<RefCell<Dispatcher>> {
        let mut dispatcher = edited_dispatcher();
        for action in [
            IssueAction::StartUpload { id: ISSUE_ID },
            IssueAction::UploadPreflightSucceeded {
                server_issue: issue("server"),
                children: vec![],
                diffs: description_diff(),
            },
        ] {
            dispatcher.dispatch(action);
            dispatcher.consume_action();
        }
        Rc::new(RefCell::new(dispatcher))
    }

    /// 編集した説明をPUTし終え、確認の取得を待っている状態。
    fn confirming_dispatcher() -> Rc<RefCell<Dispatcher>> {
        let mut dispatcher = edited_dispatcher();
        crate::test_support::dispatch_issue_upload_until_confirming(
            &mut dispatcher,
            issue("server"),
        );
        Rc::new(RefCell::new(dispatcher))
    }

    #[test]
    #[should_panic(expected = "uploading issue is not edited")]
    fn starting_an_upload_of_a_synced_issue_panics() {
        let mut dispatcher = Dispatcher::new();
        crate::test_support::dispatch_loaded_issue(&mut dispatcher, issue("server"));
        let client = Arc::new(StubClient::new(vec![], Ok(())));

        start_issue_upload(Rc::new(RefCell::new(dispatcher)), client, ISSUE_ID);
    }

    #[tokio::test]
    async fn preflight_without_conflicts_requests_a_put_of_the_diffs() {
        let client = Arc::new(StubClient::new(
            vec![Ok(fetched("server", "before put"))],
            Ok(()),
        ));

        let output = preflight_issue_upload(client.clone(), ISSUE_ID, description_diff()).await;

        let [
            Action::Issue(IssueAction::UploadPreflightSucceeded {
                server_issue,
                children,
                diffs,
            }),
        ] = output.actions.as_slice()
        else {
            panic!("expected UploadPreflightSucceeded");
        };
        assert_eq!(server_issue.issue.description, "server");
        assert_eq!(subjects(children), vec!["before put"]);
        assert_eq!(diffs, &description_diff());
        assert_eq!(
            output.requests,
            vec![UsecaseRequest::PutIssueUpload {
                id: ISSUE_ID,
                diffs: description_diff(),
            }]
        );
        assert!(client.updates.lock().unwrap().is_empty());
    }

    fn fetched_with_image(description: &str) -> FetchedIssue {
        let mut fetched = fetched(description, "child");
        fetched.aggregate.attachments = vec![sample_attachment(5, Some("image/png"), true)];
        fetched
    }

    fn image_request() -> UsecaseRequest {
        UsecaseRequest::DownloadAttachmentImage {
            attachment_id: AttachmentId::new(5),
            thumbnailable: true,
        }
    }

    #[tokio::test]
    async fn preflight_requests_images_after_the_put() {
        let client = Arc::new(StubClient::new(
            vec![Ok(fetched_with_image("server"))],
            Ok(()),
        ));

        let output = preflight_issue_upload(client, ISSUE_ID, description_diff()).await;

        assert_eq!(
            output.requests,
            vec![
                UsecaseRequest::PutIssueUpload {
                    id: ISSUE_ID,
                    diffs: description_diff(),
                },
                image_request(),
            ]
        );
    }

    #[tokio::test]
    async fn a_property_conflict_requests_images_without_putting() {
        let client = Arc::new(StubClient::new(
            vec![Ok(fetched_with_image("changed on server"))],
            Ok(()),
        ));

        let output = preflight_issue_upload(client, ISSUE_ID, description_diff()).await;

        assert_eq!(output.requests, vec![image_request()]);
    }

    #[tokio::test]
    async fn a_confirmation_requests_images() {
        let client = Arc::new(StubClient::new(
            vec![Ok(fetched_with_image("confirmed"))],
            Ok(()),
        ));

        let output = complete(confirm_issue_upload(
            confirming_dispatcher(),
            client,
            ISSUE_ID,
        ))
        .await;

        assert_eq!(output.requests, vec![image_request()]);
    }

    #[tokio::test]
    async fn a_preflight_fetch_of_another_issue_fails_without_putting() {
        let mut other = fetched("server", "before put");
        other.aggregate.issue.id = IssueId::new(99);
        let client = Arc::new(StubClient::new(vec![Ok(other)], Ok(())));

        let output = preflight_issue_upload(client.clone(), ISSUE_ID, description_diff()).await;

        let [Action::Issue(IssueAction::FailUpload { id })] = output.actions.as_slice() else {
            panic!("expected FailUpload");
        };
        assert_eq!(*id, ISSUE_ID);
        assert!(output.requests.is_empty());
        assert_eq!(
            output.events,
            [UsecaseEvent::Failure(UsecaseFailure::IssueUpload {
                id: ISSUE_ID,
                reason: "requested issue 1 but Redmine returned issue 99".to_string(),
            })]
        );
    }

    #[tokio::test]
    async fn a_property_conflict_returns_the_fetched_issue_and_children_without_putting() {
        let client = Arc::new(StubClient::new(
            vec![Ok(fetched("changed on server", "fetched"))],
            Ok(()),
        ));

        let output = preflight_issue_upload(client, ISSUE_ID, description_diff()).await;

        let [
            Action::Issue(IssueAction::UploadConflictsDetected {
                server_issue,
                conflicts,
                children,
            }),
        ] = output.actions.as_slice()
        else {
            panic!("expected UploadConflictsDetected");
        };
        assert_eq!(server_issue.issue.description, "changed on server");
        assert_eq!(conflicts, &description_diff());
        assert_eq!(subjects(children), vec!["fetched"]);
        assert!(output.requests.is_empty());
    }

    #[tokio::test]
    async fn a_put_puts_only_the_edits_and_requests_the_confirmation() {
        let client = Arc::new(StubClient::new(vec![], Ok(())));

        let output = complete(put_issue_upload(
            putting_dispatcher(),
            client.clone(),
            ISSUE_ID,
            description_diff(),
        ))
        .await;

        assert!(matches!(
            output.actions.as_slice(),
            [Action::Issue(IssueAction::UploadPutSucceeded { id, diffs })]
                if *id == ISSUE_ID && *diffs == description_diff()
        ));
        assert_eq!(
            output.requests,
            vec![UsecaseRequest::ConfirmIssueUpload { id: ISSUE_ID }]
        );
        assert_eq!(
            *client.updates.lock().unwrap(),
            vec![IssueUpdate {
                description: Some("local".to_string()),
                ..IssueUpdate::default()
            }]
        );
    }

    #[tokio::test]
    async fn a_put_sends_custom_fields_in_the_form_of_the_issue_fetched_before_it() {
        const FIELD_ID: CustomFieldId = CustomFieldId::new(4);
        let mut dispatcher = Dispatcher::new();
        let mut loaded = issue("server");
        loaded.custom_values = vec![IssueCustomValue::multiple(FIELD_ID, ["ui".to_string()])];
        crate::test_support::dispatch_loaded_issue(&mut dispatcher, loaded);
        let mut server_issue = issue("server");
        server_issue.custom_values =
            vec![IssueCustomValue::single(FIELD_ID, Some("ui".to_string()))];
        let diffs = vec![IssuePropertyDiff::CustomField(IssueCustomFieldDiff {
            id: FIELD_ID,
            before: ["ui".to_string()].into(),
            after: ["api".to_string()].into(),
        })];
        for action in [
            IssueAction::UpdateCustomField {
                id: ISSUE_ID,
                custom_field_id: FIELD_ID,
                values: ["api".to_string()].into(),
            },
            IssueAction::StartUpload { id: ISSUE_ID },
            IssueAction::UploadPreflightSucceeded {
                server_issue,
                children: vec![],
                diffs: diffs.clone(),
            },
        ] {
            dispatcher.dispatch(action);
            dispatcher.consume_action();
        }
        let client = Arc::new(StubClient::new(vec![], Ok(())));

        complete(put_issue_upload(
            Rc::new(RefCell::new(dispatcher)),
            client.clone(),
            ISSUE_ID,
            diffs,
        ))
        .await;

        assert_eq!(
            *client.updates.lock().unwrap(),
            vec![IssueUpdate {
                custom_fields: vec![IssueCustomValue::single(FIELD_ID, Some("api".to_string()))],
                ..IssueUpdate::default()
            }]
        );
    }

    #[tokio::test]
    async fn a_put_failure_keeps_the_edits_without_confirming() {
        let client = Arc::new(StubClient::new(vec![], Err(offline())));

        let output = complete(put_issue_upload(
            putting_dispatcher(),
            client,
            ISSUE_ID,
            description_diff(),
        ))
        .await;

        assert!(matches!(
            output.actions.as_slice(),
            [Action::Issue(IssueAction::FailUpload { .. })]
        ));
        assert!(output.requests.is_empty());
        assert_eq!(
            output.events,
            [UsecaseEvent::Failure(UsecaseFailure::IssueUpload {
                id: ISSUE_ID,
                reason: "network error: offline".to_string(),
            })]
        );
    }

    #[tokio::test]
    async fn a_confirmation_completes_with_the_confirmed_issue_and_children() {
        let client = Arc::new(StubClient::new(
            vec![Ok(fetched("confirmed", "after put"))],
            Ok(()),
        ));

        let output = complete(confirm_issue_upload(
            confirming_dispatcher(),
            client.clone(),
            ISSUE_ID,
        ))
        .await;

        let [Action::Issue(IssueAction::UploadSucceeded { issue, children })] =
            output.actions.as_slice()
        else {
            panic!("expected UploadSucceeded");
        };
        assert_eq!(issue.issue.description, "confirmed");
        assert_eq!(subjects(children), vec!["after put"]);
        assert!(client.updates.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_confirmation_failure_finishes_the_upload_without_putting_again() {
        let client = Arc::new(StubClient::new(vec![Err(offline())], Ok(())));

        let output = complete(confirm_issue_upload(
            confirming_dispatcher(),
            client.clone(),
            ISSUE_ID,
        ))
        .await;

        let [Action::Issue(IssueAction::UploadConfirmFailed { id, message })] =
            output.actions.as_slice()
        else {
            panic!("expected UploadConfirmFailed");
        };
        assert_eq!(*id, ISSUE_ID);
        assert_eq!(message, "network error: offline");
        assert_eq!(
            output.events,
            [UsecaseEvent::Failure(UsecaseFailure::IssueUploadConfirm {
                id: ISSUE_ID,
                reason: "network error: offline".to_string(),
            })]
        );
        assert!(output.requests.is_empty());
        assert!(client.updates.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_confirmation_retry_fetches_again_without_putting() {
        let mut dispatcher = Dispatcher::new();
        crate::test_support::dispatch_loaded_issue(&mut dispatcher, issue("server"));
        dispatcher.dispatch(IssueAction::UpdateDescription {
            id: ISSUE_ID,
            body: "local".to_string(),
        });
        dispatcher.consume_action();
        crate::test_support::dispatch_issue_upload_until_confirming(
            &mut dispatcher,
            issue("server"),
        );
        dispatcher.dispatch(IssueAction::UploadConfirmFailed {
            id: ISSUE_ID,
            message: "offline".to_string(),
        });
        dispatcher.consume_action();
        let dispatcher = Rc::new(RefCell::new(dispatcher));
        let client = Arc::new(StubClient::new(
            vec![Ok(fetched("confirmed", "after put"))],
            Ok(()),
        ));

        let task = retry_issue_upload_confirmation(dispatcher.clone(), client.clone(), ISSUE_ID);
        dispatcher.borrow_mut().consume_action();

        assert_eq!(
            dispatcher.borrow().store().try_get_issue_state(ISSUE_ID),
            Some(IssueState::Uploading)
        );
        let output = complete(task).await;
        assert!(matches!(
            output.actions.as_slice(),
            [Action::Issue(IssueAction::UploadSucceeded { issue, .. })]
                if issue.issue.description == "confirmed"
        ));
        assert!(client.updates.lock().unwrap().is_empty());
    }

    async fn complete(task: Option<UsecaseTask>) -> UsecaseOutput {
        task.expect("usecase should start").await
    }

    mod issue_update {
        use crate::clients::redmine::IssueUpdate;
        use crate::entities::IssueCustomValue;
        use crate::vos::issue_property_diff::{
            IssueAssignedToIdDiff, IssueCustomFieldDiff, IssueDescriptionDiff, IssueStatusIdDiff,
        };
        use crate::vos::{CustomFieldId, IssuePropertyDiff, IssueStatusId, UserId};

        use super::super::issue_update_from_diffs;

        fn description_diff(before: &str, after: &str) -> IssuePropertyDiff {
            IssuePropertyDiff::Description(IssueDescriptionDiff {
                before: before.to_string(),
                after: after.to_string(),
            })
        }

        #[test]
        fn sends_only_edited_properties_with_their_last_after() {
            let diffs = vec![
                description_diff("fetched", "first"),
                description_diff("first", "second"),
                IssuePropertyDiff::StatusId(IssueStatusIdDiff {
                    before: IssueStatusId::new(1),
                    after: IssueStatusId::new(2),
                }),
            ];

            let update = issue_update_from_diffs(&diffs, &[]);

            assert_eq!(
                update,
                IssueUpdate {
                    description: Some("second".to_string()),
                    status_id: Some(IssueStatusId::new(2)),
                    ..IssueUpdate::default()
                }
            );
        }

        #[test]
        fn distinguishes_clearing_a_value_from_not_sending_it() {
            let diffs = vec![IssuePropertyDiff::AssignedToId(IssueAssignedToIdDiff {
                before: Some(UserId::new(7)),
                after: None,
            })];

            let update = issue_update_from_diffs(&diffs, &[]);

            assert_eq!(update.assigned_to_id, Some(None));
            assert_eq!(update.category_id, None);
        }

        #[test]
        fn does_not_send_a_property_edited_back_to_its_original_value() {
            let diffs = vec![
                description_diff("fetched", "edited"),
                description_diff("edited", "fetched"),
            ];

            assert_eq!(issue_update_from_diffs(&diffs, &[]), IssueUpdate::default());
        }

        fn custom_field_diff(id: u32, before: &[&str], after: &[&str]) -> IssuePropertyDiff {
            IssuePropertyDiff::CustomField(IssueCustomFieldDiff {
                id: CustomFieldId::new(id),
                before: before.iter().map(ToString::to_string).collect(),
                after: after.iter().map(ToString::to_string).collect(),
            })
        }

        fn single(id: u32, value: Option<&str>) -> IssueCustomValue {
            IssueCustomValue::single(CustomFieldId::new(id), value.map(String::from))
        }

        fn multiple(id: u32, values: &[&str]) -> IssueCustomValue {
            IssueCustomValue::multiple(
                CustomFieldId::new(id),
                values.iter().map(ToString::to_string),
            )
        }

        #[test]
        fn sends_only_changed_custom_fields_in_the_form_the_issue_has() {
            let custom_values = [
                single(1, Some("Low")),
                multiple(2, &["ui"]),
                single(3, Some("unchanged")),
            ];
            let diffs = vec![
                custom_field_diff(1, &["Low"], &["High"]),
                custom_field_diff(2, &["ui"], &["api"]),
            ];

            assert_eq!(
                issue_update_from_diffs(&diffs, &custom_values),
                IssueUpdate {
                    custom_fields: vec![single(1, Some("High")), multiple(2, &["api"])],
                    ..IssueUpdate::default()
                }
            );
        }

        #[test]
        fn sends_cleared_custom_fields_with_no_values() {
            let custom_values = [single(1, Some("Low")), multiple(2, &["ui", "api"])];
            let diffs = vec![
                custom_field_diff(1, &["Low"], &[]),
                custom_field_diff(2, &["ui", "api"], &[]),
            ];

            assert_eq!(
                issue_update_from_diffs(&diffs, &custom_values),
                IssueUpdate {
                    custom_fields: vec![single(1, None), multiple(2, &[])],
                    ..IssueUpdate::default()
                }
            );
        }

        #[test]
        fn does_not_send_custom_fields_the_issue_does_not_have() {
            let diffs = vec![custom_field_diff(9, &[], &["value"])];

            assert_eq!(
                issue_update_from_diffs(&diffs, &[single(1, Some("Low"))]),
                IssueUpdate::default()
            );
        }
    }
}
