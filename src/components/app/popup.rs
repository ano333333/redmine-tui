//! popup stackへのpopupの積み下ろし、最前面popupへの入力の受け渡し、popupの描画。

use std::cell::RefCell;

use ratatui::Frame;
use ratatui::layout::Rect;

use crate::components::attachment_input_popup::{
    AttachmentDestination, AttachmentInputPopupComponent,
};
use crate::components::date_picker_popup::component::DatePickerPopupComponent;
use crate::components::issue_property_conflict_popup::IssuePropertyConflictComponent;
use crate::components::issue_select_popup::component::IssueSelectPopupComponent;
use crate::components::journal_delete_popup::JournalDeletePopupComponent;
use crate::components::number_input_popup::NumberInputPopupComponent;
use crate::components::remote_journal_conflict_popup::RemoteJournalConflictComponent;
use crate::components::select_box_popup::{EventProcessResult, SelectBoxPopupComponent};
use crate::components::spent_time_input_popup::SpentTimeInputPopupComponent;
use crate::components::{
    ComponentRequest, PopupRequest, PopupResponse, RequestSink, SelectionTarget, ToastRequest,
};
use crate::platform::input::InputEvent;
use crate::stores::{Dispatcher, Store};
use crate::vos::IssueId;

use super::{AppComponent, PopupComponent};
use crate::components::issue::IssueComponent;

pub(super) enum PopupResult {
    Request(PopupResponse),
    Selected {
        target: SelectionTarget,
        value: Option<u32>,
    },
}

impl AppComponent<'_> {
    pub(super) fn handle_popup_result(&mut self, result: PopupResult, sink: &mut RequestSink) {
        match result {
            PopupResult::Request(response) => {
                if !response.keep {
                    self.popup_components.pop_back();
                }
                self.handle_component_request(response.request, sink);
            }
            PopupResult::Selected { target, value } => {
                self.popup_components.pop_back();
                if let Err(toast) = self.apply_selection(target, value) {
                    self.push_toast(toast);
                }
            }
        }
    }

    pub(super) fn open_issue_select_popup(
        &mut self,
        focused_issue_id: Option<IssueId>,
        sink: &mut RequestSink,
    ) {
        let popup = {
            let dispatcher = self.dispatcher.borrow();
            IssueSelectPopupComponent::new(dispatcher.store(), focused_issue_id, sink)
        };
        self.popup_components
            .push_back(PopupComponent::IssueSelect(popup));
    }

    pub(super) fn push_attachment_input_popup(&mut self, destination: AttachmentDestination) {
        self.popup_components
            .push_back(PopupComponent::AttachmentInput(
                AttachmentInputPopupComponent::new(destination),
            ));
    }

    fn apply_selection(
        &mut self,
        target: SelectionTarget,
        value: Option<u32>,
    ) -> Result<(), ToastRequest> {
        match target {
            SelectionTarget::Issue { id, field } => super::selection::apply_issue_selection(
                &mut self.dispatcher.borrow_mut(),
                id,
                field,
                value,
            ),
            SelectionTarget::CustomField {
                issue_id,
                id,
                candidates,
                ..
            } => {
                return super::selection::apply_custom_field_selection(
                    &mut self.dispatcher.borrow_mut(),
                    issue_id,
                    id,
                    &candidates,
                    value,
                );
            }
            SelectionTarget::Draft(field) => {
                if let Some(component) =
                    self.main_component.as_ref().and_then(IssueComponent::draft)
                {
                    component.apply_selection(field, value);
                }
            }
            SelectionTarget::Activity => {
                if let Some(PopupComponent::SpentTimeInput(component)) =
                    self.popup_components.back_mut()
                {
                    component.select_activity(value);
                }
            }
        }
        Ok(())
    }

    pub(super) fn push_popup(&mut self, popup: PopupRequest) {
        let popup_component = match popup {
            PopupRequest::SelectBox {
                items,
                focused_index,
                include_none,
                target,
            } => PopupComponent::SelectBox(
                SelectBoxPopupComponent::new(
                    super::selection::selection_title(&target),
                    items,
                    focused_index,
                    include_none,
                ),
                target,
            ),
            PopupRequest::DatePicker {
                selected_date,
                observer,
            } => PopupComponent::DatePicker(DatePickerPopupComponent::new(selected_date, observer)),
            PopupRequest::NumberInput {
                title,
                value,
                observer,
            } => {
                PopupComponent::NumberInput(NumberInputPopupComponent::new(title, value, observer))
            }
            PopupRequest::NumberTextInput {
                title,
                kind,
                initial_text,
                observer,
            } => PopupComponent::NumberInput(NumberInputPopupComponent::for_text(
                title,
                kind,
                initial_text,
                observer,
            )),
            PopupRequest::SpentTimeInput => PopupComponent::SpentTimeInput(
                SpentTimeInputPopupComponent::new(self.dispatcher.borrow().store()),
            ),
            PopupRequest::AttachmentInput { issue_id } => {
                self.push_attachment_input_popup(AttachmentDestination::Issue(issue_id));
                return;
            }
            PopupRequest::DraftAttachmentInput { observer } => {
                self.push_attachment_input_popup(AttachmentDestination::Draft(observer));
                return;
            }
            PopupRequest::JournalDelete(target) => {
                PopupComponent::JournalDelete(JournalDeletePopupComponent::new(target))
            }
        };
        self.popup_components.push_back(popup_component);
    }

    pub(super) fn open_issue_property_conflict_popup_if_needed(&mut self, store: &Store) {
        if let Some(issue_id) = self.shown_issue_id()
            && let Some((server_issue, conflicts)) = store.try_get_issue_upload_conflict(issue_id)
            && !self.popup_components.iter().any(|popup| {
                matches!(
                    popup,
                    PopupComponent::IssuePropertyConflict(component)
                        if component.issue_id() == issue_id
                )
            })
        {
            self.popup_components
                .push_back(PopupComponent::IssuePropertyConflict(
                    IssuePropertyConflictComponent::new(
                        issue_id,
                        server_issue.clone(),
                        conflicts.to_vec(),
                    ),
                ));
        }
    }

    pub(super) fn open_remote_journal_conflict_popups_if_needed(&mut self, store: &Store) {
        if let Some(issue_id) = self.shown_issue_id() {
            for entry in store.get_remote_journals(issue_id) {
                let journal_id = entry.journal.id;
                let Some((diff, conflict)) =
                    store.try_get_remote_journal_upload_conflict(issue_id, journal_id)
                else {
                    continue;
                };
                if !self.popup_components.iter().any(|popup| {
                    matches!(
                        popup,
                        PopupComponent::RemoteJournalConflict(component)
                            if component.issue_id() == issue_id
                                && component.journal_id() == journal_id
                    )
                }) {
                    let diff = diff.clone();
                    let conflict = conflict.clone();
                    self.popup_components
                        .push_back(PopupComponent::RemoteJournalConflict(
                            RemoteJournalConflictComponent::new(
                                issue_id,
                                journal_id,
                                diff,
                                conflict.server_notes.clone(),
                            ),
                        ));
                }
            }
        }
    }

    pub(super) fn render_popup_component(&self, frame: &mut Frame, area: Rect, store: &Store) {
        for popup_component in &self.popup_components {
            match popup_component {
                PopupComponent::AttachmentInput(component) => {
                    let widget = component.create_widget();
                    frame.render_widget(widget, area);
                }
                PopupComponent::SelectBox(popup_component, _) => {
                    let widget = popup_component.create_widget();
                    frame.render_widget(widget, area);
                }
                PopupComponent::SpentTimeInput(popup_component) => {
                    let widget = popup_component.create_widget(store);
                    frame.render_widget(widget, area);
                }
                PopupComponent::DatePicker(popup_component) => {
                    let widget = popup_component.create_widget();
                    frame.render_widget(widget, area);
                }
                PopupComponent::NumberInput(popup_component) => {
                    let widget = popup_component.create_widget();
                    frame.render_widget(widget, area);
                }
                PopupComponent::IssueSelect(popup_component) => {
                    let widget = popup_component.create_widget(store);
                    frame.render_widget(widget, area);
                }
                PopupComponent::IssuePropertyConflict(component) => {
                    let widget = component.create_widget(store, area);
                    frame.render_widget(widget, area);
                }
                PopupComponent::RemoteJournalConflict(component) => {
                    let widget = component.create_widget(area);
                    frame.render_widget(widget, area);
                }
                PopupComponent::JournalDelete(component) => {
                    let widget = component.create_widget();
                    frame.render_widget(widget, area);
                }
            }
        }
    }
}

impl PopupComponent<'_> {
    /// observerが`dispatcher`を借りることがあるため、Storeを読むpopupの間だけ借りる。
    pub(super) fn process_event(
        &mut self,
        event: InputEvent,
        dispatcher: &RefCell<Dispatcher>,
    ) -> Option<PopupResult> {
        match self {
            Self::AttachmentInput(component) => component.process_event(event),
            Self::SelectBox(component, target) => Some(match component.process_event(event)? {
                EventProcessResult::Selected(value) => {
                    return Some(PopupResult::Selected {
                        target: target.clone(),
                        value,
                    });
                }
                EventProcessResult::Cancelled => PopupResponse::close(ComponentRequest::Handled),
                EventProcessResult::Handled => PopupResponse::keep(ComponentRequest::Handled),
            }),
            Self::SpentTimeInput(component) => {
                component.process_event(event, dispatcher.borrow().store())
            }
            Self::DatePicker(component) => component.process_event(event),
            Self::NumberInput(component) => component.process_event(event),
            Self::IssueSelect(component) => {
                component.process_event(event, dispatcher.borrow().store())
            }
            Self::IssuePropertyConflict(component) => component.process_event(event),
            Self::RemoteJournalConflict(component) => component.process_event(event),
            Self::JournalDelete(component) => component.process_event(event, dispatcher),
        }
        .map(PopupResult::Request)
    }
}
