import_guard::architecture! {
    outgoing {
        allow_only(crate::{i18n, usecases, stores, clients, entities, vos});
    }
}

#[cfg(feature = "native")]
pub(crate) mod app_config;
pub mod editor;
pub mod host;
pub mod input;
#[cfg(feature = "native")]
pub(crate) mod redmine_config;
pub mod runtime;
#[cfg(feature = "native")]
pub(crate) mod terminal_image;
