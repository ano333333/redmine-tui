//! native版とWeb版の起動処理を分けるentry point。

import_guard::architecture! {
    incoming { allow_only(exact(crate)); }
}

#[cfg(feature = "native")]
pub(crate) mod native;

#[cfg(feature = "web-demo")]
pub(crate) mod web;
