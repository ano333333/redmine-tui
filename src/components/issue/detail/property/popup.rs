//! 属性のpopupを開く要求に、Storeから読んだ選択肢と現在値、確定値をdispatchするobserverを付ける。

use std::cell::RefCell;
use std::rc::Rc;

use crate::components::PopupRequest;
use crate::components::property_options::{
    build_assigned_to_options, build_category_options, build_done_ratio_options,
    build_issue_status_options, build_priority_options, build_project_options,
    build_target_version_options, build_tracker_options,
};
use crate::i18n::tr;
use crate::stores::Dispatcher;
use crate::usecases::issue_popup_options::{
    assigned_to_popup_observer, category_popup_observer, current_due_date, current_estimated_hours,
    current_start_date, done_ratio_popup_observer, due_date_popup_observer,
    estimated_hours_popup_observer, issue_status_popup_observer, priority_popup_observer,
    project_popup_observer, start_date_popup_observer, target_version_popup_observer,
    tracker_popup_observer,
};
use crate::vos::IssueId;

use super::EventProcessResult;

fn select_box(
    (items, focused_index): (Vec<(u32, String)>, usize),
    include_none: bool,
    observer: Box<dyn FnMut(Option<u32>)>,
) -> PopupRequest {
    PopupRequest::SelectBox {
        items,
        focused_index,
        include_none,
        observer,
    }
}

/// `Open*Popup`をpopupの要求に変える。それ以外の結果には`None`を返す。
pub fn popup_request(
    result: &EventProcessResult,
    issue_id: IssueId,
    dispatcher: &Rc<RefCell<Dispatcher>>,
) -> Option<PopupRequest> {
    let dispatcher_ref = dispatcher.borrow();
    let store = dispatcher_ref.store();
    let issue = || store.get_issue(issue_id).0;
    let request = match result {
        EventProcessResult::OpenIssueStatusPopup => select_box(
            build_issue_status_options(store, None),
            false,
            issue_status_popup_observer(dispatcher.clone(), issue_id),
        ),
        EventProcessResult::OpenTrackerPopup => select_box(
            build_tracker_options(store, Some(issue().tracker_id())),
            false,
            tracker_popup_observer(dispatcher.clone(), issue_id),
        ),
        // FIXME: 子Issueを持つ親Issueの優先度・開始日・期日・進捗率は子から計算され、Redmineは更新を
        // エラーなしで無視する。親Issueでも編集できるため、ローカルでは変更済みに見えてしまう。
        EventProcessResult::OpenPriorityPopup => select_box(
            build_priority_options(store, Some(issue().priority_id())),
            false,
            priority_popup_observer(dispatcher.clone(), issue_id),
        ),
        EventProcessResult::OpenProjectPopup => select_box(
            build_project_options(store, issue_id),
            false,
            project_popup_observer(dispatcher.clone(), issue_id),
        ),
        EventProcessResult::OpenAssignedToPopup => select_box(
            build_assigned_to_options(store, issue().assigned_to_id()),
            true,
            assigned_to_popup_observer(dispatcher.clone(), issue_id),
        ),
        EventProcessResult::OpenTargetVersionPopup => {
            let issue = issue();
            select_box(
                build_target_version_options(store, issue.project_id(), issue.target_version_id()),
                true,
                target_version_popup_observer(dispatcher.clone(), issue_id),
            )
        }
        EventProcessResult::OpenDoneRatioPopup => select_box(
            build_done_ratio_options(Some(issue().done_ratio())),
            false,
            done_ratio_popup_observer(dispatcher.clone(), issue_id),
        ),
        EventProcessResult::OpenCategoryPopup => {
            let issue = issue();
            select_box(
                build_category_options(store, issue.project_id(), issue.category_id()),
                true,
                category_popup_observer(dispatcher.clone(), issue_id),
            )
        }
        EventProcessResult::OpenStartDatePopup => PopupRequest::DatePicker {
            selected_date: current_start_date(store, issue_id),
            observer: start_date_popup_observer(dispatcher.clone(), issue_id),
        },
        EventProcessResult::OpenDueDatePopup => PopupRequest::DatePicker {
            selected_date: current_due_date(store, issue_id),
            observer: due_date_popup_observer(dispatcher.clone(), issue_id),
        },
        EventProcessResult::OpenEstimatedHoursPopup => PopupRequest::NumberInput {
            title: tr!("property-estimated-hours"),
            value: current_estimated_hours(store, issue_id),
            observer: estimated_hours_popup_observer(dispatcher.clone(), issue_id),
        },
        EventProcessResult::OpenSpentTimeInputPopup => PopupRequest::SpentTimeInput,
        EventProcessResult::CursorLeavedFromAbove
        | EventProcessResult::CursorLeavedFromBelow
        | EventProcessResult::ComputedPropertyNotEditable { .. }
        | EventProcessResult::Handled => return None,
    };
    Some(request)
}
