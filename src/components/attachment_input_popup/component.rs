use std::path::PathBuf;

use ratatui::style::{Modifier, Style};
use ratatui_textarea::{Input, Key, TextArea};

use super::widget::AttachmentInputPopupWidget;
use crate::components::{ComponentRequest, PopupResponse};
use crate::platform::input::{InputEvent, KeyCode, KeyEvent};
use crate::usecases::{DraftAttachment, UsecaseRequest};
use crate::vos::IssueId;

/// 入力したファイルの送り先。
pub enum AttachmentDestination {
    /// 取得済みのIssueへすぐに添付する。
    Issue(IssueId),
    /// 下書きに積み、作成と同時に添付する。下書きへ積むobserverは開く側が渡す。
    Draft(Box<dyn FnMut(DraftAttachment)>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Field {
    Filename,
    Path,
}

/// 添付ファイルとして送るファイルの名前と、読み込むローカルのパスを入力するpopup。
///
/// どちらかが空のままでは確定しない。
pub struct AttachmentInputPopupComponent<'a> {
    destination: AttachmentDestination,
    filename: TextArea<'a>,
    path: TextArea<'a>,
    focused: Field,
    is_incomplete: bool,
}

impl AttachmentInputPopupComponent<'_> {
    pub fn new(destination: AttachmentDestination) -> Self {
        Self {
            destination,
            filename: Self::textarea(),
            path: Self::textarea(),
            focused: Field::Filename,
            is_incomplete: false,
        }
    }

    fn textarea() -> TextArea<'static> {
        let mut textarea = TextArea::default();
        textarea.set_cursor_line_style(Style::default());
        textarea.set_cursor_style(Style::default().add_modifier(Modifier::REVERSED));
        textarea
    }

    pub fn process_event(&mut self, event: InputEvent) -> Option<PopupResponse> {
        let InputEvent::Key(key) = event;
        match key.code {
            KeyCode::Enter => Some(self.confirm()),
            KeyCode::Esc => Some(PopupResponse::close(ComponentRequest::Handled)),
            KeyCode::Tab | KeyCode::BackTab => {
                self.focused = match self.focused {
                    Field::Filename => Field::Path,
                    Field::Path => Field::Filename,
                };
                Some(PopupResponse::keep(ComponentRequest::Handled))
            }
            KeyCode::Char(_)
            | KeyCode::Backspace
            | KeyCode::Delete
            | KeyCode::Left
            | KeyCode::Right
            | KeyCode::Home
            | KeyCode::End => {
                let textarea = match self.focused {
                    Field::Filename => &mut self.filename,
                    Field::Path => &mut self.path,
                };
                textarea.input(textarea_input(key));
                self.is_incomplete = false;
                Some(PopupResponse::keep(ComponentRequest::Handled))
            }
        }
    }

    pub fn create_widget<'b>(&'b self) -> AttachmentInputPopupWidget<'b> {
        AttachmentInputPopupWidget::new(
            &self.filename,
            &self.path,
            self.focused,
            self.is_incomplete,
        )
    }

    fn confirm(&mut self) -> PopupResponse {
        let filename = self.filename.lines()[0].clone();
        let path = self.path.lines()[0].clone();
        if filename.is_empty() || path.is_empty() {
            self.is_incomplete = true;
            return PopupResponse::keep(ComponentRequest::Handled);
        }
        let path = PathBuf::from(path);
        match &mut self.destination {
            AttachmentDestination::Issue(issue_id) => PopupResponse::close(
                ComponentRequest::Usecase(UsecaseRequest::StartAttachmentUpload {
                    issue_id: *issue_id,
                    filename,
                    path,
                }),
            ),
            AttachmentDestination::Draft(observer) => {
                observer(DraftAttachment { filename, path });
                PopupResponse::close(ComponentRequest::Handled)
            }
        }
    }
}

// Componentの入力をplatform非依存に保ち、Textareaへ渡すこの境界でだけ専用型へ変換する。
fn textarea_input(key: KeyEvent) -> Input {
    let textarea_key = match key.code {
        KeyCode::Char(c) => Key::Char(c),
        KeyCode::Backspace => Key::Backspace,
        KeyCode::Delete => Key::Delete,
        KeyCode::Left => Key::Left,
        KeyCode::Right => Key::Right,
        KeyCode::Home => Key::Home,
        KeyCode::End => Key::End,
        KeyCode::Enter | KeyCode::Esc | KeyCode::Tab | KeyCode::BackTab => {
            unreachable!("popup handles {:?} before text input", key.code)
        }
    };
    Input {
        key: textarea_key,
        ctrl: key.modifiers.is_control(),
        alt: false,
        shift: key.modifiers.is_shift(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::input::KeyModifiers;
    use crate::test_support::render_snapshot;

    fn key_event(code: KeyCode) -> InputEvent {
        InputEvent::Key(KeyEvent::new(code, KeyModifiers::none()))
    }

    fn issue_component() -> AttachmentInputPopupComponent<'static> {
        AttachmentInputPopupComponent::new(AttachmentDestination::Issue(IssueId::new(3)))
    }

    fn type_text(component: &mut AttachmentInputPopupComponent<'_>, text: &str) {
        for c in text.chars() {
            component.process_event(key_event(KeyCode::Char(c)));
        }
    }

    fn fill_in(component: &mut AttachmentInputPopupComponent<'_>) {
        type_text(component, "screen.png");
        component.process_event(key_event(KeyCode::Tab));
        type_text(component, "/tmp/q.png");
    }

    #[test]
    fn enter_for_an_issue_requests_the_upload_and_closes() {
        let mut component = issue_component();
        fill_in(&mut component);

        let result = component.process_event(key_event(KeyCode::Enter));

        let Some(PopupResponse {
            request: ComponentRequest::Usecase(request),
            keep: false,
        }) = result
        else {
            panic!("expected an upload request that closes the popup");
        };
        assert_eq!(
            request,
            UsecaseRequest::StartAttachmentUpload {
                issue_id: IssueId::new(3),
                filename: "screen.png".to_string(),
                path: PathBuf::from("/tmp/q.png"),
            }
        );
    }

    #[test]
    fn enter_for_a_draft_passes_the_file_to_the_observer_and_closes() {
        let received = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let mut component = AttachmentInputPopupComponent::new(AttachmentDestination::Draft({
            let received = received.clone();
            Box::new(move |attachment| received.borrow_mut().push(attachment))
        }));
        fill_in(&mut component);

        let result = component.process_event(key_event(KeyCode::Enter));

        assert!(matches!(
            result,
            Some(PopupResponse {
                request: ComponentRequest::Handled,
                keep: false
            })
        ));
        assert_eq!(
            *received.borrow(),
            vec![DraftAttachment {
                filename: "screen.png".to_string(),
                path: PathBuf::from("/tmp/q.png"),
            }]
        );
    }

    #[test]
    fn enter_with_an_empty_field_keeps_the_popup_open_until_edited() {
        let mut component = issue_component();
        type_text(&mut component, "screen.png");

        let result = component.process_event(key_event(KeyCode::Enter));

        assert!(matches!(
            result,
            Some(PopupResponse {
                request: ComponentRequest::Handled,
                keep: true
            })
        ));
        assert!(component.is_incomplete);
        component.process_event(key_event(KeyCode::Tab));
        type_text(&mut component, "/");
        assert!(!component.is_incomplete);
    }

    #[test]
    fn q_is_typed_and_esc_cancels() {
        let mut component = issue_component();

        type_text(&mut component, "q");
        let result = component.process_event(key_event(KeyCode::Esc));

        assert_eq!(component.filename.lines()[0], "q");
        assert!(matches!(
            result,
            Some(PopupResponse {
                request: ComponentRequest::Handled,
                keep: false
            })
        ));
    }

    #[test]
    fn snapshot_attachment_input_popup_incomplete() {
        let mut component = issue_component();
        type_text(&mut component, "screen.png");
        component.process_event(key_event(KeyCode::Tab));
        component.process_event(key_event(KeyCode::Enter));

        render_snapshot(
            "attachment_input_popup_incomplete",
            60,
            14,
            component.create_widget(),
        );
    }
}
