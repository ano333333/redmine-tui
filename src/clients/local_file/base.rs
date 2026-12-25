//! 共通層に見せる、ローカルファイルを扱うtraitとその引数・戻り値の型。

import_guard::architecture! {
    incoming(struct, enum) { allow(crate::{components, widgets, usecases}); }
}

use std::fmt;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalFileError {
    pub path: PathBuf,
    pub reason: String,
}

impl fmt::Display for LocalFileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "failed to read {}: {}", self.path.display(), self.reason)
    }
}

/// 各メソッドのFutureはbackground taskとして実行するため`Send`を契約とする。
pub trait LocalFileClient {
    /// ファイルが`max_len`バイトを超える場合は、全体をメモリへ読み込まずに`LocalFileError`を返す。
    fn read_file(
        &self,
        path: &Path,
        max_len: u64,
    ) -> impl std::future::Future<Output = Result<Vec<u8>, LocalFileError>> + Send;
    /// 一時ディレクトリに`file_name`で`content`を書き込み、書き込んだファイルのパスを返す。
    ///
    /// 同じ名前のファイルがあれば置き換える。`file_name`がパス区切りや`..`を含む場合は、
    /// 一時ディレクトリの外に書き込まないよう`LocalFileError`を返す。
    fn write_temp_file(
        &self,
        file_name: &str,
        content: Vec<u8>,
    ) -> impl std::future::Future<Output = Result<PathBuf, LocalFileError>> + Send;
}
