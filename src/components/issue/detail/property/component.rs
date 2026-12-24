use std::borrow::Cow;
use std::cell::RefCell;
use std::rc::Rc;

use super::super::field_grid::focus_state::FocusEvent;
use super::super::field_grid::widget::is_two_column;
use super::focus_state::{ComputedProperty, EventProcessResult, FocusState};
use super::row::{DETAIL_ROWS, PropertyRow};
use super::widget::{PropertyValue, PropertyWidget};
use ratatui::layout::Position;

use crate::entities::{IssueStatus, IssueView};
use crate::i18n::tr;
use crate::platform::input::InputEvent;
use crate::stores::{Dispatcher, Store};
use crate::vos::IssueId;

impl ComputedProperty {
    pub fn label(self) -> String {
        tr!(match self {
            Self::Priority => "property-priority",
            Self::StartDate => "property-start-date",
            Self::DueDate => "property-due-date",
            Self::DoneRatio => "property-done-ratio",
        })
    }
}

pub struct PropertyComponent {
    id: IssueId,
    focus_state: FocusState,
}

impl PropertyComponent {
    pub fn new(id: impl Into<IssueId>) -> Self {
        Self {
            id: id.into(),
            focus_state: FocusState::new(DETAIL_ROWS),
        }
    }

    /// 子Issueから計算される属性の編集要求は、`ComputedPropertyNotEditable`に置き換える。
    pub fn process_event(
        &mut self,
        event: InputEvent,
        dispatcher: Rc<RefCell<Dispatcher>>,
    ) -> Option<EventProcessResult> {
        let result = self.focus_state.process_event(event)?;
        let blocked_property = {
            let dispatcher_ref = dispatcher.borrow();
            let store = dispatcher_ref.store();
            match result {
                EventProcessResult::EditRequested(PropertyRow::Priority)
                    if !store.is_issue_priority_editable(self.id) =>
                {
                    Some(ComputedProperty::Priority)
                }
                EventProcessResult::EditRequested(PropertyRow::StartDate)
                    if !store.are_issue_dates_editable(self.id) =>
                {
                    Some(ComputedProperty::StartDate)
                }
                EventProcessResult::EditRequested(PropertyRow::DueDate)
                    if !store.are_issue_dates_editable(self.id) =>
                {
                    Some(ComputedProperty::DueDate)
                }
                EventProcessResult::EditRequested(PropertyRow::DoneRatio)
                    if !store.is_issue_done_ratio_editable(self.id) =>
                {
                    Some(ComputedProperty::DoneRatio)
                }
                _ => None,
            }
        };
        match blocked_property {
            Some(property) => Some(EventProcessResult::ComputedPropertyNotEditable { property }),
            None => Some(result),
        }
    }

    pub fn focus_event(&mut self, event: FocusEvent) {
        self.focus_state.focus_event(event);
    }

    pub fn update(&mut self, width: u16) {
        self.focus_state.update(is_two_column(width));
    }

    pub fn line_count(&self, store: &Store, width: u16) -> u16 {
        let (issue, _) = store.get_issue(self.id);
        let paragraph = create_property_widget(
            issue,
            store,
            store.get_issue_status(issue.status_id()),
            None,
        );
        paragraph.line_count(width) as u16
    }

    pub fn create_widget<'a>(&self, store: &'a Store) -> PropertyWidget<'a> {
        let (issue, _) = store.get_issue(self.id);
        create_property_widget(
            issue,
            store,
            store.get_issue_status(issue.status_id()),
            self.focus_state.focused_index(),
        )
    }

    pub fn get_cursor_position(&self, width: u16) -> Position {
        self.focus_state.get_cursor_position(width)
    }
}

fn unknown<'a>() -> Cow<'a, str> {
    tr!("value-unknown").into()
}

fn create_property_widget<'a>(
    issue: IssueView<'a>,
    store: &'a Store,
    issue_status: Option<&'a IssueStatus>,
    focused_index: Option<usize>,
) -> PropertyWidget<'a> {
    let author = store
        .get_user(issue.author_id())
        .map_or_else(unknown, |user| user.name.as_str().into());
    let assigned_to = issue
        .assigned_to_id()
        .and_then(|user_id| store.get_user(user_id))
        .map(|user| user.name.as_str());
    let priority = store
        .get_priority(issue.priority_id())
        .map_or_else(unknown, |priority| priority.name.as_str().into());
    let project = store
        .get_project(issue.project_id())
        .map_or_else(unknown, |project| project.name.as_str().into());
    let tracker = store
        .get_tracker(issue.tracker_id())
        .map_or_else(unknown, |tracker| tracker.name.as_str().into());
    let target_version = issue
        .target_version_id()
        .and_then(|target_version_id| store.get_target_version(target_version_id))
        .map(|target_version| target_version.name.as_str());
    let category = match issue.category_id() {
        Some(category_id) => store
            .get_category(category_id)
            .map_or_else(unknown, |category| category.name.as_str().into()),
        None => "-".into(),
    };
    let rows = vec![
        (PropertyRow::Author, PropertyValue::Text(Some(author))),
        (
            PropertyRow::CreatedOn,
            PropertyValue::Date(Some(issue.created_on())),
        ),
        (
            PropertyRow::UpdatedOn,
            PropertyValue::Date(Some(issue.updated_on())),
        ),
        (
            PropertyRow::Status,
            PropertyValue::Text(Some(
                issue_status.map_or_else(unknown, |issue_status| issue_status.name.as_str().into()),
            )),
        ),
        (PropertyRow::Tracker, PropertyValue::Text(Some(tracker))),
        (PropertyRow::Priority, PropertyValue::Text(Some(priority))),
        (PropertyRow::Project, PropertyValue::Text(Some(project))),
        (
            PropertyRow::AssignedTo,
            PropertyValue::Text(assigned_to.map(Into::into)),
        ),
        (
            PropertyRow::TargetVersion,
            PropertyValue::Text(target_version.map(Into::into)),
        ),
        (
            PropertyRow::StartDate,
            PropertyValue::Date(issue.start_date()),
        ),
        (PropertyRow::DueDate, PropertyValue::Date(issue.due_date())),
        (
            PropertyRow::DoneRatio,
            PropertyValue::Ratio(issue.done_ratio()),
        ),
        (
            PropertyRow::EstimatedHours,
            PropertyValue::Hours(issue.estimated_hours()),
        ),
        (
            PropertyRow::SpentHours,
            PropertyValue::Hours(issue.total_spent_hours()),
        ),
        (PropertyRow::Category, PropertyValue::Text(Some(category))),
    ];
    PropertyWidget::new(rows, focused_index)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::issue::detail::field_grid;
    use crate::platform::input::{InputEvent, KeyCode, KeyEvent, KeyModifiers};
    use crate::stores::Action;
    use crate::test_support::{dispatch_sample_masters, render_snapshot, sync_sample_masters};
    use crate::widgets::gutter::GUTTER_WIDTH;
    use ratatui::layout::Position;

    /// 値列の開始桁。WIDTH(=40)は2カラムに畳まない幅なので、常に左カラム。
    /// 縦線の字下げ分を含む。
    const VALUE_X: u16 = GUTTER_WIDTH + field_grid::widget::VALUE_X;

    const ISSUE_ID: u32 = 1;
    const WIDTH: u16 = 40;
    /// プロパティの項目数。
    const FIELD_COUNT: u16 = 15;
    /// WIDTH(=40)は2カラムに畳まない幅。15項目 + 縦線を引かない末尾の余白1行。
    const PROPERTY_LINE_COUNT: u16 = FIELD_COUNT + 1;
    const TARGET_VERSION_LINE: u16 = 8;
    const START_DATE_LINE: u16 = 9;
    const DUE_DATE_LINE: u16 = 10;
    const DONE_RATIO_LINE: u16 = 11;
    const TOTAL_SPENT_HOURS_LINE: u16 = 13;
    const CATEGORY_LINE: u16 = 14;
    /// フォーカス可能な最後の項目インデックス(末尾の余白行は含まない)。
    const FOCUSABLE_LAST_LINE: u16 = FIELD_COUNT - 1;

    fn key_event(code: KeyCode) -> InputEvent {
        InputEvent::Key(KeyEvent::new(code, KeyModifiers::none()))
    }

    fn store_with_property_issue() -> Store {
        let mut store = Store::new();
        sync_sample_masters(&mut store);
        crate::test_support::load_issue(&mut store, crate::test_support::sample_open_child_issue());
        store
    }

    fn dispatcher_with_issue(actions: [Action; 2]) -> Rc<RefCell<Dispatcher>> {
        let dispatcher = Rc::new(RefCell::new(Dispatcher::new()));
        {
            let mut dispatcher_ref = dispatcher.borrow_mut();
            dispatch_sample_masters(&mut dispatcher_ref);
            for action in actions {
                dispatcher_ref.dispatch(action);
            }
            consume_all(&mut dispatcher_ref);
        }
        dispatcher
    }

    fn consume_all(dispatcher: &mut Dispatcher) {
        while dispatcher.pending_action_count() > 0 {
            dispatcher.consume_action();
        }
    }

    fn dispatcher_with_property_issue() -> Rc<RefCell<Dispatcher>> {
        dispatcher_with_issue(crate::test_support::fetch_issue_actions(
            crate::test_support::sample_open_child_issue(),
        ))
    }

    /// Issue 3を子Issue 1・2とともに取得済みにする。
    fn dispatcher_with_parent_issue() -> Rc<RefCell<Dispatcher>> {
        dispatcher_with_issue(crate::test_support::fetch_sample_parent_issue_actions(
            vec![],
        ))
    }

    const PRIORITY_LINE: u16 = 5;

    fn store_with_missing_issue_status() -> Store {
        let mut store = store_with_property_issue();
        store.consume_action(Action::SyncIssueStatuses {
            issue_statuses: vec![],
        });
        store
    }

    fn assert_layout_contract(component: &PropertyComponent, store: &Store, cursor: Position) {
        assert_eq!(component.line_count(store, WIDTH), PROPERTY_LINE_COUNT);
        assert_eq!(component.get_cursor_position(WIDTH), cursor);
    }

    // FIXME: author / priority / project / tracker / category の欠損も検証する際は、
    // master data lookup の重複したセットアップを避けるため、このテストへ統合する。
    #[test]
    fn missing_status_is_rendered_without_panicking() {
        let store = store_with_missing_issue_status();
        let component = PropertyComponent::new(ISSUE_ID);

        assert_eq!(component.line_count(&store, WIDTH), PROPERTY_LINE_COUNT);
        render_snapshot(
            "property_component_missing_status",
            WIDTH,
            component.line_count(&store, WIDTH),
            component.create_widget(&store),
        );
    }

    #[test]
    fn focus_event_from_above_is_reflected_in_widget_and_cursor() {
        let store = store_with_property_issue();
        let mut component = PropertyComponent::new(ISSUE_ID);

        component.focus_event(FocusEvent::CursorEnteredFromAbove);

        assert_layout_contract(&component, &store, Position::new(VALUE_X, 0));
        render_snapshot(
            "property_component_focus_from_above",
            WIDTH,
            component.line_count(&store, WIDTH),
            component.create_widget(&store),
        );
    }

    #[test]
    fn focus_event_from_below_preserves_current_focusable_line_count() {
        let store = store_with_property_issue();
        let mut component = PropertyComponent::new(ISSUE_ID);

        component.focus_event(FocusEvent::CursorEnteredFromBelow);

        assert_layout_contract(
            &component,
            &store,
            Position::new(VALUE_X, FOCUSABLE_LAST_LINE),
        );
        render_snapshot(
            "property_component_focus_from_below",
            WIDTH,
            component.line_count(&store, WIDTH),
            component.create_widget(&store),
        );
    }

    #[test]
    fn process_event_j_updates_widget_focus_and_cursor() {
        let dispatcher = dispatcher_with_property_issue();
        let mut component = PropertyComponent::new(ISSUE_ID);
        component.focus_event(FocusEvent::CursorEnteredFromAbove);

        let result = component.process_event(key_event(KeyCode::Char('j')), dispatcher.clone());

        assert!(matches!(result, Some(EventProcessResult::Handled)));
        assert_layout_contract(
            &component,
            dispatcher.borrow().store(),
            Position::new(VALUE_X, 1),
        );
        render_snapshot(
            "property_component_process_j",
            WIDTH,
            component.line_count(dispatcher.borrow().store(), WIDTH),
            component.create_widget(dispatcher.borrow().store()),
        );
    }

    #[test]
    fn process_event_e_returns_status_edit_request_without_changing_widget_focus() {
        let dispatcher = dispatcher_with_property_issue();
        let mut component = PropertyComponent::new(ISSUE_ID);
        component.focus_event(FocusEvent::CursorEnteredFromAbove);
        for _ in 0..3 {
            component.process_event(key_event(KeyCode::Char('j')), dispatcher.clone());
        }

        let result = component.process_event(key_event(KeyCode::Char('e')), dispatcher.clone());

        assert!(matches!(
            result,
            Some(EventProcessResult::EditRequested(PropertyRow::Status))
        ));
        assert_layout_contract(
            &component,
            dispatcher.borrow().store(),
            Position::new(VALUE_X, 3),
        );
        render_snapshot(
            "property_component_process_e_on_status",
            WIDTH,
            component.line_count(dispatcher.borrow().store(), WIDTH),
            component.create_widget(dispatcher.borrow().store()),
        );
    }

    #[test]
    fn process_event_e_returns_assigned_to_edit_request_without_changing_widget_focus() {
        let dispatcher = dispatcher_with_property_issue();
        let mut component = PropertyComponent::new(ISSUE_ID);
        component.focus_event(FocusEvent::CursorEnteredFromAbove);
        for _ in 0..7 {
            component.process_event(key_event(KeyCode::Char('j')), dispatcher.clone());
        }

        let result = component.process_event(key_event(KeyCode::Char('e')), dispatcher.clone());

        assert!(matches!(
            result,
            Some(EventProcessResult::EditRequested(PropertyRow::AssignedTo))
        ));
        assert_layout_contract(
            &component,
            dispatcher.borrow().store(),
            Position::new(VALUE_X, 7),
        );
    }

    #[test]
    fn process_event_e_returns_target_version_edit_request_without_changing_widget_focus() {
        let dispatcher = dispatcher_with_property_issue();
        let mut component = PropertyComponent::new(ISSUE_ID);
        component.focus_event(FocusEvent::CursorEnteredFromAbove);
        for _ in 0..TARGET_VERSION_LINE {
            component.process_event(key_event(KeyCode::Char('j')), dispatcher.clone());
        }

        let result = component.process_event(key_event(KeyCode::Char('e')), dispatcher.clone());

        assert!(matches!(
            result,
            Some(EventProcessResult::EditRequested(
                PropertyRow::TargetVersion
            ))
        ));
        assert_layout_contract(
            &component,
            dispatcher.borrow().store(),
            Position::new(VALUE_X, TARGET_VERSION_LINE),
        );
    }

    #[test]
    fn process_event_e_returns_done_ratio_edit_request_without_changing_widget_focus() {
        let dispatcher = dispatcher_with_property_issue();
        let mut component = PropertyComponent::new(ISSUE_ID);
        component.focus_event(FocusEvent::CursorEnteredFromAbove);
        for _ in 0..DONE_RATIO_LINE {
            component.process_event(key_event(KeyCode::Char('j')), dispatcher.clone());
        }

        let result = component.process_event(key_event(KeyCode::Char('e')), dispatcher.clone());

        assert!(matches!(
            result,
            Some(EventProcessResult::EditRequested(PropertyRow::DoneRatio))
        ));
        assert_layout_contract(
            &component,
            dispatcher.borrow().store(),
            Position::new(VALUE_X, DONE_RATIO_LINE),
        );
    }

    #[test]
    fn process_event_e_returns_start_date_edit_request_without_changing_widget_focus() {
        let dispatcher = dispatcher_with_property_issue();
        let mut component = PropertyComponent::new(ISSUE_ID);
        component.focus_event(FocusEvent::CursorEnteredFromAbove);
        for _ in 0..START_DATE_LINE {
            component.process_event(key_event(KeyCode::Char('j')), dispatcher.clone());
        }

        let result = component.process_event(key_event(KeyCode::Char('e')), dispatcher.clone());

        assert!(matches!(
            result,
            Some(EventProcessResult::EditRequested(PropertyRow::StartDate))
        ));
        assert_layout_contract(
            &component,
            dispatcher.borrow().store(),
            Position::new(VALUE_X, START_DATE_LINE),
        );
    }

    #[test]
    fn process_event_e_returns_due_date_edit_request_without_changing_widget_focus() {
        let dispatcher = dispatcher_with_property_issue();
        let mut component = PropertyComponent::new(ISSUE_ID);
        component.focus_event(FocusEvent::CursorEnteredFromAbove);
        for _ in 0..DUE_DATE_LINE {
            component.process_event(key_event(KeyCode::Char('j')), dispatcher.clone());
        }

        let result = component.process_event(key_event(KeyCode::Char('e')), dispatcher.clone());

        assert!(matches!(
            result,
            Some(EventProcessResult::EditRequested(PropertyRow::DueDate))
        ));
        assert_layout_contract(
            &component,
            dispatcher.borrow().store(),
            Position::new(VALUE_X, DUE_DATE_LINE),
        );
    }

    #[test]
    fn process_event_e_returns_spent_time_edit_request_without_changing_widget_focus() {
        let dispatcher = dispatcher_with_property_issue();
        let mut component = PropertyComponent::new(ISSUE_ID);
        component.focus_event(FocusEvent::CursorEnteredFromBelow);
        component.process_event(key_event(KeyCode::Char('k')), dispatcher.clone());

        let result = component.process_event(key_event(KeyCode::Char('e')), dispatcher.clone());

        assert!(matches!(
            result,
            Some(EventProcessResult::EditRequested(PropertyRow::SpentHours))
        ));
        assert_layout_contract(
            &component,
            dispatcher.borrow().store(),
            Position::new(VALUE_X, TOTAL_SPENT_HOURS_LINE),
        );
        render_snapshot(
            "property_component_process_e_on_spent_time",
            WIDTH,
            component.line_count(dispatcher.borrow().store(), WIDTH),
            component.create_widget(dispatcher.borrow().store()),
        );
    }

    #[test]
    fn process_event_e_returns_category_edit_request_without_changing_widget_focus() {
        let dispatcher = dispatcher_with_property_issue();
        let mut component = PropertyComponent::new(ISSUE_ID);
        component.focus_event(FocusEvent::CursorEnteredFromBelow);

        let result = component.process_event(key_event(KeyCode::Char('e')), dispatcher.clone());

        assert!(matches!(
            result,
            Some(EventProcessResult::EditRequested(PropertyRow::Category))
        ));
        assert_layout_contract(
            &component,
            dispatcher.borrow().store(),
            Position::new(VALUE_X, CATEGORY_LINE),
        );
    }

    /// `id`のIssueのプロパティ先頭行から`line`行下へフォーカスを移し、`e`を押す。
    fn press_e_on_line(
        dispatcher: Rc<RefCell<Dispatcher>>,
        id: u32,
        line: u16,
    ) -> Option<EventProcessResult> {
        let mut component = PropertyComponent::new(id);
        component.focus_event(FocusEvent::CursorEnteredFromAbove);
        for _ in 0..line {
            component.process_event(key_event(KeyCode::Char('j')), dispatcher.clone());
        }
        component.process_event(key_event(KeyCode::Char('e')), dispatcher)
    }

    #[test]
    fn process_event_e_on_derived_property_of_issue_with_children_returns_not_editable() {
        for (line, expected) in [
            (PRIORITY_LINE, ComputedProperty::Priority),
            (START_DATE_LINE, ComputedProperty::StartDate),
            (DUE_DATE_LINE, ComputedProperty::DueDate),
            (DONE_RATIO_LINE, ComputedProperty::DoneRatio),
        ] {
            let dispatcher = dispatcher_with_parent_issue();

            let result = press_e_on_line(dispatcher.clone(), 3, line);

            assert!(matches!(
                result,
                Some(EventProcessResult::ComputedPropertyNotEditable { property })
                    if property == expected
            ));
            assert_eq!(dispatcher.borrow().pending_action_count(), 0);
        }
    }

    #[test]
    fn process_event_e_on_priority_of_issue_without_children_requests_edit() {
        let dispatcher = dispatcher_with_property_issue();

        let result = press_e_on_line(dispatcher.clone(), ISSUE_ID, PRIORITY_LINE);

        assert!(matches!(
            result,
            Some(EventProcessResult::EditRequested(PropertyRow::Priority))
        ));
        assert_eq!(dispatcher.borrow().pending_action_count(), 0);
    }

    #[test]
    fn process_event_e_on_category_of_issue_with_children_requests_edit() {
        let dispatcher = dispatcher_with_parent_issue();

        let result = press_e_on_line(dispatcher.clone(), 3, CATEGORY_LINE);

        assert!(matches!(
            result,
            Some(EventProcessResult::EditRequested(PropertyRow::Category))
        ));
        assert_eq!(dispatcher.borrow().pending_action_count(), 0);
    }
}
