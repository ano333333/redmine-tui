//! 取得元を問わず、表示する画像を扱うUsecase。

mod prepare_image;

pub use prepare_image::{IMAGE_FILE_MAX_BYTES, IMAGE_MAX_SIDE, prepare_image};

use crate::stores::{ImageAction, ImageKey};
use crate::usecases::{UsecaseEvent, UsecaseFailure, UsecaseOutput};

/// 画像を`Failed`にし、失敗の理由をイベントで知らせる。
pub(crate) fn fail_image(key: ImageKey, reason: String) -> UsecaseOutput {
    UsecaseOutput {
        actions: vec![ImageAction::Fail { key }.into()],
        requests: Vec::new(),
        events: vec![UsecaseEvent::Failure(UsecaseFailure::ImageLoad {
            key,
            reason,
        })],
    }
}
