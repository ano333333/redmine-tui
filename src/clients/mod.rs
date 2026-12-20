import_guard::architecture! {
    outgoing { allow_only(crate::{libs, entities, vos}); }
    for(redmine::{default, demo}) {
        incoming {
            deny(crate::{components, widgets, usecases}, reason = "共通層はclientsの実装ではなくtraitを使う");
        }
    }
    for(local_file::{native, demo}) {
        incoming {
            deny(crate::{components, widgets, usecases}, reason = "共通層はclientsの実装ではなくtraitを使う");
        }
    }
}

pub mod local_file;
pub mod redmine;
