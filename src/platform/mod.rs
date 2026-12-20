import_guard::architecture! {
    incoming { allow_only(crate::{components, entry, runner}); }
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
