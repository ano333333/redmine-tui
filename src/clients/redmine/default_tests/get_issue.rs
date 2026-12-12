use super::{block_on, expect_error, mount_get};
use crate::clients::redmine::{DefaultRedmineClient, RedmineClient, RedmineClientError};
use crate::entities::{CustomValue, IssueCustomValue};
use crate::vos::{
    AttachmentId, CustomFieldId, IssueId, JournalDetail, JournalDetailAttachment,
    JournalDetailAttachmentChange, JournalDetailAttr, JournalId, UserId,
};

#[test]
fn get_issue_skips_unsupported_journal_detail_properties() {
    let mock_server = block_on(wiremock::MockServer::start());
    mount_get(
        &mock_server,
        "/issues/42.json",
        200,
        r#"{
            "issue": {
                "id": 42,
                "subject": "Fix login",
                "author": {"id": 1000},
                "created_on": "2026-08-18T12:00:00Z",
                "updated_on": "2026-08-18T13:00:00Z",
                "project": {"id": 10},
                "tracker": {"id": 2},
                "status": {"id": 1},
                "priority": {"id": 5},
                "done_ratio": 30,
                "journals": [
                    {
                        "id": 500,
                        "user": {"id": 1000, "name": "Taro Yamada"},
                        "updated_on": "2026-08-18T14:00:00Z",
                        "notes": "first journal",
                        "details": [
                            {"property": "attr", "name": "status_id", "old_value": "1", "new_value": "2"},
                            {"property": "cf_1", "name": "custom1", "old_value": null, "new_value": "custom value"},
                            {"property": "relation", "name": "43", "relation_type": "child"}
                        ]
                    }
                ]
            }
        }"#,
    );
    let client = DefaultRedmineClient::new(mock_server.uri(), "secret-token");

    let fetched = block_on(client.get_issue(IssueId::new(42))).unwrap();

    assert_eq!(fetched.aggregate.journals.len(), 1);
    assert_eq!(fetched.aggregate.journals[0].id, JournalId::new(500));
    assert_eq!(fetched.aggregate.journals[0].issue_id, IssueId::new(42));
    assert_eq!(fetched.aggregate.journals[0].details.len(), 1);
    match &fetched.aggregate.journals[0].details[0] {
        JournalDetail::Attr(JournalDetailAttr::StatusId { old, new }) => {
            assert_eq!(*old, crate::vos::IssueStatusId::new(1));
            assert_eq!(*new, crate::vos::IssueStatusId::new(2));
        }
        _ => panic!("unsupported details were not skipped"),
    }
}

#[test]
fn get_issue_requests_and_converts_attachments() {
    let mock_server = block_on(wiremock::MockServer::start());
    block_on(
        wiremock::Mock::given(wiremock::matchers::method("GET"))
            .and(wiremock::matchers::path("/issues/42.json"))
            .and(wiremock::matchers::query_param(
                "include",
                "children,journals,attachments",
            ))
            .respond_with(wiremock::ResponseTemplate::new(200).set_body_string(
                r#"{
                    "issue": {
                        "id": 42,
                        "subject": "Fix login",
                        "author": {"id": 1000},
                        "created_on": "2026-08-18T12:00:00Z",
                        "updated_on": "2026-08-18T13:00:00Z",
                        "project": {"id": 10},
                        "tracker": {"id": 2},
                        "status": {"id": 1},
                        "priority": {"id": 5},
                        "done_ratio": 30,
                        "attachments": [
                            {
                                "id": 7,
                                "filename": "first.png",
                                "filesize": 100,
                                "content_type": "image/png",
                                "description": "",
                                "content_url": "http://redmine.test/attachments/download/7/first.png",
                                "author": {"id": 1000, "name": "Taro Yamada"},
                                "created_on": "2026-08-18T12:30:00Z"
                            },
                            {
                                "id": 8,
                                "filename": "second.txt",
                                "filesize": 200,
                                "content_type": "text/plain",
                                "description": "log",
                                "content_url": "http://redmine.test/attachments/download/8/second.txt",
                                "author": {"id": 1000, "name": "Taro Yamada"},
                                "created_on": "2026-08-18T12:40:00Z"
                            }
                        ]
                    }
                }"#,
            ))
            .expect(1)
            .mount(&mock_server),
    );
    let client = DefaultRedmineClient::new(mock_server.uri(), "secret-token");

    let fetched = block_on(client.get_issue(IssueId::new(42))).unwrap();

    let filenames: Vec<_> = fetched
        .aggregate
        .attachments
        .iter()
        .map(|attachment| attachment.filename.as_str())
        .collect();
    assert_eq!(filenames, vec!["first.png", "second.txt"]);
}

#[test]
fn get_issue_converts_ids_above_u16_range() {
    let mock_server = block_on(wiremock::MockServer::start());
    mount_get(
        &mock_server,
        "/issues/70000.json",
        200,
        r#"{
            "issue": {
                "id": 70000,
                "subject": "Fix login",
                "author": {"id": 70001},
                "created_on": "2026-08-18T12:00:00Z",
                "updated_on": "2026-08-18T13:00:00Z",
                "project": {"id": 10},
                "tracker": {"id": 2},
                "status": {"id": 1},
                "priority": {"id": 5},
                "done_ratio": 30,
                "parent": {"id": 70002},
                "attachments": [
                    {
                        "id": 70003,
                        "filename": "first.png",
                        "filesize": 100,
                        "content_type": "image/png",
                        "description": "",
                        "content_url": "http://redmine.test/attachments/download/70003/first.png",
                        "author": {"id": 70001, "name": "Taro Yamada"},
                        "created_on": "2026-08-18T12:30:00Z"
                    }
                ],
                "journals": [
                    {
                        "id": 70004,
                        "user": {"id": 70001, "name": "Taro Yamada"},
                        "updated_on": "2026-08-18T14:00:00Z",
                        "notes": "",
                        "details": [
                            {"property": "attr", "name": "parent_id", "old_value": null, "new_value": "70002"},
                            {"property": "attachment", "name": "70003", "old_value": null, "new_value": "first.png"}
                        ]
                    }
                ]
            }
        }"#,
    );
    let client = DefaultRedmineClient::new(mock_server.uri(), "secret-token");

    let fetched = block_on(client.get_issue(IssueId::new(70000))).unwrap();

    let aggregate = &fetched.aggregate;
    assert_eq!(aggregate.issue.id, IssueId::new(70000));
    assert_eq!(aggregate.author_id, UserId::new(70001));
    assert_eq!(aggregate.parent_id, Some(IssueId::new(70002)));
    assert_eq!(aggregate.attachments[0].id, AttachmentId::new(70003));
    let journal = &aggregate.journals[0];
    assert_eq!(journal.id, JournalId::new(70004));
    assert_eq!(journal.issue_id, IssueId::new(70000));
    assert!(matches!(
        journal.details[0],
        JournalDetail::Attr(JournalDetailAttr::ParentId {
            old: None,
            new: Some(id),
        }) if id == IssueId::new(70002)
    ));
    assert!(matches!(
        journal.details[1],
        JournalDetail::Attachment(JournalDetailAttachment {
            change: JournalDetailAttachmentChange::Added { ref filename },
        }) if filename == "first.png"
    ));
}

fn issue_json_with_custom_fields(custom_fields: &str) -> String {
    format!(
        r#"{{
            "issue": {{
                "id": 42,
                "subject": "Fix login",
                "author": {{"id": 1000}},
                "created_on": "2026-08-18T12:00:00Z",
                "updated_on": "2026-08-18T13:00:00Z",
                "project": {{"id": 10}},
                "tracker": {{"id": 2}},
                "status": {{"id": 1}},
                "priority": {{"id": 5}},
                "done_ratio": 30{custom_fields}
            }}
        }}"#
    )
}

#[test]
fn get_issue_without_custom_fields_key_has_no_custom_values() {
    let mock_server = block_on(wiremock::MockServer::start());
    mount_get(
        &mock_server,
        "/issues/42.json",
        200,
        &issue_json_with_custom_fields(""),
    );
    let client = DefaultRedmineClient::new(mock_server.uri(), "secret-token");

    let fetched = block_on(client.get_issue(IssueId::new(42))).unwrap();

    assert_eq!(fetched.aggregate.custom_values, vec![]);
}

#[test]
fn get_issue_converts_null_multiple_custom_value_to_empty_values() {
    let mock_server = block_on(wiremock::MockServer::start());
    mount_get(
        &mock_server,
        "/issues/42.json",
        200,
        &issue_json_with_custom_fields(
            r#", "custom_fields": [{"id": 1, "name": "Reviewers", "multiple": true, "value": null}]"#,
        ),
    );
    let client = DefaultRedmineClient::new(mock_server.uri(), "secret-token");

    let fetched = block_on(client.get_issue(IssueId::new(42))).unwrap();

    assert_eq!(
        fetched.aggregate.custom_values,
        vec![IssueCustomValue {
            id: CustomFieldId::new(1),
            value: CustomValue::Multiple(vec![]),
        }]
    );
}

#[test]
fn get_issue_rejects_custom_value_whose_shape_does_not_match_multiple() {
    let cases = [
        r#", "custom_fields": [{"id": 1, "name": "Reviewers", "multiple": true, "value": "1001"}]"#,
        r#", "custom_fields": [{"id": 3, "name": "Severity", "value": ["High"]}]"#,
    ];

    for custom_fields in cases {
        let mock_server = block_on(wiremock::MockServer::start());
        mount_get(
            &mock_server,
            "/issues/42.json",
            200,
            &issue_json_with_custom_fields(custom_fields),
        );
        let client = DefaultRedmineClient::new(mock_server.uri(), "secret-token");

        let error = expect_error(
            block_on(client.get_issue(IssueId::new(42))),
            "mismatched custom value was accepted",
        );

        assert!(
            matches!(error, RedmineClientError::Client { .. }),
            "unexpected error for {custom_fields}: {error:?}"
        );
    }
}
