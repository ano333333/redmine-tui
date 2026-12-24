use std::borrow::Cow;
use std::cell::RefCell;
use std::rc::Rc;

use chrono::{DateTime, Local};
use ratatui::Frame;
use ratatui::layout::{Offset, Position, Rect};
use ratatui::widgets::Widget;

use crate::components::issue::detail::IssueDetailWidgetState;
use crate::components::issue::detail::attachments_list::focus_state::{
    EventProcessResult as AttachmentsListEventProcessResult,
    FocusEvent as AttachmentsListFocusEvent, FocusState as AttachmentsListFocusState,
};
use crate::components::issue::detail::attachments_list::widget::{
    AttachmentRow, AttachmentsListWidget, row_count,
};
use crate::components::issue::detail::body::{
    BodyComponent, EventProcessResult as BodyEventProcessResult, FocusEvent as BodyFocusEvent,
};
use crate::components::issue::detail::field_grid::focus_state::FocusEvent as FieldGridFocusEvent;
use crate::components::issue::detail::field_grid::widget::is_two_column;
use crate::components::issue::detail::header::component::parent_issue;
use crate::components::issue::detail::header::focus_state::{
    EventProcessResult as HeaderEventProcessResult, FocusEvent as HeaderFocusEvent,
    FocusState as HeaderFocusState,
};
use crate::components::issue::detail::header::widget::{HeaderBadge, HeaderWidget, TitleDecorater};
use crate::components::issue::detail::markdown_view::MarkdownImages;
use crate::components::issue::detail::property::PropertyRow;
use crate::components::issue::detail::property::focus_state::{
    EventProcessResult as PropertyEventProcessResult, FocusState as PropertyFocusState,
};
use crate::components::issue::detail::property::row::DRAFT_ROWS;
use crate::components::issue::detail::property::widget::{PropertyValue, PropertyWidget};
use crate::components::issue::detail::widget::SectionHeader;
use crate::components::property_options::{
    build_assigned_to_options, build_category_options, build_done_ratio_options,
    build_issue_status_options, build_priority_options, build_target_version_options,
    build_tracker_options,
};
use crate::components::{
    ComponentRequest, DraftSelection, EditorIntent, EditorTarget, PopupObserver, PopupRequest,
    SelectionTarget, ToastRequest,
};
use crate::i18n::tr;
use crate::platform::input::{InputEvent, KeyCode};
use crate::stores::Store;
use crate::usecases::{IssueCreationId, NewIssueDraft, UsecaseRequest};
use crate::vos::{
    CategoryId, IssueId, IssueStatusId, PriorityId, ProjectId, TargetVersionId, TrackerId, UserId,
};

use super::NewIssueWidget;

/// 下書きで編集できる項目。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DraftField {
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

/// 選んだ日付を下書きへ書き戻すobserver。
type DateObserver = PopupObserver<'static, DateTime<Local>>;
/// 入力した工数を下書きへ書き戻すobserver。
type HoursObserver = Box<dyn FnMut(Option<f64>)>;

/// select boxで値を選ぶ項目の、選択肢・フォーカス位置・書き戻し先。
struct DraftSelectBox {
    items: Vec<(u32, String)>,
    /// `items`のうち現在値の位置。Noneは、現在値がなく「選択なし」にフォーカスすることを表す。
    focused_index: Option<usize>,
    field: DraftSelection,
}

#[derive(PartialEq)]
enum FocusedComponent {
    Header,
    Property,
    Body,
    AttachmentsList,
}

/// Issueの新規作成画面。下書きを持ち、作成の要求とその結果を`creation_id`で対応付ける。
pub struct NewIssueComponent {
    creation_id: IssueCreationId,
    /// 編集popupのobserverが書き換えるため共有する。
    draft: Rc<RefCell<NewIssueDraft>>,
    /// 作成の完了を待つ間は、下書きの編集と再度の作成を受け付けない。
    submitting: bool,
    focused_component: FocusedComponent,
    header: HeaderFocusState,
    property: PropertyFocusState,
    body: BodyComponent,
    attachments_list: AttachmentsListFocusState,
    widget_state: IssueDetailWidgetState,
    width: u16,
}

impl NewIssueComponent {
    pub fn new(project_id: ProjectId, parent_issue_id: Option<IssueId>) -> Self {
        let mut header = HeaderFocusState::new();
        header.focus_event(HeaderFocusEvent::Focused);
        Self {
            creation_id: IssueCreationId::new(),
            draft: Rc::new(RefCell::new(NewIssueDraft::new(
                project_id,
                parent_issue_id,
            ))),
            submitting: false,
            focused_component: FocusedComponent::Header,
            header,
            property: PropertyFocusState::new(DRAFT_ROWS),
            body: BodyComponent::new(),
            attachments_list: AttachmentsListFocusState::new(),
            widget_state: IssueDetailWidgetState::new(),
            // 初期化の直後のupdateに初期化を遅延する
            width: 0,
        }
    }

    /// 下書きの変更を子へ渡し、フォーカス行が表示範囲に入るようスクロール量を更新する。renderが後続する。
    pub fn update(&mut self, store: &Store, area: Rect) {
        self.width = area.width;
        let draft = self.draft.clone();
        let draft = draft.borrow();
        let header = self.header_widget(store, &draft);
        let title_position = Position::new(header.title_start_x(), 0);
        let parent = draft
            .parent_issue_id
            .zip(header.parent_id_position(area.width));
        let header_height = header.line_count(area.width) as u16;
        self.header.update(title_position, parent);
        self.property.update(is_two_column(area.width));
        self.body
            .update(&draft.description, area.width, &MarkdownImages::none());
        self.attachments_list
            .update(row_count(draft.attachments.len(), false));
        self.widget_state.update(
            self.calc_cursor_global_position(store, &draft),
            NewIssueWidget::content_area(area).height,
            header_height,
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

    /// 題名のある下書きの作成を要求すると、作成の完了を待つ間は作成中になる。
    pub fn process_event(&mut self, event: &InputEvent, store: &Store) -> Option<ComponentRequest> {
        let InputEvent::Key(key) = *event;
        match key.code {
            KeyCode::Char('s') if key.modifiers.is_control() => {
                if self.submitting {
                    return Some(ComponentRequest::Handled);
                }
                if self.draft.borrow().subject.trim().is_empty() {
                    return Some(ComponentRequest::Toast(
                        ToastRequest::NewIssueSubjectRequired,
                    ));
                }
                self.submitting = true;
                return Some(ComponentRequest::Usecase(UsecaseRequest::CreateIssue {
                    creation_id: self.creation_id,
                    draft: self.draft.borrow().clone(),
                }));
            }
            _ => {}
        }

        let result = match self.focused_component {
            FocusedComponent::Header => match self.header.process_event(*event)? {
                HeaderEventProcessResult::CursorLeavedFromBelow => {
                    self.header.focus_event(HeaderFocusEvent::Unfocused);
                    self.focused_component = FocusedComponent::Property;
                    self.property
                        .focus_event(FieldGridFocusEvent::CursorEnteredFromAbove);
                    ComponentRequest::Handled
                }
                // 親を開くと下書きを失うため、押下を消費するだけにする
                HeaderEventProcessResult::OpenIssueRequested { .. } => ComponentRequest::Handled,
                HeaderEventProcessResult::EditTitleRequested => {
                    self.edit(DraftField::Subject, store)
                }
                HeaderEventProcessResult::Handled => ComponentRequest::Handled,
            },
            FocusedComponent::Property => match self.property.process_event(*event)? {
                PropertyEventProcessResult::CursorLeavedFromAbove => {
                    self.property.focus_event(FieldGridFocusEvent::Unfocused);
                    self.focused_component = FocusedComponent::Header;
                    self.header
                        .focus_event(HeaderFocusEvent::CursorEnteredFromBelow);
                    ComponentRequest::Handled
                }
                PropertyEventProcessResult::CursorLeavedFromBelow => {
                    self.property.focus_event(FieldGridFocusEvent::Unfocused);
                    self.focused_component = FocusedComponent::Body;
                    self.body
                        .focus_event(BodyFocusEvent::CursorEnteredFromAbove);
                    ComponentRequest::Handled
                }
                PropertyEventProcessResult::EditRequested(row) => {
                    self.edit(draft_field(row)?, store)
                }
                // FocusStateはこの結果を返さない
                PropertyEventProcessResult::ComputedPropertyNotEditable { .. }
                | PropertyEventProcessResult::Handled => ComponentRequest::Handled,
            },
            FocusedComponent::Body => match self.body.process_event(*event)? {
                BodyEventProcessResult::CursorLeavedFromAbove => {
                    self.body.focus_event(BodyFocusEvent::Unfocused);
                    self.focused_component = FocusedComponent::Property;
                    self.property
                        .focus_event(FieldGridFocusEvent::CursorEnteredFromBelow);
                    ComponentRequest::Handled
                }
                BodyEventProcessResult::CursorLeavedFromBelow => {
                    self.body.focus_event(BodyFocusEvent::Unfocused);
                    self.focused_component = FocusedComponent::AttachmentsList;
                    self.attachments_list
                        .focus_event(AttachmentsListFocusEvent::CursorEnteredFromAbove);
                    ComponentRequest::Handled
                }
                BodyEventProcessResult::EditRequested { .. } => {
                    self.edit(DraftField::Description, store)
                }
                BodyEventProcessResult::Handled => ComponentRequest::Handled,
            },
            FocusedComponent::AttachmentsList => {
                match self.attachments_list.process_event(event)? {
                    AttachmentsListEventProcessResult::CursorLeavedFromAbove => {
                        self.attachments_list
                            .focus_event(AttachmentsListFocusEvent::Unfocused);
                        self.focused_component = FocusedComponent::Body;
                        self.body
                            .focus_event(BodyFocusEvent::CursorEnteredFromBelow);
                        ComponentRequest::Handled
                    }
                    AttachmentsListEventProcessResult::CursorLeavedFromBelow
                    | AttachmentsListEventProcessResult::Handled => ComponentRequest::Handled,
                    AttachmentsListEventProcessResult::AddRequested if self.submitting => {
                        ComponentRequest::Handled
                    }
                    AttachmentsListEventProcessResult::AddRequested => {
                        let draft = self.draft.clone();
                        ComponentRequest::Popup(PopupRequest::DraftAttachmentInput {
                            observer: Box::new(move |attachment| {
                                draft.borrow_mut().attachments.push(attachment)
                            }),
                        })
                    }
                }
            }
        };
        Some(result)
    }

    /// `field`の編集に使うeditorかpopupを要求する。作成中は何も開かない。
    fn edit(&self, field: DraftField, store: &Store) -> ComponentRequest {
        if self.submitting {
            return ComponentRequest::Handled;
        }
        let creation_id = self.creation_id;
        let edit_text = |target, initial_text| {
            ComponentRequest::Editor(EditorIntent::Edit {
                target,
                initial_text,
            })
        };
        match field {
            DraftField::Subject => edit_text(
                EditorTarget::NewIssueSubject { creation_id },
                self.draft.borrow().subject.clone(),
            ),
            DraftField::Description => edit_text(
                EditorTarget::NewIssueDescription { creation_id },
                self.draft.borrow().description.clone(),
            ),
            DraftField::StartDate | DraftField::DueDate => {
                let (selected_date, observer) = self.date_popup(field);
                ComponentRequest::Popup(PopupRequest::DatePicker {
                    selected_date,
                    observer,
                })
            }
            DraftField::EstimatedHours => {
                let (value, observer) = self.estimated_hours_popup();
                ComponentRequest::Popup(PopupRequest::NumberInput {
                    title: tr!("property-estimated-hours"),
                    value,
                    observer,
                })
            }
            field => match self.select_box(store, field) {
                Some(select_box) => ComponentRequest::Popup(PopupRequest::SelectBox {
                    items: select_box.items,
                    focused_index: select_box.focused_index,
                    include_none: true,
                    target: SelectionTarget::Draft(select_box.field),
                }),
                None => ComponentRequest::Handled,
            },
        }
    }

    /// `field`がselect boxで値を選ぶ項目なら、その選択肢を返す。
    ///
    /// 「選択なし」は値の解除か、Redmineの既定値に戻すことを表す。
    fn select_box(&self, store: &Store, field: DraftField) -> Option<DraftSelectBox> {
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
    fn date_popup(&self, field: DraftField) -> (Option<DateTime<Local>>, DateObserver) {
        let draft = self.draft.clone();
        match field {
            DraftField::StartDate => (
                self.draft.borrow().start_date,
                Box::new(move |date| {
                    draft.borrow_mut().start_date = date;
                    Ok(())
                }),
            ),
            DraftField::DueDate => (
                self.draft.borrow().due_date,
                Box::new(move |date| {
                    draft.borrow_mut().due_date = date;
                    Ok(())
                }),
            ),
            field => panic!("{field:?} is not a date field"),
        }
    }

    /// 予定工数の現在値と、入力値を下書きへ書き戻すobserverを返す。
    fn estimated_hours_popup(&self) -> (Option<f64>, HoursObserver) {
        let draft = self.draft.clone();
        (
            self.draft.borrow().estimated_hours,
            Box::new(move |hours| draft.borrow_mut().estimated_hours = hours),
        )
    }

    pub fn render(&self, store: &Store, frame: &mut Frame, area: Rect) {
        let draft = self.draft.borrow();
        self.create_widget(store, &draft)
            .render(area, frame.buffer_mut());
    }

    pub fn calc_cursor_position(&self, store: &Store, area: Rect) -> Position {
        let draft = self.draft.borrow();
        let header_height = self.header_widget(store, &draft).line_count(area.width) as u16;
        self.widget_state.calc_cursor_area_position(
            self.calc_cursor_global_position(store, &draft),
            NewIssueWidget::content_area(area),
            header_height,
        )
    }

    /// Headerを含む下書き全体の仮想バッファから見たカーソル位置。
    fn calc_cursor_global_position(&self, store: &Store, draft: &NewIssueDraft) -> Position {
        if self.focused_component == FocusedComponent::Header {
            return self.header.get_cursor_position();
        }
        let mut offset = Offset {
            x: 0,
            y: self.header_widget(store, draft).line_count(self.width) as i32,
        };
        if self.focused_component == FocusedComponent::Property {
            return self.property.get_cursor_position(self.width) + offset;
        }
        offset.y += self.property_widget(store, draft).line_count(self.width) as i32
            + i32::from(SectionHeader::LINE_COUNT);
        if self.focused_component == FocusedComponent::Body {
            return self.body.get_cursor_position() + offset;
        }
        // 本文と添付ファイルの間の空行
        offset.y += i32::from(self.body.line_count(self.width)) + 1;
        self.attachments_list.get_cursor_position() + offset
    }

    fn create_widget<'a>(
        &'a self,
        store: &'a Store,
        draft: &'a NewIssueDraft,
    ) -> NewIssueWidget<'a> {
        let attachments = draft
            .attachments
            .iter()
            .map(|attachment| AttachmentRow {
                filename: &attachment.filename,
                details: None,
            })
            .collect();
        NewIssueWidget {
            header: self.header_widget(store, draft),
            property: self.property_widget(store, draft),
            body: self.body.create_widget(),
            attachments_list: AttachmentsListWidget::new(
                attachments,
                None,
                !self.submitting,
                self.attachments_list.focused_index(),
            ),
            state: &self.widget_state,
            submitting: self.submitting,
        }
    }

    fn header_widget<'a>(&self, store: &'a Store, draft: &'a NewIssueDraft) -> HeaderWidget<'a> {
        HeaderWidget::new(
            HeaderBadge::Draft,
            &draft.subject,
            draft.parent_issue_id.map(|id| parent_issue(store, id)),
            self.header.focused_row(),
            self.submitting.then_some(TitleDecorater::Creating),
        )
    }

    fn property_widget<'a>(
        &self,
        store: &'a Store,
        draft: &'a NewIssueDraft,
    ) -> PropertyWidget<'a> {
        PropertyWidget::new(
            DRAFT_ROWS
                .iter()
                .map(|row| (*row, property_value(*row, draft, store)))
                .collect(),
            self.property.focused_index(),
        )
    }
}

/// 下書きで編集しない行(プロジェクトなど)は`None`。
fn draft_field(row: PropertyRow) -> Option<DraftField> {
    Some(match row {
        PropertyRow::Status => DraftField::Status,
        PropertyRow::Tracker => DraftField::Tracker,
        PropertyRow::Priority => DraftField::Priority,
        PropertyRow::AssignedTo => DraftField::AssignedTo,
        PropertyRow::TargetVersion => DraftField::TargetVersion,
        PropertyRow::StartDate => DraftField::StartDate,
        PropertyRow::DueDate => DraftField::DueDate,
        PropertyRow::DoneRatio => DraftField::DoneRatio,
        PropertyRow::EstimatedHours => DraftField::EstimatedHours,
        PropertyRow::Category => DraftField::Category,
        PropertyRow::Author
        | PropertyRow::CreatedOn
        | PropertyRow::UpdatedOn
        | PropertyRow::Project
        | PropertyRow::SpentHours => return None,
    })
}

/// 未設定の値は`-`、Redmineの既定値にする項目は`value-default`の文言で表示する。
fn property_value<'a>(
    row: PropertyRow,
    draft: &'a NewIssueDraft,
    store: &'a Store,
) -> PropertyValue<'a> {
    fn name(name: Option<&str>) -> PropertyValue<'_> {
        PropertyValue::Text(name.map(Cow::Borrowed))
    }
    fn name_or_default(name: Option<&str>) -> PropertyValue<'_> {
        PropertyValue::Text(Some(
            name.map_or_else(|| tr!("value-default").into(), Cow::Borrowed),
        ))
    }
    match row {
        PropertyRow::Status => name_or_default(
            draft
                .status_id
                .and_then(|id| store.get_issue_status(id))
                .map(|status| status.name.as_str()),
        ),
        PropertyRow::Tracker => name_or_default(
            draft
                .tracker_id
                .and_then(|id| store.get_tracker(id))
                .map(|tracker| tracker.name.as_str()),
        ),
        PropertyRow::Priority => name_or_default(
            draft
                .priority_id
                .and_then(|id| store.get_priority(id))
                .map(|priority| priority.name.as_str()),
        ),
        PropertyRow::Project => {
            PropertyValue::Text(Some(store.get_project(draft.project_id).map_or_else(
                || tr!("value-unknown").into(),
                |project| project.name.as_str().into(),
            )))
        }
        PropertyRow::AssignedTo => name(
            draft
                .assigned_to_id
                .and_then(|id| store.get_user(id))
                .map(|user| user.name.as_str()),
        ),
        PropertyRow::TargetVersion => name(
            draft
                .target_version_id
                .and_then(|id| store.get_target_version(id))
                .map(|version| version.name.as_str()),
        ),
        PropertyRow::Category => name(
            draft
                .category_id
                .and_then(|id| store.get_category(id))
                .map(|category| category.name.as_str()),
        ),
        PropertyRow::StartDate => PropertyValue::Date(draft.start_date),
        PropertyRow::DueDate => PropertyValue::Date(draft.due_date),
        PropertyRow::DoneRatio => match draft.done_ratio {
            Some(ratio) => PropertyValue::Ratio(ratio),
            None => name_or_default(None),
        },
        PropertyRow::EstimatedHours => PropertyValue::Hours(draft.estimated_hours),
        PropertyRow::Author
        | PropertyRow::CreatedOn
        | PropertyRow::UpdatedOn
        | PropertyRow::SpentHours => PropertyValue::Text(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::input::{KeyEvent, KeyModifiers};
    use crate::stores::Dispatcher;
    use crate::test_support::sample_issue_aggregate;
    use crate::test_support::{
        dispatch_loaded_issue, dispatch_sample_masters, render_frame_snapshot,
    };
    use crate::usecases::DraftAttachment;

    /// 2カラムで表示できる幅。
    const AREA: Rect = Rect::new(0, 0, 80, 40);

    fn key(code: KeyCode) -> InputEvent {
        InputEvent::Key(KeyEvent::new(code, KeyModifiers::none()))
    }

    fn ctrl_s() -> InputEvent {
        InputEvent::Key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::control()))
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

    /// 要求のうち、テストで見分ける種類と書き戻し先。
    #[derive(Debug, PartialEq)]
    enum Requested {
        Handled,
        Editor(EditorTarget),
        DatePicker,
        NumberInput,
        SelectBox(SelectionTarget),
        DraftAttachmentInput,
        CreateIssue,
        SubjectRequired,
    }

    fn requested(request: ComponentRequest) -> Requested {
        match request {
            ComponentRequest::Handled => Requested::Handled,
            ComponentRequest::Editor(EditorIntent::Edit { target, .. }) => {
                Requested::Editor(target)
            }
            ComponentRequest::Popup(PopupRequest::DatePicker { .. }) => Requested::DatePicker,
            ComponentRequest::Popup(PopupRequest::NumberInput { .. }) => Requested::NumberInput,
            ComponentRequest::Popup(PopupRequest::SelectBox { target, .. }) => {
                Requested::SelectBox(target)
            }
            ComponentRequest::Popup(PopupRequest::DraftAttachmentInput { .. }) => {
                Requested::DraftAttachmentInput
            }
            ComponentRequest::Usecase(UsecaseRequest::CreateIssue { .. }) => Requested::CreateIssue,
            ComponentRequest::Toast(ToastRequest::NewIssueSubjectRequired) => {
                Requested::SubjectRequired
            }
            request => panic!("unexpected request: {request:?}"),
        }
    }

    fn process(
        component: &mut NewIssueComponent,
        store: &Store,
        event: InputEvent,
    ) -> Option<Requested> {
        component.process_event(&event, store).map(requested)
    }

    /// `update`を挟みながらキーを押し、最後のキーの結果を返す。
    fn press(
        component: &mut NewIssueComponent,
        store: &Store,
        codes: &[KeyCode],
    ) -> Option<Requested> {
        let mut result = None;
        for code in codes {
            component.update(store, AREA);
            result = process(component, store, key(*code));
            component.update(store, AREA);
        }
        result
    }

    fn cursor(component: &NewIssueComponent, store: &Store) -> Position {
        component.calc_cursor_position(store, AREA)
    }

    fn draft_attachment(filename: &str) -> DraftAttachment {
        DraftAttachment {
            filename: filename.to_string(),
            path: std::path::PathBuf::from(format!("/tmp/{filename}")),
        }
    }

    // 親のない下書きを幅80で表示したときのカーソル位置。
    // Headerは題名1行と空行1行。題名は「 New 」のバッジと区切りの空白の後から始まる。
    const TITLE: Position = Position::new(5, 0);
    // Propertyの値は縦線2桁とラベル14桁の後から始まる。11行を左6行・右5行に畳む。
    const PROPERTY_STATUS: Position = Position::new(16, 2);
    const PROPERTY_TARGET_VERSION: Position = Position::new(16, 7);
    // 右カラムは、縦線を除いた78桁を間の2桁で等分した右側(2 + 38 + 2)から始まる。
    const PROPERTY_START_DATE: Position = Position::new(56, 2);
    // Header 2行 + Property 7行(6行と余白1行) + SectionHeader 3行の次が本文。
    const BODY: Position = Position::new(2, 12);
    // 空の本文は余白1行だけになる。その後の空行1行、添付ファイルの見出し2行の次が追加行。
    const ADD_ATTACHMENT: Position = Position::new(2, 16);

    #[test]
    fn j_moves_focus_from_header_through_property_and_body_to_attachments() {
        let dispatcher = loaded_dispatcher();
        let store = dispatcher.store();
        let mut component = NewIssueComponent::new(ProjectId::new(1), None);
        component.update(store, AREA);
        assert_eq!(cursor(&component, store), TITLE);

        let j = KeyCode::Char('j');
        assert_eq!(press(&mut component, store, &[j]), Some(Requested::Handled));
        assert_eq!(cursor(&component, store), PROPERTY_STATUS);
        press(&mut component, store, &[j, j, j, j, j]);
        assert_eq!(cursor(&component, store), PROPERTY_TARGET_VERSION);
        press(&mut component, store, &[j]);
        assert_eq!(cursor(&component, store), BODY);
        press(&mut component, store, &[j]);
        assert_eq!(cursor(&component, store), ADD_ATTACHMENT);
        assert_eq!(press(&mut component, store, &[j]), Some(Requested::Handled));
        assert_eq!(cursor(&component, store), ADD_ATTACHMENT);
    }

    #[test]
    fn snapshot_long_subject_keeps_the_focused_property_on_a_short_screen() {
        // 40x7の画面。最下行はヒントなので、下書きを描くのは6行。
        const SHORT_AREA: Rect = Rect::new(0, 0, 40, 7);
        let dispatcher = loaded_dispatcher();
        let store = dispatcher.store();
        let mut component = NewIssueComponent::new(ProjectId::new(1), None);
        component.draft().borrow_mut().subject = "long ".repeat(40);
        component.update(store, SHORT_AREA);

        component.process_event(&key(KeyCode::Char('j')), store);
        component.update(store, SHORT_AREA);

        // Headerは6行の半分を超えるので、本文と一緒にスクロールする。
        // Statusの行を下書きの最下行に入れ、カーソルは値の先頭に乗る。
        let cursor = component.calc_cursor_position(store, SHORT_AREA);
        assert_eq!(cursor, Position::new(16, 5));
        render_frame_snapshot(
            "new_issue_component_long_subject_keeps_focused_property",
            SHORT_AREA.width,
            SHORT_AREA.height,
            |frame| component.render(store, frame, frame.area()),
        );
    }

    #[test]
    fn k_moves_focus_from_attachments_back_to_header() {
        let dispatcher = loaded_dispatcher();
        let store = dispatcher.store();
        let mut component = NewIssueComponent::new(ProjectId::new(1), None);
        let (j, k) = (KeyCode::Char('j'), KeyCode::Char('k'));
        press(&mut component, store, &[j; 8]);
        assert_eq!(cursor(&component, store), ADD_ATTACHMENT);

        press(&mut component, store, &[k]);
        assert_eq!(cursor(&component, store), BODY);
        press(&mut component, store, &[k]);
        assert_eq!(cursor(&component, store), PROPERTY_TARGET_VERSION);
        press(&mut component, store, &[k, k, k, k, k]);
        assert_eq!(cursor(&component, store), PROPERTY_STATUS);
        press(&mut component, store, &[k]);
        assert_eq!(cursor(&component, store), TITLE);
        assert_eq!(press(&mut component, store, &[k]), None);
    }

    #[test]
    fn h_and_l_move_between_the_two_property_columns() {
        let dispatcher = loaded_dispatcher();
        let store = dispatcher.store();
        let mut component = NewIssueComponent::new(ProjectId::new(1), None);
        press(&mut component, store, &[KeyCode::Char('j')]);

        press(&mut component, store, &[KeyCode::Char('l')]);
        assert_eq!(cursor(&component, store), PROPERTY_START_DATE);
        press(&mut component, store, &[KeyCode::Char('h')]);
        assert_eq!(cursor(&component, store), PROPERTY_STATUS);
    }

    #[test]
    fn e_requests_editing_the_title_property_and_body_under_focus() {
        let dispatcher = loaded_dispatcher();
        let store = dispatcher.store();
        let mut component = NewIssueComponent::new(ProjectId::new(1), None);
        let (h, j, l, e) = (
            KeyCode::Char('h'),
            KeyCode::Char('j'),
            KeyCode::Char('l'),
            KeyCode::Char('e'),
        );
        let creation_id = component.creation_id();
        let select_box = |field| Some(Requested::SelectBox(SelectionTarget::Draft(field)));

        assert_eq!(
            press(&mut component, store, &[e]),
            Some(Requested::Editor(EditorTarget::NewIssueSubject {
                creation_id
            }))
        );
        assert_eq!(
            press(&mut component, store, &[j, e]),
            select_box(DraftSelection::Status)
        );
        // 右カラムの5行目(分類)へは、左カラムの5行目(担当者)からlで移る。
        assert_eq!(
            press(&mut component, store, &[j, j, j, j, l, e]),
            select_box(DraftSelection::Category)
        );
        assert_eq!(
            press(&mut component, store, &[h, j, j, e]),
            Some(Requested::Editor(EditorTarget::NewIssueDescription {
                creation_id
            }))
        );
    }

    #[test]
    fn e_on_the_project_row_requests_nothing() {
        let dispatcher = loaded_dispatcher();
        let store = dispatcher.store();
        let mut component = NewIssueComponent::new(ProjectId::new(1), None);
        let j = KeyCode::Char('j');

        // Header -> 状態 -> トラッカー -> 優先度 -> プロジェクト
        assert_eq!(
            press(&mut component, store, &[j, j, j, j, KeyCode::Char('e')]),
            None
        );
    }

    #[test]
    fn enter_on_the_add_attachment_row_requests_a_draft_attachment() {
        let dispatcher = loaded_dispatcher();
        let store = dispatcher.store();
        let mut component = NewIssueComponent::new(ProjectId::new(1), None);
        component.draft().borrow_mut().attachments = vec![draft_attachment("a.png")];
        let j = KeyCode::Char('j');
        // Header -> Property(左カラム6行) -> Body -> 添付ファイル a.png -> 追加行
        press(&mut component, store, &[j; 9]);

        assert_eq!(
            press(&mut component, store, &[KeyCode::Enter]),
            Some(Requested::DraftAttachmentInput)
        );
    }

    #[test]
    fn enter_on_the_parent_row_is_consumed_without_opening_the_parent() {
        let dispatcher = loaded_dispatcher();
        let store = dispatcher.store();
        let mut component = NewIssueComponent::new(ProjectId::new(1), Some(IssueId::new(3)));
        press(&mut component, store, &[KeyCode::Char('j')]);
        // 親Issueの行の「Parent #3」の`#`
        assert_eq!(cursor(&component, store), Position::new(7, 1));

        assert_eq!(
            press(&mut component, store, &[KeyCode::Enter]),
            Some(Requested::Handled)
        );
    }

    #[test]
    fn ctrl_s_requires_a_subject_before_submitting() {
        let dispatcher = loaded_dispatcher();
        let store = dispatcher.store();
        let mut component = NewIssueComponent::new(ProjectId::new(1), None);
        component.draft().borrow_mut().subject = "  ".to_string();

        assert_eq!(
            process(&mut component, store, ctrl_s()),
            Some(Requested::SubjectRequired)
        );
        assert_eq!(
            process(&mut component, store, ctrl_s()),
            Some(Requested::SubjectRequired)
        );
    }

    #[test]
    fn submitting_draft_ignores_edits_until_the_creation_fails() {
        let dispatcher = loaded_dispatcher();
        let store = dispatcher.store();
        let mut component = NewIssueComponent::new(ProjectId::new(1), None);
        component.draft().borrow_mut().subject = "新しいIssue".to_string();
        let e = KeyCode::Char('e');

        assert_eq!(
            process(&mut component, store, ctrl_s()),
            Some(Requested::CreateIssue)
        );
        assert_eq!(
            process(&mut component, store, ctrl_s()),
            Some(Requested::Handled)
        );
        assert_eq!(press(&mut component, store, &[e]), Some(Requested::Handled));

        component.finish_submitting();

        assert_eq!(
            press(&mut component, store, &[e]),
            Some(Requested::Editor(EditorTarget::NewIssueSubject {
                creation_id: component.creation_id()
            }))
        );
    }

    #[test]
    fn submitting_draft_consumes_enter_on_the_add_attachment_row() {
        let dispatcher = loaded_dispatcher();
        let store = dispatcher.store();
        let mut component = NewIssueComponent::new(ProjectId::new(1), None);
        component.draft().borrow_mut().subject = "新しいIssue".to_string();
        press(&mut component, store, &[KeyCode::Char('j'); 8]);
        process(&mut component, store, ctrl_s());

        assert_eq!(
            press(&mut component, store, &[KeyCode::Enter]),
            Some(Requested::Handled)
        );
    }

    #[test]
    fn each_component_has_its_own_creation_id() {
        let first = NewIssueComponent::new(ProjectId::new(1), None);
        let second = NewIssueComponent::new(ProjectId::new(1), None);

        assert_ne!(first.creation_id(), second.creation_id());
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
        assert_eq!(start_date(Some(date)), Ok(()));
        let (_, mut due_date) = component.date_popup(DraftField::DueDate);
        assert_eq!(due_date(Some(date)), Ok(()));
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

    #[test]
    fn date_observers_clear_the_draft_dates_with_none() {
        let component = NewIssueComponent::new(ProjectId::new(1), None);
        {
            let draft = component.draft();
            let mut draft = draft.borrow_mut();
            draft.start_date = Some(crate::test_support::local_date(2026, 11, 21));
            draft.due_date = Some(crate::test_support::local_date(2026, 11, 28));
        }

        let (_, mut start_date) = component.date_popup(DraftField::StartDate);
        assert_eq!(start_date(None), Ok(()));
        let (_, mut due_date) = component.date_popup(DraftField::DueDate);
        assert_eq!(due_date(None), Ok(()));

        let draft = component.draft();
        let draft = draft.borrow();
        assert_eq!(draft.start_date, None);
        assert_eq!(draft.due_date, None);
    }

    fn render_component_snapshot(
        name: &str,
        component: &mut NewIssueComponent,
        store: &Store,
        height: u16,
    ) {
        let area = Rect::new(0, 0, 80, height);
        component.update(store, area);
        render_frame_snapshot(name, area.width, area.height, |frame| {
            component.render(store, frame, frame.area())
        });
    }

    #[test]
    fn snapshot_draft_resolves_names_from_the_store() {
        let dispatcher = loaded_dispatcher();
        let mut component = NewIssueComponent::new(ProjectId::new(1), Some(IssueId::new(3)));
        {
            let draft = component.draft();
            let mut draft = draft.borrow_mut();
            draft.subject = "ログイン画面の不具合".to_string();
            draft.description = "## 再現手順\n\n1. **ログイン**する".to_string();
            draft.tracker_id = Some(TrackerId::new(1));
            draft.priority_id = Some(PriorityId::new(3));
            draft.assigned_to_id = Some(UserId::new(1001));
            draft.start_date = Some(crate::test_support::local_date(2026, 11, 21));
            draft.done_ratio = Some(30);
            draft.estimated_hours = Some(1.5);
            draft.attachments = vec![draft_attachment("screen.png")];
        }

        render_component_snapshot(
            "new_issue_component_resolves_names",
            &mut component,
            dispatcher.store(),
            28,
        );
    }

    #[test]
    fn snapshot_draft_scrolls_to_the_focused_add_attachment_row() {
        let dispatcher = loaded_dispatcher();
        let store = dispatcher.store();
        let mut component = NewIssueComponent::new(ProjectId::new(1), Some(IssueId::new(3)));
        component.draft().borrow_mut().attachments =
            ["a.png", "b.png", "c.png"].map(draft_attachment).into();
        // Header(題名・親) -> Property(左カラム6行) -> Body -> 添付ファイル3件 -> 追加行
        press(&mut component, store, &[KeyCode::Char('j'); 12]);

        render_component_snapshot(
            "new_issue_component_scrolls_to_add_attachment",
            &mut component,
            store,
            14,
        );
    }
}
