//! fixtureやRedmineの書式で書かれた本文などの外部表現を、domain型や表示に使う形へ変換する。

import_guard::architecture! {
    incoming { allow_only(crate::{components, clients}); }
}

pub mod redmine_markdown;
#[cfg(any(feature = "web-demo", test))]
pub mod yaml;
