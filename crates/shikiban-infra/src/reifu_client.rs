use std::env;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use shikiban_core::error::{ErrorCode, UiError};
use shikiban_core::path_policy::is_local_absolute_path;
use shikiban_core::reifu::{
    args_init, args_link, args_new, args_preset_list, args_status, args_sync, classify_exit_code,
    parse_link_report, parse_presets, parse_setup_report, parse_status_report, parse_sync_report,
    LinkAction, LinkCommandReport, Preset, ReifuCommandKind, ReifuExitOutcome, SetupReport,
    StatusReport, SyncReport,
};

use crate::exec::{
    resolve_executable_with_env, run_command, stderr_tail, ActiveOp, ExecOutput, ExecRequest,
    ProjectBusyTracker, STDERR_TAIL_LINES,
};

/// `reifu new` / `reifu init` の既定タイムアウト（02 §4.3）。
pub const DEFAULT_SETUP_TIMEOUT: Duration = Duration::from_secs(60);

/// その他の単発 reifu 操作の既定タイムアウト（02 §4.3）。
pub const DEFAULT_OP_TIMEOUT: Duration = Duration::from_secs(30);

/// reifu 操作のタイムアウト設定（テストで短く差し込める）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReifuTimeouts {
    pub setup: Duration,
    pub standard: Duration,
}

impl Default for ReifuTimeouts {
    fn default() -> Self {
        Self {
            setup: DEFAULT_SETUP_TIMEOUT,
            standard: DEFAULT_OP_TIMEOUT,
        }
    }
}

/// 現在の環境から reifu 実行ファイルを解決する（`configured_path` が空なら `PATH` の `reifu.exe`）。
pub fn resolve_reifu(configured_path: &str) -> Result<String, UiError> {
    let path_env = env::var("PATH").ok();
    let pathext_env = env::var("PATHEXT").ok();
    resolve_reifu_with_env(configured_path, path_env.as_deref(), pathext_env.as_deref())
}

/// 指定した `PATH` / `PATHEXT` で reifu 実行ファイルを解決する。
pub fn resolve_reifu_with_env(
    configured_path: &str,
    path_env: Option<&str>,
    pathext_env: Option<&str>,
) -> Result<String, UiError> {
    let trimmed = configured_path.trim();
    let resolved = if trimmed.is_empty() {
        resolve_executable_with_env("reifu.exe", path_env, pathext_env)
    } else {
        if !is_local_absolute_path(trimmed) || !is_exe_path(trimmed) {
            return Err(reifu_not_found(trimmed));
        }
        resolve_executable_with_env(trimmed, None, None)
    };

    match resolved {
        Ok(path) if is_exe_path(&path) => Ok(path),
        _ => Err(reifu_not_found(if trimmed.is_empty() {
            "reifu.exe"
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

fn reifu_not_found(target: &str) -> UiError {
    UiError::new(
        ErrorCode::ReifuNotFound,
        format!(
            "reifu が見つかりません（{target}）。PATH または設定の reifu_path を確認してください"
        ),
    )
}

/// reifu CLI クライアント。
///
/// 単発操作の排他制御（`ProjectBusyTracker`）を内包し、Phase 5 の `run` 起動・管理を
/// 同じクライアントおよびトラッカー上に拡張できる構成になっている。
#[derive(Debug, Clone)]
pub struct ReifuClient {
    busy_tracker: Arc<ProjectBusyTracker>,
    timeouts: ReifuTimeouts,
    extra_env: Vec<(String, String)>,
}

impl Default for ReifuClient {
    fn default() -> Self {
        Self::new()
    }
}

impl ReifuClient {
    pub fn new() -> Self {
        Self::with_busy_tracker(Arc::new(ProjectBusyTracker::new()))
    }

    pub fn with_busy_tracker(busy_tracker: Arc<ProjectBusyTracker>) -> Self {
        Self {
            busy_tracker,
            timeouts: ReifuTimeouts::default(),
            extra_env: Vec::new(),
        }
    }

    pub fn with_timeouts(mut self, timeouts: ReifuTimeouts) -> Self {
        self.timeouts = timeouts;
        self
    }

    pub fn with_extra_env(mut self, extra_env: Vec<(String, String)>) -> Self {
        self.extra_env = extra_env;
        self
    }

    pub fn busy_tracker(&self) -> Arc<ProjectBusyTracker> {
        Arc::clone(&self.busy_tracker)
    }

    pub fn is_available(&self, configured_path: &str) -> bool {
        resolve_reifu(configured_path).is_ok()
    }

    pub fn is_project_busy(&self, project_dir: &str) -> bool {
        self.busy_tracker.is_busy(project_dir)
    }

    pub fn is_project_running(&self, project_dir: &str) -> bool {
        self.busy_tracker.is_running(project_dir)
    }

    /// `reifu preset list --json`
    pub fn preset_list(&self, configured_path: &str) -> Result<Vec<Preset>, UiError> {
        let (out, _) = self.run_once(
            configured_path,
            ReifuCommandKind::PresetList,
            args_preset_list(),
            self.timeouts.standard,
            None,
            "preset list",
        )?;
        parse_presets(&out.stdout)
    }

    /// `reifu new <dir> --preset <p> [--dry-run] --json`
    pub fn new_project(
        &self,
        configured_path: &str,
        dir: &str,
        preset: &str,
        dry_run: bool,
    ) -> Result<SetupReport, UiError> {
        let args = args_new(dir, preset, dry_run)?;
        let (out, _) = self.run_once(
            configured_path,
            ReifuCommandKind::New,
            args,
            self.timeouts.setup,
            Some(dir),
            "reifu new",
        )?;
        parse_setup_report(&out.stdout)
    }

    /// `reifu init <dir> --preset <p> [--dry-run] --json`
    pub fn init_project(
        &self,
        configured_path: &str,
        dir: &str,
        preset: &str,
        dry_run: bool,
    ) -> Result<SetupReport, UiError> {
        let args = args_init(dir, preset, dry_run)?;
        let (out, _) = self.run_once(
            configured_path,
            ReifuCommandKind::Init,
            args,
            self.timeouts.setup,
            Some(dir),
            "reifu init",
        )?;
        parse_setup_report(&out.stdout)
    }

    /// `reifu status <dir> --json`（読み取り専用のため `busy` ロックを取らない）
    pub fn status(&self, configured_path: &str, dir: &str) -> Result<StatusReport, UiError> {
        let args = args_status(dir)?;
        let (out, _) = self.run_once(
            configured_path,
            ReifuCommandKind::Status,
            args,
            self.timeouts.standard,
            None,
            "reifu status",
        )?;
        parse_status_report(&out.stdout)
    }

    /// `reifu sync <dir> [--dry-run] --json`（Exit 0 および Exit 2 の結果を正常に返す）
    pub fn sync(
        &self,
        configured_path: &str,
        dir: &str,
        dry_run: bool,
    ) -> Result<SyncReport, UiError> {
        let args = args_sync(dir, dry_run)?;
        let (out, _) = self.run_once(
            configured_path,
            ReifuCommandKind::Sync,
            args,
            self.timeouts.standard,
            Some(dir),
            "reifu sync",
        )?;
        parse_sync_report(&out.stdout)
    }

    /// `reifu link <dir> [--check | --force] --json`（`--check` の Exit 3 を正常に返す）
    pub fn link(
        &self,
        configured_path: &str,
        dir: &str,
        action: LinkAction,
    ) -> Result<LinkCommandReport, UiError> {
        let args = args_link(dir, action)?;
        let kind = match action {
            LinkAction::Check => ReifuCommandKind::LinkCheck,
            LinkAction::Repair | LinkAction::Force => ReifuCommandKind::LinkApply,
        };
        let (out, _) = self.run_once(
            configured_path,
            kind,
            args,
            self.timeouts.standard,
            Some(dir),
            "reifu link",
        )?;
        parse_link_report(&out.stdout)
    }

    fn run_once(
        &self,
        configured_path: &str,
        kind: ReifuCommandKind,
        args: Vec<String>,
        timeout: Duration,
        busy_dir: Option<&str>,
        op_label: &'static str,
    ) -> Result<(ExecOutput, ReifuExitOutcome), UiError> {
        let _lease = match busy_dir {
            Some(dir) => Some(
                self.busy_tracker
                    .try_acquire(dir, ActiveOp::SingleOp(op_label))?,
            ),
            None => None,
        };

        let program = resolve_reifu(configured_path)?;
        let req = ExecRequest {
            program,
            args,
            cwd: None,
            env: self.extra_env.clone(),
            timeout,
        };
        let output = run_command(&req).map_err(UiError::from)?;
        let tail = stderr_tail(&output.stderr, STDERR_TAIL_LINES);
        let outcome = classify_exit_code(kind, output.exit_code, &tail)?;
        Ok((output, outcome))
    }
}
