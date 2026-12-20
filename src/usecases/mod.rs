import_guard::architecture! {
    outgoing {
        allow_only(crate::{stores, clients, entities, vos});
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
}

mod clients;
mod event;
pub mod image;
pub mod issue_popup_options;
mod new_issue;
pub mod redmine;
mod request;
mod task;

pub use clients::UsecaseClients;
pub use event::{IssueCreateFailure, UsecaseEvent, UsecaseFailure};
pub use new_issue::{DraftAttachment, IssueCreationId, NewIssueDraft};
pub use request::{UsecaseRequest, start_usecase};
pub use task::{UsecaseOutput, UsecaseTask};
