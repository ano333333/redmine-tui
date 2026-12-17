use std::cell::RefCell;
use std::rc::Rc;

use chrono::{DateTime, Local};
use ratatui::Frame;
use ratatui::layout::{Position, Rect};
use ratatui::widgets::Widget;

use crate::components::DraftSelection;
use crate::components::property_options::{
    build_assigned_to_options, build_category_options, build_done_ratio_options,
    build_issue_status_options, build_priority_options, build_target_version_options,
    build_tracker_options,
};
use crate::i18n::tr;
use crate::platform::input::{InputEvent, KeyCode};
use crate::stores::Store;
use crate::usecases::{IssueCreationId, NewIssueDraft};
use crate::vos::{
    CategoryId, IssueId, IssueStatusId, PriorityId, ProjectId, TargetVersionId, TrackerId, UserId,
};
use crate::widgets::VerticalScrollWidgetState;

use super::NewIssueWidget;

/// 下書きで編集できる項目。表示順に並べる。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DraftField {
    Subject,
    Description,
    Tracker,
    Status,
    Priority,
    AssignedTo,
    TargetVersion,
    StartDate,
    DueDate,
    DoneRatio,
    EstimatedHours,
    Category,
}

const FIELDS: [DraftField; 12] = [
    DraftField::Subject,
    DraftField::Description,
    DraftField::Tracker,
    DraftField::Status,
    DraftField::Priority,
    DraftField::AssignedTo,
    DraftField::TargetVersion,
    DraftField::StartDate,
    DraftField::DueDate,
    DraftField::DoneRatio,
    DraftField::EstimatedHours,
    DraftField::Category,
];

#[derive(Debug, PartialEq, Eq)]
pub enum EventProcessResult {
    EditFieldRequested {
        field: DraftField,
    },
    AddAttachmentRequested,
    /// 題名のある下書きの作成を要求する。要求したComponentは作成中になる。
    SubmitRequested,
    SubjectRequired,
    OpenIssueSelectPopup,
    Handled,
}

/// 選んだ日付を下書きへ書き戻すobserver。
pub type DateObserver = Box<dyn FnMut(DateTime<Local>)>;
/// 入力した工数を下書きへ書き戻すobserver。
pub type HoursObserver = Box<dyn FnMut(Option<f64>)>;

/// select boxで値を選ぶ項目の、選択肢・フォーカス位置・書き戻し先。
pub struct DraftSelectBox {
    pub items: Vec<(u32, String)>,
    /// `items`のうち現在値の位置。Noneは、現在値がなく「選択なし」にフォーカスすることを表す。
    pub focused_index: Option<usize>,
    pub field: DraftSelection,
}

/// Issueの新規作成画面。下書きを持ち、作成の要求とその結果を`creation_id`で対応付ける。
pub struct NewIssueComponent {
    creation_id: IssueCreationId,
    /// 編集popupのobserverが書き換えるため共有する。
    draft: Rc<RefCell<NewIssueDraft>>,
    /// `FIELDS`の後に添付ファイルの追加行を数えたindex。
    focused_index: usize,
    /// 作成の完了を待つ間は、下書きの編集と再度の作成を受け付けない。
    submitting: bool,
    scroll_state: VerticalScrollWidgetState,
}

impl NewIssueComponent {
    pub fn new(project_id: ProjectId, parent_issue_id: Option<IssueId>) -> Self {
        Self {
            creation_id: IssueCreationId::new(),
            draft: Rc::new(RefCell::new(NewIssueDraft::new(
                project_id,
                parent_issue_id,
            ))),
            focused_index: 0,
            submitting: false,
            scroll_state: VerticalScrollWidgetState::new(),
        }
    }

    /// フォーカス行が本文の表示範囲に入るよう、スクロール量を更新する。renderが後続する。
    pub fn update(&mut self, height: u16) {
        let draft = self.draft.borrow();
        let focused_row = NewIssueWidget::focused_row(
            draft.parent_issue_id.is_some(),
            FIELDS.len(),
            draft.attachments.len(),
            self.focused_index,
        );
        self.scroll_state.update(
            Position::new(0, focused_row),
            NewIssueWidget::body_height(height),
        );
    }

    /// 作成に失敗した下書きを、編集と再度の作成を受け付ける状態に戻す。
    pub fn finish_submitting(&mut self) {
        self.submitting = false;
    }

    pub fn creation_id(&self) -> IssueCreationId {
        self.creation_id
    }

    pub fn draft(&self) -> Rc<RefCell<NewIssueDraft>> {
        self.draft.clone()
    }

    pub fn process_event(&mut self, event: &InputEvent) -> Option<EventProcessResult> {
        let InputEvent::Key(key) = event;
        match key.code {
            KeyCode::Char('j') => {
                self.focused_index = (self.focused_index + 1).min(FIELDS.len());
            }
            KeyCode::Char('k') => {
                self.focused_index = self.focused_index.saturating_sub(1);
            }
            KeyCode::Char('y') => return Some(EventProcessResult::OpenIssueSelectPopup),
            KeyCode::Char('s') if key.modifiers.is_control() => {
                if self.submitting {
                    return Some(EventProcessResult::Handled);
                }
                if self.draft.borrow().subject.trim().is_empty() {
                    return Some(EventProcessResult::SubjectRequired);
                }
                self.submitting = true;
                return Some(EventProcessResult::SubmitRequested);
            }
            KeyCode::Enter if self.submitting => {}
            KeyCode::Enter => {
                return Some(match FIELDS.get(self.focused_index) {
                    Some(field) => EventProcessResult::EditFieldRequested { field: *field },
                    None => EventProcessResult::AddAttachmentRequested,
                });
            }
            _ => return None,
        }
        Some(EventProcessResult::Handled)
    }

    /// `field`がselect boxで値を選ぶ項目なら、その選択肢を返す。
    ///
    /// 「選択なし」は値の解除か、Redmineの既定値に戻すことを表す。
    pub fn select_box(&self, store: &Store, field: DraftField) -> Option<DraftSelectBox> {
        let draft = self.draft.borrow();
        let project_id = draft.project_id;
        let (field, (items, focused_index), has_current) = match field {
            DraftField::Tracker => (
                DraftSelection::Tracker,
                build_tracker_options(store, draft.tracker_id),
                draft.tracker_id.is_some(),
            ),
            DraftField::Status => (
                DraftSelection::Status,
                build_issue_status_options(store, draft.status_id),
                draft.status_id.is_some(),
            ),
            DraftField::Priority => (
                DraftSelection::Priority,
                build_priority_options(store, draft.priority_id),
                draft.priority_id.is_some(),
            ),
            DraftField::AssignedTo => (
                DraftSelection::AssignedTo,
                build_assigned_to_options(store, draft.assigned_to_id),
                draft.assigned_to_id.is_some(),
            ),
            DraftField::TargetVersion => (
                DraftSelection::TargetVersion,
                build_target_version_options(store, project_id, draft.target_version_id),
                draft.target_version_id.is_some(),
            ),
            DraftField::DoneRatio => (
                DraftSelection::DoneRatio,
                build_done_ratio_options(draft.done_ratio),
                draft.done_ratio.is_some(),
            ),
            DraftField::Category => (
                DraftSelection::Category,
                build_category_options(store, project_id, draft.category_id),
                draft.category_id.is_some(),
            ),
            _ => return None,
        };
        Some(DraftSelectBox {
            items,
            focused_index: has_current.then_some(focused_index),
            field,
        })
    }

    pub fn apply_selection(&self, field: DraftSelection, id: Option<u32>) {
        let mut draft = self.draft.borrow_mut();
        match field {
            DraftSelection::Tracker => draft.tracker_id = id.map(TrackerId::new),
            DraftSelection::Status => draft.status_id = id.map(IssueStatusId::new),
            DraftSelection::Priority => draft.priority_id = id.map(PriorityId::new),
            DraftSelection::AssignedTo => draft.assigned_to_id = id.map(UserId::new),
            DraftSelection::TargetVersion => draft.target_version_id = id.map(TargetVersionId::new),
            DraftSelection::DoneRatio => draft.done_ratio = id.map(|ratio| ratio as u16),
            DraftSelection::Category => draft.category_id = id.map(CategoryId::new),
        }
    }

    /// 開始日か期日の現在値と、選んだ日付を下書きへ書き戻すobserverを返す。
    ///
    /// # Panics
    ///
    /// `field`が開始日でも期日でもない場合にpanicする。
    pub fn date_popup(&self, field: DraftField) -> (Option<DateTime<Local>>, DateObserver) {
        let draft = self.draft.clone();
        match field {
            DraftField::StartDate => (
                self.draft.borrow().start_date,
                Box::new(move |date| draft.borrow_mut().start_date = Some(date)),
            ),
            DraftField::DueDate => (
                self.draft.borrow().due_date,
                Box::new(move |date| draft.borrow_mut().due_date = Some(date)),
            ),
            field => panic!("{field:?} is not a date field"),
        }
    }

    /// 予定工数の現在値と、入力値を下書きへ書き戻すobserverを返す。
    pub fn estimated_hours_popup(&self) -> (Option<f64>, HoursObserver) {
        let draft = self.draft.clone();
        (
            self.draft.borrow().estimated_hours,
            Box::new(move |hours| draft.borrow_mut().estimated_hours = hours),
        )
    }

    pub fn create_widget<'a>(&'a self, store: &'a Store) -> NewIssueWidget<'a> {
        let draft = self.draft.borrow();
        let parent = draft.parent_issue_id.map(|id| {
            let subject = store
                .try_get_issue_state(id)
                .map(|_| store.get_issue(id).0.subject())
                .unwrap_or("");
            (id, subject)
        });
        NewIssueWidget {
            scroll_state: &self.scroll_state,
            project: store
                .get_project(draft.project_id)
                .map_or_else(|| tr!("value-unknown"), |project| project.name.clone()),
            parent,
            fields: FIELDS
                .iter()
                .map(|field| (label(*field), display_value(*field, &draft, store)))
                .collect(),
            attachments: draft
                .attachments
                .iter()
                .map(|attachment| attachment.filename.clone())
                .collect(),
            focused_index: self.focused_index,
            submitting: self.submitting,
        }
    }

    pub fn render(&self, store: &Store, frame: &mut Frame, area: Rect) {
        self.create_widget(store).render(area, frame.buffer_mut());
    }
}

fn label(field: DraftField) -> String {
    tr!(match field {
        DraftField::Subject => "property-subject",
        DraftField::Description => "property-description",
        DraftField::Tracker => "property-tracker",
        DraftField::Status => "property-status",
        DraftField::Priority => "property-priority",
        DraftField::AssignedTo => "property-assignee",
        DraftField::TargetVersion => "property-target-version",
        DraftField::StartDate => "property-start-date",
        DraftField::DueDate => "property-due-date",
        DraftField::DoneRatio => "property-done-ratio",
        DraftField::EstimatedHours => "property-estimated-hours",
        DraftField::Category => "property-category",
    })
}

/// 項目の表示値。値のない項目は`-`、Redmineの既定値にする項目は`value-default`の文言で表示する。
fn display_value(field: DraftField, draft: &NewIssueDraft, store: &Store) -> String {
    fn or_dash(value: Option<String>) -> String {
        value.unwrap_or_else(|| "-".to_string())
    }
    fn or_default(value: Option<String>) -> String {
        value.unwrap_or_else(|| tr!("value-default"))
    }
    let date = |date: Option<chrono::DateTime<chrono::Local>>| {
        or_dash(date.map(|date| date.format("%Y/%m/%d").to_string()))
    };
    match field {
        DraftField::Subject => draft.subject.clone(),
        DraftField::Description => or_dash(draft.description.lines().next().map(|line| {
            match draft.description.lines().count() {
                1 => line.to_string(),
                count => tr!(
                    "new-issue-description-lines",
                    first_line = line,
                    count = count
                ),
            }
        })),
        DraftField::Tracker => or_default(
            draft
                .tracker_id
                .and_then(|id| store.get_tracker(id))
                .map(|tracker| tracker.name.clone()),
        ),
        DraftField::Status => or_default(
            draft
                .status_id
                .and_then(|id| store.get_issue_status(id))
                .map(|status| status.name.clone()),
        ),
        DraftField::Priority => or_default(
            draft
                .priority_id
                .and_then(|id| store.get_priority(id))
                .map(|priority| priority.name.clone()),
        ),
        DraftField::AssignedTo => or_dash(
            draft
                .assigned_to_id
                .and_then(|id| store.get_user(id))
                .map(|user| user.name.clone()),
        ),
        DraftField::TargetVersion => or_dash(
            draft
                .target_version_id
                .and_then(|id| store.get_target_version(id))
                .map(|version| version.name.clone()),
        ),
        DraftField::StartDate => date(draft.start_date),
        DraftField::DueDate => date(draft.due_date),
        DraftField::DoneRatio => or_default(draft.done_ratio.map(|ratio| format!("{ratio}%"))),
        DraftField::EstimatedHours => {
            or_dash(draft.estimated_hours.map(|hours| format!("{hours} h")))
        }
        DraftField::Category => or_dash(
            draft
                .category_id
                .and_then(|id| store.get_category(id))
                .map(|category| category.name.clone()),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::input::{KeyEvent, KeyModifiers};
    use crate::stores::Dispatcher;
    use crate::test_support::sample_issue_aggregate;
    use crate::test_support::{dispatch_loaded_issue, dispatch_sample_masters, render_snapshot};

    fn key(code: KeyCode) -> InputEvent {
        InputEvent::Key(KeyEvent::new(code, KeyModifiers::none()))
    }

    fn loaded_dispatcher() -> Dispatcher {
        let mut dispatcher = Dispatcher::new();
        dispatch_sample_masters(&mut dispatcher);
        while dispatcher.pending_action_count() > 0 {
            dispatcher.consume_action();
        }
        dispatch_loaded_issue(
            &mut dispatcher,
            sample_issue_aggregate(3, "親のIssue", 1.into(), None, None, None, 0),
        );
        dispatcher
    }

    #[test]
    fn focus_moves_between_fields_and_the_add_attachment_row_within_bounds() {
        let mut component = NewIssueComponent::new(ProjectId::new(1), None);

        assert_eq!(
            component.process_event(&key(KeyCode::Char('k'))),
            Some(EventProcessResult::Handled)
        );
        assert_eq!(component.focused_index, 0);
        for _ in 0..20 {
            component.process_event(&key(KeyCode::Char('j')));
        }
        assert_eq!(component.focused_index, FIELDS.len());
        assert_eq!(
            component.process_event(&key(KeyCode::Enter)),
            Some(EventProcessResult::AddAttachmentRequested)
        );
        assert_eq!(component.process_event(&key(KeyCode::Char('x'))), None);
    }

    #[test]
    fn enter_requests_editing_the_focused_field() {
        let mut component = NewIssueComponent::new(ProjectId::new(1), None);
        component.process_event(&key(KeyCode::Char('j')));

        assert_eq!(
            component.process_event(&key(KeyCode::Enter)),
            Some(EventProcessResult::EditFieldRequested {
                field: DraftField::Description
            })
        );
    }

    #[test]
    fn select_box_selections_write_the_selection_back_to_the_draft() {
        let dispatcher = loaded_dispatcher();
        let component = NewIssueComponent::new(ProjectId::new(1), None);

        for field in [
            DraftField::Tracker,
            DraftField::Status,
            DraftField::Priority,
            DraftField::AssignedTo,
            DraftField::TargetVersion,
            DraftField::DoneRatio,
            DraftField::Category,
        ] {
            let select_box = component
                .select_box(dispatcher.store(), field)
                .unwrap_or_else(|| panic!("{field:?} should be selected from a select box"));
            component.apply_selection(select_box.field, Some(1));
        }

        let draft = component.draft();
        let draft = draft.borrow();
        assert_eq!(draft.tracker_id, Some(TrackerId::new(1)));
        assert_eq!(draft.status_id, Some(IssueStatusId::new(1)));
        assert_eq!(draft.priority_id, Some(PriorityId::new(1)));
        assert_eq!(draft.assigned_to_id, Some(UserId::new(1)));
        assert_eq!(draft.target_version_id, Some(TargetVersionId::new(1)));
        assert_eq!(draft.done_ratio, Some(1));
        assert_eq!(draft.category_id, Some(CategoryId::new(1)));
    }

    #[test]
    fn select_box_focuses_the_none_choice_while_the_field_is_unset() {
        let dispatcher = loaded_dispatcher();
        let component = NewIssueComponent::new(ProjectId::new(1), None);

        for field in [
            DraftField::Tracker,
            DraftField::Status,
            DraftField::Priority,
            DraftField::AssignedTo,
            DraftField::TargetVersion,
            DraftField::DoneRatio,
            DraftField::Category,
        ] {
            let select_box = component.select_box(dispatcher.store(), field).unwrap();
            assert_eq!(select_box.focused_index, None, "{field:?}");
        }
    }

    #[test]
    fn status_select_box_focuses_the_current_status() {
        let dispatcher = loaded_dispatcher();
        let component = NewIssueComponent::new(ProjectId::new(1), None);
        component.draft().borrow_mut().status_id = Some(IssueStatusId::new(4));

        let select_box = component
            .select_box(dispatcher.store(), DraftField::Status)
            .unwrap();

        let focused = select_box
            .focused_index
            .map(|index| select_box.items[index].0);
        assert_eq!(focused, Some(4));
    }

    #[test]
    fn select_box_none_returns_the_field_to_the_server_default() {
        let dispatcher = loaded_dispatcher();
        let component = NewIssueComponent::new(ProjectId::new(1), None);
        component.draft().borrow_mut().tracker_id = Some(TrackerId::new(2));

        let select_box = component
            .select_box(dispatcher.store(), DraftField::Tracker)
            .unwrap();
        assert_eq!(select_box.focused_index, Some(1));
        component.apply_selection(select_box.field, None);

        assert_eq!(component.draft().borrow().tracker_id, None);
    }

    #[test]
    fn text_and_input_fields_have_no_select_box() {
        let dispatcher = loaded_dispatcher();
        let component = NewIssueComponent::new(ProjectId::new(1), None);

        for field in [
            DraftField::Subject,
            DraftField::Description,
            DraftField::StartDate,
            DraftField::DueDate,
            DraftField::EstimatedHours,
        ] {
            assert!(component.select_box(dispatcher.store(), field).is_none());
        }
    }

    #[test]
    fn date_and_estimated_hours_observers_write_back_to_the_draft() {
        let component = NewIssueComponent::new(ProjectId::new(1), None);
        let date = crate::test_support::local_date(2026, 11, 21);

        let (_, mut start_date) = component.date_popup(DraftField::StartDate);
        start_date(date);
        let (_, mut due_date) = component.date_popup(DraftField::DueDate);
        due_date(date);
        let (_, mut estimated_hours) = component.estimated_hours_popup();
        estimated_hours(Some(1.5));

        let draft = component.draft();
        let draft = draft.borrow();
        assert_eq!(draft.start_date, Some(date));
        assert_eq!(draft.due_date, Some(date));
        assert_eq!(draft.estimated_hours, Some(1.5));
        drop(draft);
        let (current, _) = component.date_popup(DraftField::DueDate);
        assert_eq!(current, Some(date));
    }

    fn ctrl_s() -> InputEvent {
        InputEvent::Key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::control()))
    }

    #[test]
    fn ctrl_s_requires_a_subject_before_submitting() {
        let mut component = NewIssueComponent::new(ProjectId::new(1), None);
        component.draft().borrow_mut().subject = "  ".to_string();

        assert_eq!(
            component.process_event(&ctrl_s()),
            Some(EventProcessResult::SubjectRequired)
        );
        assert!(!component.submitting);
    }

    #[test]
    fn submitting_draft_ignores_edits_until_the_creation_fails() {
        let mut component = NewIssueComponent::new(ProjectId::new(1), None);
        component.draft().borrow_mut().subject = "新しいIssue".to_string();

        assert_eq!(
            component.process_event(&ctrl_s()),
            Some(EventProcessResult::SubmitRequested)
        );
        assert_eq!(
            component.process_event(&ctrl_s()),
            Some(EventProcessResult::Handled)
        );
        assert_eq!(
            component.process_event(&key(KeyCode::Enter)),
            Some(EventProcessResult::Handled)
        );
        assert_eq!(
            component.process_event(&key(KeyCode::Char('y'))),
            Some(EventProcessResult::OpenIssueSelectPopup)
        );

        component.finish_submitting();

        assert!(matches!(
            component.process_event(&key(KeyCode::Enter)),
            Some(EventProcessResult::EditFieldRequested { .. })
        ));
    }

    #[test]
    fn snapshot_draft_scrolls_to_the_focused_add_attachment_row() {
        let dispatcher = loaded_dispatcher();
        let mut component = NewIssueComponent::new(ProjectId::new(1), Some(IssueId::new(3)));
        component.draft().borrow_mut().attachments = ["a.png", "b.png", "c.png"]
            .map(|filename| crate::usecases::DraftAttachment {
                filename: filename.to_string(),
                path: std::path::PathBuf::from(format!("/tmp/{filename}")),
            })
            .into();
        for _ in 0..FIELDS.len() {
            component.process_event(&key(KeyCode::Char('j')));
        }

        component.update(12);

        render_snapshot(
            "new_issue_component_scrolls_to_add_attachment",
            60,
            12,
            component.create_widget(dispatcher.store()),
        );
    }

    #[test]
    fn y_requests_the_issue_select_popup() {
        let mut component = NewIssueComponent::new(ProjectId::new(1), None);

        assert_eq!(
            component.process_event(&key(KeyCode::Char('y'))),
            Some(EventProcessResult::OpenIssueSelectPopup)
        );
    }

    #[test]
    fn each_component_has_its_own_creation_id() {
        let first = NewIssueComponent::new(ProjectId::new(1), None);
        let second = NewIssueComponent::new(ProjectId::new(1), None);

        assert_ne!(first.creation_id(), second.creation_id());
    }

    #[test]
    fn snapshot_draft_resolves_names_from_the_store() {
        let dispatcher = loaded_dispatcher();
        let component = NewIssueComponent::new(ProjectId::new(1), Some(IssueId::new(3)));
        {
            let draft = component.draft();
            let mut draft = draft.borrow_mut();
            draft.subject = "ログイン画面の不具合".to_string();
            draft.description = "再現手順\n1. ログインする".to_string();
            draft.tracker_id = Some(TrackerId::new(1));
            draft.priority_id = Some(PriorityId::new(3));
            draft.assigned_to_id = Some(UserId::new(1001));
            draft.estimated_hours = Some(1.5);
        }

        render_snapshot(
            "new_issue_component_resolves_names",
            60,
            22,
            component.create_widget(dispatcher.store()),
        );
    }
}
