import_guard::architecture! {
    incoming { allow_only(crate::{components, platform, i18n, usecases, entry, runner}); }
    // traitの引数・戻り値の型は、定義したmoduleがallowで見せる。
    incoming(inherent, fn, struct, enum, union, type, const, static, macro) {
        deny(
            crate::{components, widgets, usecases},
            reason = "共通層はclientsの実装ではなくtraitを使う",
        );
    }
}

pub mod local_file;
pub mod redmine;
