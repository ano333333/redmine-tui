#[cfg(feature = "native")]
pub mod native;
#[cfg(feature = "web-demo")]
pub mod web;

pub struct EditorRequest {
    pub initial_text: String,
}

/// platform固有のeditor sessionを開始し、同じUI thread上で完了を待つ。
///
/// 確定せずに閉じる操作でも、編集前の文字列を返す。閉じただけの完了は、編集結果と区別できない。
///
/// Web実装はDOM要素やJS callbackなど`!Send`な値を保持したまま完了を待つため、返すFutureに`Send`を要求しない。
pub trait TextEditor {
    fn edit(
        &self,
        request: EditorRequest,
    ) -> impl std::future::Future<Output = std::io::Result<String>>;
}
