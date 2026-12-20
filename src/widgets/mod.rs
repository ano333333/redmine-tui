import_guard::architecture! {
    outgoing {
        allow_only(crate::{i18n, stores, entities, vos});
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

pub mod gutter;
pub mod monthly_calendar_widget;
pub mod theme;
pub mod toast_widget;
pub mod vertical_scroll_widget;

pub use toast_widget::ToastWidget;
pub use vertical_scroll_widget::{VerticalScrollWidget, VerticalScrollWidgetState};
