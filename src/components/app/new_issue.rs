//! 表示中の新規作成画面を、作成の要求と対応付けて探す。

use crate::components::new_issue::NewIssueComponent;
use crate::usecases::IssueCreationId;

use super::{AppComponent, MainComponent};

impl AppComponent<'_> {
    /// 表示中の新規作成画面が`creation_id`の下書きなら返す。
    pub(super) fn new_issue_component_mut(
        &mut self,
        creation_id: IssueCreationId,
    ) -> Option<&mut NewIssueComponent> {
        match &mut self.main_component {
            Some(MainComponent::NewIssue(new_issue_component))
                if new_issue_component.creation_id() == creation_id =>
            {
                Some(new_issue_component)
            }
            _ => None,
        }
    }
}
