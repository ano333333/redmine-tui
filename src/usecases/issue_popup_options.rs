use std::cell::RefCell;
use std::rc::Rc;

use chrono::{DateTime, Local};

use crate::stores::{Dispatcher, IssueAction, Store};
use crate::vos::{
    CategoryId, IssueId, IssueStatusId, PriorityId, ProjectId, TargetVersionId, TrackerId, UserId,
};

/// IssueStatusPopupの選択結果からUpdateStatusをdispatchするobserverを組み立てる。
///
/// statusは必須項目のため、選択なし(None)は無視する。
pub fn issue_status_popup_observer(
    dispatcher: Rc<RefCell<Dispatcher>>,
    issue_id: IssueId,
) -> Box<dyn FnMut(Option<u32>)> {
    Box::new(move |status_id| {
        if let Some(status_id) = status_id {
            dispatcher.borrow_mut().dispatch(IssueAction::UpdateStatus {
                id: issue_id,
                status_id: IssueStatusId::new(status_id),
            });
        }
    })
}

/// TrackerPopupの選択結果からUpdateTrackerをdispatchするobserverを組み立てる。
///
/// trackerは必須項目のため、選択なし(None)は無視する。
// FIXME: tracker変更時、Redmineは新trackerで使えないステータスを既定ステータスへ戻すことがある。
// upload後に再取得しないため、ローカルのステータスとずれる。
pub fn tracker_popup_observer(
    dispatcher: Rc<RefCell<Dispatcher>>,
    issue_id: IssueId,
) -> Box<dyn FnMut(Option<u32>)> {
    Box::new(move |tracker_id| {
        if let Some(tracker_id) = tracker_id {
            dispatcher
                .borrow_mut()
                .dispatch(IssueAction::UpdateTracker {
                    id: issue_id,
                    tracker_id: TrackerId::new(tracker_id),
                });
        }
    })
}

/// ProjectPopupの選択結果からUpdateProjectをdispatchするobserverを組み立てる。
///
/// projectは必須項目のため、選択なし(None)は無視する。現在と同じprojectを選んだ場合も、
/// 対象バージョンとカテゴリーを消さないようdispatchしない。
// FIXME: project移動時、Redmineは移動先で無効なtrackerを先頭のtrackerへ変え、別rootのprojectへ
// 移すと親チケットを外す。upload後に再取得しないため、ローカルの値とずれる。
// また、移動したIssueはProjectIssuesStoreに移動前のprojectの一覧として残る。
pub fn project_popup_observer(
    dispatcher: Rc<RefCell<Dispatcher>>,
    issue_id: IssueId,
) -> Box<dyn FnMut(Option<u32>)> {
    Box::new(move |project_id| {
        let Some(project_id) = project_id.map(ProjectId::new) else {
            return;
        };
        let current_project_id = dispatcher
            .borrow()
            .store()
            .get_issue(issue_id)
            .0
            .project_id();
        if project_id == current_project_id {
            return;
        }
        dispatcher
            .borrow_mut()
            .dispatch(IssueAction::UpdateProject {
                id: issue_id,
                project_id,
            });
    })
}

/// PriorityPopupの選択結果からUpdatePriorityをdispatchするobserverを組み立てる。
///
/// priorityは必須項目のため、選択なし(None)は無視する。
pub fn priority_popup_observer(
    dispatcher: Rc<RefCell<Dispatcher>>,
    issue_id: IssueId,
) -> Box<dyn FnMut(Option<u32>)> {
    Box::new(move |priority_id| {
        if let Some(priority_id) = priority_id {
            dispatcher
                .borrow_mut()
                .dispatch(IssueAction::UpdatePriority {
                    id: issue_id,
                    priority_id: PriorityId::new(priority_id),
                });
        }
    })
}

/// AssignedToPopupの選択結果からUpdateAssignedToをdispatchするobserverを組み立てる。
pub fn assigned_to_popup_observer(
    dispatcher: Rc<RefCell<Dispatcher>>,
    issue_id: IssueId,
) -> Box<dyn FnMut(Option<u32>)> {
    Box::new(move |assigned_to_id| {
        dispatcher
            .borrow_mut()
            .dispatch(IssueAction::UpdateAssignedTo {
                id: issue_id,
                assigned_to_id: assigned_to_id.map(UserId::new),
            });
    })
}

/// TargetVersionPopupの選択結果からUpdateTargetVersionをdispatchするobserverを組み立てる。
pub fn target_version_popup_observer(
    dispatcher: Rc<RefCell<Dispatcher>>,
    issue_id: IssueId,
) -> Box<dyn FnMut(Option<u32>)> {
    Box::new(move |target_version_id| {
        dispatcher
            .borrow_mut()
            .dispatch(IssueAction::UpdateTargetVersion {
                id: issue_id,
                target_version_id: target_version_id.map(TargetVersionId::new),
            });
    })
}

/// DoneRatioPopupの選択結果からUpdateDoneRatioをdispatchするobserverを組み立てる。
///
/// 選択なし(None)はキャンセルとして扱い、dispatchしない。
pub fn done_ratio_popup_observer(
    dispatcher: Rc<RefCell<Dispatcher>>,
    issue_id: IssueId,
) -> Box<dyn FnMut(Option<u32>)> {
    Box::new(move |done_ratio| {
        if let Some(done_ratio) = done_ratio {
            let done_ratio =
                u16::try_from(done_ratio).expect("done ratio options are limited to 0..=100");
            dispatcher
                .borrow_mut()
                .dispatch(IssueAction::UpdateDoneRatio {
                    id: issue_id,
                    done_ratio,
                });
        }
    })
}

/// CategoryPopupの選択結果からUpdateCategoryをdispatchするobserverを組み立てる。
pub fn category_popup_observer(
    dispatcher: Rc<RefCell<Dispatcher>>,
    issue_id: IssueId,
) -> Box<dyn FnMut(Option<u32>)> {
    Box::new(move |category_id| {
        dispatcher
            .borrow_mut()
            .dispatch(IssueAction::UpdateCategory {
                id: issue_id,
                category_id: category_id.map(CategoryId::new),
            });
    })
}

/// EstimatedHoursPopup用の現在値を取得する。
pub fn current_estimated_hours(store: &Store, issue_id: IssueId) -> Option<f64> {
    store.get_issue(issue_id).0.estimated_hours()
}

/// EstimatedHoursPopupの入力結果からUpdateEstimatedHoursをdispatchするobserverを組み立てる。
pub fn estimated_hours_popup_observer(
    dispatcher: Rc<RefCell<Dispatcher>>,
    issue_id: IssueId,
) -> Box<dyn FnMut(Option<f64>)> {
    Box::new(move |estimated_hours| {
        dispatcher
            .borrow_mut()
            .dispatch(IssueAction::UpdateEstimatedHours {
                id: issue_id,
                estimated_hours,
            });
    })
}

/// StartDatePopup用の現在値(選択済み開始日)を取得する。
pub fn current_start_date(store: &Store, issue_id: IssueId) -> Option<DateTime<Local>> {
    store.get_issue(issue_id).0.start_date()
}

/// DueDatePopup用の現在値(選択済み期日)を取得する。
pub fn current_due_date(store: &Store, issue_id: IssueId) -> Option<DateTime<Local>> {
    store.get_issue(issue_id).0.due_date()
}

/// StartDatePopupの選択結果からUpdateStartDateをdispatchするobserverを組み立てる。
pub fn start_date_popup_observer(
    dispatcher: Rc<RefCell<Dispatcher>>,
    issue_id: IssueId,
) -> Box<dyn FnMut(DateTime<Local>)> {
    Box::new(move |date| {
        dispatcher
            .borrow_mut()
            .dispatch(IssueAction::UpdateStartDate {
                id: issue_id,
                start_date: Some(date),
            });
    })
}

/// DueDatePopupの選択結果からUpdateDueDateをdispatchするobserverを組み立てる。
pub fn due_date_popup_observer(
    dispatcher: Rc<RefCell<Dispatcher>>,
    issue_id: IssueId,
) -> Box<dyn FnMut(DateTime<Local>)> {
    Box::new(move |date| {
        dispatcher
            .borrow_mut()
            .dispatch(IssueAction::UpdateDueDate {
                id: issue_id,
                due_date: Some(date),
            });
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stores::{Dispatcher, IssueAction};
    use crate::test_support::{dispatch_sample_masters, sample_issue_aggregate};

    fn loaded_dispatcher() -> Dispatcher {
        let mut dispatcher = Dispatcher::new();
        dispatch_sample_masters(&mut dispatcher);
        let mut issue = sample_issue_aggregate(3, "issue", 3.into(), Some(1001), None, None, 0);
        issue.tracker_id = TrackerId::new(3);
        for action in crate::test_support::fetch_issue_actions(issue) {
            dispatcher.dispatch(action);
        }
        while dispatcher.pending_action_count() > 0 {
            dispatcher.consume_action();
        }
        dispatcher
    }

    fn shared_loaded_dispatcher() -> Rc<RefCell<Dispatcher>> {
        Rc::new(RefCell::new(loaded_dispatcher()))
    }

    #[test]
    fn issue_status_observer_dispatches_update_status_when_selected() {
        let dispatcher = shared_loaded_dispatcher();
        let mut observer = issue_status_popup_observer(dispatcher.clone(), 3.into());

        observer(Some(2));

        assert_eq!(dispatcher.borrow().pending_action_count(), 1);
        dispatcher.borrow_mut().consume_action();
        assert_eq!(
            dispatcher.borrow().store().get_issue(3).0.status_id(),
            IssueStatusId::new(2)
        );
    }

    #[test]
    fn issue_status_observer_ignores_none() {
        let dispatcher = shared_loaded_dispatcher();
        let mut observer = issue_status_popup_observer(dispatcher.clone(), 3.into());

        observer(None);

        assert_eq!(dispatcher.borrow().pending_action_count(), 0);
    }

    #[test]
    fn tracker_observer_dispatches_update_tracker_when_selected() {
        let dispatcher = shared_loaded_dispatcher();
        let mut observer = tracker_popup_observer(dispatcher.clone(), 3.into());

        observer(Some(1));

        assert_eq!(dispatcher.borrow().pending_action_count(), 1);
        dispatcher.borrow_mut().consume_action();
        assert_eq!(
            dispatcher.borrow().store().get_issue(3).0.tracker_id(),
            TrackerId::new(1)
        );
    }

    #[test]
    fn tracker_observer_ignores_none() {
        let dispatcher = shared_loaded_dispatcher();
        let mut observer = tracker_popup_observer(dispatcher.clone(), 3.into());

        observer(None);

        assert_eq!(dispatcher.borrow().pending_action_count(), 0);
    }

    #[test]
    fn project_observer_dispatches_update_project_when_another_project_is_selected() {
        let dispatcher = shared_loaded_dispatcher();
        let mut observer = project_popup_observer(dispatcher.clone(), 3.into());

        observer(Some(2));

        assert_eq!(dispatcher.borrow().pending_action_count(), 1);
        dispatcher.borrow_mut().consume_action();
        assert_eq!(
            dispatcher.borrow().store().get_issue(3).0.project_id(),
            ProjectId::new(2)
        );
    }

    #[test]
    fn project_observer_ignores_none_and_the_current_project() {
        let dispatcher = shared_loaded_dispatcher();
        let mut observer = project_popup_observer(dispatcher.clone(), 3.into());

        observer(None);
        observer(Some(1));

        assert_eq!(dispatcher.borrow().pending_action_count(), 0);
    }

    #[test]
    fn priority_observer_dispatches_update_priority_when_selected() {
        let dispatcher = shared_loaded_dispatcher();
        let mut observer = priority_popup_observer(dispatcher.clone(), 3.into());

        observer(Some(2));

        assert_eq!(dispatcher.borrow().pending_action_count(), 1);
        dispatcher.borrow_mut().consume_action();
        assert_eq!(
            dispatcher.borrow().store().get_issue(3).0.priority_id(),
            PriorityId::new(2)
        );
    }

    #[test]
    fn priority_observer_ignores_none() {
        let dispatcher = shared_loaded_dispatcher();
        let mut observer = priority_popup_observer(dispatcher.clone(), 3.into());

        observer(None);

        assert_eq!(dispatcher.borrow().pending_action_count(), 0);
    }

    #[test]
    fn assigned_to_observer_dispatches_update_assigned_to_even_when_cleared() {
        let dispatcher = shared_loaded_dispatcher();
        let mut observer = assigned_to_popup_observer(dispatcher.clone(), 3.into());

        observer(None);

        assert_eq!(dispatcher.borrow().pending_action_count(), 1);
        dispatcher.borrow_mut().consume_action();
        assert_eq!(
            dispatcher.borrow().store().get_issue(3).0.assigned_to_id(),
            None
        );
    }

    #[test]
    fn target_version_observer_dispatches_update_target_version_even_when_cleared() {
        let dispatcher = shared_loaded_dispatcher();
        let mut observer = target_version_popup_observer(dispatcher.clone(), 3.into());

        observer(None);

        assert_eq!(dispatcher.borrow().pending_action_count(), 1);
        dispatcher.borrow_mut().consume_action();
        assert_eq!(
            dispatcher
                .borrow()
                .store()
                .get_issue(3)
                .0
                .target_version_id(),
            None
        );
    }

    #[test]
    fn done_ratio_observer_ignores_none() {
        let dispatcher = shared_loaded_dispatcher();
        let mut observer = done_ratio_popup_observer(dispatcher.clone(), 3.into());

        observer(None);

        assert_eq!(dispatcher.borrow().pending_action_count(), 0);
    }

    #[test]
    fn done_ratio_observer_dispatches_update_done_ratio_when_selected() {
        let dispatcher = shared_loaded_dispatcher();
        let mut observer = done_ratio_popup_observer(dispatcher.clone(), 3.into());

        observer(Some(40));

        assert_eq!(dispatcher.borrow().pending_action_count(), 1);
        dispatcher.borrow_mut().consume_action();
        assert_eq!(dispatcher.borrow().store().get_issue(3).0.done_ratio(), 40);
    }

    #[test]
    fn category_observer_dispatches_update_category_even_when_cleared() {
        let dispatcher = shared_loaded_dispatcher();
        let mut observer = category_popup_observer(dispatcher.clone(), 3.into());

        observer(None);

        assert_eq!(dispatcher.borrow().pending_action_count(), 1);
        dispatcher.borrow_mut().consume_action();
        assert_eq!(
            dispatcher.borrow().store().get_issue(3).0.category_id(),
            None
        );
    }

    #[test]
    fn estimated_hours_observer_dispatches_update_estimated_hours_even_when_cleared() {
        let dispatcher = shared_loaded_dispatcher();
        dispatcher
            .borrow_mut()
            .dispatch(IssueAction::UpdateEstimatedHours {
                id: 3.into(),
                estimated_hours: Some(1.5),
            });
        dispatcher.borrow_mut().consume_action();
        assert_eq!(
            current_estimated_hours(dispatcher.borrow().store(), 3.into()),
            Some(1.5)
        );
        let mut observer = estimated_hours_popup_observer(dispatcher.clone(), 3.into());

        observer(None);

        assert_eq!(dispatcher.borrow().pending_action_count(), 1);
        dispatcher.borrow_mut().consume_action();
        assert_eq!(
            current_estimated_hours(dispatcher.borrow().store(), 3.into()),
            None
        );
    }

    fn sample_date() -> DateTime<Local> {
        crate::test_support::local_datetime("2026-02-17T00:00:00+09:00")
    }

    #[test]
    fn current_start_date_reads_the_issue_start_date() {
        let mut dispatcher = loaded_dispatcher();
        dispatcher.dispatch(IssueAction::UpdateStartDate {
            id: 3.into(),
            start_date: Some(sample_date()),
        });
        dispatcher.consume_action();

        assert_eq!(
            current_start_date(dispatcher.store(), 3.into()),
            Some(sample_date())
        );
    }

    #[test]
    fn current_due_date_reads_the_issue_due_date() {
        let mut dispatcher = loaded_dispatcher();
        dispatcher.dispatch(IssueAction::UpdateDueDate {
            id: 3.into(),
            due_date: Some(sample_date()),
        });
        dispatcher.consume_action();

        assert_eq!(
            current_due_date(dispatcher.store(), 3.into()),
            Some(sample_date())
        );
    }

    #[test]
    fn start_date_observer_dispatches_update_start_date_when_selected() {
        let dispatcher = shared_loaded_dispatcher();
        let mut observer = start_date_popup_observer(dispatcher.clone(), 3.into());

        observer(sample_date());

        assert_eq!(dispatcher.borrow().pending_action_count(), 1);
        dispatcher.borrow_mut().consume_action();
        assert_eq!(
            dispatcher.borrow().store().get_issue(3).0.start_date(),
            Some(sample_date())
        );
    }

    #[test]
    fn due_date_observer_dispatches_update_due_date_when_selected() {
        let dispatcher = shared_loaded_dispatcher();
        let mut observer = due_date_popup_observer(dispatcher.clone(), 3.into());

        observer(sample_date());

        assert_eq!(dispatcher.borrow().pending_action_count(), 1);
        dispatcher.borrow_mut().consume_action();
        assert_eq!(
            dispatcher.borrow().store().get_issue(3).0.due_date(),
            Some(sample_date())
        );
    }
}
