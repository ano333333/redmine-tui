use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use super::attachment_image_requests;
use super::start_remote_journal_upload::{apply_saved_notes, mismatched_issue_message};
use crate::clients::redmine::RedmineClient;
use crate::stores::{
    Dispatcher, IssueState, JournalAction, JournalFetchedAction, RemoteJournalState,
};
use crate::usecases::{UsecaseEvent, UsecaseFailure, UsecaseOutput, UsecaseTask};
use crate::vos::{IssueId, JournalId};

/// Remote Journalの削除を始める。
///
/// `StartRemoteDeletion`は、Futureをpollする前に同期的に積む。
///
/// # Panics
///
/// Issueか、同じIssueの別Journalがupload中の場合にpanicする。
/// 対象がSyncedでもEditedでもない場合もpanicする。
pub fn delete_remote_journal<C>(
    dispatcher: Rc<RefCell<Dispatcher>>,
    client: Arc<C>,
    issue_id: IssueId,
    journal_id: JournalId,
) -> Option<UsecaseTask>
where
    C: RedmineClient + Send + Sync + 'static,
{
    let last_fetched_notes = {
        let dispatcher = dispatcher.borrow();
        let store = dispatcher.store();
        if matches!(
            store.try_get_issue_state(issue_id),
            Some(IssueState::Uploading)
        ) {
            panic!("cannot delete remote journal while issue {issue_id} is uploading");
        }
        let entry = store.get_remote_journal(issue_id, journal_id);
        if !matches!(
            entry.state,
            RemoteJournalState::Synced | RemoteJournalState::Edited { .. }
        ) {
            panic!("cannot delete remote journal {journal_id} unless it is synced or edited");
        }
        if store.has_uploading_journal(issue_id) {
            panic!(
                "cannot delete remote journal while another journal of issue {issue_id} is uploading"
            );
        }
        // 編集差分のbeforeは編集開始時の値で、その後の取得値より古いことがある。
        entry.journal.notes.clone()
    };

    dispatcher
        .borrow_mut()
        .dispatch(JournalAction::StartRemoteDeletion {
            issue_id,
            journal_id,
        });

    Some(Box::pin(async move {
        delete_remote_journal_action(client.as_ref(), issue_id, journal_id, &last_fetched_notes)
            .await
    }))
}

/// 削除前の取得、notesを空にするPUT、確認の取得を順に行う。
///
/// 確認の取得だけが失敗した場合は、削除前の取得値に削除を反映して完了させる。
// FIXME: 削除前の取得・PUT・確認の取得を1つのFutureで続けて実行している。
// PUT成功をStoreへ確定する前に、確認の取得を始めてしまう。
// 確認の取得だけを再試行する経路もない。
// リクエストごとに完了Actionを適用して次へ進む実行方式で分割する。
async fn delete_remote_journal_action<C>(
    client: &C,
    issue_id: IssueId,
    journal_id: JournalId,
    last_fetched_notes: &str,
) -> UsecaseOutput
where
    C: RedmineClient + Send + Sync + 'static,
{
    let mut preflight = match client.get_issue(issue_id).await {
        Ok(fetched) if fetched.aggregate.issue.id == issue_id => fetched,
        Ok(fetched) => {
            let reason = mismatched_issue_message(issue_id, fetched.aggregate.issue.id);
            return failure_output(issue_id, journal_id, reason);
        }
        Err(error) => return failure_output(issue_id, journal_id, error.to_string()),
    };
    let preflight_image_requests = attachment_image_requests(&preflight.aggregate);
    let server_notes = preflight
        .aggregate
        .journals
        .iter()
        .find(|journal| journal.id == journal_id)
        .map(|journal| journal.notes.as_str());
    // 対象がないか、notesが既に空白だけなら、削除は済んでいる。
    if server_notes.is_none_or(|notes| notes.trim().is_empty()) {
        return UsecaseOutput {
            actions: vec![
                JournalFetchedAction::CompleteRemoteDeletion {
                    journal_id,
                    issue: preflight.aggregate,
                    children: preflight.children,
                }
                .into(),
            ],
            requests: preflight_image_requests,
            events: Vec::new(),
        };
    }
    if server_notes != Some(last_fetched_notes) {
        return UsecaseOutput {
            actions: vec![
                JournalFetchedAction::AbortRemoteDeletion {
                    journal_id,
                    issue: preflight.aggregate,
                    children: preflight.children,
                }
                .into(),
            ],
            requests: preflight_image_requests,
            events: vec![UsecaseEvent::Failure(
                UsecaseFailure::RemoteJournalDeleteAborted { journal_id },
            )],
        };
    }

    // Redmineに削除のAPIはない。notesを空にすると、detailのないJournalは削除される。
    // detailのあるJournalは、notesが空のまま残る。
    if let Err(error) = client.update_journal_notes(journal_id, "").await {
        return failure_output(issue_id, journal_id, error.to_string());
    }

    let reason = match client.get_issue(issue_id).await {
        Ok(confirmed) if confirmed.aggregate.issue.id == issue_id => {
            return UsecaseOutput {
                requests: attachment_image_requests(&confirmed.aggregate),
                actions: vec![
                    JournalFetchedAction::CompleteRemoteDeletion {
                        journal_id,
                        issue: confirmed.aggregate,
                        children: confirmed.children,
                    }
                    .into(),
                ],
                events: Vec::new(),
            };
        }
        Ok(confirmed) => mismatched_issue_message(issue_id, confirmed.aggregate.issue.id),
        Err(error) => error.to_string(),
    };
    apply_saved_notes(&mut preflight.aggregate.journals, journal_id, "");
    UsecaseOutput {
        actions: vec![
            JournalFetchedAction::CompleteRemoteDeletion {
                journal_id,
                issue: preflight.aggregate,
                children: preflight.children,
            }
            .into(),
        ],
        requests: preflight_image_requests,
        events: vec![UsecaseEvent::Failure(
            UsecaseFailure::RemoteJournalDeleteConfirm { journal_id, reason },
        )],
    }
}

fn failure_output(issue_id: IssueId, journal_id: JournalId, reason: String) -> UsecaseOutput {
    UsecaseOutput {
        actions: vec![
            JournalAction::FailRemoteDeletion {
                issue_id,
                journal_id,
            }
            .into(),
        ],
        requests: Vec::new(),
        events: vec![UsecaseEvent::Failure(UsecaseFailure::RemoteJournalDelete {
            journal_id,
            reason,
        })],
    }
}

#[cfg(test)]
mod tests {
    use super::super::start_remote_journal_upload::tests::{
        StubClient, dispatch_all, fetched, image_request, journal_with_notes, offline, with_image,
    };
    use super::*;
    use crate::clients::redmine::RedmineClientError;
    use crate::clients::redmine::base::FetchedIssue;
    use crate::entities::Journal;
    use crate::stores::{Action, IssueAction};
    use crate::test_support::dispatch_loaded_issue;
    use crate::vos::{IssueStatusId, JournalDetail, JournalDetailAttr};

    const ISSUE_ID: IssueId = IssueId::new(1);
    const JOURNAL_ID: JournalId = JournalId::new(10);
    const OTHER_JOURNAL_ID: JournalId = JournalId::new(11);

    fn journal() -> Journal {
        journal_with_notes("remote notes")
    }

    fn journal_with_details(notes: &str) -> Journal {
        Journal {
            details: vec![JournalDetail::Attr(JournalDetailAttr::StatusId {
                old: IssueStatusId::new(1),
                new: IssueStatusId::new(2),
            })],
            ..journal_with_notes(notes)
        }
    }

    fn mismatched_issue() -> FetchedIssue {
        let mut other = fetched(vec![journal()], "fetched");
        other.aggregate.issue.id = IssueId::new(99);
        other
    }

    fn dispatcher_with(journals: Vec<Journal>, actions: Vec<Action>) -> Rc<RefCell<Dispatcher>> {
        let mut dispatcher = Dispatcher::new();
        dispatch_loaded_issue(&mut dispatcher, fetched(journals, "loaded").aggregate);
        let dispatcher = Rc::new(RefCell::new(dispatcher));
        dispatch_all(&dispatcher, actions);
        dispatcher
    }

    fn edit(journal_id: JournalId) -> Action {
        JournalAction::EditRemoteNotes {
            issue_id: ISSUE_ID,
            journal_id,
            notes: "edited notes".to_string(),
        }
        .into()
    }

    fn start_upload(journal_id: JournalId) -> Action {
        JournalAction::StartRemoteUpload {
            issue_id: ISSUE_ID,
            journal_id,
        }
        .into()
    }

    /// 削除を最後まで実行してStoreへ適用し、後続要求とイベントを返す。
    async fn delete(
        dispatcher: &Rc<RefCell<Dispatcher>>,
        client: &Arc<StubClient>,
    ) -> UsecaseOutput {
        let task = delete_remote_journal(dispatcher.clone(), client.clone(), ISSUE_ID, JOURNAL_ID);
        let mut output = task.expect("usecase should start").await;
        dispatch_all(dispatcher, std::mem::take(&mut output.actions));
        output
    }

    fn client(
        get_results: Vec<Result<FetchedIssue, RedmineClientError>>,
        put_result: Result<(), RedmineClientError>,
    ) -> Arc<StubClient> {
        Arc::new(StubClient::new(get_results, put_result))
    }

    #[track_caller]
    fn assert_put_notes(client: &StubClient, expected: &[&str]) {
        assert_eq!(*client.put_notes.lock().unwrap(), expected);
    }

    #[track_caller]
    fn assert_synced(dispatcher: &Rc<RefCell<Dispatcher>>, notes: &str) {
        let dispatcher = dispatcher.borrow();
        let entry = dispatcher.store().get_remote_journal(ISSUE_ID, JOURNAL_ID);
        assert_eq!(*entry.state, RemoteJournalState::Synced);
        assert_eq!(entry.journal.notes, notes);
    }

    #[track_caller]
    fn assert_removed(dispatcher: &Rc<RefCell<Dispatcher>>) {
        let dispatcher = dispatcher.borrow();
        assert!(dispatcher.store().get_remote_journals(ISSUE_ID).is_empty());
    }

    fn failure(reason: &str) -> UsecaseEvent {
        UsecaseEvent::Failure(UsecaseFailure::RemoteJournalDelete {
            journal_id: JOURNAL_ID,
            reason: reason.to_string(),
        })
    }

    fn confirm_failure(reason: &str) -> UsecaseEvent {
        UsecaseEvent::Failure(UsecaseFailure::RemoteJournalDeleteConfirm {
            journal_id: JOURNAL_ID,
            reason: reason.to_string(),
        })
    }

    fn start(dispatcher: Rc<RefCell<Dispatcher>>) {
        delete_remote_journal(dispatcher, client(vec![], Ok(())), ISSUE_ID, JOURNAL_ID);
    }

    #[test]
    #[should_panic(expected = "cannot delete remote journal while issue 1 is uploading")]
    fn start_panics_when_the_issue_is_uploading() {
        start(dispatcher_with(
            vec![journal()],
            vec![
                IssueAction::UpdateDescription {
                    id: ISSUE_ID,
                    body: "edited issue body".to_string(),
                }
                .into(),
                IssueAction::StartUpload { id: ISSUE_ID }.into(),
            ],
        ));
    }

    #[test]
    #[should_panic(expected = "while another journal of issue 1 is uploading")]
    fn start_panics_when_another_journal_is_uploading() {
        let other = Journal {
            id: OTHER_JOURNAL_ID,
            ..journal()
        };
        start(dispatcher_with(
            vec![journal(), other],
            vec![edit(OTHER_JOURNAL_ID), start_upload(OTHER_JOURNAL_ID)],
        ));
    }

    #[test]
    #[should_panic(expected = "unless it is synced or edited")]
    fn start_panics_when_the_target_is_uploading() {
        start(dispatcher_with(
            vec![journal()],
            vec![edit(JOURNAL_ID), start_upload(JOURNAL_ID)],
        ));
    }

    #[tokio::test]
    async fn a_failed_preflight_fails_without_a_put() {
        for (result, reason) in [
            (Err(offline()), "network error: offline"),
            (
                Ok(mismatched_issue()),
                "requested issue 1 but Redmine returned issue 99",
            ),
        ] {
            let dispatcher = dispatcher_with(vec![journal()], vec![]);
            let client = client(vec![result], Ok(()));

            let output = delete(&dispatcher, &client).await;

            assert_eq!(output.events, [failure(reason)]);
            assert_put_notes(&client, &[]);
            assert_synced(&dispatcher, "remote notes");
        }
    }

    #[tokio::test]
    async fn a_target_missing_from_the_server_leaves_the_list_without_a_put() {
        let dispatcher = dispatcher_with(vec![journal()], vec![]);
        let client = client(vec![Ok(with_image(fetched(vec![], "fetched"), 5))], Ok(()));

        let output = delete(&dispatcher, &client).await;

        assert_eq!(output.events, []);
        assert_eq!(output.requests, [image_request(5)]);
        assert_put_notes(&client, &[]);
        assert_removed(&dispatcher);
    }

    #[tokio::test]
    async fn notes_already_blank_on_the_server_complete_without_a_put() {
        let dispatcher = dispatcher_with(vec![journal_with_details("remote notes")], vec![]);
        let client = client(
            vec![Ok(fetched(vec![journal_with_details(" \n")], "fetched"))],
            Ok(()),
        );

        let output = delete(&dispatcher, &client).await;

        assert_eq!(output.events, []);
        assert_put_notes(&client, &[]);
        assert_synced(&dispatcher, " \n");
    }

    #[tokio::test]
    async fn notes_changed_on_the_server_abort_and_a_retry_deletes() {
        let changed = || fetched(vec![journal_with_notes("server notes")], "fetched");
        let dispatcher = dispatcher_with(vec![journal()], vec![]);
        let client = client(
            vec![
                Ok(with_image(changed(), 5)),
                Ok(changed()),
                Ok(fetched(vec![], "after put")),
            ],
            Ok(()),
        );

        let aborted = delete(&dispatcher, &client).await;

        assert_eq!(
            aborted.events,
            [UsecaseEvent::Failure(
                UsecaseFailure::RemoteJournalDeleteAborted {
                    journal_id: JOURNAL_ID
                }
            )]
        );
        assert_eq!(aborted.requests, [image_request(5)]);
        assert_put_notes(&client, &[]);
        assert_synced(&dispatcher, "server notes");

        let retried = delete(&dispatcher, &client).await;

        assert_eq!(retried.events, []);
        assert_put_notes(&client, &[""]);
        assert_removed(&dispatcher);
    }

    #[tokio::test]
    async fn an_edited_journal_is_compared_with_the_last_fetched_notes() {
        let refetched = || fetched(vec![journal_with_notes("refetched notes")], "fetched");
        // 編集を残したまま取得値を更新するため、Local Journalの保存を完了させる。
        let dispatcher = dispatcher_with(
            vec![journal()],
            vec![
                edit(JOURNAL_ID),
                JournalAction::CreateLocal { issue_id: ISSUE_ID }.into(),
                JournalAction::StartLocalUpload { issue_id: ISSUE_ID }.into(),
                JournalFetchedAction::CompleteLocalUploadWithFetched {
                    issue: refetched().aggregate,
                    children: vec![],
                }
                .into(),
            ],
        );
        {
            let dispatcher = dispatcher.borrow();
            let entry = dispatcher.store().get_remote_journal(ISSUE_ID, JOURNAL_ID);
            let RemoteJournalState::Edited { diff, .. } = entry.state else {
                panic!("expected edited state");
            };
            assert_eq!(diff.before, "remote notes");
        }
        let client = client(
            vec![Ok(refetched()), Ok(fetched(vec![], "after put"))],
            Ok(()),
        );

        let output = delete(&dispatcher, &client).await;

        assert_eq!(output.events, []);
        assert_put_notes(&client, &[""]);
        assert_removed(&dispatcher);
    }

    #[tokio::test]
    async fn a_failed_put_fails_without_a_confirmation() {
        let dispatcher = dispatcher_with(vec![journal()], vec![]);
        let client = client(
            vec![Ok(fetched(vec![journal()], "fetched"))],
            Err(offline()),
        );

        let output = delete(&dispatcher, &client).await;

        assert_eq!(output.events, [failure("network error: offline")]);
        assert_put_notes(&client, &[""]);
        assert_synced(&dispatcher, "remote notes");
    }

    #[tokio::test]
    async fn a_confirmed_deletion_takes_in_the_confirmed_issue() {
        let dispatcher = dispatcher_with(vec![journal_with_details("remote notes")], vec![]);
        let before_put = fetched(vec![journal_with_details("remote notes")], "before put");
        let after_put = fetched(vec![journal_with_details("")], "after put");
        let client = client(
            vec![Ok(with_image(before_put, 5)), Ok(with_image(after_put, 6))],
            Ok(()),
        );

        let output = delete(&dispatcher, &client).await;

        assert_eq!(output.events, []);
        assert_eq!(output.requests, [image_request(6)]);
        assert_put_notes(&client, &[""]);
        assert_synced(&dispatcher, "");
    }

    #[tokio::test]
    async fn a_failed_confirmation_removes_a_journal_without_details() {
        for (result, reason) in [
            (Err(offline()), "network error: offline"),
            (
                Ok(mismatched_issue()),
                "requested issue 1 but Redmine returned issue 99",
            ),
        ] {
            let dispatcher = dispatcher_with(vec![journal()], vec![]);
            let before_put = with_image(fetched(vec![journal()], "before put"), 5);
            let client = client(vec![Ok(before_put), result], Ok(()));

            let output = delete(&dispatcher, &client).await;

            assert_eq!(output.events, [confirm_failure(reason)]);
            assert_eq!(output.requests, [image_request(5)]);
            assert_put_notes(&client, &[""]);
            assert_removed(&dispatcher);
        }
    }

    #[tokio::test]
    async fn a_failed_confirmation_keeps_a_journal_with_details_and_empty_notes() {
        let dispatcher = dispatcher_with(vec![journal_with_details("remote notes")], vec![]);
        let before_put = fetched(vec![journal_with_details("remote notes")], "before put");
        let client = client(vec![Ok(before_put), Err(offline())], Ok(()));

        delete(&dispatcher, &client).await;

        assert_synced(&dispatcher, "");
    }
}
