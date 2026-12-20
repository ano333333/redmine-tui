//! TUIの画面部品。
//!
//! FocusStateとComponentの`process_event`は`Option<EventProcessResult>`を返す。`None`は
//! 入力を解釈しなかったこと、`Some(Handled)`は入力を使い親への要求がないことを表し、それ以外は
//! 親への要求である。端で動けなかった場合も、解釈したキーなら`Handled`を返す。子の
//! `CursorLeavedFrom*`を受けた親は、隣の子へfocusを移せたら`Handled`を返し、移せなければ外へ返す。
//! ただし、画面の最上位のComponent（`IssueDetailComponent`）は外へ返さず`Handled`にする。
//! `IssueComponent`と`IssueDetailComponent`は、`EventProcessResult`の代わりに`AppComponent`が
//! 解釈する`ComponentRequest`を同じ規則で返す。

import_guard::architecture! {
    outgoing {
        allow_only(
            crate::{widgets, platform, i18n, usecases, stores, clients, libs, entities, vos},
        );
        deny(
            ::{
                crossterm, ratatui_crossterm, ratzilla, web_sys, js_sys, wasm_bindgen,
                wasm_bindgen_futures, tokio, reqwest, directories,
            },
            ::ratatui::{crossterm, backend},
            ::std::{env, fs, net, os, process},
            reason = "共通層はplatformの実装に直接依存しない",
        );
        deny(
            ::{ratatui_image, image},
            reason = "wasm32でbuildできない画像crate。stores::terminal_imageだけが例外を持つ",
        );
    }
    for(**::widget) {
        outgoing {
            deny(
                crate::{platform, usecases, clients, stores::store, components::request_sink},
                reason = "Widgetの責務はsrc/components/AGENTS.mdに従う",
            );
            deny(
                ::std::{io, print, println, eprint, eprintln, dbg},
                reason = "Widgetは端末へ直接読み書きしない",
            );
        }
    }
    for(**::focus_state) {
        outgoing {
            deny(
                crate::{stores, entities, usecases, clients, i18n, components::request_sink},
                reason = "FocusStateの責務はsrc/components/AGENTS.mdに従う",
            );
        }
        outgoing(inherent) {
            deny(crate::{widgets, components::**::widget}, reason = "FocusStateはWidgetを作らない");
        }
    }
}

pub mod app;
pub mod attachment_input_popup;
pub mod component_request;
mod custom_field_value;
pub mod date_picker_popup;
pub mod issue;
#[allow(dead_code)]
pub mod issue_property_conflict_popup;
pub mod issue_select_popup;
pub mod journal_delete_popup;
pub mod number_input_popup;
mod popup_markdown;
mod property_options;
pub mod remote_journal_conflict_popup;
pub mod request_sink;
pub mod select_box_popup;
pub mod spent_time_input_popup;
pub mod toast_list;

pub use app::AppComponent;
pub use component_request::{
    ComponentRequest, DraftSelection, EditorIntent, EditorTarget, IssueSelection,
    JournalDeleteTarget, NavigationRequest, NumberTextKind, PopupObserver, PopupRequest,
    PopupResponse, SelectionTarget, ToastRequest,
};
pub use request_sink::RequestSink;
