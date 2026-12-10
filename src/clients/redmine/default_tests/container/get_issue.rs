use super::integration_support::{
    TEST_API_KEY, authenticated_client, expect_not_found, expect_unauthorized, run_contract,
    test_error, unauthorized_client,
};
use crate::clients::redmine::RedmineClient;
use crate::entities::{CustomValue, IssueCustomValue};
use crate::test_support::{SAMPLE_MARKDOWN, local_date, local_datetime};
use crate::vos::{
    CustomFieldId, EntityIdValue, IssueId, JournalDetail, JournalDetailAttr,
    JournalDetailCustomField,
};

#[test]
fn get_issue_contract_against_redmine_container() {
    run_contract(|base_url| async move {
        assert_get_issue_200(&base_url).await?;
        assert_get_issue_returns_parent_and_grandchildren(&base_url).await?;
        assert_get_issue_returns_seeded_attachment(&base_url).await?;
        assert_get_issue_returns_seeded_custom_values(&base_url).await?;
        assert_get_issue_returns_empty_custom_values_for_unset_fields(&base_url).await?;
        assert_get_issue_returns_custom_field_journal_details(&base_url).await?;
        assert_get_issue_401(&base_url).await?;
        assert_get_issue_404(&base_url).await?;
        Ok(())
    });
}

/// seedのIssue 3は親を持たず、子Issue 1・2と、status変更・期日変更・notesのJournal 1〜3を持つ。
async fn assert_get_issue_200(base_url: &str) -> Result<(), Box<dyn std::error::Error>> {
    let fetched = authenticated_client(base_url)
        .get_issue(IssueId::new(3))
        .await
        .map_err(|error| test_error(format!("get_issue(3) returned {error:?}")))?;

    let issue = fetched.aggregate;
    assert_eq!(issue.issue.id.get(), 3);
    assert_eq!(issue.issue.project_id.get(), 1);
    assert_eq!(
        issue.issue.subject,
        "issue1(長ああああああああああああああああああああああああああああああああああああいタイトル)"
    );
    assert_eq!(
        issue.issue.description,
        format!("{SAMPLE_MARKDOWN}\n\n![](sample.png)")
    );
    assert_eq!(issue.issue.status_id.get(), 3);
    assert_eq!(issue.author_id.get(), 1001);
    assert_eq!(issue.created_on, local_datetime("2026-02-04T00:00:00Z"));
    assert_eq!(issue.updated_on, local_datetime("2026-02-16T00:00:00Z"));
    assert_eq!(issue.tracker_id.get(), 3);
    assert_eq!(issue.priority_id.get(), 1);
    assert_eq!(issue.assigned_to_id.map(|id| id.get()), Some(1001));
    assert_eq!(issue.target_version_id, None);
    assert_eq!(issue.start_date, Some(local_date(2026, 2, 16)));
    assert_eq!(issue.due_date, Some(local_date(2026, 2, 17)));
    assert_eq!(issue.done_ratio, 0);
    assert_eq!(issue.estimated_hours, None);
    assert_eq!(issue.total_spent_hours, Some(0.0));
    assert_eq!(issue.category_id.map(|id| id.get()), Some(1));
    assert_eq!(issue.parent_id, None);
    assert_eq!(
        fetched
            .children
            .iter()
            .map(|child| (
                child.id.get(),
                child.tracker_id.get(),
                child.subject.as_str(),
                child.children.len()
            ))
            .collect::<Vec<_>>(),
        vec![(1, 1, "issue1", 1), (2, 2, "issue2", 0)]
    );

    assert_eq!(
        issue
            .journals
            .iter()
            .map(|journal| (
                journal.id.get(),
                journal.issue_id.get(),
                journal.user.as_str(),
                journal.updated_on,
                journal.notes.as_str(),
            ))
            .collect::<Vec<_>>(),
        vec![
            (
                1,
                3,
                "user1 Fixture",
                Some(local_datetime("2026-02-10T00:00:00Z")),
                "",
            ),
            (
                2,
                3,
                "user1 Fixture",
                Some(local_datetime("2026-02-16T00:00:00Z")),
                "",
            ),
            (
                3,
                3,
                "user1 Fixture",
                Some(local_datetime("2026-02-16T00:00:00Z")),
                SAMPLE_MARKDOWN,
            ),
        ]
    );
    assert!(matches!(
        issue.journals[0].details.as_slice(),
        [JournalDetail::Attr(JournalDetailAttr::StatusId { old, new })]
            if old.get() == 1 && new.get() == 2
    ));
    assert!(matches!(
        issue.journals[1].details.as_slice(),
        [JournalDetail::Attr(JournalDetailAttr::DueDate { old, new })]
            if *old == Some(local_date(2026, 2, 16)) && *new == Some(local_date(2026, 2, 17))
    ));
    assert!(issue.journals[2].details.is_empty());

    Ok(())
}

/// seedのIssue 1は親Issue 3を持ち、その下に孫のIssue 4がある。
async fn assert_get_issue_returns_parent_and_grandchildren(
    base_url: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let client = authenticated_client(base_url);

    let child = client
        .get_issue(IssueId::new(1))
        .await
        .map_err(|error| test_error(format!("get_issue(1) returned {error:?}")))?;
    let parent = client
        .get_issue(IssueId::new(3))
        .await
        .map_err(|error| test_error(format!("get_issue(3) returned {error:?}")))?;

    assert_eq!(child.aggregate.parent_id, Some(IssueId::new(3)));
    assert_eq!(
        parent.children[0]
            .children
            .iter()
            .map(|grandchild| (grandchild.id.get(), grandchild.subject.as_str()))
            .collect::<Vec<_>>(),
        vec![(4, "issue4")]
    );
    Ok(())
}

/// seedのIssue 3は、`datas/attachment_files/sample.png`を添付ファイルとして持ち、説明でその画像を参照する。
async fn assert_get_issue_returns_seeded_attachment(
    base_url: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let fetched = authenticated_client(base_url)
        .get_issue(IssueId::new(3))
        .await
        .map_err(|error| test_error(format!("get_issue(3) returned {error:?}")))?;

    let [attachment] = fetched.aggregate.attachments.as_slice() else {
        return Err(test_error(format!(
            "expected one attachment, got {:?}",
            fetched.aggregate.attachments
        )));
    };
    assert_eq!(attachment.id.get(), 1);
    assert_eq!(attachment.filename, "sample.png");
    assert_eq!(attachment.filesize, 1_471_702);
    assert_eq!(attachment.content_type.as_deref(), Some("image/png"));
    assert_eq!(attachment.description, "サンプル画像");
    assert!(attachment.thumbnailable);
    assert_eq!(attachment.author, "user1 Fixture");
    assert_eq!(
        attachment.created_on,
        local_datetime("2026-02-05T00:00:00Z")
    );

    // content_urlのホスト名はRedmineの設定値になり、テスト用のポートを含まないため、パスだけを使う。
    let downloaded = reqwest::Client::new()
        .get(format!("{base_url}/attachments/download/1/sample.png"))
        .header("X-Redmine-API-Key", TEST_API_KEY)
        .send()
        .await?
        .error_for_status()?
        .bytes()
        .await?;
    assert_eq!(downloaded.len(), 1_471_702);
    Ok(())
}

/// seedのIssue 1（Bugトラッカー）は、`datas/issues/1.yml`のとおり10個すべてのフィールドに値を持つ。
async fn assert_get_issue_returns_seeded_custom_values(
    base_url: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let fetched = authenticated_client(base_url)
        .get_issue(IssueId::new(1))
        .await
        .map_err(|error| test_error(format!("get_issue(1) returned {error:?}")))?;

    assert_eq!(
        fetched.aggregate.custom_values,
        vec![
            multiple(1, &["1001", "1002"]),
            single(2, "2"),
            single(3, "High"),
            multiple(4, &["ui", "api"]),
            single(5, "2026-01-20"),
            single(6, "1"),
            single(7, "2"),
            single(8, "5"),
            single(9, "first line\nsecond line"),
            single(10, "2026.01.03-rc1"),
        ]
    );
    Ok(())
}

/// seedのIssue 3（Supportトラッカー）は`Severity`と`Approved`だけに値を持ち、
/// Bugトラッカーだけで有効な`Build`(ID 10)を含まない。
async fn assert_get_issue_returns_empty_custom_values_for_unset_fields(
    base_url: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let fetched = authenticated_client(base_url)
        .get_issue(IssueId::new(3))
        .await
        .map_err(|error| test_error(format!("get_issue(3) returned {error:?}")))?;

    assert_eq!(
        fetched.aggregate.custom_values,
        vec![
            multiple(1, &[]),
            single(2, ""),
            single(3, "Low"),
            multiple(4, &[]),
            single(5, ""),
            single(6, "0"),
            single(7, ""),
            single(8, ""),
            single(9, ""),
        ]
    );
    Ok(())
}

/// seedのIssue 1のJournal 4は、`Severity`(ID 3)の変更と、`multiple`の`Labels`(ID 4)の値の追加・削除を持つ。
async fn assert_get_issue_returns_custom_field_journal_details(
    base_url: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let fetched = authenticated_client(base_url)
        .get_issue(IssueId::new(1))
        .await
        .map_err(|error| test_error(format!("get_issue(1) returned {error:?}")))?;

    let [journal] = fetched.aggregate.journals.as_slice() else {
        return Err(test_error(format!(
            "expected one journal, got {:?}",
            fetched.aggregate.journals
        )));
    };
    assert_eq!(journal.id.get(), 4);
    let details: Vec<&JournalDetailCustomField> = journal
        .details
        .iter()
        .map(|detail| match detail {
            JournalDetail::CustomField(field) => Ok(field),
            other => Err(test_error(format!("unexpected journal detail {other:?}"))),
        })
        .collect::<Result<_, _>>()?;
    assert_eq!(
        details,
        vec![
            &custom_field_change(3, Some("Medium"), Some("High")),
            &custom_field_change(4, None, Some("api")),
            &custom_field_change(4, Some("docs"), None),
        ]
    );
    Ok(())
}

fn custom_field_change(id: u32, old: Option<&str>, new: Option<&str>) -> JournalDetailCustomField {
    JournalDetailCustomField {
        id: CustomFieldId::new(id),
        old: old.map(str::to_string),
        new: new.map(str::to_string),
    }
}

fn single(id: u32, value: &str) -> IssueCustomValue {
    IssueCustomValue {
        id: CustomFieldId::new(id),
        value: CustomValue::Single(value.to_string()),
    }
}

fn multiple(id: u32, values: &[&str]) -> IssueCustomValue {
    IssueCustomValue {
        id: CustomFieldId::new(id),
        value: CustomValue::Multiple(values.iter().map(|value| value.to_string()).collect()),
    }
}

async fn assert_get_issue_401(base_url: &str) -> Result<(), Box<dyn std::error::Error>> {
    let client = unauthorized_client(base_url);
    expect_unauthorized(client.get_issue(IssueId::new(1)).await).await
}

async fn assert_get_issue_404(base_url: &str) -> Result<(), Box<dyn std::error::Error>> {
    let client = authenticated_client(base_url);
    expect_not_found(client.get_issue(IssueId::new(9999)).await).await
}
