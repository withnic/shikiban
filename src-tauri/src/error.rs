use shikiban_core::error::{ErrorCode, UiError};

pub type CommandResult<T> = Result<T, UiError>;

pub fn lock_error() -> UiError {
    UiError::new(
        ErrorCode::StorageFailed,
        "アプリ状態のロック取得に失敗しました",
    )
}
