use serde::{Deserialize, Serialize};

use crate::error::{ErrorCode, UiError};

/// コミットメッセージの最大文字数（02 §3）。
pub const MAX_COMMIT_MESSAGE_LEN: usize = 2000;

/// shikiban が許可する Git 操作のすべて（03 §4）。
/// `push` / `reset` / `checkout` / `clean` など外部影響・破壊的操作は型レベルで存在させない。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GitOp {
    Init,
    StatusPorcelain,
    RevParseHead,
    AddAll,
    Commit { message: String },
}

/// `git status --porcelain=v1 -z --untracked-files=all` の 1 エントリ。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitStatusEntry {
    pub index_status: char,
    pub worktree_status: char,
    pub status: String,
    pub path: String,
    pub orig_path: Option<String>,
}

/// コミットメッセージを 02 §3 の規則で検証する（1〜2000 文字、`\0` 不可、改行可）。
pub fn validate_commit_message(message: &str) -> Result<(), UiError> {
    if message.contains('\0') {
        return Err(UiError::new(
            ErrorCode::UnsafeArgument,
            "コミットメッセージに NUL 文字を含めることはできません",
        ));
    }
    let char_len = message.chars().count();
    if char_len == 0 || message.trim().is_empty() {
        return Err(UiError::new(
            ErrorCode::GitFailed,
            "コミットメッセージを入力してください",
        ));
    }
    if char_len > MAX_COMMIT_MESSAGE_LEN {
        return Err(UiError::new(
            ErrorCode::GitFailed,
            format!("コミットメッセージは {MAX_COMMIT_MESSAGE_LEN} 文字以内で入力してください"),
        ));
    }
    Ok(())
}

/// 許可された `GitOp` からのみ Git の引数配列を組み立てる。
pub fn build_git_args(op: &GitOp) -> Result<Vec<String>, UiError> {
    match op {
        GitOp::Init => Ok(args_init()),
        GitOp::StatusPorcelain => Ok(args_status_porcelain()),
        GitOp::RevParseHead => Ok(args_rev_parse_head()),
        GitOp::AddAll => Ok(args_add_all()),
        GitOp::Commit { message } => args_commit(message),
    }
}

/// `git init` の引数。
pub fn args_init() -> Vec<String> {
    vec!["init".to_string()]
}

/// `git status --porcelain=v1 -z --untracked-files=all` の引数。
pub fn args_status_porcelain() -> Vec<String> {
    vec![
        "status".to_string(),
        "--porcelain=v1".to_string(),
        "-z".to_string(),
        "--untracked-files=all".to_string(),
    ]
}

/// `git rev-parse --verify HEAD` の引数。
pub fn args_rev_parse_head() -> Vec<String> {
    vec![
        "rev-parse".to_string(),
        "--verify".to_string(),
        "HEAD".to_string(),
    ]
}

/// `git add -A` の引数。
pub fn args_add_all() -> Vec<String> {
    vec!["add".to_string(), "-A".to_string()]
}

/// `git commit -m <message>` の引数。
pub fn args_commit(message: &str) -> Result<Vec<String>, UiError> {
    validate_commit_message(message)?;
    Ok(vec![
        "commit".to_string(),
        "-m".to_string(),
        message.to_string(),
    ])
}

/// `git status --porcelain=v1 -z --untracked-files=all` の出力を解析する。
///
/// `-z` 形式では各レコードが NUL (`\0`) 終端され、改名 (`R`) / コピー (`C`) では
/// `XY <new_path>\0<orig_path>\0` の順で 2 レコード出力される。
pub fn parse_porcelain_z(output: &str) -> Result<Vec<GitStatusEntry>, UiError> {
    if output.is_empty() {
        return Ok(Vec::new());
    }

    let mut entries = Vec::new();
    let mut parts = output.split('\0').peekable();

    while let Some(record) = parts.next() {
        if record.is_empty() {
            // 末尾の NUL の後ろの空要素で終了
            if parts.peek().is_none() {
                break;
            }
            return Err(UiError::new(
                ErrorCode::GitFailed,
                "git status の出力に不正な空レコードが含まれています",
            ));
        }

        let bytes = record.as_bytes();
        if bytes.len() < 4
            || !is_valid_porcelain_status_byte(bytes[0])
            || !is_valid_porcelain_status_byte(bytes[1])
            || bytes[2] != b' '
        {
            return Err(UiError::new(
                ErrorCode::GitFailed,
                format!("git status の出力形式が不正です: {record}"),
            ));
        }

        let index_status = bytes[0] as char;
        let worktree_status = bytes[1] as char;
        let status = record[..2].to_string();
        let path = record[3..].to_string();

        let is_rename_or_copy =
            matches!(index_status, 'R' | 'C') || matches!(worktree_status, 'R' | 'C');

        let orig_path = if is_rename_or_copy {
            let Some(orig) = parts.next() else {
                return Err(UiError::new(
                    ErrorCode::GitFailed,
                    format!("git status の改名・コピー元パスが欠落しています: {path}"),
                ));
            };
            if orig.is_empty() {
                return Err(UiError::new(
                    ErrorCode::GitFailed,
                    format!("git status の改名・コピー元パスが空です: {path}"),
                ));
            }
            Some(orig.to_string())
        } else {
            None
        };

        entries.push(GitStatusEntry {
            index_status,
            worktree_status,
            status,
            path,
            orig_path,
        });
    }

    Ok(entries)
}

fn is_valid_porcelain_status_byte(b: u8) -> bool {
    b == b' ' || b.is_ascii_graphic()
}
