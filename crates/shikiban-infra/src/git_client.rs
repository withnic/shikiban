use std::env;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use shikiban_core::error::{ErrorCode, UiError};
use shikiban_core::git::{build_git_args, parse_porcelain_z, GitOp, GitStatusEntry};
use shikiban_core::path_policy::{is_local_absolute_path, validate_local_absolute_path};

use crate::exec::{
    resolve_executable_with_env, run_command, stderr_tail, ActiveOp, ExecOutput, ExecRequest,
    ProjectBusyTracker, STDERR_TAIL_LINES,
};

/// 単発 Git 操作の既定タイムアウト（02 §4.3）。
pub const DEFAULT_GIT_TIMEOUT: Duration = Duration::from_secs(30);

/// 現在の環境から Git 実行ファイルを解決する（`configured_path` が空なら `PATH` の `git.exe`）。
pub fn resolve_git(configured_path: &str) -> Result<String, UiError> {
    let path_env = env::var("PATH").ok();
    let pathext_env = env::var("PATHEXT").ok();
    resolve_git_with_env(configured_path, path_env.as_deref(), pathext_env.as_deref())
}

/// 指定した `PATH` / `PATHEXT` で Git 実行ファイルを解決する。
pub fn resolve_git_with_env(
    configured_path: &str,
    path_env: Option<&str>,
    pathext_env: Option<&str>,
) -> Result<String, UiError> {
    let trimmed = configured_path.trim();
    let resolved = if trimmed.is_empty() {
        resolve_executable_with_env("git.exe", path_env, pathext_env)
    } else {
        if !is_local_absolute_path(trimmed) || !is_exe_path(trimmed) {
            return Err(git_not_found(trimmed));
        }
        resolve_executable_with_env(trimmed, None, None)
    };

    match resolved {
        Ok(path) if is_exe_path(&path) => Ok(path),
        _ => Err(git_not_found(if trimmed.is_empty() {
            "git.exe"
        } else {
            trimmed
        })),
    }
}

fn is_exe_path(path: &str) -> bool {
    Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
}

fn git_not_found(target: &str) -> UiError {
    UiError::new(
        ErrorCode::GitNotFound,
        format!("Git が見つかりません（{target}）。PATH または設定の git_path を確認してください"),
    )
}

/// Git CLI クライアント。
///
/// 実行できる操作は `shikiban_core::git::GitOp`（`init` / `status` / `rev-parse` / `add -A` / `commit`）のみ。
#[derive(Debug, Clone)]
pub struct GitClient {
    busy_tracker: Arc<ProjectBusyTracker>,
    timeout: Duration,
    extra_env: Vec<(String, String)>,
}

impl Default for GitClient {
    fn default() -> Self {
        Self::new()
    }
}

impl GitClient {
    pub fn new() -> Self {
        Self::with_busy_tracker(Arc::new(ProjectBusyTracker::new()))
    }

    pub fn with_busy_tracker(busy_tracker: Arc<ProjectBusyTracker>) -> Self {
        Self {
            busy_tracker,
            timeout: DEFAULT_GIT_TIMEOUT,
            extra_env: Vec::new(),
        }
    }

    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    pub fn with_extra_env(mut self, extra_env: Vec<(String, String)>) -> Self {
        self.extra_env = extra_env;
        self
    }

    pub fn is_available(&self, configured_path: &str) -> bool {
        resolve_git(configured_path).is_ok()
    }

    /// `git init`
    pub fn init(&self, configured_path: &str, repo_dir: &str) -> Result<(), UiError> {
        let out = self.run_git(
            configured_path,
            repo_dir,
            &GitOp::Init,
            Some("git init"),
            &[],
        )?;
        ensure_git_ok(&out)
    }

    /// `git status --porcelain=v1 -z --untracked-files=all`
    pub fn status_porcelain(
        &self,
        configured_path: &str,
        repo_dir: &str,
    ) -> Result<Vec<GitStatusEntry>, UiError> {
        let out = self.run_git(
            configured_path,
            repo_dir,
            &GitOp::StatusPorcelain,
            None,
            &[],
        )?;
        ensure_git_ok(&out)?;
        parse_porcelain_z(&out.stdout)
    }

    /// `git rev-parse --verify HEAD`（コミットが 1 つでもあれば `true`、未コミット初期リポジトリなら `false`）
    pub fn has_head_commit(&self, configured_path: &str, repo_dir: &str) -> Result<bool, UiError> {
        let out = self.run_git(
            configured_path,
            repo_dir,
            &GitOp::RevParseHead,
            None,
            &[("LC_ALL", "C")],
        )?;
        match out.exit_code {
            Some(0) => Ok(true),
            Some(128) => {
                if out
                    .stderr
                    .to_ascii_lowercase()
                    .contains("needed a single revision")
                {
                    Ok(false)
                } else {
                    Err(git_failed(&out))
                }
            }
            _ => Err(git_failed(&out)),
        }
    }

    /// `git add -A`
    pub fn add_all(&self, configured_path: &str, repo_dir: &str) -> Result<(), UiError> {
        let out = self.run_git(
            configured_path,
            repo_dir,
            &GitOp::AddAll,
            Some("git add"),
            &[],
        )?;
        ensure_git_ok(&out)
    }

    /// `git commit -m <message>`（シェルを通さず引数配列で直接渡す）
    pub fn commit(
        &self,
        configured_path: &str,
        repo_dir: &str,
        message: &str,
    ) -> Result<(), UiError> {
        let op = GitOp::Commit {
            message: message.to_string(),
        };
        let out = self.run_git(configured_path, repo_dir, &op, Some("git commit"), &[])?;
        ensure_git_ok(&out)
    }

    /// Hold one lease across staging and committing.
    pub fn commit_all(
        &self,
        configured_path: &str,
        repo_dir: &str,
        message: &str,
    ) -> Result<(), UiError> {
        shikiban_core::git::validate_commit_message(message)?;
        let _lease = self
            .busy_tracker
            .try_acquire(repo_dir, ActiveOp::SingleOp("git commit"))?;
        let out = self.run_git(configured_path, repo_dir, &GitOp::AddAll, None, &[])?;
        ensure_git_ok(&out)?;
        let op = GitOp::Commit {
            message: message.to_string(),
        };
        let out = self.run_git(configured_path, repo_dir, &op, None, &[])?;
        ensure_git_ok(&out)
    }

    fn run_git(
        &self,
        configured_path: &str,
        repo_dir: &str,
        op: &GitOp,
        busy_label: Option<&'static str>,
        op_env: &[(&str, &str)],
    ) -> Result<ExecOutput, UiError> {
        validate_local_absolute_path(repo_dir)?;
        let args = build_git_args(op)?;

        let _lease = match busy_label {
            Some(label) => Some(
                self.busy_tracker
                    .try_acquire(repo_dir, ActiveOp::SingleOp(label))?,
            ),
            None => None,
        };

        let program = resolve_git(configured_path)?;
        let mut env = self.extra_env.clone();
        for (k, v) in op_env {
            env.push(((*k).to_string(), (*v).to_string()));
        }
        let req = ExecRequest {
            program,
            args,
            cwd: Some(repo_dir.to_string()),
            env,
            timeout: self.timeout,
        };
        run_command(&req).map_err(UiError::from)
    }
}

fn ensure_git_ok(output: &ExecOutput) -> Result<(), UiError> {
    if output.exit_code == Some(0) {
        Ok(())
    } else {
        Err(git_failed(output))
    }
}

fn git_failed(output: &ExecOutput) -> UiError {
    let code_label = output
        .exit_code
        .map(|c| c.to_string())
        .unwrap_or_else(|| "不明".to_string());
    let tail = stderr_tail(&output.stderr, STDERR_TAIL_LINES);
    let message = if tail.is_empty() {
        format!("Git が終了コード {code_label} で失敗しました")
    } else {
        format!("Git が終了コード {code_label} で失敗しました:\n{tail}")
    };
    UiError::new(ErrorCode::GitFailed, message)
}
