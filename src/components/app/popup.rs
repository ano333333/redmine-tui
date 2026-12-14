//! popup stackへのpopupの積み下ろし、最前面popupへの入力の受け渡し、popupの描画。

use std::cell::RefCell;
use std::rc::Rc;

use ratatui::Frame;
use ratatui::layout::Rect;

use crate::components::attachment_input_popup::{
    AttachmentInputPopupComponent, EventProcessResult as AttachmentInputPopupEventProcessResult,
};
use crate::components::date_picker_popup::component::{
    DatePickerPopupComponent, EventProcessResult as DatePickerPopupEventProcessResult,
};
use crate::components::issue_property_conflict_popup::{
    EventProcessResult as IssuePropertyConflictEventProcessResult, IssuePropertyConflictComponent,
};
use crate::components::issue_select_popup::component::EventProcessResult as IssueSelectPopupEventProcessResult;
use crate::components::issue_select_popup::component::IssueSelectPopupComponent;
use crate::components::new_issue::NewIssueComponent;
use crate::components::number_input_popup::{
    EventProcessResult as NumberInputPopupEventProcessResult, NumberInputPopupComponent,
};
use crate::components::remote_journal_conflict_popup::{
    EventProcessResult as RemoteJournalConflictEventProcessResult, RemoteJournalConflictComponent,
};
use crate::components::select_box_popup::{
    EventProcessResult as SelectBoxPopupEventProcessResult, SelectBoxPopupComponent,
};
use crate::components::spent_time_input_popup::{
    EventProcessResult as SpentTimeInputPopupEventProcessResult, SpentTimeInputPopupComponent,
};
use crate::components::{PopupRequest, RequestSink};
use crate::platform::input::InputEvent;
use crate::stores::{Dispatcher, Store};
use crate::usecases::{DraftAttachment, UsecaseRequest};
use crate::vos::{EntityIdValue, IssueId, TimeEntityActivityId};

use super::{AppComponent, AttachmentDestination, MainComponent, PopupComponent};

impl<'a> AppComponent<'a> {
    /// 最前面のpopupへイベントを渡し、結果に応じてpopup stackを更新する。
    /// popupがイベントを使った場合にtrueを返す。
    pub(super) fn process_popup_event(
        &mut self,
        event: InputEvent,
        dispatcher: Rc<RefCell<Dispatcher>>,
        sink: &mut RequestSink,
    ) -> bool {
        let popup_component_rc = self
            .popup_components
            .back()
            .expect("caller checked that a popup exists")
            .clone();
        match &mut *(popup_component_rc.borrow_mut()) {
            PopupComponent::AttachmentInput {
                destination,
                component,
            } => {
                let Some(result) = component.process_event(event) else {
                    return false;
                };
                match result {
                    AttachmentInputPopupEventProcessResult::Entered { filename, path } => {
                        match destination {
                            AttachmentDestination::Issue(issue_id) => {
                                sink.request_usecase(UsecaseRequest::StartAttachmentUpload {
                                    issue_id: *issue_id,
                                    filename,
                                    path,
                                });
                            }
                            AttachmentDestination::Draft(draft) => {
                                draft
                                    .borrow_mut()
                                    .attachments
                                    .push(DraftAttachment { filename, path });
                            }
                        }
                        self.popup_components.pop_back();
                    }
                    AttachmentInputPopupEventProcessResult::Canceled => {
                        self.popup_components.pop_back();
                    }
                    AttachmentInputPopupEventProcessResult::Handled => {}
                }
            }
            PopupComponent::SelectBox(popup_component) => {
                let Some(result) = popup_component.process_event(event) else {
                    return false;
                };
                match result {
                    SelectBoxPopupEventProcessResult::Entered
                    | SelectBoxPopupEventProcessResult::Quited => {
                        self.popup_components.pop_back();
                    }
                    SelectBoxPopupEventProcessResult::Handled => {}
                }
            }
            PopupComponent::SpentTimeInput(popup_component) => {
                let Some(result) = popup_component.process_event(event) else {
                    return false;
                };
                match result {
                    SpentTimeInputPopupEventProcessResult::Quited => {
                        self.popup_components.pop_back();
                    }
                    SpentTimeInputPopupEventProcessResult::OpenTimeEntityActivitiesPopup => {
                        let popup_component = Self::create_spent_time_input_popup_component(
                            dispatcher.clone(),
                            popup_component_rc.clone(),
                        );
                        self.popup_components.push_back(popup_component);
                    }
                    SpentTimeInputPopupEventProcessResult::Submited => {
                        // FIXME: Storeの更新
                        self.popup_components.pop_back();
                    }
                    SpentTimeInputPopupEventProcessResult::Handled => {}
                }
            }
            PopupComponent::DatePicker(popup_component) => {
                let Some(result) = popup_component.process_event(event) else {
                    return false;
                };
                match result {
                    DatePickerPopupEventProcessResult::Entered
                    | DatePickerPopupEventProcessResult::Canceled => {
                        self.popup_components.pop_back();
                    }
                    DatePickerPopupEventProcessResult::Handled => {}
                }
            }
            PopupComponent::NumberInput(popup_component) => {
                let Some(result) = popup_component.process_event(event) else {
                    return false;
                };
                match result {
                    NumberInputPopupEventProcessResult::Entered
                    | NumberInputPopupEventProcessResult::Canceled => {
                        self.popup_components.pop_back();
                    }
                    NumberInputPopupEventProcessResult::Handled => {}
                }
            }
            PopupComponent::IssueSelect(popup_component) => {
                let result = {
                    let dispatcher = dispatcher.borrow();
                    popup_component.process_event(event, dispatcher.store(), sink)
                };
                let Some(result) = result else {
                    return false;
                };
                match result {
                    IssueSelectPopupEventProcessResult::Selected { issue_id } => {
                        self.select_issue(issue_id, sink);
                    }
                    IssueSelectPopupEventProcessResult::CreateRequested { project_id } => {
                        self.popup_components.pop_back();
                        self.main_component = Some(MainComponent::NewIssue(
                            NewIssueComponent::new(project_id, None),
                        ));
                    }
                    IssueSelectPopupEventProcessResult::Quited => {
                        self.close_issue_select_popup();
                    }
                    IssueSelectPopupEventProcessResult::Handled => {}
                }
            }
            PopupComponent::IssuePropertyConflict {
                issue_id,
                component,
            } => {
                let Some(result) = component.process_event(event) else {
                    return false;
                };
                match result {
                    IssuePropertyConflictEventProcessResult::Canceled => {
                        sink.request_usecase(UsecaseRequest::CancelIssueUpload { id: *issue_id });
                        self.popup_components.pop_back();
                    }
                    IssuePropertyConflictEventProcessResult::Continued { diffs } => {
                        sink.request_usecase(UsecaseRequest::ContinueIssueUpload {
                            id: *issue_id,
                            selected_local_diffs: diffs,
                        });
                        self.popup_components.pop_back();
                    }
                    IssuePropertyConflictEventProcessResult::Handled => {}
                }
            }
            PopupComponent::RemoteJournalConflict {
                issue_id,
                journal_id,
                component,
            } => {
                let Some(result) = component.process_event(event) else {
                    return false;
                };
                match result {
                    RemoteJournalConflictEventProcessResult::Canceled => {
                        sink.request_usecase(UsecaseRequest::CancelRemoteJournalUpload {
                            issue_id: *issue_id,
                            journal_id: *journal_id,
                        });
                        self.popup_components.pop_back();
                    }
                    RemoteJournalConflictEventProcessResult::Continued { resolved_notes } => {
                        sink.request_usecase(UsecaseRequest::ContinueRemoteJournalUpload {
                            issue_id: *issue_id,
                            journal_id: *journal_id,
                            resolved_notes,
                        });
                        self.popup_components.pop_back();
                    }
                    RemoteJournalConflictEventProcessResult::Handled => {}
                }
            }
        }
        true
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
            .push_back(Rc::new(RefCell::new(PopupComponent::IssueSelect(popup))));
    }

    fn close_issue_select_popup(&mut self) {
        self.popup_components.pop_back();
    }

    pub(super) fn push_attachment_input_popup(&mut self, destination: AttachmentDestination) {
        self.popup_components
            .push_back(Rc::new(RefCell::new(PopupComponent::AttachmentInput {
                destination,
                component: AttachmentInputPopupComponent::new(),
            })));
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
        self.popup_components
            .push_back(Rc::new(RefCell::new(popup_component)));
    }

    pub(super) fn open_issue_property_conflict_popup_if_needed(&mut self, store: &Store) {
        if let Some(issue_component) = self.issue_component()
            && let Some((server_issue, conflicts)) =
                store.try_get_issue_upload_conflict(issue_component.issue_id())
            && !self.popup_components.iter().any(|popup| {
                matches!(
                    &*popup.borrow(),
                    PopupComponent::IssuePropertyConflict { issue_id, .. }
                        if *issue_id == issue_component.issue_id()
                )
            })
        {
            self.popup_components.push_back(Rc::new(RefCell::new(
                PopupComponent::IssuePropertyConflict {
                    issue_id: issue_component.issue_id(),
                    component: IssuePropertyConflictComponent::new(
                        server_issue.clone(),
                        conflicts.to_vec(),
                    ),
                },
            )));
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
                        &*popup.borrow(),
                        PopupComponent::RemoteJournalConflict {
                            issue_id: popup_issue_id,
                            journal_id: popup_journal_id,
                            ..
                        }
                            if *popup_issue_id == issue_id
                                && *popup_journal_id == journal_id
                    )
                }) {
                    let diff = diff.clone();
                    let conflict = conflict.clone();
                    self.popup_components.push_back(Rc::new(RefCell::new(
                        PopupComponent::RemoteJournalConflict {
                            issue_id,
                            journal_id,
                            component: RemoteJournalConflictComponent::new(
                                diff,
                                conflict.server_notes.clone(),
                            ),
                        },
                    )));
                }
            }
        }
    }

    pub(super) fn render_popup_component(&self, frame: &mut Frame, area: Rect, store: &Store) {
        for popup_component in &self.popup_components {
            let popup_component = popup_component.clone();
            match &mut *(popup_component.borrow_mut()) {
                PopupComponent::AttachmentInput { component, .. } => {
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
                PopupComponent::IssuePropertyConflict { component, .. } => {
                    let widget = component.create_widget(area);
                    frame.render_widget(widget, area);
                }
                PopupComponent::RemoteJournalConflict { component, .. } => {
                    let widget = component.create_widget(area);
                    frame.render_widget(widget, area);
                }
            }
        }
    }

    fn create_spent_time_input_popup_component(
        dispatcher: Rc<RefCell<Dispatcher>>,
        popup_component: Rc<RefCell<PopupComponent<'a>>>,
    ) -> Rc<RefCell<PopupComponent<'a>>> {
        let dispatcher = dispatcher.borrow();
        let acts = dispatcher.store().get_time_entity_activities();
        let act_names = acts
            .iter()
            .map(|(id, status)| (id.get(), status.name.clone()))
            .collect::<Vec<_>>();
        let focused_index = acts
            .iter()
            .enumerate()
            .find(|(_, (_, act))| act.is_default)
            .map_or(0, |(id, _)| id);
        drop(dispatcher);
        let popup_component_weak = Rc::downgrade(&popup_component);
        Rc::new(RefCell::new(PopupComponent::SelectBox(
            SelectBoxPopupComponent::new(
                &act_names,
                focused_index,
                false,
                Box::new(move |act_id| {
                    if let (Some(act_id), Some(popup_component)) =
                        (act_id, popup_component_weak.upgrade())
                    {
                        let popup_component = &mut *popup_component.borrow_mut();
                        if let PopupComponent::SpentTimeInput(popup_component) = popup_component {
                            popup_component.on_time_entity_activity_selected(
                                TimeEntityActivityId::new(act_id),
                            );
                        }
                    }
                }),
            ),
        )))
    }
}
