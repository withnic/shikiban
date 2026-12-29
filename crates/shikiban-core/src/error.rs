use std::fmt;

use serde::{Deserialize, Serialize};

/// UI に返すエラーコード（02_data_modeling §5.2）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    ConfigInvalid,
    PathInvalid,
    PathOutsideRoot,
    NameInvalid,
    ProjectExists,
    NestedRepoUnconfirmed,
    ProjectLimitReached,
    PromptUnsupported,
    CommandNotFound,
    UnsafeArgument,
    LaunchFailed,
    ReifuNotFound,
    GitNotFound,
    ReifuFailed,
    GitFailed,
    ReifuBadOutput,
    Busy,
    Timeout,
    StorageFailed,
    SetupFailed,
    Cancelled,
    ChatUnavailable,
}

/// Tauri コマンドから UI へ返す構造化エラー。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiError {
    pub code: ErrorCode,
    pub message: String,
}

impl UiError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

impl fmt::Display for UiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for UiError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ui_error_serializes_as_code_and_message() {
        let err = UiError::new(ErrorCode::PathOutsideRoot, "プロジェクトの外です");
        let val = serde_json::to_value(&err).expect("serialize UiError");
        assert_eq!(
            val,
            serde_json::json!({
                "code": "path_outside_root",
                "message": "プロジェクトの外です"
            })
        );
    }

    #[test]
    fn all_error_codes_serialize_as_snake_case() {
        let cases = [
            (ErrorCode::ConfigInvalid, "config_invalid"),
            (ErrorCode::PathInvalid, "path_invalid"),
            (ErrorCode::PathOutsideRoot, "path_outside_root"),
            (ErrorCode::NameInvalid, "name_invalid"),
            (ErrorCode::ProjectExists, "project_exists"),
            (ErrorCode::NestedRepoUnconfirmed, "nested_repo_unconfirmed"),
            (ErrorCode::ProjectLimitReached, "project_limit_reached"),
            (ErrorCode::PromptUnsupported, "prompt_unsupported"),
            (ErrorCode::CommandNotFound, "command_not_found"),
            (ErrorCode::UnsafeArgument, "unsafe_argument"),
            (ErrorCode::LaunchFailed, "launch_failed"),
            (ErrorCode::ReifuNotFound, "reifu_not_found"),
            (ErrorCode::GitNotFound, "git_not_found"),
            (ErrorCode::ReifuFailed, "reifu_failed"),
            (ErrorCode::GitFailed, "git_failed"),
            (ErrorCode::ReifuBadOutput, "reifu_bad_output"),
            (ErrorCode::Busy, "busy"),
            (ErrorCode::Timeout, "timeout"),
            (ErrorCode::StorageFailed, "storage_failed"),
            (ErrorCode::SetupFailed, "setup_failed"),
            (ErrorCode::Cancelled, "cancelled"),
            (ErrorCode::ChatUnavailable, "chat_unavailable"),
        ];
        for (code, expected) in cases {
            let serialized = serde_json::to_value(code).expect("serialize ErrorCode");
            assert_eq!(serialized, serde_json::Value::String(expected.to_string()));
        }
    }
}
