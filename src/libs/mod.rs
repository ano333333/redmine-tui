//! fixtureやRedmineの書式で書かれた本文などの外部表現を、domain型や表示に使う形へ変換する。

import_guard::architecture! {
    // libsはclientsの実装からも使うため、clientsと同じくstoresとusecasesを禁じる。
    outgoing { allow_only(crate::{entities, vos}); }
}

pub mod redmine_markdown;
#[cfg(any(feature = "web-demo", test))]
pub mod yaml;
