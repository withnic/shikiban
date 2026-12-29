use std::env;
use std::sync::Arc;
use std::time::Duration;

use shikiban_core::error::{ErrorCode, UiError};
use shikiban_core::git::{
    build_git_args, parse_porcelain_z, parse_rev_list_left_right_count, GitOp, GitStatusEntry,
    RevListCounts,
};
use shikiban_core::path_policy::validate_local_absolute_path;

use crate::exec::{
    resolve_required_exe, run_command, stderr_tail, ActiveOp, ExecOutput, ExecRequest,
    ProjectBusyTracker, ResolvedExecutable, STDERR_TAIL_LINES,
};

/// 単発 Git 操作の既定タイムアウト（02 §4.3）。
pub const DEFAULT_GIT_TIMEOUT: Duration = Duration::from_secs(30);

pub fn resolve_git(configured_path: &str) -> Result<String, UiError> {
    resolve_git_details(configured_path).map(|found| found.path)
}

pub fn resolve_git_details(configured_path: &str) -> Result<ResolvedExecutable, UiError> {
    resolve_required_exe(configured_path, "git.exe", ErrorCode::GitNotFound, |key| {
        env::var(key).ok()
    })
}

/// 指定した PATH / PATHEXT だけを使うテスト用 API。
pub fn resolve_git_with_env(
    configured_path: &str,
    path_env: Option<&str>,
    pathext_env: Option<&str>,
) -> Result<String, UiError> {
    resolve_required_exe(
        configured_path,
        "git.exe",
        ErrorCode::GitNotFound,
        |key| match key {
            "PATH" => path_env.map(str::to_owned),
            "PATHEXT" => pathext_env.map(str::to_owned),
            _ => None,
        },
    )
    .map(|found| found.path)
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

    /// `git rev-list --left-right --count refs/heads/<base_branch>...HEAD`（読み取り専用）
    pub fn rev_list_counts(
        &self,
        configured_path: &str,
        repo_dir: &str,
        base_branch: &str,
    ) -> Result<RevListCounts, UiError> {
        let op = GitOp::RevListLeftRightCount {
            base_branch: base_branch.to_string(),
        };
        let out = self.run_git(configured_path, repo_dir, &op, None, &[])?;
        ensure_git_ok(&out)?;
        parse_rev_list_left_right_count(&out.stdout)
    }

    /// `git show-ref --verify --quiet refs/heads/<branch>`（読み取り専用）
    pub fn branch_exists(
        &self,
        configured_path: &str,
        repo_dir: &str,
        branch: &str,
    ) -> Result<bool, UiError> {
        let op = GitOp::ShowRefBranch {
            branch: branch.to_string(),
        };
        let out = self.run_git(configured_path, repo_dir, &op, None, &[])?;
        match out.exit_code {
            Some(0) => Ok(true),
            Some(1) => Ok(false),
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
