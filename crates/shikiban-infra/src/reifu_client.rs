use std::env;
use std::sync::Arc;
use std::time::Duration;

use shikiban_core::error::{ErrorCode, UiError};
use shikiban_core::path_policy::validate_local_absolute_path;
use shikiban_core::reifu::{
    args_init, args_link, args_new, args_phase_list, args_preset_list, args_ps, args_status,
    args_sync, args_worktree_add, args_worktree_remove, classify_exit_code, parse_link_report,
    parse_phase_list, parse_presets, parse_ps_report, parse_setup_report, parse_status_report,
    parse_sync_report, parse_worktree_remove_report, LinkAction, LinkCommandReport,
    PhaseListReport, Preset, PsReport, ReifuCommandKind, ReifuExitOutcome, SetupReport,
    StatusReport, SyncReport, WorktreeRemoveReport,
};

use crate::exec::{
    resolve_required_exe, run_command, stderr_tail, ActiveOp, BusyLease, ExecOutput, ExecRequest,
    ProjectBusyTracker, ResolvedExecutable, STDERR_TAIL_LINES,
};

/// `reifu new` / `reifu init` の既定タイムアウト（02 §4.3）。
pub const DEFAULT_SETUP_TIMEOUT: Duration = Duration::from_secs(60);

/// その他の単発 reifu 操作の既定タイムアウト（02 §4.3）。
pub const DEFAULT_OP_TIMEOUT: Duration = Duration::from_secs(30);

/// `reifu worktree remove` の制限時間。生成物の多いフォルダーの削除には数分かかる。
const WORKTREE_REMOVE_TIMEOUT: Duration = Duration::from_secs(15 * 60);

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

pub fn resolve_reifu(configured_path: &str) -> Result<String, UiError> {
    resolve_reifu_details(configured_path).map(|found| found.path)
}

pub fn resolve_reifu_details(configured_path: &str) -> Result<ResolvedExecutable, UiError> {
    resolve_required_exe(
        configured_path,
        "reifu.exe",
        ErrorCode::ReifuNotFound,
        |key| env::var(key).ok(),
    )
}

/// 指定した PATH / PATHEXT だけを使うテスト用 API。
pub fn resolve_reifu_with_env(
    configured_path: &str,
    path_env: Option<&str>,
    pathext_env: Option<&str>,
) -> Result<String, UiError> {
    resolve_required_exe(
        configured_path,
        "reifu.exe",
        ErrorCode::ReifuNotFound,
        |key| match key {
            "PATH" => path_env.map(str::to_owned),
            "PATHEXT" => pathext_env.map(str::to_owned),
            _ => None,
        },
    )
    .map(|found| found.path)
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

    /// `reifu preset apply <name> <dir> --json`。sync が止まっても（Exit 2）結果を返す。
    pub fn preset_apply(
        &self,
        configured_path: &str,
        dir: &str,
        preset: &str,
    ) -> Result<shikiban_core::reifu::PresetApplyReport, UiError> {
        let (out, _) = self.run_once(
            configured_path,
            ReifuCommandKind::PresetApply,
            shikiban_core::reifu::args_preset_apply(dir, preset)?,
            self.timeouts.standard,
            Some(dir),
            "reifu preset apply",
        )?;
        serde_json::from_str(&out.stdout).map_err(|err| {
            UiError::new(ErrorCode::ReifuFailed, format!("reifu preset apply: {err}"))
        })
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

    /// `reifu ps --json`（読み取り専用のため `busy` ロックを取らない）
    pub fn ps(&self, configured_path: &str) -> Result<PsReport, UiError> {
        let (out, _) = self.run_once(
            configured_path,
            ReifuCommandKind::Ps,
            args_ps(),
            self.timeouts.standard,
            None,
            "reifu ps",
        )?;
        parse_ps_report(&out.stdout)
    }

    /// `reifu phase list <dir> --json`（読み取り専用のため `busy` ロックを取らない）
    pub fn phase_list(&self, configured_path: &str, dir: &str) -> Result<PhaseListReport, UiError> {
        let args = args_phase_list(dir)?;
        let (out, _) = self.run_once(
            configured_path,
            ReifuCommandKind::PhaseList,
            args,
            self.timeouts.standard,
            None,
            "reifu phase list",
        )?;
        parse_phase_list(&out.stdout)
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

    /// すでに `dir` の `BusyLease` を保持した状態で `reifu sync` を実行する。
    pub fn sync_with_lease(
        &self,
        configured_path: &str,
        dir: &str,
        dry_run: bool,
        _lease: &BusyLease,
    ) -> Result<SyncReport, UiError> {
        let args = args_sync(dir, dry_run)?;
        let (out, _) = self.run_once(
            configured_path,
            ReifuCommandKind::Sync,
            args,
            self.timeouts.standard,
            None,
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

    /// すでに `dir` の `BusyLease` を保持した状態で `reifu link` を実行する。
    pub fn link_with_lease(
        &self,
        configured_path: &str,
        dir: &str,
        action: LinkAction,
        _lease: &BusyLease,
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
            None,
            "reifu link",
        )?;
        parse_link_report(&out.stdout)
    }

    /// すでに `base_dir` の `BusyLease` を保持した状態で `reifu worktree add --json --from <from_branch> <name>` を実行し、
    /// 生の `ExecOutput` を返す（リンク段階の Exit 1 でも作成結果の JSON を検証するため）。
    pub fn worktree_add_with_lease(
        &self,
        configured_path: &str,
        base_dir: &str,
        from_branch: &str,
        name: &str,
        _lease: &BusyLease,
    ) -> Result<ExecOutput, UiError> {
        validate_local_absolute_path(base_dir)?;
        let args = args_worktree_add(from_branch, name)?;
        let program = resolve_reifu(configured_path)?;
        let req = ExecRequest {
            program,
            args,
            cwd: Some(base_dir.to_string()),
            env: self.extra_env.clone(),
            timeout: self.timeouts.setup,
        };
        run_command(&req).map_err(UiError::from)
    }

    /// すでに `base_dir` の `BusyLease` を保持した状態で `reifu worktree remove --json --delete-branch [--dry-run] <folder_name>` を実行する。
    /// `--force` は渡さない。
    pub fn worktree_remove_with_lease(
        &self,
        configured_path: &str,
        base_dir: &str,
        folder_name: &str,
        dry_run: bool,
        _lease: &BusyLease,
    ) -> Result<WorktreeRemoveReport, UiError> {
        validate_local_absolute_path(base_dir)?;
        let args = args_worktree_remove(folder_name, dry_run)?;
        let program = resolve_reifu(configured_path)?;
        let req = ExecRequest {
            program,
            args,
            cwd: Some(base_dir.to_string()),
            env: self.extra_env.clone(),
            // `node_modules` や `target` を消し終える前に打ち切ると、半端に残る。
            timeout: if dry_run {
                self.timeouts.standard
            } else {
                self.timeouts.standard.max(WORKTREE_REMOVE_TIMEOUT)
            },
        };
        let out = run_command(&req).map_err(UiError::from)?;
        let err_tail = stderr_tail(&out.stderr, STDERR_TAIL_LINES);
        let tail = if !err_tail.trim().is_empty() {
            err_tail
        } else {
            stderr_tail(&out.stdout, STDERR_TAIL_LINES)
        };
        classify_exit_code(ReifuCommandKind::WorktreeRemove, out.exit_code, &tail)?;
        parse_worktree_remove_report(&out.stdout)
    }

    pub fn trust_codex(&self, configured_path: &str, dir: &str) -> Result<(), UiError> {
        let (output, _) = self.run_once(
            configured_path,
            ReifuCommandKind::CodexTrust,
            ["codex", "trust", dir, "--json"].map(str::to_owned).into(),
            self.timeouts.standard,
            Some(dir),
            "reifu codex trust",
        )?;
        let result: shikiban_core::reifu::CodexStatus = serde_json::from_str(&output.stdout)
            .map_err(|err| {
                UiError::new(ErrorCode::ReifuFailed, format!("reifu codex trust: {err}"))
            })?;
        if result.trust != shikiban_core::reifu::CodexTrust::Trusted {
            return Err(UiError::new(
                ErrorCode::ReifuFailed,
                "Codex の信頼を登録できませんでした",
            ));
        }
        Ok(())
    }

    /// エージェントの信頼を登録する（reifu 018）。失敗したエージェントがあっても、ほかの結果を返す。
    pub fn trust_agents(
        &self,
        configured_path: &str,
        dir: &str,
        agents: &[String],
    ) -> Result<shikiban_core::reifu::TrustReport, UiError> {
        if agents.is_empty()
            || agents
                .iter()
                .any(|agent| !shikiban_core::reifu::LIMIT_AGENTS.contains(&agent.as_str()))
        {
            return Err(UiError::new(
                ErrorCode::UnsafeArgument,
                format!("信頼を登録できないエージェントです: {}", agents.join(", ")),
            ));
        }
        let (output, _) = self.run_once(
            configured_path,
            ReifuCommandKind::Trust,
            vec![
                "trust".to_owned(),
                dir.to_owned(),
                "--agent".to_owned(),
                agents.join(","),
                "--json".to_owned(),
            ],
            self.timeouts.standard,
            Some(dir),
            "reifu trust",
        )?;
        serde_json::from_str(&output.stdout).map_err(|err| {
            let tail = stderr_tail(&output.stderr, STDERR_TAIL_LINES);
            UiError::new(
                ErrorCode::ReifuFailed,
                format!("reifu trust: {err}\n{}", tail.trim())
                    .trim_end()
                    .to_owned(),
            )
        })
    }

    /// 利用の上限を解除する（課金でリセットしたときなど）。上限はアカウントごとなので、プロジェクトは要らない。
    pub fn clear_limit(&self, configured_path: &str, agent: &str) -> Result<(), UiError> {
        if !shikiban_core::reifu::LIMIT_AGENTS.contains(&agent) {
            return Err(UiError::new(
                ErrorCode::UnsafeArgument,
                format!("上限を解除できないエージェントです: {agent}"),
            ));
        }
        self.run_once(
            configured_path,
            ReifuCommandKind::LimitsClear,
            ["limits", "clear", agent, "--json"]
                .map(str::to_owned)
                .into(),
            self.timeouts.standard,
            None,
            "reifu limits clear",
        )?;
        Ok(())
    }

    pub fn enable_network(&self, configured_path: &str, dir: &str) -> Result<(), UiError> {
        let (out, _) = self.run_once(
            configured_path,
            ReifuCommandKind::Network,
            ["sandbox", "network", "on", dir, "--json"]
                .map(str::to_owned)
                .into(),
            self.timeouts.standard,
            Some(dir),
            "reifu sandbox network",
        )?;
        let result = shikiban_core::reifu::parse_network_change(&out.stdout)?;
        if !result.network_access || (result.changed && !result.synced) {
            return Err(UiError::new(
                ErrorCode::ReifuFailed,
                "ネットワーク設定を同期できませんでした",
            ));
        }
        Ok(())
    }

    pub fn scan(
        &self,
        configured_path: &str,
        dir: &str,
        unpushed: bool,
    ) -> Result<shikiban_core::reifu::ScanReport, UiError> {
        let mut args: Vec<_> = ["scan", dir, "--json"].map(str::to_owned).into();
        if unpushed {
            args.push("--unpushed".to_owned());
        }
        let (out, _) = self.run_once(
            configured_path,
            ReifuCommandKind::Scan,
            args,
            self.timeouts.standard,
            Some(dir),
            "reifu scan",
        )?;
        shikiban_core::reifu::parse_scan_report(&out.stdout)
    }

    pub fn latest_run(
        &self,
        configured_path: &str,
        dir: &str,
    ) -> Result<shikiban_core::reifu::RunState, UiError> {
        let (out, _) = self.run_once(
            configured_path,
            ReifuCommandKind::Logs,
            ["logs", dir, "--json"].map(str::to_owned).into(),
            self.timeouts.standard,
            None,
            "reifu logs",
        )?;
        shikiban_core::reifu::parse_run_state(&out.stdout)
    }

    pub fn phase_log(
        &self,
        configured_path: &str,
        dir: &str,
        run: &str,
        phase: &str,
        review: bool,
    ) -> Result<String, UiError> {
        let mut args: Vec<_> = ["logs", dir, "--run", run, "--phase", phase]
            .map(str::to_owned)
            .into();
        if review {
            args.push("--review".to_owned());
        }
        let (out, _) = self.run_once(
            configured_path,
            ReifuCommandKind::Logs,
            args,
            self.timeouts.standard,
            None,
            "reifu logs",
        )?;
        Ok(out.stdout)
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

pub const RUN_CANCEL_GRACE: Duration = Duration::from_secs(10);

#[derive(Clone)]
pub struct RunCancel(Arc<std::sync::Mutex<RunInput>>);

struct RunInput {
    child: std::process::Child,
    stdin: Option<std::process::ChildStdin>,
    canceled_at: Option<std::time::Instant>,
}

impl RunCancel {
    pub fn cancel(&self) {
        let mut input = self.0.lock().unwrap_or_else(|err| err.into_inner());
        input
            .canceled_at
            .get_or_insert_with(std::time::Instant::now);
        drop(input.stdin.take());
    }

    pub fn force_kill(&self) -> Result<(), UiError> {
        let mut input = self.0.lock().unwrap_or_else(|err| err.into_inner());
        let child = &mut input.child;
        let wait_error = |err: std::io::Error| crate::exec::ExecError::WaitFailed(err.to_string());
        if child.try_wait().map_err(wait_error)?.is_none() {
            child.kill().map_err(wait_error)?;
        }
        Ok(())
    }

    fn canceled_at(&self) -> Option<std::time::Instant> {
        self.0
            .lock()
            .unwrap_or_else(|err| err.into_inner())
            .canceled_at
    }
}

pub struct RunningReifu {
    cancel: RunCancel,
    _lease: crate::exec::BusyLease,
}

impl ReifuClient {
    pub fn start_run(
        &self,
        configured_path: &str,
        project: &str,
        options: &shikiban_core::reifu::RunOptions,
    ) -> Result<RunningReifu, UiError> {
        use std::process::{Command, Stdio};

        let args = shikiban_core::reifu::args_run(project, options)?;
        let lease = self.busy_tracker.try_acquire(project, ActiveOp::Run)?;
        let program = resolve_reifu(configured_path)?;
        let mut command = Command::new(&program);
        command
            .args(args)
            .envs(self.extra_env.iter().cloned())
            .current_dir(project)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(crate::exec::CREATE_NO_WINDOW);
        }
        let mut child = command
            .spawn()
            .map_err(|err| crate::exec::ExecError::SpawnFailed {
                program,
                message: err.to_string(),
            })?;
        let stdin = child.stdin.take();
        let cancel = RunCancel(Arc::new(std::sync::Mutex::new(RunInput {
            child,
            stdin,
            canceled_at: None,
        })));
        Ok(RunningReifu {
            cancel,
            _lease: lease,
        })
    }
}

impl RunningReifu {
    pub fn cancel_handle(&self) -> RunCancel {
        self.cancel.clone()
    }

    pub fn wait(
        self,
        cancel_grace: Duration,
        mut on_event: impl FnMut(shikiban_core::reifu::RunEvent),
    ) -> Result<(), UiError> {
        use shikiban_core::reifu::{parse_run_event_line, RunEventType};
        use std::io::{BufRead, BufReader, Read};
        use std::sync::mpsc;
        use std::time::Instant;

        let (stdout, stderr) = {
            let mut input = self.cancel.0.lock().unwrap_or_else(|err| err.into_inner());
            (
                input.child.stdout.take().expect("piped stdout"),
                input.child.stderr.take().expect("piped stderr"),
            )
        };
        let (events_tx, events_rx) = mpsc::sync_channel(64);
        std::thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            for line in reader.by_ref().lines() {
                let event = line
                    .map_err(|err| UiError::new(ErrorCode::ReifuBadOutput, err.to_string()))
                    .and_then(|line| parse_run_event_line(&line));
                let invalid = event.is_err();
                if events_tx.send(event).is_err() {
                    return;
                }
                if invalid {
                    drop(events_tx);
                    let _ = std::io::copy(&mut reader, &mut std::io::sink());
                    return;
                }
            }
        });
        let (stderr_tx, stderr_rx) = mpsc::channel();
        std::thread::spawn(move || {
            let mut stderr = stderr;
            let mut tail = Vec::new();
            let mut chunk = [0; 4096];
            while let Ok(count @ 1..) = stderr.read(&mut chunk) {
                tail.extend_from_slice(&chunk[..count]);
                tail.drain(..tail.len().saturating_sub(16384));
            }
            let _ = stderr_tx.send(tail);
        });

        let mut output_error = None;
        let mut terminal = false;
        let mut stdout_closed = false;
        let mut exited_at = None;
        let exit = loop {
            let status = self
                .cancel
                .0
                .lock()
                .unwrap_or_else(|err| err.into_inner())
                .child
                .try_wait()
                .map_err(|err| crate::exec::ExecError::WaitFailed(err.to_string()))?;
            if let Some(status) = status {
                let since = exited_at.get_or_insert_with(Instant::now);
                if stdout_closed || since.elapsed() >= Duration::from_millis(500) {
                    break status;
                }
            } else if self
                .cancel
                .canceled_at()
                .is_some_and(|at| at.elapsed() >= cancel_grace)
            {
                self.cancel.force_kill()?;
                return Err(output_error.unwrap_or_else(|| {
                    UiError::new(
                        ErrorCode::Timeout,
                        "中止の猶予時間を超えたため reifu を強制終了しました",
                    )
                }));
            }
            if stdout_closed {
                std::thread::sleep(Duration::from_millis(10));
                continue;
            }
            match events_rx.recv_timeout(Duration::from_millis(10)) {
                Ok(Ok(event)) => {
                    terminal |= matches!(
                        event.event_type,
                        RunEventType::RunCompleted
                            | RunEventType::RunFailed
                            | RunEventType::RunPlan
                    );
                    on_event(event);
                }
                Ok(Err(err)) => {
                    self.cancel.cancel();
                    output_error = Some(err);
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    stdout_closed = true;
                    if !terminal {
                        self.cancel.cancel();
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
        };
        if let Some(err) = output_error {
            return Err(err);
        }
        let stderr = stderr_rx
            .recv_timeout(Duration::from_millis(100))
            .unwrap_or_default();
        let tail = stderr_tail(&String::from_utf8_lossy(&stderr), STDERR_TAIL_LINES);
        classify_exit_code(ReifuCommandKind::Run, exit.code(), &tail)?;
        if !terminal {
            return Err(UiError::new(
                ErrorCode::ReifuBadOutput,
                format!("reifu の終端イベントがありません\n{tail}"),
            ));
        }
        Ok(())
    }
}

impl Drop for RunningReifu {
    fn drop(&mut self) {
        self.cancel.cancel();
        let _ = self.cancel.force_kill();
        let mut input = self.cancel.0.lock().unwrap_or_else(|err| err.into_inner());
        let _ = input.child.wait();
    }
}
