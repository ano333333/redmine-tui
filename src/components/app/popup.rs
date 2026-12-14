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
use crate::components::number_input_popup::NumberInputPopupComponent;
use crate::components::remote_journal_conflict_popup::RemoteJournalConflictComponent;
use crate::components::select_box_popup::SelectBoxPopupComponent;
use crate::components::spent_time_input_popup::SpentTimeInputPopupComponent;
use crate::components::{PopupRequest, PopupResponse, RequestSink};
use crate::platform::input::InputEvent;
use crate::stores::{Dispatcher, Store};
use crate::vos::IssueId;

use super::{AppComponent, PopupComponent};

impl AppComponent<'_> {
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

    pub(super) fn push_popup(&mut self, popup: PopupRequest) {
        let popup_component = match popup {
            PopupRequest::SelectBox {
                items,
                focused_index,
                include_none,
                observer,
            } => PopupComponent::SelectBox(SelectBoxPopupComponent::new(
                &items,
                focused_index,
                include_none,
                observer,
            )),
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
            PopupRequest::SpentTimeInput => PopupComponent::SpentTimeInput(
                SpentTimeInputPopupComponent::new(self.dispatcher.borrow().store()),
            ),
            PopupRequest::AttachmentInput { issue_id } => {
                self.push_attachment_input_popup(AttachmentDestination::Issue(issue_id));
                return;
            }
        };
        self.popup_components.push_back(popup_component);
    }

    pub(super) fn open_issue_property_conflict_popup_if_needed(&mut self, store: &Store) {
        if let Some(issue_component) = self.issue_component()
            && let Some((server_issue, conflicts)) =
                store.try_get_issue_upload_conflict(issue_component.issue_id())
            && !self.popup_components.iter().any(|popup| {
                matches!(
                    popup,
                    PopupComponent::IssuePropertyConflict(component)
                        if component.issue_id() == issue_component.issue_id()
                )
            })
        {
            self.popup_components
                .push_back(PopupComponent::IssuePropertyConflict(
                    IssuePropertyConflictComponent::new(
                        issue_component.issue_id(),
                        server_issue.clone(),
                        conflicts.to_vec(),
                    ),
                ));
        }
    }

    pub(super) fn open_remote_journal_conflict_popups_if_needed(&mut self, store: &Store) {
        if let Some(issue_component) = self.issue_component() {
            let issue_id = issue_component.issue_id();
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
                PopupComponent::SelectBox(popup_component) => {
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
                    let widget = component.create_widget(area);
                    frame.render_widget(widget, area);
                }
                PopupComponent::RemoteJournalConflict(component) => {
                    let widget = component.create_widget(area);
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
    ) -> Option<PopupResponse> {
        match self {
            Self::AttachmentInput(component) => component.process_event(event),
            Self::SelectBox(component) => component.process_event(event),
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
        }
    }
}
