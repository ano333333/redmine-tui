//! 属性の編集対象と、Storeから読んだ選択肢や現在値をpopupの要求にまとめる。

use std::cell::RefCell;
use std::rc::Rc;

use chrono::{DateTime, Local};

use crate::components::property_options::{
    build_assigned_to_options, build_category_options, build_done_ratio_options,
    build_issue_status_options, build_priority_options, build_project_options,
    build_target_version_options, build_tracker_options,
};
use crate::components::{IssueSelection, PopupObserver, PopupRequest, SelectionTarget};
use crate::i18n::tr;
use crate::stores::Dispatcher;
use crate::usecases::issue_popup_options::{
    current_due_date, current_estimated_hours, current_start_date, due_date_popup_observer,
    estimated_hours_popup_observer, start_date_popup_observer,
};
use crate::vos::IssueId;

use super::PropertyRow;

/// 編集を要求された行をpopupの要求に変える。詳細画面で編集できない行には`None`を返す。
pub fn popup_request(
    row: PropertyRow,
    issue_id: IssueId,
    dispatcher: &Rc<RefCell<Dispatcher>>,
) -> Option<PopupRequest> {
    let dispatcher_ref = dispatcher.borrow();
    let store = dispatcher_ref.store();
    let issue = || store.get_issue(issue_id).0;
    let select_box = |(items, focused_index), include_none, field| PopupRequest::SelectBox {
        items,
        focused_index: Some(focused_index),
        include_none,
        target: SelectionTarget::Issue {
            id: issue_id,
            field,
        },
    };
    let request = match row {
        PropertyRow::Status => select_box(
            build_issue_status_options(store, None),
            false,
            IssueSelection::IssueStatus,
        ),
        PropertyRow::Tracker => select_box(
            build_tracker_options(store, Some(issue().tracker_id())),
            false,
            IssueSelection::Tracker,
        ),
        // FIXME: 子Issueを持つ親Issueの優先度・開始日・期日・進捗率は子から計算され、Redmineは更新を
        // エラーなしで無視する。親Issueでも編集できるため、ローカルでは変更済みに見えてしまう。
        PropertyRow::Priority => select_box(
            build_priority_options(store, Some(issue().priority_id())),
            false,
            IssueSelection::Priority,
        ),
        PropertyRow::Project => select_box(
            build_project_options(store, issue_id),
            false,
            IssueSelection::Project,
        ),
        PropertyRow::AssignedTo => select_box(
            build_assigned_to_options(store, issue().assigned_to_id()),
            true,
            IssueSelection::AssignedTo,
        ),
        PropertyRow::TargetVersion => {
            let issue = issue();
            select_box(
                build_target_version_options(store, issue.project_id(), issue.target_version_id()),
                true,
                IssueSelection::TargetVersion,
            )
        }
        PropertyRow::DoneRatio => select_box(
            build_done_ratio_options(Some(issue().done_ratio())),
            false,
            IssueSelection::DoneRatio,
        ),
        PropertyRow::Category => {
            let issue = issue();
            select_box(
                build_category_options(store, issue.project_id(), issue.category_id()),
                true,
                IssueSelection::Category,
            )
        }
        PropertyRow::StartDate => PopupRequest::DatePicker {
            selected_date: current_start_date(store, issue_id),
            observer: always_accept(start_date_popup_observer(dispatcher.clone(), issue_id)),
        },
        PropertyRow::DueDate => PopupRequest::DatePicker {
            selected_date: current_due_date(store, issue_id),
            observer: always_accept(due_date_popup_observer(dispatcher.clone(), issue_id)),
        },
        PropertyRow::EstimatedHours => PopupRequest::NumberInput {
            title: tr!("property-estimated-hours"),
            value: current_estimated_hours(store, issue_id),
            observer: estimated_hours_popup_observer(dispatcher.clone(), issue_id),
        },
        PropertyRow::SpentHours => PopupRequest::SpentTimeInput,
        PropertyRow::Author | PropertyRow::CreatedOn | PropertyRow::UpdatedOn => return None,
    };
    Some(request)
}

fn always_accept(
    mut observer: Box<dyn FnMut(Option<DateTime<Local>>)>,
) -> PopupObserver<'static, DateTime<Local>> {
    Box::new(move |date| {
        observer(date);
        Ok(())
    })
}
