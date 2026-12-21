use std::cell::RefCell;
use std::rc::Rc;

use chrono::{DateTime, Local};

use crate::stores::{Dispatcher, IssueAction, Store};
use crate::vos::IssueId;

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
) -> Box<dyn FnMut(Option<DateTime<Local>>)> {
    Box::new(move |date| {
        dispatcher
            .borrow_mut()
            .dispatch(IssueAction::UpdateStartDate {
                id: issue_id,
                start_date: date,
            });
    })
}

/// DueDatePopupの選択結果からUpdateDueDateをdispatchするobserverを組み立てる。
pub fn due_date_popup_observer(
    dispatcher: Rc<RefCell<Dispatcher>>,
    issue_id: IssueId,
) -> Box<dyn FnMut(Option<DateTime<Local>>)> {
    Box::new(move |date| {
        dispatcher
            .borrow_mut()
            .dispatch(IssueAction::UpdateDueDate {
                id: issue_id,
                due_date: date,
            });
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::test_support::{dispatch_loaded_issue, sample_issue_aggregate};

    fn loaded_dispatcher() -> Dispatcher {
        let mut dispatcher = Dispatcher::new();
        dispatch_loaded_issue(
            &mut dispatcher,
            sample_issue_aggregate(3, "issue", 3.into(), Some(1001), None, None, 0),
        );
        dispatcher
    }

    fn shared_loaded_dispatcher() -> Rc<RefCell<Dispatcher>> {
        Rc::new(RefCell::new(loaded_dispatcher()))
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

        observer(Some(sample_date()));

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

        observer(Some(sample_date()));

        assert_eq!(dispatcher.borrow().pending_action_count(), 1);
        dispatcher.borrow_mut().consume_action();
        assert_eq!(
            dispatcher.borrow().store().get_issue(3).0.due_date(),
            Some(sample_date())
        );
    }

    #[test]
    fn start_date_observer_dispatches_update_start_date_when_cleared() {
        let dispatcher = shared_loaded_dispatcher();
        dispatcher
            .borrow_mut()
            .dispatch(IssueAction::UpdateStartDate {
                id: 3.into(),
                start_date: Some(sample_date()),
            });
        dispatcher.borrow_mut().consume_action();
        let mut observer = start_date_popup_observer(dispatcher.clone(), 3.into());

        observer(None);

        assert_eq!(dispatcher.borrow().pending_action_count(), 1);
        dispatcher.borrow_mut().consume_action();
        assert_eq!(
            dispatcher.borrow().store().get_issue(3).0.start_date(),
            None
        );
    }

    #[test]
    fn due_date_observer_dispatches_update_due_date_when_cleared() {
        let dispatcher = shared_loaded_dispatcher();
        dispatcher
            .borrow_mut()
            .dispatch(IssueAction::UpdateDueDate {
                id: 3.into(),
                due_date: Some(sample_date()),
            });
        dispatcher.borrow_mut().consume_action();
        let mut observer = due_date_popup_observer(dispatcher.clone(), 3.into());

        observer(None);

        assert_eq!(dispatcher.borrow().pending_action_count(), 1);
        dispatcher.borrow_mut().consume_action();
        assert_eq!(dispatcher.borrow().store().get_issue(3).0.due_date(), None);
    }
}
