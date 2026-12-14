//! 新規Issue画面の操作結果に応じたeditor・popupの起動と作成要求。

use std::cell::RefCell;
use std::rc::Rc;

use crate::components::RequestSink;
use crate::components::attachment_input_popup::AttachmentDestination;
use crate::components::date_picker_popup::component::DatePickerPopupComponent;
use crate::components::new_issue::{
    DraftField, EventProcessResult as NewIssueEventProcessResult, NewIssueComponent,
};
use crate::components::number_input_popup::NumberInputPopupComponent;
use crate::components::select_box_popup::SelectBoxPopupComponent;
use crate::i18n::tr;
use crate::platform::input::InputEvent;
use crate::usecases::{IssueCreationId, UsecaseRequest};

use super::{AppComponent, MainComponent, PendingEditorContext, PopupComponent};

impl AppComponent<'_> {
    /// NewIssueComponentへイベントを渡し、結果に応じてpopupを開く。
    /// NewIssueComponentがイベントを使った場合にtrueを返す。
    pub(super) fn process_new_issue_event(
        &mut self,
        event: InputEvent,
        sink: &mut RequestSink,
    ) -> bool {
        let Some(MainComponent::NewIssue(new_issue_component)) = &mut self.main_component else {
            unreachable!("caller checked that NewIssueComponent exists");
        };
        let Some(result) = new_issue_component.process_event(&event) else {
            return false;
        };
        let creation_id = new_issue_component.creation_id();
        let draft = new_issue_component.draft();
        match result {
            NewIssueEventProcessResult::EditFieldRequested { field } => {
                let (context, initial_text) = match field {
                    DraftField::Subject => (
                        PendingEditorContext::NewIssueSubject { creation_id },
                        draft.borrow().subject.clone(),
                    ),
                    DraftField::Description => (
                        PendingEditorContext::NewIssueDescription { creation_id },
                        draft.borrow().description.clone(),
                    ),
                    DraftField::StartDate | DraftField::DueDate => {
                        let (selected_date, observer) = new_issue_component.date_popup(field);
                        self.popup_components.push_back(Rc::new(RefCell::new(
                            PopupComponent::DatePicker(DatePickerPopupComponent::new(
                                selected_date,
                                observer,
                            )),
                        )));
                        return true;
                    }
                    DraftField::EstimatedHours => {
                        let (estimated_hours, observer) =
                            new_issue_component.estimated_hours_popup();
                        self.popup_components.push_back(Rc::new(RefCell::new(
                            PopupComponent::NumberInput(NumberInputPopupComponent::new(
                                tr!("property-estimated-hours"),
                                estimated_hours,
                                observer,
                            )),
                        )));
                        return true;
                    }
                    field => {
                        let select_box = {
                            let dispatcher = self.dispatcher.borrow();
                            new_issue_component.select_box(dispatcher.store(), field)
                        };
                        if let Some(select_box) = select_box {
                            let popup = SelectBoxPopupComponent::new(
                                &select_box.items,
                                select_box.focused_index.unwrap_or(0),
                                true,
                                select_box.observer,
                            );
                            let popup = if select_box.focused_index.is_none() {
                                popup.focus_none_choice()
                            } else {
                                popup
                            };
                            self.popup_components
                                .push_back(Rc::new(RefCell::new(PopupComponent::SelectBox(popup))));
                        }
                        return true;
                    }
                };
                self.start_editing(context, initial_text, sink);
            }
            NewIssueEventProcessResult::SubmitRequested => {
                let draft = draft.borrow().clone();
                sink.request_usecase(UsecaseRequest::CreateIssue { creation_id, draft });
            }
            NewIssueEventProcessResult::SubjectRequired => {
                self.toast_list.push_new_issue_subject_required();
            }
            NewIssueEventProcessResult::AddAttachmentRequested => {
                self.push_attachment_input_popup(AttachmentDestination::Draft(Box::new(
                    move |attachment| draft.borrow_mut().attachments.push(attachment),
                )));
            }
            NewIssueEventProcessResult::OpenIssueSelectPopup => {
                self.open_issue_select_popup(None, sink);
            }
            NewIssueEventProcessResult::Handled => {}
        }
        true
    }

    /// 表示中の新規作成画面が`creation_id`の下書きなら返す。
    pub(super) fn new_issue_component_mut(
        &mut self,
        creation_id: IssueCreationId,
    ) -> Option<&mut NewIssueComponent> {
        match &mut self.main_component {
            Some(MainComponent::NewIssue(new_issue_component))
                if new_issue_component.creation_id() == creation_id =>
            {
                Some(new_issue_component)
            }
            _ => None,
        }
    }
}
