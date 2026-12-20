//! 添付ファイルとして送るローカルファイルの読み込みと、取得した添付ファイルの一時保存を、
//! platform固有の実装から分離する。

use std::path::{Component, Path, PathBuf};

mod base;
#[cfg(any(feature = "web-demo", test))]
pub mod demo;
#[cfg(feature = "native")]
pub mod native;

pub use base::{LocalFileClient, LocalFileError};

pub(crate) fn too_large(path: &Path, max_len: u64) -> LocalFileError {
    LocalFileError {
        path: path.to_path_buf(),
        reason: format!("the file exceeds the upload limit of {max_len} bytes"),
    }
}

/// `file_name`が、ディレクトリを含まない1つのファイル名かを返す。
pub(crate) fn is_plain_file_name(file_name: &str) -> bool {
    let mut components = Path::new(file_name).components();
    matches!(
        (components.next(), components.next()),
        (Some(Component::Normal(_)), None)
    )
}

pub(crate) fn invalid_file_name(file_name: &str) -> LocalFileError {
    LocalFileError {
        path: PathBuf::from(file_name),
        reason: "the temporary file name must not contain a directory".to_string(),
    }
}
