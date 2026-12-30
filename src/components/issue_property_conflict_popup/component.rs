use std::collections::BTreeSet;

use ratatui::layout::{Position, Rect, Size};

use crate::components::issue::custom_field_display::{custom_field_name, format_custom_value};
use crate::components::{ComponentRequest, PopupResponse};
use crate::entities::IssueAggregate;
use crate::i18n::tr;
use crate::platform::input::InputEvent;
use crate::stores::Store;
use crate::usecases::UsecaseRequest;
use crate::vos::{CustomFieldId, EntityIdValue, IssueId, IssuePropertyDiff};
use crate::widgets::{VerticalScrollWidget, VerticalScrollWidgetState};

use super::focus_state::{EventProcessResult as RawEventProcessResult, FocusState, FocusTarget};
use super::widget::{
    IssuePropertyConflictFocus, IssuePropertyConflictPopupWidget, IssuePropertyConflictRow,
    IssuePropertyConflictWidget, IssuePropertyConflictWidgetState,
};

pub struct IssuePropertyConflictComponent {
    issue_id: IssueId,
    server_issue: IssueAggregate,
    diffs: Vec<IssuePropertyDiff>,
    selected_choices: Vec<IssuePropertyConflictFocus>,
    focus_state: FocusState,
    widget_state: IssuePropertyConflictWidgetState,
    vertical_scroll_state: VerticalScrollWidgetState,
}

impl IssuePropertyConflictComponent {
    /// `issue_id`のuploadで競合した、サーバーの現在値と競合解決対象の差分からComponentを作成する。
    ///
    /// 渡された差分は、サーバー現在値からローカル編集後値へ変更する候補として扱う。
    pub fn new(
        issue_id: IssueId,
        server_issue: IssueAggregate,
        diffs: Vec<IssuePropertyDiff>,
    ) -> Self {
        let selected_choices = vec![IssuePropertyConflictFocus::After; diffs.len()];
        Self {
            issue_id,
            server_issue,
            focus_state: FocusState::new(diffs.len()),
            widget_state: IssuePropertyConflictWidgetState::new(),
            vertical_scroll_state: VerticalScrollWidgetState::new(),
            diffs,
            selected_choices,
        }
    }

    /// 描画領域に合わせてMarkdownの値を描き直し、スクロール状態を更新する。
    pub fn update(&mut self, store: &Store, area: Rect) {
        let content_area = IssuePropertyConflictPopupWidget::content_area(area);
        self.widget_state
            .update(content_area.width, &self.widget_rows(store));
        let cursor = self.cursor_global_position(store, content_area.width);
        self.vertical_scroll_state
            .update(cursor, content_area.height);
    }

    pub fn issue_id(&self) -> IssueId {
        self.issue_id
    }

    /// キーイベントを処理し、取消しと続行ではuploadの再開か中止を要求してpopupを閉じる。
    pub fn process_event(&mut self, event: InputEvent) -> Option<PopupResponse> {
        self.focus_state
            .process_event(event)
            .map(|result| match result {
                RawEventProcessResult::Selected { row_index, choice } => {
                    if let Some(selected_choice) = self.selected_choices.get_mut(row_index) {
                        *selected_choice = choice;
                    }
                    PopupResponse::keep(ComponentRequest::Handled)
                }
                RawEventProcessResult::Canceled => PopupResponse::close(ComponentRequest::Usecase(
                    UsecaseRequest::CancelIssueUpload { id: self.issue_id },
                )),
                RawEventProcessResult::Continued => PopupResponse::close(
                    ComponentRequest::Usecase(UsecaseRequest::ContinueIssueUpload {
                        id: self.issue_id,
                        selected_local_diffs: self.resolved_diffs(),
                    }),
                ),
                RawEventProcessResult::Handled => PopupResponse::keep(ComponentRequest::Handled),
            })
    }

    /// 現在の状態を反映したWidgetを作成する。
    pub fn create_widget(&self, store: &Store, area: Rect) -> IssuePropertyConflictPopupWidget<'_> {
        let content_area = IssuePropertyConflictPopupWidget::content_area(area);
        let rows = self.widget_rows(store);
        let widget = IssuePropertyConflictWidget::new(&rows, &self.widget_state)
            .with_focused_button(self.focus_state.focused_button());
        let line_count = widget.line_count(content_area.width) as u16;
        let mut scroll_widget = VerticalScrollWidget::new(
            &self.vertical_scroll_state,
            Size::new(content_area.width, content_area.height),
        );
        scroll_widget.render_widget(widget, line_count);
        IssuePropertyConflictPopupWidget::new(scroll_widget)
    }

    /// スクロール適用後の画面上カーソル位置を返す。
    pub fn cursor_position(&self, store: &Store, area: Rect) -> Option<Position> {
        let content_area = IssuePropertyConflictPopupWidget::content_area(area);
        let cursor = self.cursor_global_position(store, content_area.width);
        let position = self
            .vertical_scroll_state
            .calc_cursor_area_position(cursor, content_area);
        if position.y >= content_area.y
            && position.y < content_area.y.saturating_add(content_area.height)
        {
            Some(position)
        } else {
            None
        }
    }

    fn widget_rows(&self, store: &Store) -> Vec<IssuePropertyConflictRow> {
        self.diffs
            .iter()
            .zip(self.selected_choices.iter().copied())
            .map(|(diff, choice)| row_from_diff(store, &self.server_issue, diff, choice))
            .collect()
    }

    fn resolved_diffs(&self) -> Vec<IssuePropertyDiff> {
        self.diffs
            .iter()
            .cloned()
            .zip(self.selected_choices.iter().copied())
            .filter_map(|(diff, choice)| match choice {
                IssuePropertyConflictFocus::After => Some(diff),
                IssuePropertyConflictFocus::Server => None,
            })
            .collect()
    }

    fn cursor_global_position(&self, store: &Store, width: u16) -> Position {
        let rows = self.widget_rows(store);
        let widget = IssuePropertyConflictWidget::new(&rows, &self.widget_state)
            .with_focused_button(self.focus_state.focused_button());
        match self.focus_state.target() {
            FocusTarget::Cell { row_index, column } => {
                widget.cursor_position_for_cell(row_index, column, width)
            }
            FocusTarget::Button(button) => widget.cursor_position_for_button(button, width),
        }
    }
}

fn row_from_diff(
    store: &Store,
    server_issue: &IssueAggregate,
    diff: &IssuePropertyDiff,
    focused_choice: IssuePropertyConflictFocus,
) -> IssuePropertyConflictRow {
    let value = diff_value_text(store, server_issue, diff);
    if matches!(diff, IssuePropertyDiff::Description(_)) {
        IssuePropertyConflictRow::new_markdown(
            property_name(store, diff),
            value.before,
            value.after,
            value.server,
            focused_choice,
        )
    } else {
        IssuePropertyConflictRow::new(
            property_name(store, diff),
            value.before,
            value.after,
            value.server,
            focused_choice,
        )
    }
}

struct DiffValueText {
    before: String,
    after: String,
    server: String,
}

fn diff_value_text(
    store: &Store,
    server_issue: &IssueAggregate,
    diff: &IssuePropertyDiff,
) -> DiffValueText {
    match diff {
        IssuePropertyDiff::ProjectId(diff) => id_diff_text(
            diff.before,
            diff.after,
            server_issue.issue.project_id,
            |id| store.get_project(id).map(|master| master.name.as_str()),
        ),
        IssuePropertyDiff::TrackerId(diff) => {
            id_diff_text(diff.before, diff.after, server_issue.tracker_id, |id| {
                store.get_tracker(id).map(|master| master.name.as_str())
            })
        }
        IssuePropertyDiff::StatusId(diff) => id_diff_text(
            diff.before,
            diff.after,
            server_issue.issue.status_id,
            |id| {
                store
                    .get_issue_status(id)
                    .map(|master| master.name.as_str())
            },
        ),
        IssuePropertyDiff::PriorityId(diff) => {
            id_diff_text(diff.before, diff.after, server_issue.priority_id, |id| {
                store.get_priority(id).map(|master| master.name.as_str())
            })
        }
        IssuePropertyDiff::AssignedToId(diff) => {
            option_id_diff_text(diff.before, diff.after, server_issue.assigned_to_id, |id| {
                store.get_user(id).map(|master| master.name.as_str())
            })
        }
        IssuePropertyDiff::TargetVersionId(diff) => option_id_diff_text(
            diff.before,
            diff.after,
            server_issue.target_version_id,
            |id| {
                store
                    .get_target_version(id)
                    .map(|master| master.name.as_str())
            },
        ),
        IssuePropertyDiff::StartDate(diff) => {
            option_diff_text(&diff.before, &diff.after, &server_issue.start_date)
        }
        IssuePropertyDiff::DueDate(diff) => {
            option_diff_text(&diff.before, &diff.after, &server_issue.due_date)
        }
        IssuePropertyDiff::DoneRatio(diff) => {
            diff_text(&diff.before, &diff.after, &server_issue.done_ratio)
        }
        IssuePropertyDiff::EstimatedHours(diff) => {
            option_diff_text(&diff.before, &diff.after, &server_issue.estimated_hours)
        }
        IssuePropertyDiff::CategoryId(diff) => {
            option_id_diff_text(diff.before, diff.after, server_issue.category_id, |id| {
                store.get_category(id).map(|master| master.name.as_str())
            })
        }
        IssuePropertyDiff::Description(diff) => {
            diff_text(&diff.before, &diff.after, &server_issue.issue.description)
        }
        IssuePropertyDiff::CustomField(diff) => diff_text(
            &custom_field_text(store, diff.id, &diff.before),
            &custom_field_text(store, diff.id, &diff.after),
            &custom_field_text(store, diff.id, &server_issue.custom_field_values(diff.id)),
        ),
    }
}

fn diff_text(
    before: &impl ToString,
    after: &impl ToString,
    server: &impl ToString,
) -> DiffValueText {
    let before = before.to_string();
    let after = after.to_string();
    DiffValueText {
        server: server.to_string(),
        before,
        after,
    }
}

fn id_diff_text<'a, Id: EntityIdValue>(
    before: Id,
    after: Id,
    server: Id,
    find_name: impl Fn(Id) -> Option<&'a str>,
) -> DiffValueText {
    option_id_diff_text(Some(before), Some(after), Some(server), find_name)
}

/// 名前で表示する。マスターにないIDは`#<id>`、IDが違うのに名前が同じ値は`#<id> <名前>`にして、
/// どの値を残すか見分けられるようにする。
fn option_id_diff_text<'a, Id: EntityIdValue>(
    before: Option<Id>,
    after: Option<Id>,
    server: Option<Id>,
    find_name: impl Fn(Id) -> Option<&'a str>,
) -> DiffValueText {
    let text = |id: Option<Id>| {
        let Some(id) = id else {
            return tr!("value-none");
        };
        let Some(name) = find_name(id) else {
            return format!("#{}", id.get());
        };
        let shares_name = [before, after, server]
            .into_iter()
            .flatten()
            .any(|other| other != id && find_name(other) == Some(name));
        if shares_name {
            // 長い名前は末尾が省略されるため、IDを先に置く。
            format!("#{} {name}", id.get())
        } else {
            name.to_string()
        }
    };
    DiffValueText {
        before: text(before),
        after: text(after),
        server: text(server),
    }
}

fn option_diff_text<T: ToString>(
    before: &Option<T>,
    after: &Option<T>,
    server: &Option<T>,
) -> DiffValueText {
    diff_text(
        &option_text(before),
        &option_text(after),
        &option_text(server),
    )
}

fn option_text<T: ToString>(value: &Option<T>) -> String {
    value
        .as_ref()
        .map(ToString::to_string)
        .unwrap_or_else(|| tr!("value-none"))
}

fn custom_field_text(store: &Store, id: CustomFieldId, values: &BTreeSet<String>) -> String {
    let values: Vec<String> = values.iter().cloned().collect();
    format_custom_value(store, id, &values).unwrap_or_else(|| tr!("value-none"))
}

fn property_name(store: &Store, diff: &IssuePropertyDiff) -> String {
    match diff {
        IssuePropertyDiff::ProjectId(_) => tr!("property-project"),
        IssuePropertyDiff::TrackerId(_) => tr!("property-tracker"),
        IssuePropertyDiff::StatusId(_) => tr!("property-status"),
        IssuePropertyDiff::PriorityId(_) => tr!("property-priority"),
        IssuePropertyDiff::AssignedToId(_) => tr!("property-assignee"),
        IssuePropertyDiff::TargetVersionId(_) => tr!("property-target-version"),
        IssuePropertyDiff::StartDate(_) => tr!("property-start-date"),
        IssuePropertyDiff::DueDate(_) => tr!("property-due-date"),
        IssuePropertyDiff::DoneRatio(_) => tr!("property-done-ratio"),
        IssuePropertyDiff::EstimatedHours(_) => tr!("property-estimated-hours"),
        IssuePropertyDiff::CategoryId(_) => tr!("property-category"),
        IssuePropertyDiff::Description(_) => tr!("property-description"),
        IssuePropertyDiff::CustomField(diff) => custom_field_name(store, diff.id),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::platform::input::{InputEvent, KeyCode, KeyEvent, KeyModifiers};
    use ratatui::buffer::Buffer;
    use ratatui::layout::{Position, Rect};
    use ratatui::widgets::Widget;

    use crate::entities::{CustomField, CustomFieldFormat, IssueCustomValue, IssueStatus, User};
    use crate::stores::Action;

    use crate::test_support::render_snapshot;
    use crate::test_support::{sample_issue_aggregate, sync_sample_masters};

    use crate::vos::IssuePropertyDiff;
    use crate::vos::issue_property_diff::{
        IssueAssignedToIdDiff, IssueCategoryIdDiff, IssueCustomFieldDiff, IssueDescriptionDiff,
        IssuePriorityIdDiff, IssueProjectIdDiff, IssueStatusIdDiff, IssueTargetVersionIdDiff,
        IssueTrackerIdDiff,
    };

    /// 枠の内側に、競合2行の表とボタンがスクロールせずに収まる大きさ。
    const AREA: Rect = Rect {
        x: 0,
        y: 0,
        width: 80,
        height: 12,
    };

    fn key_event(code: KeyCode) -> InputEvent {
        InputEvent::Key(KeyEvent::new(code, KeyModifiers::none()))
    }

    fn diffs() -> Vec<IssuePropertyDiff> {
        vec![
            IssuePropertyDiff::StatusId(IssueStatusIdDiff {
                before: 1.into(),
                after: 2.into(),
            }),
            IssuePropertyDiff::Description(IssueDescriptionDiff {
                before: "server body".to_string(),
                after: "# local body".to_string(),
            }),
        ]
    }

    fn store() -> Store {
        let mut store = Store::new();
        sync_sample_masters(&mut store);
        store
    }

    fn component(diffs: Vec<IssuePropertyDiff>) -> IssuePropertyConflictComponent {
        let mut server_issue =
            sample_issue_aggregate(1, "server subject", 1.into(), None, None, None, 0);
        server_issue.issue.description = "server body".to_string();
        IssuePropertyConflictComponent::new(IssueId::new(1), server_issue, diffs)
    }

    /// 編集前・編集後・サーバーの順に並べた表示。
    fn value_texts(server_issue: &IssueAggregate, diff: IssuePropertyDiff) -> [String; 3] {
        let value = diff_value_text(&store(), server_issue, &diff);
        [value.before, value.after, value.server]
    }

    #[test]
    fn required_id_properties_are_shown_by_name() {
        let mut server_issue = sample_issue_aggregate(1, "subject", 3.into(), None, None, None, 0);
        server_issue.priority_id = 3.into();
        server_issue.tracker_id = 3.into();
        server_issue.issue.project_id = 1.into();

        for (diff, expected) in [
            (
                IssuePropertyDiff::ProjectId(IssueProjectIdDiff {
                    before: 1.into(),
                    after: 2.into(),
                }),
                ["Sample Project", "Sample Project 2", "Sample Project"],
            ),
            (
                IssuePropertyDiff::TrackerId(IssueTrackerIdDiff {
                    before: 1.into(),
                    after: 2.into(),
                }),
                ["Bug", "Feature", "Support"],
            ),
            (
                IssuePropertyDiff::StatusId(IssueStatusIdDiff {
                    before: 1.into(),
                    after: 2.into(),
                }),
                ["新規(new)", "割り当て(assigned)", "進行中(accepted)"],
            ),
            (
                IssuePropertyDiff::PriorityId(IssuePriorityIdDiff {
                    before: 1.into(),
                    after: 2.into(),
                }),
                ["major", "minor", "critical"],
            ),
        ] {
            assert_eq!(value_texts(&server_issue, diff), expected);
        }
    }

    #[test]
    fn optional_id_properties_are_shown_by_name_or_as_none() {
        let mut server_issue =
            sample_issue_aggregate(1, "subject", 1.into(), Some(1002), None, None, 0);
        server_issue.target_version_id = Some(1.into());
        server_issue.category_id = Some(1.into());

        for (diff, expected) in [
            (
                IssuePropertyDiff::AssignedToId(IssueAssignedToIdDiff {
                    before: None,
                    after: Some(1001.into()),
                }),
                ["(none)", "user1", "user2"],
            ),
            (
                IssuePropertyDiff::TargetVersionId(IssueTargetVersionIdDiff {
                    before: Some(1.into()),
                    after: None,
                }),
                ["v1.2.3", "(none)", "v1.2.3"],
            ),
            (
                IssuePropertyDiff::CategoryId(IssueCategoryIdDiff {
                    before: Some(1.into()),
                    after: None,
                }),
                ["category1", "(none)", "category1"],
            ),
        ] {
            assert_eq!(value_texts(&server_issue, diff), expected);
        }
    }

    #[test]
    fn ids_missing_from_the_masters_are_shown_as_distinct_ids() {
        let server_issue =
            sample_issue_aggregate(1, "subject", 9.into(), Some(2002), None, None, 0);

        assert_eq!(
            value_texts(
                &server_issue,
                IssuePropertyDiff::StatusId(IssueStatusIdDiff {
                    before: 1.into(),
                    after: 8.into(),
                })
            ),
            ["新規(new)", "#8", "#9"]
        );
        assert_eq!(
            value_texts(
                &server_issue,
                IssuePropertyDiff::AssignedToId(IssueAssignedToIdDiff {
                    before: None,
                    after: Some(2001.into()),
                })
            ),
            ["(none)", "#2001", "#2002"]
        );
    }

    #[test]
    fn different_ids_with_the_same_name_are_shown_with_their_ids() {
        let mut store = Store::new();
        store.consume_action(Action::SyncUsers {
            users: [(1, "Taro"), (2, "Taro"), (3, "Hanako")]
                .map(|(id, name)| User {
                    id: id.into(),
                    name: name.to_string(),
                })
                .into(),
        });
        let server_issue = sample_issue_aggregate(1, "subject", 1.into(), Some(2), None, None, 0);

        let value = diff_value_text(
            &store,
            &server_issue,
            &IssuePropertyDiff::AssignedToId(IssueAssignedToIdDiff {
                before: Some(3.into()),
                after: Some(1.into()),
            }),
        );

        assert_eq!(value.before, "Hanako");
        assert_eq!(value.after, "#1 Taro");
        assert_eq!(value.server, "#2 Taro");
    }

    #[test]
    fn long_names_on_a_table_taller_than_the_popup_keep_the_cursor_on_the_focused_row() {
        let mut store = Store::new();
        store.consume_action(Action::SyncIssueStatuses {
            issue_statuses: (1..=11)
                .map(|id| IssueStatus {
                    id: id.into(),
                    name: format!("{id:02} with a long descriptive name"),
                    is_closed: false,
                })
                .collect(),
        });
        let diffs = (1..=10)
            .map(|id| {
                IssuePropertyDiff::StatusId(IssueStatusIdDiff {
                    before: 11.into(),
                    after: id.into(),
                })
            })
            .collect();
        let mut component = component(diffs);

        for expected in ["01", "02", "03", "04", "05", "06", "07", "08", "09", "10"] {
            component.update(&store, AREA);
            let mut buffer = Buffer::empty(AREA);
            component
                .create_widget(&store, AREA)
                .render(AREA, &mut buffer);
            let cursor = component
                .cursor_position(&store, AREA)
                .expect("cursor should be visible");
            let text = [cursor.x, cursor.x + 1].map(|x| buffer[(x, cursor.y)].symbol());
            assert_eq!(text.concat(), expected);
            component.process_event(key_event(KeyCode::Char('j')));
        }
    }

    /// フィールド名と、編集前・編集後・サーバーの順に並べた表示。
    fn custom_field_texts(server_value: IssueCustomValue, diff: IssuePropertyDiff) -> [String; 4] {
        let mut store = Store::new();
        store.consume_action(Action::SyncCustomFields {
            custom_fields: [
                (1, "Deadline", CustomFieldFormat::Date, false),
                (2, "Reviewers", CustomFieldFormat::User, true),
            ]
            .map(|(id, name, format, multiple)| CustomField {
                id: CustomFieldId::new(id),
                name: name.to_string(),
                format,
                multiple,
                is_required: false,
                possible_values: vec![],
            })
            .into(),
        });
        store.consume_action(Action::SyncUsers {
            users: [(5, "Alice"), (6, "Bob")]
                .map(|(id, name)| User {
                    id: id.into(),
                    name: name.to_string(),
                })
                .into(),
        });
        let mut server_issue = sample_issue_aggregate(1, "subject", 1.into(), None, None, None, 0);
        server_issue.custom_values = vec![server_value];
        let value = diff_value_text(&store, &server_issue, &diff);
        [
            property_name(&store, &diff),
            value.before,
            value.after,
            value.server,
        ]
    }

    fn custom_field_diff(id: u32, before: &[&str], after: &[&str]) -> IssuePropertyDiff {
        let values = |values: &[&str]| values.iter().map(|value| value.to_string()).collect();
        IssuePropertyDiff::CustomField(IssueCustomFieldDiff {
            id: CustomFieldId::new(id),
            before: values(before),
            after: values(after),
        })
    }

    #[test]
    fn custom_field_is_shown_by_name_with_formatted_values() {
        assert_eq!(
            custom_field_texts(
                IssueCustomValue::single(CustomFieldId::new(1), Some("2026-01-22".to_string())),
                custom_field_diff(1, &["2026-01-20"], &["2026-01-21"]),
            ),
            ["Deadline", "2026/01/20", "2026/01/21", "2026/01/22"]
        );
    }

    #[test]
    fn custom_field_joins_multiple_values_and_shows_none_for_no_values() {
        assert_eq!(
            custom_field_texts(
                IssueCustomValue::multiple(CustomFieldId::new(2), ["6".to_string()]),
                custom_field_diff(2, &[], &["5", "6"]),
            ),
            ["Reviewers", "(none)", "Alice, Bob", "Bob"]
        );
    }

    #[test]
    fn custom_field_without_a_definition_is_shown_by_id_with_raw_values() {
        assert_eq!(
            custom_field_texts(
                IssueCustomValue::single(CustomFieldId::new(9), None),
                custom_field_diff(9, &["2026-01-20"], &["2026-01-21"]),
            ),
            ["#9", "2026-01-20", "2026-01-21", "(none)"]
        );
    }

    #[test]
    fn description_is_shown_as_is() {
        let mut server_issue = sample_issue_aggregate(1, "subject", 1.into(), None, None, None, 0);
        server_issue.issue.description = "# server body".to_string();

        assert_eq!(
            value_texts(
                &server_issue,
                IssuePropertyDiff::Description(IssueDescriptionDiff {
                    before: "original body".to_string(),
                    after: "# local body".to_string(),
                })
            ),
            ["original body", "# local body", "# server body"]
        );
    }

    #[test]
    fn new_focuses_first_after_cell() {
        let store = store();
        let mut component = component(diffs());

        component.update(&store, AREA);

        assert_eq!(
            component.cursor_position(&store, AREA),
            Some(Position { x: 39, y: 4 })
        );
    }

    #[test]
    fn j_and_k_move_cursor_between_rows() {
        let store = store();
        let mut component = component(diffs());
        component.update(&store, AREA);

        assert!(matches!(
            component.process_event(key_event(KeyCode::Char('j'))),
            Some(PopupResponse {
                request: ComponentRequest::Handled,
                keep: true
            })
        ));
        component.update(&store, AREA);
        assert_eq!(
            component.cursor_position(&store, AREA),
            Some(Position { x: 39, y: 5 })
        );

        assert!(matches!(
            component.process_event(key_event(KeyCode::Char('k'))),
            Some(PopupResponse {
                request: ComponentRequest::Handled,
                keep: true
            })
        ));
        component.update(&store, AREA);
        assert_eq!(
            component.cursor_position(&store, AREA),
            Some(Position { x: 39, y: 4 })
        );
    }

    #[test]
    fn l_and_h_move_cursor_between_after_and_server_columns() {
        let store = store();
        let mut component = component(diffs());
        component.update(&store, AREA);

        assert!(matches!(
            component.process_event(key_event(KeyCode::Char('l'))),
            Some(PopupResponse {
                request: ComponentRequest::Handled,
                keep: true
            })
        ));
        component.update(&store, AREA);
        assert_eq!(
            component.cursor_position(&store, AREA),
            Some(Position { x: 60, y: 4 })
        );

        assert!(matches!(
            component.process_event(key_event(KeyCode::Char('h'))),
            Some(PopupResponse {
                request: ComponentRequest::Handled,
                keep: true
            })
        ));
        component.update(&store, AREA);
        assert_eq!(
            component.cursor_position(&store, AREA),
            Some(Position { x: 39, y: 4 })
        );
    }

    #[test]
    fn enter_on_cell_changes_resolved_diffs_returned_by_continue() {
        let mut component = component(diffs());

        component.process_event(key_event(KeyCode::Char('l')));
        let result = component.process_event(key_event(KeyCode::Enter));

        assert!(matches!(
            result,
            Some(PopupResponse {
                request: ComponentRequest::Handled,
                keep: true
            })
        ));
        component.process_event(key_event(KeyCode::Char('j')));
        component.process_event(key_event(KeyCode::Char('j')));

        let Some(PopupResponse {
            request:
                ComponentRequest::Usecase(UsecaseRequest::ContinueIssueUpload {
                    id,
                    selected_local_diffs: diffs,
                }),
            keep: false,
        }) = component.process_event(key_event(KeyCode::Enter))
        else {
            panic!("continue should return selected diffs");
        };
        assert_eq!(id, IssueId::new(1));
        assert_eq!(
            diffs,
            vec![IssuePropertyDiff::Description(IssueDescriptionDiff {
                before: "server body".to_string(),
                after: "# local body".to_string(),
            })]
        );
    }

    #[test]
    fn j_from_last_row_focuses_continue_button_and_h_moves_to_cancel() {
        let store = store();
        let mut component = component(diffs());
        component.update(&store, AREA);

        component.process_event(key_event(KeyCode::Char('j')));
        component.process_event(key_event(KeyCode::Char('j')));
        component.update(&store, AREA);
        assert_eq!(
            component.cursor_position(&store, AREA),
            Some(Position { x: 70, y: 8 })
        );

        component.process_event(key_event(KeyCode::Char('h')));
        component.update(&store, AREA);
        assert_eq!(
            component.cursor_position(&store, AREA),
            Some(Position { x: 55, y: 8 })
        );
    }

    #[test]
    fn q_and_enter_on_cancel_request_popup_close() {
        let mut component = component(diffs());

        assert!(matches!(
            component.process_event(key_event(KeyCode::Char('q'))),
            Some(PopupResponse { request: ComponentRequest::Usecase(UsecaseRequest::CancelIssueUpload { id }), keep: false }) if id == IssueId::new(1)
        ));

        component.process_event(key_event(KeyCode::Char('j')));
        component.process_event(key_event(KeyCode::Char('j')));
        component.process_event(key_event(KeyCode::Char('h')));
        assert!(matches!(
            component.process_event(key_event(KeyCode::Enter)),
            Some(PopupResponse { request: ComponentRequest::Usecase(UsecaseRequest::CancelIssueUpload { id }), keep: false }) if id == IssueId::new(1)
        ));
    }

    #[test]
    fn enter_on_continue_returns_selected_after_diffs_and_omits_server_choices() {
        let mut component = component(diffs());

        component.process_event(key_event(KeyCode::Char('l')));
        component.process_event(key_event(KeyCode::Enter));
        component.process_event(key_event(KeyCode::Char('j')));
        component.process_event(key_event(KeyCode::Char('j')));
        let result = component.process_event(key_event(KeyCode::Enter));

        let Some(PopupResponse {
            request:
                ComponentRequest::Usecase(UsecaseRequest::ContinueIssueUpload {
                    id,
                    selected_local_diffs: diffs,
                }),
            keep: false,
        }) = result
        else {
            panic!("continue should return selected diffs");
        };
        assert_eq!(id, IssueId::new(1));
        assert_eq!(
            diffs,
            vec![IssuePropertyDiff::Description(IssueDescriptionDiff {
                before: "server body".to_string(),
                after: "# local body".to_string(),
            })]
        );
    }

    #[test]
    fn update_keeps_cursor_visible_when_cursor_moves_outside_visible_area() {
        let store = store();
        let many_rows = (0..10)
            .map(|index| {
                IssuePropertyDiff::StatusId(IssueStatusIdDiff {
                    before: (index + 1).into(),
                    after: (index + 2).into(),
                })
            })
            .collect();
        let mut component = component(many_rows);

        component.update(&store, AREA);
        for _ in 0..8 {
            component.process_event(key_event(KeyCode::Char('j')));
            component.update(&store, AREA);
        }

        let cursor = component
            .cursor_position(&store, AREA)
            .expect("cursor should be visible after scroll update");
        assert!(cursor.y < AREA.y + AREA.height);
    }

    #[test]
    fn snapshot_create_widget_renders_vertical_scroll_widget_with_button_focus() {
        let store = store();
        let mut component = component(diffs());
        component.process_event(key_event(KeyCode::Char('j')));
        component.process_event(key_event(KeyCode::Char('j')));
        component.update(&store, AREA);

        render_snapshot(
            "issue_property_conflict_component_vertical_scroll_widget_continue_focus",
            AREA.width,
            AREA.height,
            component.create_widget(&store, AREA),
        );
    }
}
