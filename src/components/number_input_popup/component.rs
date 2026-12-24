use ratatui::style::{Modifier, Style};
use ratatui_textarea::{Input, Key, TextArea};

use super::widget::NumberInputPopupWidget;
use crate::components::{ComponentRequest, NumberTextKind, PopupObserver, PopupResponse};
use crate::i18n::tr;
use crate::platform::input::{InputEvent, KeyCode, KeyEvent};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Confirm,
    Cancel,
    InputKey(KeyEvent),
}

/// 数値を1つ入力するpopup。空欄での確定は値なし(None)として扱う。
pub struct NumberInputPopupComponent<'a> {
    title: String,
    textarea: TextArea<'a>,
    accepts_sign: bool,
    kind: NumberTextKind,
    /// 直前の確定で値を受け付けなかった理由。
    error: Option<String>,
    observer: PopupObserver<'a, String>,
}

impl<'a> NumberInputPopupComponent<'a> {
    /// 0以上の数を入力する。
    pub fn new(
        title: String,
        value: Option<f64>,
        mut observer: Box<dyn FnMut(Option<f64>) + 'a>,
    ) -> Self {
        Self::with_accepted_chars(
            title,
            value.map(|value| value.to_string()).unwrap_or_default(),
            /* accepts_sign = */ false,
            NumberTextKind::Decimal,
            Box::new(move |text| {
                observer(text.map(|text| {
                    text.parse()
                        .expect("confirmed text is checked to be a number")
                }));
                Ok(())
            }),
        )
    }

    /// 負の数も受け付け、入力した文字列を`observer`へ渡す。数値に変換しないため、桁や表記が変わらない。
    ///
    /// `initial_text`は`kind`の数でなくてもよく、確定するときに確かめる。
    pub fn for_text(
        title: String,
        kind: NumberTextKind,
        initial_text: String,
        observer: PopupObserver<'a, String>,
    ) -> Self {
        Self::with_accepted_chars(
            title,
            initial_text,
            /* accepts_sign = */ true,
            kind,
            observer,
        )
    }

    fn with_accepted_chars(
        title: String,
        initial_text: String,
        accepts_sign: bool,
        kind: NumberTextKind,
        observer: PopupObserver<'a, String>,
    ) -> Self {
        let mut textarea = TextArea::default();
        textarea.set_cursor_line_style(Style::default());
        textarea.set_cursor_style(Style::default().add_modifier(Modifier::REVERSED));
        textarea.insert_str(initial_text);

        Self {
            title,
            textarea,
            accepts_sign,
            kind,
            error: None,
            observer,
        }
    }

    pub fn process_event(&mut self, event: InputEvent) -> Option<PopupResponse> {
        let InputEvent::Key(key) = event;

        let action = self.interpret_key_event(key)?;
        self.process_action(action)
    }

    pub fn create_widget<'b>(&'b self) -> NumberInputPopupWidget<'b> {
        NumberInputPopupWidget::new(&self.title, &self.textarea, self.error.as_deref())
    }

    fn interpret_key_event(&self, key: KeyEvent) -> Option<Action> {
        match key.code {
            KeyCode::Enter => Some(Action::Confirm),
            // 数値入力でqは使わないため、SelectBoxPopupと同じく閉じる操作に割り当てる
            KeyCode::Esc | KeyCode::Char('q') => Some(Action::Cancel),
            KeyCode::Char(c) if c.is_ascii_digit() => Some(Action::InputKey(key)),
            // 小数点は整数部の後ろに1つだけ受け付ける
            KeyCode::Char('.')
                if self.kind == NumberTextKind::Decimal
                    && self.textarea.cursor().1 > 0
                    && !self.textarea.lines()[0].contains('.') =>
            {
                Some(Action::InputKey(key))
            }
            KeyCode::Char('-')
                if self.accepts_sign
                    && self.textarea.cursor().1 == 0
                    && !self.textarea.lines()[0].starts_with(['-', '+']) =>
            {
                Some(Action::InputKey(key))
            }
            KeyCode::Backspace
            | KeyCode::Delete
            | KeyCode::Left
            | KeyCode::Right
            | KeyCode::Home
            | KeyCode::End => Some(Action::InputKey(key)),
            _ => None,
        }
    }

    // Componentの入力をplatform非依存に保ち、Textareaへ渡すこの境界でだけ専用型へ変換する。
    fn textarea_input(key: KeyEvent) -> Input {
        let textarea_key = match key.code {
            KeyCode::Char(c) => Key::Char(c),
            KeyCode::Enter => Key::Enter,
            KeyCode::Esc => Key::Esc,
            KeyCode::Tab | KeyCode::BackTab => Key::Tab,
            KeyCode::Backspace => Key::Backspace,
            KeyCode::Delete => Key::Delete,
            KeyCode::Left => Key::Left,
            KeyCode::Right => Key::Right,
            KeyCode::Home => Key::Home,
            KeyCode::End => Key::End,
        };
        Input {
            key: textarea_key,
            ctrl: key.modifiers.is_control(),
            alt: false,
            shift: key.modifiers.is_shift() || key.code == KeyCode::BackTab,
        }
    }

    fn process_action(&mut self, action: Action) -> Option<PopupResponse> {
        match action {
            // 初期値は改行を含むことがある。1行目だけを見ると、残りの行を黙って捨ててしまう。
            Action::Confirm => match entered_number(&self.textarea.lines().join("\n"), self.kind) {
                Ok(number) => Some(PopupResponse::confirmed((self.observer)(number))),
                Err(error) => {
                    self.error = Some(error);
                    Some(PopupResponse::keep(ComponentRequest::Handled))
                }
            },
            Action::Cancel => Some(PopupResponse::close(ComponentRequest::Handled)),
            Action::InputKey(key) => {
                self.textarea.input(Self::textarea_input(key));
                self.error = None;
                Some(PopupResponse::keep(ComponentRequest::Handled))
            }
        }
    }
}

/// 空欄は`None`にする。`kind`の数でない文字列と、無限大になる小数には、表示する理由を返す。
fn entered_number(text: &str, kind: NumberTextKind) -> Result<Option<String>, String> {
    if text.is_empty() {
        return Ok(None);
    }
    match kind {
        NumberTextKind::Integer if is_integer(text) => Ok(Some(text.to_string())),
        NumberTextKind::Integer => Err(tr!("number-input-not-a-number")),
        NumberTextKind::Decimal => entered_decimal(text).map(Some),
    }
}

/// Redmineは整数の桁数を制限しないため、数値には変換せずに判定する。
fn is_integer(text: &str) -> bool {
    let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
    !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit())
}

fn entered_decimal(text: &str) -> Result<String, String> {
    // `-.`は、下で`0`を補うと`-.0`として数になってしまう。
    if text == "-." {
        return Err(tr!("number-input-not-a-number"));
    }
    // `.`だけの入力は、`0`を補って`.0`として扱う。それ以外は、`2.`のような表記も入力のまま返す。
    let text = if text == "." {
        ".0".to_string()
    } else {
        text.to_string()
    };
    match text.parse::<f64>() {
        Ok(number) if number.is_finite() => Ok(text),
        Ok(_) => Err(tr!("number-input-too-large")),
        Err(_) => Err(tr!("number-input-not-a-number")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    use crate::components::ToastRequest;
    use crate::platform::input::KeyModifiers;
    use crate::test_support::render_snapshot;

    fn key_event(code: KeyCode) -> InputEvent {
        InputEvent::Key(KeyEvent::new(code, KeyModifiers::none()))
    }

    fn component_with_observer(
        value: Option<f64>,
        entered: Rc<RefCell<Option<Option<f64>>>>,
    ) -> NumberInputPopupComponent<'static> {
        NumberInputPopupComponent::new(
            "Estimate".to_string(),
            value,
            Box::new(move |value| {
                *entered.borrow_mut() = Some(value);
            }),
        )
    }

    fn type_text(component: &mut NumberInputPopupComponent<'_>, text: &str) {
        for c in text.chars() {
            component.process_event(key_event(KeyCode::Char(c)));
        }
    }

    #[test]
    fn new_fills_textarea_with_current_value() {
        let entered = Rc::new(RefCell::new(None));
        let component = component_with_observer(Some(1.5), entered);

        assert_eq!(component.textarea.lines()[0], "1.5");
    }

    #[test]
    fn enter_notifies_typed_fractional_value() {
        let entered = Rc::new(RefCell::new(None));
        let mut component = component_with_observer(None, entered.clone());
        type_text(&mut component, "2.25");

        let result = component.process_event(key_event(KeyCode::Enter));

        assert!(matches!(
            result,
            Some(PopupResponse {
                request: ComponentRequest::Handled,
                keep: false
            })
        ));
        assert_eq!(*entered.borrow(), Some(Some(2.25)));
    }

    #[test]
    fn enter_on_empty_text_notifies_none() {
        let entered = Rc::new(RefCell::new(None));
        let mut component = component_with_observer(Some(8.0), entered.clone());
        component.process_event(key_event(KeyCode::Backspace));

        let result = component.process_event(key_event(KeyCode::Enter));

        assert!(matches!(
            result,
            Some(PopupResponse {
                request: ComponentRequest::Handled,
                keep: false
            })
        ));
        assert_eq!(*entered.borrow(), Some(None));
    }

    #[test]
    fn non_numeric_chars_are_ignored() {
        let entered = Rc::new(RefCell::new(None));
        let mut component = component_with_observer(None, entered);

        type_text(&mut component, "1a-h2");

        assert_eq!(component.textarea.lines()[0], "12");
    }

    #[test]
    fn keys_other_than_editing_keys_are_ignored() {
        let entered = Rc::new(RefCell::new(None));
        let mut component = component_with_observer(Some(1.0), entered);

        component.process_event(key_event(KeyCode::Tab));
        component.process_event(key_event(KeyCode::BackTab));
        component.process_event(key_event(KeyCode::Left));
        component.process_event(key_event(KeyCode::Char('5')));

        assert_eq!(component.textarea.lines()[0], "51");
    }

    #[test]
    fn second_decimal_point_is_ignored() {
        let entered = Rc::new(RefCell::new(None));
        let mut component = component_with_observer(None, entered);

        type_text(&mut component, "1..2.3");

        assert_eq!(component.textarea.lines()[0], "1.23");
    }

    #[test]
    fn leading_decimal_point_is_ignored() {
        let entered = Rc::new(RefCell::new(None));
        let mut component = component_with_observer(Some(5.0), entered);

        component.process_event(key_event(KeyCode::Home));
        component.process_event(key_event(KeyCode::Char('.')));

        assert_eq!(component.textarea.lines()[0], "5");
    }

    #[test]
    fn enter_on_trailing_decimal_point_completes_zero() {
        let entered = Rc::new(RefCell::new(None));
        let mut component = component_with_observer(None, entered.clone());
        type_text(&mut component, "1.");

        let result = component.process_event(key_event(KeyCode::Enter));

        assert!(matches!(
            result,
            Some(PopupResponse {
                request: ComponentRequest::Handled,
                keep: false
            })
        ));
        assert_eq!(*entered.borrow(), Some(Some(1.0)));
    }

    #[test]
    fn enter_on_only_decimal_point_notifies_zero() {
        let entered = Rc::new(RefCell::new(None));
        let mut component = component_with_observer(None, entered.clone());
        type_text(&mut component, "1.");
        component.process_event(key_event(KeyCode::Home));
        component.process_event(key_event(KeyCode::Delete));

        let result = component.process_event(key_event(KeyCode::Enter));

        assert!(matches!(
            result,
            Some(PopupResponse {
                request: ComponentRequest::Handled,
                keep: false
            })
        ));
        assert_eq!(*entered.borrow(), Some(Some(0.0)));
    }

    #[test]
    fn enter_on_too_large_value_keeps_popup_open_until_edited() {
        let entered = Rc::new(RefCell::new(None));
        let mut component = component_with_observer(None, entered.clone());
        type_text(&mut component, &"9".repeat(400));

        let result = component.process_event(key_event(KeyCode::Enter));

        assert!(matches!(
            result,
            Some(PopupResponse {
                request: ComponentRequest::Handled,
                keep: true
            })
        ));
        assert!(component.error.is_some());
        assert_eq!(*entered.borrow(), None);

        component.process_event(key_event(KeyCode::Backspace));
        assert!(component.error.is_none());
    }

    #[test]
    fn esc_and_q_cancel_without_notifying() {
        for code in [KeyCode::Esc, KeyCode::Char('q')] {
            let entered = Rc::new(RefCell::new(None));
            let mut component = component_with_observer(Some(1.0), entered.clone());

            let result = component.process_event(key_event(code));

            assert!(matches!(
                result,
                Some(PopupResponse {
                    request: ComponentRequest::Handled,
                    keep: false
                })
            ));
            assert_eq!(*entered.borrow(), None);
        }
    }

    #[test]
    fn snapshot_number_input_popup_too_large_value() {
        let entered = Rc::new(RefCell::new(None));
        let mut component = component_with_observer(None, entered);
        type_text(&mut component, &"9".repeat(400));
        component.process_event(key_event(KeyCode::Enter));

        render_snapshot(
            "number_input_popup_too_large_value",
            50,
            12,
            component.create_widget(),
        );
    }

    fn text_component(
        kind: NumberTextKind,
        initial_text: &str,
        entered: Rc<RefCell<Option<Option<String>>>>,
    ) -> NumberInputPopupComponent<'static> {
        NumberInputPopupComponent::for_text(
            "Build number".to_string(),
            kind,
            initial_text.to_string(),
            Box::new(move |text| {
                *entered.borrow_mut() = Some(text);
                Ok(())
            }),
        )
    }

    #[test]
    fn text_input_notifies_the_number_as_typed() {
        let cases = [
            (NumberTextKind::Integer, "-12", "-12"),
            (NumberTextKind::Integer, "1.5", "15"),
            // f64では9007199254740992に丸まる。
            (
                NumberTextKind::Integer,
                "9007199254740993",
                "9007199254740993",
            ),
            (NumberTextKind::Decimal, "-1.50", "-1.50"),
            (NumberTextKind::Decimal, "2.", "2."),
        ];
        for (kind, typed, expected) in cases {
            let entered = Rc::new(RefCell::new(None));
            let mut component = text_component(kind, "", entered.clone());
            type_text(&mut component, typed);

            component.process_event(key_event(KeyCode::Enter));

            assert_eq!(
                *entered.borrow(),
                Some(Some(expected.to_string())),
                "{kind:?}: {typed}"
            );
        }
    }

    #[test]
    fn integer_text_accepts_more_digits_than_f64_can_hold() {
        const DIGITS: &str = concat!(
            "1234567890123456789012345678901234567890123456789012345678901234567890123456789",
            "1234567890123456789012345678901234567890123456789012345678901234567890123456789",
            "1234567890123456789012345678901234567890123456789012345678901234567890123456789",
            "1234567890123456789012345678901234567890123456789012345678901234567890123456789",
        );
        let entered = Rc::new(RefCell::new(None));
        let mut component = text_component(NumberTextKind::Integer, "", entered.clone());
        type_text(&mut component, DIGITS);

        component.process_event(key_event(KeyCode::Enter));

        assert_eq!(*entered.borrow(), Some(Some(DIGITS.to_string())));
    }

    #[test]
    fn integer_text_that_is_not_an_integer_keeps_the_popup_open_without_notifying() {
        for text in ["1.5", "2.", "1e3", "+", "+-1", "１"] {
            let entered = Rc::new(RefCell::new(None));
            let mut component = text_component(NumberTextKind::Integer, text, entered.clone());

            let result = component.process_event(key_event(KeyCode::Enter));

            assert!(
                matches!(
                    result,
                    Some(PopupResponse {
                        request: ComponentRequest::Handled,
                        keep: true
                    })
                ),
                "{text}"
            );
            assert_eq!(*entered.borrow(), None, "{text}");
        }
    }

    #[test]
    fn text_input_keeps_the_notation_of_the_initial_text() {
        for (kind, text, expected) in [
            (NumberTextKind::Integer, "+007", "+007"),
            (NumberTextKind::Decimal, "1.10", "1.10"),
        ] {
            let entered = Rc::new(RefCell::new(None));
            let mut component = text_component(kind, text, entered.clone());

            component.process_event(key_event(KeyCode::Enter));

            assert_eq!(*entered.borrow(), Some(Some(expected.to_string())));
        }
    }

    #[test]
    fn enter_on_an_invalid_initial_text_keeps_the_popup_open_without_notifying() {
        for (kind, text) in [
            (NumberTextKind::Decimal, "1e309"),
            (NumberTextKind::Decimal, "abc"),
            (NumberTextKind::Decimal, "\n1.5"),
            (NumberTextKind::Integer, "\n5"),
            (NumberTextKind::Integer, "5\n6"),
        ] {
            let entered = Rc::new(RefCell::new(None));
            let mut component = text_component(kind, text, entered.clone());

            let result = component.process_event(key_event(KeyCode::Enter));

            assert!(
                matches!(
                    result,
                    Some(PopupResponse {
                        request: ComponentRequest::Handled,
                        keep: true
                    })
                ),
                "{text:?}"
            );
            assert_eq!(*entered.borrow(), None, "{text:?}");
        }
    }

    #[test]
    fn invalid_initial_text_can_be_corrected_from_its_end() {
        let entered = Rc::new(RefCell::new(None));
        let mut component = text_component(NumberTextKind::Decimal, "1e309", entered.clone());
        component.process_event(key_event(KeyCode::Enter));

        component.process_event(key_event(KeyCode::Backspace));
        type_text(&mut component, "8");
        component.process_event(key_event(KeyCode::Enter));

        assert_eq!(*entered.borrow(), Some(Some("1e308".to_string())));
    }

    #[test]
    fn enter_on_empty_text_input_notifies_none() {
        let entered = Rc::new(RefCell::new(None));
        let mut component = text_component(NumberTextKind::Integer, "7", entered.clone());
        component.process_event(key_event(KeyCode::Backspace));

        component.process_event(key_event(KeyCode::Enter));

        assert_eq!(*entered.borrow(), Some(None));
    }

    #[test]
    fn sign_is_accepted_only_once_at_the_beginning() {
        let entered = Rc::new(RefCell::new(None));
        let mut component = text_component(NumberTextKind::Integer, "5", entered);

        type_text(&mut component, "-");
        component.process_event(key_event(KeyCode::Home));
        type_text(&mut component, "-");
        component.process_event(key_event(KeyCode::Home));
        type_text(&mut component, "-");

        assert_eq!(component.textarea.lines()[0], "-5");
    }

    #[test]
    fn enter_on_a_sign_and_a_decimal_point_keeps_the_popup_open_without_notifying() {
        let entered = Rc::new(RefCell::new(None));
        let mut component = text_component(NumberTextKind::Decimal, "", entered.clone());
        type_text(&mut component, "-.");

        let result = component.process_event(key_event(KeyCode::Enter));

        assert!(matches!(
            result,
            Some(PopupResponse {
                request: ComponentRequest::Handled,
                keep: true
            })
        ));
        assert_eq!(*entered.borrow(), None);
    }

    #[test]
    fn enter_on_only_a_sign_keeps_the_popup_open_without_notifying() {
        let entered = Rc::new(RefCell::new(None));
        let mut component = text_component(NumberTextKind::Integer, "", entered.clone());
        type_text(&mut component, "-");

        let result = component.process_event(key_event(KeyCode::Enter));

        assert!(matches!(
            result,
            Some(PopupResponse {
                request: ComponentRequest::Handled,
                keep: true
            })
        ));
        assert_eq!(*entered.borrow(), None);
        render_snapshot(
            "number_input_popup_not_a_number",
            50,
            12,
            component.create_widget(),
        );
    }

    #[test]
    fn rejected_text_closes_the_popup_and_returns_the_toast() {
        let mut component = NumberInputPopupComponent::for_text(
            "Build number".to_string(),
            NumberTextKind::Integer,
            String::new(),
            Box::new(|_| {
                Err(ToastRequest::CustomFieldRequired {
                    field: "Build number".to_string(),
                })
            }),
        );

        let Some(PopupResponse {
            request: ComponentRequest::Toast(toast),
            keep: false,
        }) = component.process_event(key_event(KeyCode::Enter))
        else {
            panic!("expected a toast closing the popup");
        };
        assert_eq!(
            toast,
            ToastRequest::CustomFieldRequired {
                field: "Build number".to_string()
            }
        );
    }
}
