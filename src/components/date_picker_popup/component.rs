use chrono::{DateTime, Datelike, Days, Local, Months, NaiveDate, TimeZone};
use ratatui_textarea::TextArea;

use crate::components::{ComponentRequest, PopupObserver, PopupResponse};
use crate::platform::input::{InputEvent, KeyCode, KeyEvent};

use super::focus_state::{CalendarFocus, DateField, EventProcessResult, FocusField, FocusState};
use super::widget::{DatePickerPopupFocus, DatePickerPopupWidget};

pub struct DatePickerPopupComponent<'a> {
    year_textarea: TextArea<'a>,
    month_textarea: TextArea<'a>,
    day_textarea: TextArea<'a>,
    focused_date: DateTime<Local>,
    focus_state: FocusState,
    is_invalid: bool,
    observer: PopupObserver<'a, DateTime<Local>>,
}

impl<'a> DatePickerPopupComponent<'a> {
    pub fn new(
        selected_date: Option<DateTime<Local>>,
        observer: PopupObserver<'a, DateTime<Local>>,
    ) -> Self {
        let input_date = start_of_local_day(selected_date.unwrap_or_else(Local::now));

        Self {
            year_textarea: textarea_with_value(&format!("{:04}", input_date.year())),
            month_textarea: textarea_with_value(&format!("{:02}", input_date.month())),
            day_textarea: textarea_with_value(&format!("{:02}", input_date.day())),
            focused_date: input_date,
            focus_state: FocusState::new(),
            is_invalid: false,
            observer,
        }
    }

    pub fn process_event(&mut self, event: InputEvent) -> Option<PopupResponse> {
        let result = self.focus_state.process_event(event)?;
        // エラーは次に扱ったキーで消す。focusが移ると案内の行をそのfocusの案内に戻すため。
        self.is_invalid = false;
        Some(self.process_result(result))
    }

    pub fn create_widget<'b>(&'b self) -> DatePickerPopupWidget<'b> {
        DatePickerPopupWidget::new(
            &self.year_textarea,
            &self.month_textarea,
            &self.day_textarea,
            match self.focus_state.field() {
                FocusField::Date(DateField::Year) => DatePickerPopupFocus::Year,
                FocusField::Date(DateField::Month) => DatePickerPopupFocus::Month,
                FocusField::Date(DateField::Day) => DatePickerPopupFocus::Day,
                FocusField::Calendar(CalendarFocus::Whole) => DatePickerPopupFocus::Calendar,
                FocusField::Calendar(CalendarFocus::Day) => DatePickerPopupFocus::CalendarDay,
                FocusField::Clear => DatePickerPopupFocus::Clear,
                FocusField::Cancel => DatePickerPopupFocus::Cancel,
            },
            self.focused_date,
            self.input_date(),
            self.is_invalid,
        )
    }

    fn process_result(&mut self, result: EventProcessResult) -> PopupResponse {
        match result {
            EventProcessResult::ConfirmInput => {
                let Some(date) = self.input_date() else {
                    self.is_invalid = true;
                    return PopupResponse::keep(ComponentRequest::Handled);
                };
                PopupResponse::confirmed((self.observer)(Some(date)))
            }
            EventProcessResult::CalendarDayEntered | EventProcessResult::CalendarDayLeft => {
                self.follow_input_date();
                PopupResponse::keep(ComponentRequest::Handled)
            }
            EventProcessResult::ConfirmCalendarDate => {
                PopupResponse::confirmed((self.observer)(Some(self.focused_date)))
            }
            EventProcessResult::ConfirmClear => PopupResponse::confirmed((self.observer)(None)),
            EventProcessResult::MoveFocusedDate(days) => {
                self.move_focused_date(days);
                PopupResponse::keep(ComponentRequest::Handled)
            }
            EventProcessResult::MoveFocusedMonth(months) => {
                self.move_focused_month(months);
                PopupResponse::keep(ComponentRequest::Handled)
            }
            EventProcessResult::Canceled => PopupResponse::close(ComponentRequest::Handled),
            EventProcessResult::InputKey(field, key) => {
                let mut edited = self.textarea_mut(field).clone();
                edited.input(Self::textarea_input(key));
                if field == DateField::Year && !is_acceptable_year_text(&textarea_text(&edited)) {
                    return PopupResponse::keep(ComponentRequest::Handled);
                }
                *self.textarea_mut(field) = edited;
                self.follow_input_date();
                PopupResponse::keep(ComponentRequest::Handled)
            }
            EventProcessResult::Handled => PopupResponse::keep(ComponentRequest::Handled),
        }
    }

    // Componentの入力をplatform非依存に保ち、Textareaへ渡すこの境界でだけ専用型へ変換する。
    fn textarea_input(key: KeyEvent) -> ratatui_textarea::Input {
        let textarea_key = match key.code {
            KeyCode::Char(c) => ratatui_textarea::Key::Char(c),
            KeyCode::Enter => ratatui_textarea::Key::Enter,
            KeyCode::Esc => ratatui_textarea::Key::Esc,
            KeyCode::Tab | KeyCode::BackTab => ratatui_textarea::Key::Tab,
            KeyCode::Backspace => ratatui_textarea::Key::Backspace,
            KeyCode::Delete => ratatui_textarea::Key::Delete,
            KeyCode::Left => ratatui_textarea::Key::Left,
            KeyCode::Right => ratatui_textarea::Key::Right,
            KeyCode::Home => ratatui_textarea::Key::Home,
            KeyCode::End => ratatui_textarea::Key::End,
        };
        ratatui_textarea::Input {
            key: textarea_key,
            ctrl: key.modifiers.is_control(),
            alt: false,
            shift: key.modifiers.is_shift() || key.code == KeyCode::BackTab,
        }
    }

    fn follow_input_date(&mut self) {
        // 入力欄が日付として不正な場合は、カレンダーで見ていた日付のままにする
        if let Some(input_date) = self.input_date() {
            self.focused_date = input_date;
        }
    }

    fn move_focused_date(&mut self, days: i64) {
        self.focused_date = if days >= 0 {
            self.focused_date
                .checked_add_days(Days::new(days as u64))
                .unwrap_or(self.focused_date)
        } else {
            self.focused_date
                .checked_sub_days(Days::new(days.unsigned_abs()))
                .unwrap_or(self.focused_date)
        };
    }

    fn move_focused_month(&mut self, months: i32) {
        let moved = if months >= 0 {
            self.focused_date
                .checked_add_months(Months::new(months as u32))
        } else {
            self.focused_date
                .checked_sub_months(Months::new(months.unsigned_abs()))
        };

        if let Some(moved) = moved {
            self.focused_date = moved;
        }
    }

    fn textarea_mut(&mut self, field: DateField) -> &mut TextArea<'a> {
        match field {
            DateField::Year => &mut self.year_textarea,
            DateField::Month => &mut self.month_textarea,
            DateField::Day => &mut self.day_textarea,
        }
    }

    fn input_date(&self) -> Option<DateTime<Local>> {
        let year = textarea_text(&self.year_textarea).parse::<i32>().ok()?;
        let month = textarea_text(&self.month_textarea).parse::<u32>().ok()?;
        let day = textarea_text(&self.day_textarea).parse::<u32>().ok()?;
        local_date(year, month, day)
    }
}

fn textarea_with_value(value: &str) -> TextArea<'static> {
    let mut textarea = TextArea::default();
    textarea.insert_str(value);
    textarea
}

/// 3000年以上は入力ミスとみなして受け付けない。カレンダーが9999年12月の翌日を計算できず
/// panicする年にも届かなくなる。数字以外は日付の誤りとして表示するので受け付ける。
fn is_acceptable_year_text(text: &str) -> bool {
    text.chars().count() <= 4 && text.parse::<i32>().map_or(true, |year| year < 3000)
}

fn textarea_text(textarea: &TextArea<'_>) -> String {
    textarea.lines().join("")
}

fn start_of_local_day(date: DateTime<Local>) -> DateTime<Local> {
    local_date(date.year(), date.month(), date.day()).expect("existing DateTime has a valid date")
}

fn local_date(year: i32, month: u32, day: u32) -> Option<DateTime<Local>> {
    let date = NaiveDate::from_ymd_opt(year, month, day)?;
    // 夏時間の切り替えで午前0時が2回ある日は早い方を、午前0時が存在しない日は午前1時を使う。
    [0, 1].into_iter().find_map(|hour| {
        Local
            .from_local_datetime(&date.and_hms_opt(hour, 0, 0)?)
            .earliest()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::ToastRequest;
    use crate::platform::input::{InputEvent, KeyCode, KeyEvent, KeyModifiers};
    use crate::test_support::{find_text, local_datetime};
    use std::cell::RefCell;
    use std::rc::Rc;

    fn key_event(code: KeyCode) -> InputEvent {
        InputEvent::Key(KeyEvent::new(code, KeyModifiers::none()))
    }

    fn key_event_with_modifiers(code: KeyCode, modifiers: KeyModifiers) -> InputEvent {
        InputEvent::Key(KeyEvent::new(code, modifiers))
    }

    fn component_with_observer(
        selected: Rc<RefCell<Option<Option<chrono::DateTime<chrono::Local>>>>>,
    ) -> DatePickerPopupComponent<'static> {
        DatePickerPopupComponent::new(
            Some(local_datetime("2026-02-16T00:00:00+09:00")),
            Box::new(move |date| {
                *selected.borrow_mut() = Some(date);
                Ok(())
            }),
        )
    }

    fn press(component: &mut DatePickerPopupComponent<'_>, codes: &[KeyCode]) {
        for code in codes {
            component.process_event(key_event(*code));
        }
    }

    fn focus_clear(component: &mut DatePickerPopupComponent<'_>) {
        press(component, &[KeyCode::Char('j'), KeyCode::Char('j')]);
    }

    fn focus_cancel(component: &mut DatePickerPopupComponent<'_>) {
        focus_clear(component);
        press(component, &[KeyCode::Char('l')]);
    }

    /// 年の欄から、カレンダー全体を経て日付の選択に入る。
    fn enter_calendar_day(component: &mut DatePickerPopupComponent<'_>) {
        press(component, &[KeyCode::Char('j'), KeyCode::Enter]);
    }

    /// 年の欄から日の欄へ移り、日の欄を `day` に書き換える。
    fn type_day(component: &mut DatePickerPopupComponent<'_>, day: &str) {
        press(
            component,
            &[
                KeyCode::Tab,
                KeyCode::Tab,
                KeyCode::Backspace,
                KeyCode::Backspace,
            ],
        );
        press(
            component,
            &day.chars().map(KeyCode::Char).collect::<Vec<_>>(),
        );
    }

    fn render_to_buffer(component: &DatePickerPopupComponent<'_>) -> ratatui::buffer::Buffer {
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(60, 24)).unwrap();
        terminal
            .draw(|frame| frame.render_widget(component.create_widget(), frame.area()))
            .unwrap();
        terminal.backend().buffer().clone()
    }

    #[test]
    fn new_focuses_selected_date() {
        let selected = Rc::new(RefCell::new(None));

        let component = component_with_observer(selected);

        assert_eq!(
            component.focused_date,
            local_datetime("2026-02-16T00:00:00+09:00")
        );
    }

    #[test]
    fn new_without_selected_date_focuses_today() {
        let selected: Rc<RefCell<Option<Option<chrono::DateTime<chrono::Local>>>>> =
            Rc::new(RefCell::new(None));
        let before_today = start_of_local_day(Local::now());

        let component = DatePickerPopupComponent::new(
            None,
            Box::new(move |date| {
                *selected.borrow_mut() = Some(date);
                Ok(())
            }),
        );
        let after_today = start_of_local_day(Local::now());

        assert!(
            component.focused_date == before_today || component.focused_date == after_today,
            "focused_date should be today's local date"
        );
    }

    #[test]
    fn calendar_follows_valid_date_typed_into_inputs() {
        let selected = Rc::new(RefCell::new(None));
        let mut component = component_with_observer(selected.clone());

        type_day(&mut component, "25");

        assert_eq!(
            component.focused_date,
            local_datetime("2026-02-25T00:00:00+09:00")
        );
        assert_eq!(*selected.borrow(), None);
    }

    /// 年の欄を消して `year` を打つ。
    fn retype_year(component: &mut DatePickerPopupComponent<'_>, year: &str) {
        press(component, &[KeyCode::Backspace; 4]);
        press(
            component,
            &year.chars().map(KeyCode::Char).collect::<Vec<_>>(),
        );
    }

    #[test]
    fn year_input_accepts_2999() {
        let mut component = component_with_observer(Rc::new(RefCell::new(None)));

        retype_year(&mut component, "2999");

        let buffer = render_to_buffer(&component);
        assert!(find_text(&buffer, "February 2999").is_some());
    }

    #[test]
    fn year_input_rejects_the_key_that_makes_3000() {
        let mut component = component_with_observer(Rc::new(RefCell::new(None)));

        retype_year(&mut component, "3000");

        let buffer = render_to_buffer(&component);
        assert_eq!(find_text(&buffer, "3000"), None);
        assert!(find_text(&buffer, "300").is_some());
    }

    #[test]
    fn year_input_rejects_a_fifth_character() {
        let mut component = component_with_observer(Rc::new(RefCell::new(None)));

        press(&mut component, &[KeyCode::Home, KeyCode::Char('1')]);

        let buffer = render_to_buffer(&component);
        assert_eq!(find_text(&buffer, "12026"), None);
        assert!(find_text(&buffer, "February 2026").is_some());
    }

    #[test]
    fn calendar_shows_month_typed_into_inputs() {
        // 2026-04-01 は水曜日
        let mut component = DatePickerPopupComponent::new(
            Some(local_datetime("2026-02-02T00:00:00+09:00")),
            Box::new(|_| Ok(())),
        );

        press(
            &mut component,
            &[
                KeyCode::Tab,
                KeyCode::Backspace,
                KeyCode::Backspace,
                KeyCode::Char('0'),
                KeyCode::Char('4'),
            ],
        );

        let buffer = render_to_buffer(&component);
        assert!(find_text(&buffer, "April 2026").is_some());
        assert_eq!(find_text(&buffer, "February"), None);
        assert_eq!(find_text(&buffer, "March"), None);
    }

    #[test]
    fn invalid_input_leaves_the_calendar_cursor_where_it_was() {
        let selected = Rc::new(RefCell::new(None));
        let mut component = component_with_observer(selected);
        // 月の欄を "02" から "0" にする
        press(&mut component, &[KeyCode::Tab, KeyCode::Backspace]);
        enter_calendar_day(&mut component);

        press(
            &mut component,
            &[KeyCode::Char('l'), KeyCode::Char('q'), KeyCode::Enter],
        );

        assert_eq!(
            component.focused_date,
            local_datetime("2026-02-17T00:00:00+09:00")
        );
    }

    #[test]
    fn entering_calendar_day_starts_the_cursor_at_the_input_date() {
        let selected = Rc::new(RefCell::new(None));
        let mut component = component_with_observer(selected.clone());
        enter_calendar_day(&mut component);
        press(&mut component, &[KeyCode::Char('l'), KeyCode::Char('q')]);

        let result = component.process_event(key_event(KeyCode::Enter));

        assert!(matches!(
            result,
            Some(PopupResponse {
                request: ComponentRequest::Handled,
                keep: true
            })
        ));
        assert_eq!(
            component.focused_date,
            local_datetime("2026-02-16T00:00:00+09:00")
        );
        assert_eq!(*selected.borrow(), None);
    }

    #[test]
    fn calendar_h_l_j_k_move_focused_date() {
        let selected = Rc::new(RefCell::new(None));
        let mut component = component_with_observer(selected);
        enter_calendar_day(&mut component);

        component.process_event(key_event(KeyCode::Char('l')));
        assert_eq!(
            component.focused_date,
            local_datetime("2026-02-17T00:00:00+09:00")
        );
        component.process_event(key_event(KeyCode::Char('h')));
        assert_eq!(
            component.focused_date,
            local_datetime("2026-02-16T00:00:00+09:00")
        );
        component.process_event(key_event(KeyCode::Char('j')));
        assert_eq!(
            component.focused_date,
            local_datetime("2026-02-23T00:00:00+09:00")
        );
        component.process_event(key_event(KeyCode::Char('k')));
        assert_eq!(
            component.focused_date,
            local_datetime("2026-02-16T00:00:00+09:00")
        );
    }

    #[test]
    fn calendar_shift_d_and_shift_u_move_focused_date_by_month() {
        let selected = Rc::new(RefCell::new(None));
        let mut component = component_with_observer(selected);
        enter_calendar_day(&mut component);

        component.process_event(key_event_with_modifiers(
            KeyCode::Char('D'),
            KeyModifiers::shift(),
        ));
        assert_eq!(
            component.focused_date,
            local_datetime("2026-03-16T00:00:00+09:00")
        );

        component.process_event(key_event_with_modifiers(
            KeyCode::Char('U'),
            KeyModifiers::shift(),
        ));
        assert_eq!(
            component.focused_date,
            local_datetime("2026-02-16T00:00:00+09:00")
        );
    }

    #[test]
    fn enter_on_calendar_day_notifies_observer_with_cursor_date_and_closes() {
        let selected = Rc::new(RefCell::new(None));
        let mut component = component_with_observer(selected.clone());
        enter_calendar_day(&mut component);
        component.process_event(key_event_with_modifiers(
            KeyCode::Char('D'),
            KeyModifiers::shift(),
        ));
        component.process_event(key_event(KeyCode::Char('l')));

        let result = component.process_event(key_event(KeyCode::Enter));

        assert!(matches!(
            result,
            Some(PopupResponse {
                request: ComponentRequest::Handled,
                keep: false
            })
        ));
        assert_eq!(
            *selected.borrow(),
            Some(Some(local_datetime("2026-03-17T00:00:00+09:00")))
        );
    }

    #[test]
    fn q_and_esc_on_calendar_day_keep_popup_without_notifying_observer() {
        for code in [KeyCode::Char('q'), KeyCode::Esc] {
            let selected = Rc::new(RefCell::new(None));
            let mut component = component_with_observer(selected.clone());
            enter_calendar_day(&mut component);
            component.process_event(key_event(KeyCode::Char('l')));

            let result = component.process_event(key_event(code));

            assert!(matches!(
                result,
                Some(PopupResponse {
                    request: ComponentRequest::Handled,
                    keep: true
                })
            ));
            assert_eq!(*selected.borrow(), None);
        }
    }

    #[test]
    fn leaving_calendar_day_without_confirming_shows_the_input_month_again() {
        let mut component = DatePickerPopupComponent::new(
            Some(local_datetime("2026-04-30T00:00:00+09:00")),
            Box::new(|_| Ok(())),
        );
        enter_calendar_day(&mut component);
        // 2026-04-30 の翌日に移って5月を表示させてから抜ける
        press(&mut component, &[KeyCode::Char('l'), KeyCode::Esc]);

        let buffer = render_to_buffer(&component);
        assert!(find_text(&buffer, "April 2026").is_some());
        assert_eq!(find_text(&buffer, "May 2026"), None);
    }

    #[test]
    fn enter_on_valid_date_inputs_notifies_observer_with_input_date() {
        let selected = Rc::new(RefCell::new(None));
        let mut component = component_with_observer(selected.clone());
        component.year_textarea.delete_line_by_head();
        component.year_textarea.insert_str("2026");
        component.month_textarea.delete_line_by_head();
        component.month_textarea.insert_str("04");
        component.day_textarea.delete_line_by_head();
        component.day_textarea.insert_str("30");

        let result = component.process_event(key_event(KeyCode::Enter));

        assert!(matches!(
            result,
            Some(PopupResponse {
                request: ComponentRequest::Handled,
                keep: false
            })
        ));
        assert_eq!(
            *selected.borrow(),
            Some(Some(local_datetime("2026-04-30T00:00:00+09:00")))
        );
    }

    #[test]
    fn enter_on_invalid_date_inputs_does_not_notify_observer() {
        let selected = Rc::new(RefCell::new(None));
        let mut component = component_with_observer(selected.clone());
        component.month_textarea.delete_line_by_head();
        component.month_textarea.insert_str("02");
        component.day_textarea.delete_line_by_head();
        component.day_textarea.insert_str("30");

        let result = component.process_event(key_event(KeyCode::Enter));

        assert!(matches!(
            result,
            Some(PopupResponse {
                request: ComponentRequest::Handled,
                keep: true
            })
        ));
        assert_eq!(*selected.borrow(), None);
    }

    #[test]
    fn enter_on_invalid_date_inputs_shows_error_in_place_of_hint() {
        let mut component = DatePickerPopupComponent::new(
            Some(local_datetime("2026-02-16T00:00:00+09:00")),
            Box::new(|_| Ok(())),
        );
        type_day(&mut component, "30");

        component.process_event(key_event(KeyCode::Enter));

        let buffer = render_to_buffer(&component);
        assert!(find_text(&buffer, "Not a valid date").is_some());
        assert_eq!(find_text(&buffer, "Enter: OK"), None);
    }

    #[test]
    fn editing_input_after_invalid_enter_clears_error() {
        let mut component = DatePickerPopupComponent::new(
            Some(local_datetime("2026-02-16T00:00:00+09:00")),
            Box::new(|_| Ok(())),
        );
        type_day(&mut component, "30");
        component.process_event(key_event(KeyCode::Enter));

        component.process_event(key_event(KeyCode::Backspace));

        let buffer = render_to_buffer(&component);
        assert_eq!(find_text(&buffer, "Not a valid date"), None);
        assert!(find_text(&buffer, "Enter: OK").is_some());
    }

    #[test]
    fn moving_focus_after_invalid_enter_clears_error() {
        let mut component = DatePickerPopupComponent::new(
            Some(local_datetime("2026-02-16T00:00:00+09:00")),
            Box::new(|_| Ok(())),
        );
        type_day(&mut component, "30");
        component.process_event(key_event(KeyCode::Enter));

        component.process_event(key_event(KeyCode::BackTab));

        let buffer = render_to_buffer(&component);
        assert_eq!(find_text(&buffer, "Not a valid date"), None);
        assert!(find_text(&buffer, "Enter: OK").is_some());
    }

    #[test]
    fn enter_on_cancel_does_not_notify_observer() {
        let selected = Rc::new(RefCell::new(None));
        let mut component = component_with_observer(selected.clone());
        focus_cancel(&mut component);

        let result = component.process_event(key_event(KeyCode::Enter));

        assert!(matches!(
            result,
            Some(PopupResponse {
                request: ComponentRequest::Handled,
                keep: false
            })
        ));
        assert_eq!(*selected.borrow(), None);
    }

    #[test]
    fn enter_on_clear_notifies_observer_with_none_and_closes() {
        let selected = Rc::new(RefCell::new(None));
        let mut component = component_with_observer(selected.clone());
        focus_clear(&mut component);

        let result = component.process_event(key_event(KeyCode::Enter));

        assert!(matches!(
            result,
            Some(PopupResponse {
                request: ComponentRequest::Handled,
                keep: false
            })
        ));
        assert_eq!(*selected.borrow(), Some(None));
    }

    #[test]
    fn q_and_esc_on_clear_close_without_notifying_observer() {
        for code in [KeyCode::Char('q'), KeyCode::Esc] {
            let selected = Rc::new(RefCell::new(None));
            let mut component = component_with_observer(selected.clone());
            focus_clear(&mut component);

            let result = component.process_event(key_event(code));

            assert!(matches!(
                result,
                Some(PopupResponse {
                    request: ComponentRequest::Handled,
                    keep: false
                })
            ));
            assert_eq!(*selected.borrow(), None, "{code:?}");
        }
    }

    #[test]
    fn esc_on_year_field_closes_without_notifying_observer() {
        let selected = Rc::new(RefCell::new(None));
        let mut component = component_with_observer(selected.clone());

        let result = component.process_event(key_event(KeyCode::Esc));

        assert!(matches!(
            result,
            Some(PopupResponse {
                request: ComponentRequest::Handled,
                keep: false
            })
        ));
        assert_eq!(*selected.borrow(), None);
    }

    #[test]
    fn q_on_year_field_is_input_and_handled() {
        let mut component = DatePickerPopupComponent::new(None, Box::new(|_| Ok(())));
        // 4桁の年は5文字目を受け付けないので、1文字消して空きを作る。
        press(&mut component, &[KeyCode::Backspace]);

        let result = component.process_event(key_event(KeyCode::Char('q')));

        assert!(matches!(
            result,
            Some(PopupResponse {
                request: ComponentRequest::Handled,
                keep: true
            })
        ));
        assert!(textarea_text(&component.year_textarea).contains('q'));
    }

    #[test]
    fn q_on_cancel_button_returns_canceled() {
        let mut component = DatePickerPopupComponent::new(None, Box::new(|_| Ok(())));
        focus_cancel(&mut component);

        let result = component.process_event(key_event(KeyCode::Char('q')));

        assert!(matches!(
            result,
            Some(PopupResponse {
                request: ComponentRequest::Handled,
                keep: false
            })
        ));
    }

    #[test]
    fn focus_move_returns_handled() {
        let mut component = DatePickerPopupComponent::new(None, Box::new(|_| Ok(())));

        let result = component.process_event(key_event(KeyCode::Tab));

        assert!(matches!(
            result,
            Some(PopupResponse {
                request: ComponentRequest::Handled,
                keep: true
            })
        ));
    }

    #[test]
    fn create_widget_reflects_cancel_focus() {
        let selected = Rc::new(RefCell::new(None));
        let mut component = component_with_observer(selected);
        focus_cancel(&mut component);

        let buffer = render_to_buffer(&component);

        let popup_area = DatePickerPopupWidget::popup_area(buffer.area);
        // 枠1行 + 入力欄3行 + カレンダー10行の下にあるボタンの枠の1行目
        let button_y = popup_area.y + 14;
        let calendar_y = popup_area.y + 4;
        assert_eq!(
            buffer[(popup_area.x + 13, button_y)].fg,
            crate::widgets::theme::ACCENT
        );
        assert_eq!(
            buffer[(popup_area.x + 1, calendar_y)].fg,
            crate::widgets::theme::TIMELINE_FG
        );
    }

    #[test]
    fn rejected_clear_closes_the_popup_and_returns_the_toast() {
        let mut component = DatePickerPopupComponent::new(
            Some(local_datetime("2026-02-16T00:00:00+09:00")),
            Box::new(|_| {
                Err(ToastRequest::CustomFieldRequired {
                    field: "Deadline".to_string(),
                })
            }),
        );
        focus_clear(&mut component);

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
                field: "Deadline".to_string()
            }
        );
    }
}
