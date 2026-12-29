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
    StatusPorcelainIgnored,
    RevParseHead,
    HeadCommitTime,
    RevListLeftRightCount {
        base_branch: String,
    },
    ShowRefBranch {
        branch: String,
    },
    LogSubjects {
        base_branch: String,
        head: String,
        max_count: usize,
    },
    MergeTreeConflicts {
        base_branch: String,
        head: String,
    },
    MergeBaseIsAncestor {
        head: String,
    },
    MergeFastForward {
        head: String,
    },
    MergeNoFf {
        branch: String,
        head: String,
    },
    MergeAbort,
    AddAll,
    Commit {
        message: String,
    },
}

/// `git rev-list --left-right --count refs/heads/<base>...HEAD` の解析結果。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RevListCounts {
    pub ahead: u32,
    pub behind: u32,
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
        GitOp::StatusPorcelainIgnored => Ok(args_status_porcelain_ignored()),
        GitOp::RevParseHead => Ok(args_rev_parse_head()),
        GitOp::HeadCommitTime => Ok(args_head_commit_time()),
        GitOp::RevListLeftRightCount { base_branch } => args_rev_list_left_right_count(base_branch),
        GitOp::ShowRefBranch { branch } => args_show_ref_branch(branch),
        GitOp::LogSubjects {
            base_branch,
            head,
            max_count,
        } => args_log_subjects(base_branch, head, *max_count),
        GitOp::MergeTreeConflicts { base_branch, head } => {
            args_merge_tree_conflicts(base_branch, head)
        }
        GitOp::MergeBaseIsAncestor { head } => args_merge_base_is_ancestor(head),
        GitOp::MergeFastForward { head } => args_merge_ff_only(head),
        GitOp::MergeNoFf { branch, head } => args_merge_no_ff(branch, head),
        GitOp::MergeAbort => Ok(args_merge_abort()),
        GitOp::AddAll => Ok(args_add_all()),
        GitOp::Commit { message } => args_commit(message),
    }
}

/// コミットハッシュ（SHA-1: 40 桁 または SHA-256: 64 桁の 16 進文字列）か検証する（仕様 023 §3.7）。
pub fn validate_commit_hash(hash: &str) -> Result<(), UiError> {
    let valid_len = hash.len() == 40 || hash.len() == 64;
    if valid_len && hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        Ok(())
    } else {
        Err(UiError::new(
            ErrorCode::UnsafeArgument,
            "コミットハッシュの形式が不正です",
        ))
    }
}

/// ブランチ参照名として安全に `refs/heads/<branch>` へ渡せるか検証する。
pub fn validate_branch_ref_name(branch: &str) -> Result<(), UiError> {
    if branch.is_empty() {
        return Err(UiError::new(
            ErrorCode::UnsafeArgument,
            "ブランチ名が空です",
        ));
    }
    if branch.starts_with('-')
        || branch.starts_with('/')
        || branch.ends_with('/')
        || branch.ends_with('.')
        || branch.ends_with(".lock")
        || branch.contains("..")
    {
        return Err(UiError::new(
            ErrorCode::UnsafeArgument,
            format!("不正なブランチ名です: {branch}"),
        ));
    }
    if branch.chars().any(|c| {
        c.is_control()
            || c.is_ascii_whitespace()
            || matches!(c, '~' | '^' | ':' | '?' | '*' | '[' | '\\')
    }) {
        return Err(UiError::new(
            ErrorCode::UnsafeArgument,
            format!("ブランチ名に使用できない文字が含まれています: {branch}"),
        ));
    }
    Ok(())
}

/// `git rev-list --left-right --count refs/heads/<base_branch>...HEAD` の引数。
pub fn args_rev_list_left_right_count(base_branch: &str) -> Result<Vec<String>, UiError> {
    validate_branch_ref_name(base_branch)?;
    Ok(vec![
        "rev-list".to_string(),
        "--left-right".to_string(),
        "--count".to_string(),
        format!("refs/heads/{base_branch}...HEAD"),
    ])
}

/// `git rev-list --left-right --count refs/heads/<base>...HEAD` の出力を解析する。
/// 左側が `behind`（基準だけにある数）、右側が `ahead`（基準にない数）。
pub fn parse_rev_list_left_right_count(output: &str) -> Result<RevListCounts, UiError> {
    let mut parts = output.split_whitespace();
    let (Some(left), Some(right), None) = (parts.next(), parts.next(), parts.next()) else {
        return Err(UiError::new(
            ErrorCode::GitFailed,
            format!("git rev-list の出力形式が不正です: {}", output.trim()),
        ));
    };
    let behind = left.parse::<u32>().map_err(|_| {
        UiError::new(
            ErrorCode::GitFailed,
            format!("git rev-list の behind 値を解析できません: {left}"),
        )
    })?;
    let ahead = right.parse::<u32>().map_err(|_| {
        UiError::new(
            ErrorCode::GitFailed,
            format!("git rev-list の ahead 値を解析できません: {right}"),
        )
    })?;
    Ok(RevListCounts { ahead, behind })
}

/// `git show-ref --verify --quiet refs/heads/<branch>` の引数。
pub fn args_show_ref_branch(branch: &str) -> Result<Vec<String>, UiError> {
    validate_branch_ref_name(branch)?;
    Ok(vec![
        "show-ref".to_string(),
        "--verify".to_string(),
        "--quiet".to_string(),
        format!("refs/heads/{branch}"),
    ])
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

/// `git status --porcelain=v1 -z --ignored` の引数（仕様 023 §3.8）。
pub fn args_status_porcelain_ignored() -> Vec<String> {
    vec![
        "status".to_string(),
        "--porcelain=v1".to_string(),
        "-z".to_string(),
        "--ignored".to_string(),
    ]
}

/// `git log -z --max-count=<n> --format=%s refs/heads/<base_branch>..<head>` の引数。
pub fn args_log_subjects(
    base_branch: &str,
    head: &str,
    max_count: usize,
) -> Result<Vec<String>, UiError> {
    validate_branch_ref_name(base_branch)?;
    validate_commit_hash(head)?;
    Ok(vec![
        "log".to_string(),
        "-z".to_string(),
        format!("--max-count={max_count}"),
        "--format=%s".to_string(),
        format!("refs/heads/{base_branch}..{head}"),
    ])
}

/// `git log -z --format=%s` の出力を解析する。
pub fn parse_log_subjects_z(output: &str) -> Vec<String> {
    if output.is_empty() {
        return Vec::new();
    }
    output
        .split('\0')
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}

/// `git merge-tree --write-tree --name-only --no-messages -z refs/heads/<base_branch> <head>` の引数。
pub fn args_merge_tree_conflicts(base_branch: &str, head: &str) -> Result<Vec<String>, UiError> {
    validate_branch_ref_name(base_branch)?;
    validate_commit_hash(head)?;
    Ok(vec![
        "merge-tree".to_string(),
        "--write-tree".to_string(),
        "--name-only".to_string(),
        "--no-messages".to_string(),
        "-z".to_string(),
        format!("refs/heads/{base_branch}"),
        head.to_string(),
    ])
}

/// `git merge-tree --write-tree --name-only --no-messages -z` の出力から衝突ファイル一覧を取り出す。
/// 先頭要素はツリー OID のため飛ばし、空要素の手前までを重複なしで返す。
pub fn parse_merge_tree_conflicts_z(output: &str) -> Vec<String> {
    let mut parts = output.split('\0');
    // 先頭の tree OID を読み飛ばす。
    let _tree_oid = parts.next();
    let mut conflicts = Vec::new();
    for part in parts {
        if part.is_empty() {
            break;
        }
        if !conflicts.iter().any(|existing: &String| existing == part) {
            conflicts.push(part.to_string());
        }
    }
    conflicts
}

/// `git merge-base --is-ancestor HEAD <head>` の引数。
pub fn args_merge_base_is_ancestor(head: &str) -> Result<Vec<String>, UiError> {
    validate_commit_hash(head)?;
    Ok(vec![
        "merge-base".to_string(),
        "--is-ancestor".to_string(),
        "HEAD".to_string(),
        head.to_string(),
    ])
}

/// `git merge --ff-only <head>` の引数。
pub fn args_merge_ff_only(head: &str) -> Result<Vec<String>, UiError> {
    validate_commit_hash(head)?;
    Ok(vec![
        "merge".to_string(),
        "--ff-only".to_string(),
        head.to_string(),
    ])
}

/// `git merge --no-ff --no-edit -m "Merge branch '<branch>'" <head>` の引数。
pub fn args_merge_no_ff(branch: &str, head: &str) -> Result<Vec<String>, UiError> {
    validate_branch_ref_name(branch)?;
    validate_commit_hash(head)?;
    Ok(vec![
        "merge".to_string(),
        "--no-ff".to_string(),
        "--no-edit".to_string(),
        "-m".to_string(),
        format!("Merge branch '{branch}'"),
        head.to_string(),
    ])
}

/// `git merge --abort` の引数。
pub fn args_merge_abort() -> Vec<String> {
    vec!["merge".to_string(), "--abort".to_string()]
}

/// パスの末尾要素（ファイル名）が `.env` で始まるか判定する（大文字小文字を区別しない）。
pub fn is_env_file_path(path: &str) -> bool {
    let trimmed = path.trim_end_matches(['/', '\\']);
    let name = trimmed.rsplit(['/', '\\']).next().unwrap_or(trimmed);
    name.to_ascii_lowercase().starts_with(".env")
}

/// `git status --porcelain=v1 -z --ignored` の結果から `!!` の項目を抽出する。
/// `.env` で始まるものを先頭に寄せ（安定順）、`limit` 件までに切り詰める。
/// 戻り値は `(表示用一覧, 総件数)`。
pub fn collect_ignored_paths(entries: &[GitStatusEntry], limit: usize) -> (Vec<String>, usize) {
    let mut env_items = Vec::new();
    let mut other_items = Vec::new();
    for entry in entries {
        if entry.status != "!!" {
            continue;
        }
        if is_env_file_path(&entry.path) {
            env_items.push(entry.path.clone());
        } else {
            other_items.push(entry.path.clone());
        }
    }
    let total = env_items.len() + other_items.len();
    env_items.extend(other_items);
    env_items.truncate(limit);
    (env_items, total)
}

/// `git rev-parse --verify HEAD` の引数。
pub fn args_rev_parse_head() -> Vec<String> {
    vec![
        "rev-parse".to_string(),
        "--verify".to_string(),
        "HEAD".to_string(),
    ]
}

/// `git log -1 --format=%ct HEAD` の引数（最後のコミットの日時。UNIX 秒）。
pub fn args_head_commit_time() -> Vec<String> {
    vec![
        "log".to_string(),
        "-1".to_string(),
        "--format=%ct".to_string(),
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
