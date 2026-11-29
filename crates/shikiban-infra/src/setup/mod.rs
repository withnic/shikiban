mod processes;
mod updates;
pub use updates::ReifuUpdateNotice;
pub mod registry;
pub mod reifu_download;
pub mod runner;

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use shikiban_core::config::Config;
use shikiban_core::error::{ErrorCode, UiError};
use shikiban_core::path_policy::is_local_absolute_path;
use shikiban_core::setup::{
    build_git_config_get_args, build_git_config_set_args, build_npm_install_args,
    build_rustup_toolchain_args, build_vswhere_args, build_winget_install_args, evaluate_setup,
    has_missing_required, is_winget_success_exit_code, required_items_for_preset, setup_item_spec,
    validate_git_user_email, validate_git_user_name, AgentProbe, GitConfigKey, GitIdentityProbe,
    InstallMethod, MissingPresetTool, NodeProbe, ReifuArch, RustProbe, SetupCheckReport,
    SetupItemId, SetupItemState, SetupItemStatus, SetupProbeResult, WingetPackage,
    DEFAULT_INSTALL_TIMEOUT_SECS, INSTALL_CANCELLED_REASON, NPM_UNAVAILABLE_REASON,
    POST_INSTALL_NOT_FOUND_REASON, REIFU_DOWNLOAD_TIMEOUT_SECS, WINGET_UNAVAILABLE_REASON,
};

use crate::exec::{
    resolve_executable_with, resolve_required_exe_with, stderr_tail, ExecRequest, STDERR_TAIL_LINES,
};

pub use processes::ProcessEntry;
pub use registry::{
    append_dir_to_user_path, refresh_process_path, OsSetupEnv, PathRegistry, RegPathKind,
    RegPathValue, SetupEnv, WinPathRegistry,
};
pub use reifu_download::{
    download_bytes_with_redirects, extract_reifu_exe_from_zip, install_reifu_from_release,
    sha256_hex, HttpClient, HttpResponse, UreqHttpClient,
};
pub use runner::{OsSetupCommandRunner, SetupCommandRunner, StreamingOutcome, StreamingRequest};

const GEMINI_API_KEY_NAMES: [&str; 2] = ["GEMINI_API_KEY", "GOOGLE_API_KEY"];
const PROBE_COMMAND_TIMEOUT: Duration = Duration::from_secs(15);

/// 導入 1 回分の結果（導入後の PATH 取り直しと再確認を含む）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstallOutcome {
    pub item: SetupItemState,
    pub report: SetupCheckReport,
    pub cancelled: bool,
}

#[derive(Debug)]
struct ActiveInstall {
    item: SetupItemId,
    cancel: Arc<AtomicBool>,
}

struct InstallLease<'a> {
    slot: &'a Mutex<Option<ActiveInstall>>,
}

impl Drop for InstallLease<'_> {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.slot.lock() {
            *guard = None;
        }
    }
}

enum StepRunResult {
    Success,
    Cancelled,
    Failed(UiError),
}

/// セットアップの確認・導入・Git ユーザー設定・PATH 取り直しを統括するサービス。
/// 通信・レジストリ・子プロセス・環境はすべて trait で差し替え可能。
pub struct SetupService {
    env: Arc<dyn SetupEnv>,
    registry: Arc<dyn PathRegistry>,
    http: Arc<dyn HttpClient>,
    runner: Arc<dyn SetupCommandRunner>,
    list_processes: Box<dyn Fn() -> Option<Vec<ProcessEntry>> + Send + Sync>,
    active: Mutex<Option<ActiveInstall>>,
    install_timeout: Duration,
    reifu_timeout: Duration,
    arch: Option<ReifuArch>,
    extra_env: Vec<(String, String)>,
}

impl Default for SetupService {
    fn default() -> Self {
        Self::new()
    }
}

impl SetupService {
    pub fn new() -> Self {
        Self::with_deps(
            Arc::new(OsSetupEnv),
            Arc::new(WinPathRegistry),
            Arc::new(UreqHttpClient),
            Arc::new(OsSetupCommandRunner),
        )
        .with_process_list(processes::list_processes)
    }

    pub fn with_deps(
        env: Arc<dyn SetupEnv>,
        registry: Arc<dyn PathRegistry>,
        http: Arc<dyn HttpClient>,
        runner: Arc<dyn SetupCommandRunner>,
    ) -> Self {
        Self {
            env,
            registry,
            http,
            runner,
            list_processes: Box::new(|| None),
            active: Mutex::new(None),
            install_timeout: Duration::from_secs(DEFAULT_INSTALL_TIMEOUT_SECS),
            reifu_timeout: Duration::from_secs(REIFU_DOWNLOAD_TIMEOUT_SECS),
            arch: ReifuArch::current(),
            extra_env: Vec::new(),
        }
    }

    pub fn with_process_list(
        mut self,
        list: impl Fn() -> Option<Vec<ProcessEntry>> + Send + Sync + 'static,
    ) -> Self {
        self.list_processes = Box::new(list);
        self
    }

    pub fn background_installer_notice(&self) -> Option<String> {
        let entries = (self.list_processes)()?;
        let process = processes::background_installer(&entries, std::process::id())?;
        Some(format!(
            "前の導入が裏で続いています（{}）。終わってから『再確認』してください",
            process.name
        ))
    }

    pub fn with_install_timeout(mut self, timeout: Duration) -> Self {
        self.install_timeout = timeout;
        self
    }

    pub fn with_reifu_timeout(mut self, timeout: Duration) -> Self {
        self.reifu_timeout = timeout;
        self
    }

    pub fn with_arch(mut self, arch: ReifuArch) -> Self {
        self.arch = Some(arch);
        self
    }

    pub fn with_extra_env(mut self, extra_env: Vec<(String, String)>) -> Self {
        self.extra_env = extra_env;
        self
    }

    /// 現在実行中の導入項目を返す。
    pub fn active_install(&self) -> Option<SetupItemId> {
        self.active
            .lock()
            .ok()
            .and_then(|guard| guard.as_ref().map(|a| a.item))
    }

    /// 実行中の導入に中止シグナルを送る。実行中であれば `true`。
    pub fn cancel_install(&self) -> bool {
        let Ok(guard) = self.active.lock() else {
            return false;
        };
        if let Some(active) = guard.as_ref() {
            active.cancel.store(true, Ordering::Release);
            true
        } else {
            false
        }
    }

    /// レジストリから `PATH` を取り直してプロセスの `PATH` を更新する（005 §3.7）。
    pub fn refresh_path(&self) -> Result<String, UiError> {
        refresh_process_path(self.registry.as_ref(), self.env.as_ref())
    }

    pub fn refresh_path_for_config(&self, config: &Config) -> Result<String, UiError> {
        let agents = config
            .agents
            .iter()
            .filter_map(|agent| agent.command.first().map(String::as_str));
        registry::refresh_process_path_with_agents(
            self.registry.as_ref(),
            self.env.as_ref(),
            agents,
        )
    }

    pub fn refresh_path_or_log(&self, config: &Config) {
        if let Err(err) = self.refresh_path_for_config(config) {
            eprintln!("PATH: {}", err.message);
        }
    }

    /// 各ツールの実在・Git の名前とメールアドレス・vswhere を確認して生データを返す。
    pub fn probe(&self, config: &Config) -> SetupProbeResult {
        let winget_path = self.resolve_program("winget.exe");
        let git_path = self.resolve_required(&config.general.git_path, "git.exe");
        let reifu_path = self.resolve_required(&config.general.reifu_path, "reifu.exe");

        let git_identity = match git_path.as_deref() {
            Some(git_exe) => GitIdentityProbe {
                name: self.read_git_global_config(git_exe, GitConfigKey::UserName),
                email: self.read_git_global_config(git_exe, GitConfigKey::UserEmail),
            },
            None => GitIdentityProbe::default(),
        };

        let agents = config
            .agents
            .iter()
            .map(|agent| {
                let path = agent
                    .command
                    .first()
                    .and_then(|cmd| self.resolve_program(cmd));
                AgentProbe {
                    id: agent.id.clone(),
                    enabled: agent.enabled,
                    path,
                }
            })
            .collect();

        let rust = RustProbe {
            cargo_path: self.resolve_program("cargo.exe"),
            rustup_path: self.resolve_program("rustup.exe"),
            has_msvc_tools: self.check_msvc_tools(),
        };

        let go_path = self.resolve_program("go.exe");
        let node = NodeProbe {
            node_path: self.resolve_program("node.exe"),
            npm_path: self.resolve_program("npm.cmd"),
        };
        let wt_path = self.resolve_program("wt.exe");

        let gemini_api_key_present = GEMINI_API_KEY_NAMES.iter().any(|name| {
            self.registry
                .nonempty_environment_value(name)
                .unwrap_or_else(|| self.env.has_nonempty_var(name))
        });

        SetupProbeResult {
            gemini_api_key_present,
            winget_path,
            git_path,
            git_identity,
            reifu_path,
            agents,
            rust,
            go_path,
            node,
            wt_path,
        }
    }

    /// 全項目を確認して判定結果レポートを返す（005 §3.2）。
    pub fn check_all(&self, config: &Config) -> SetupCheckReport {
        let probe = self.probe(config);
        let mut report = evaluate_setup(&probe);
        report.reifu_version = probe
            .reifu_path
            .as_deref()
            .and_then(|path| self.local_version(path).ok());
        report.reifu_update_required = report
            .reifu_version
            .as_deref()
            .and_then(shikiban_core::setup::compare_reifu_to_minimum)
            == Some(std::cmp::Ordering::Less);
        report
    }

    /// 選んだプリセットに必要な任意ツールのうち不足しているものを確認して返す（005 §3.9）。
    /// 表にないプリセット（`minimal` や独自プリセット）は空を返し、外部コマンドを起動しない。
    pub fn missing_tools_for_preset(&self, preset: &str) -> Vec<MissingPresetTool> {
        let required = required_items_for_preset(preset);
        if required.is_empty() {
            return Vec::new();
        }
        let mut missing = Vec::new();
        for id in required {
            let present = match id {
                SetupItemId::Rust => {
                    self.resolve_program("cargo.exe").is_some()
                        && self.resolve_program("rustup.exe").is_some()
                        && self.check_msvc_tools()
                }
                SetupItemId::Go => self.resolve_program("go.exe").is_some(),
                SetupItemId::NodeJs => {
                    self.resolve_program("node.exe").is_some()
                        && self.resolve_program("npm.cmd").is_some()
                }
                _ => true,
            };
            if !present {
                let spec = setup_item_spec(id);
                missing.push(MissingPresetTool {
                    id,
                    label: spec.label.to_string(),
                });
            }
        }
        missing
    }

    /// Git のグローバルな名前とメールアドレスを検証して設定し、最新の確認結果を返す（005 §3.5）。
    pub fn set_git_identity(
        &self,
        config: &Config,
        name: &str,
        email: &str,
    ) -> Result<SetupCheckReport, UiError> {
        let clean_name = validate_git_user_name(name)?;
        let clean_email = validate_git_user_email(email)?;

        let git_exe = self
            .resolve_required(&config.general.git_path, "git.exe")
            .ok_or_else(|| {
                UiError::new(
                    ErrorCode::GitNotFound,
                    "Git が見つかりません。先に Git を入れてください",
                )
            })?;

        if self
            .read_git_global_config(&git_exe, GitConfigKey::UserName)
            .as_deref()
            != Some(&clean_name)
        {
            self.run_git_config_set(&git_exe, GitConfigKey::UserName, &clean_name)?;
        }
        if self
            .read_git_global_config(&git_exe, GitConfigKey::UserEmail)
            .as_deref()
            != Some(&clean_email)
        {
            self.run_git_config_set(&git_exe, GitConfigKey::UserEmail, &clean_email)?;
        }

        Ok(self.check_all(config))
    }

    /// 指定された 1 項目を導入する。同時実行は 1 件に限る（実行中なら `ErrorCode::Busy`）。
    /// 完了・中止・失敗のいずれも `PATH` を取り直してから全項目を再確認する（005 §3.3・§3.7）。
    pub fn install_item(
        &self,
        item_id: SetupItemId,
        config: &Config,
        on_log: &mut dyn FnMut(&str),
    ) -> Result<InstallOutcome, UiError> {
        self.install_item_with_cancel(item_id, config, Arc::new(AtomicBool::new(false)), on_log)
    }

    /// Shares the cancellation flag with the queue before the runner starts.
    pub fn install_item_with_cancel(
        &self,
        item_id: SetupItemId,
        config: &Config,
        cancel: Arc<AtomicBool>,
        on_log: &mut dyn FnMut(&str),
    ) -> Result<InstallOutcome, UiError> {
        let spec = setup_item_spec(item_id);
        if spec.install == InstallMethod::GitIdentityForm {
            return Err(UiError::new(
                ErrorCode::SetupFailed,
                "Git の名前とメールアドレスは入力欄から設定してください",
            ));
        }

        let _lease = self.acquire_install_lease(item_id, Arc::clone(&cancel))?;

        let step_result = if cancel.load(Ordering::Acquire) {
            StepRunResult::Cancelled
        } else {
            match spec.install {
                InstallMethod::Winget(package) => {
                    self.run_winget_package(package, self.install_timeout, &cancel, on_log)
                }
                InstallMethod::NpmGlobal { package } => self.run_npm(package, &cancel, on_log),
                InstallMethod::ReifuRelease => self.run_reifu_install(&cancel, on_log),
                InstallMethod::RustToolchain => self.run_rust_install(&cancel, on_log),
                InstallMethod::GitIdentityForm => unreachable!(),
            }
        };

        // 導入が終わるたびに PATH を取り直してから確かめ直す（005 §3.3・§3.7）。
        if let Err(err) = self.refresh_path_for_config(config) {
            on_log(&format!(
                "PATH の取り直しで警告が発生しました: {}",
                err.message
            ));
        }

        let mut probe = self.probe(config);
        let hide_gemini = item_id == SetupItemId::AgentGemini
            && !shikiban_core::setup::show_gemini_in_setup(&probe);
        // インストール中に表示条件が消えても、呼び出し元には導入結果を返す。
        probe.gemini_api_key_present |= hide_gemini;
        let mut report = evaluate_setup(&probe);
        let cancelled = matches!(step_result, StepRunResult::Cancelled);

        if let Some(row) = report.items.iter_mut().find(|r| r.id == item_id) {
            match step_result {
                StepRunResult::Success => {
                    if row.status != SetupItemStatus::Ok {
                        row.status = SetupItemStatus::Failed;
                        row.reason = Some(POST_INSTALL_NOT_FOUND_REASON.to_string());
                    }
                }
                StepRunResult::Cancelled => {
                    if row.status != SetupItemStatus::Ok {
                        row.reason = Some(INSTALL_CANCELLED_REASON.to_string());
                    }
                }
                StepRunResult::Failed(err) => {
                    row.status = SetupItemStatus::Failed;
                    row.reason = Some(err.message);
                }
            }
        }
        report.has_missing_required = has_missing_required(&report.items, &probe.agents);

        let item = report
            .items
            .iter()
            .find(|r| r.id == item_id)
            .cloned()
            .expect("item exists in report");
        if hide_gemini {
            report.items.retain(|row| row.id != item_id);
        }

        Ok(InstallOutcome {
            item,
            report,
            cancelled,
        })
    }

    fn acquire_install_lease(
        &self,
        item: SetupItemId,
        cancel: Arc<AtomicBool>,
    ) -> Result<InstallLease<'_>, UiError> {
        let mut guard = self.active.lock().map_err(|_| {
            UiError::new(
                ErrorCode::StorageFailed,
                "導入状態のロック取得に失敗しました",
            )
        })?;
        if let Some(existing) = guard.as_ref() {
            let label = setup_item_spec(existing.item).label;
            return Err(UiError::new(
                ErrorCode::Busy,
                format!("別の項目（{label}）を導入中です"),
            ));
        }
        *guard = Some(ActiveInstall {
            item,
            cancel: Arc::clone(&cancel),
        });
        Ok(InstallLease { slot: &self.active })
    }

    fn run_winget_package(
        &self,
        package: WingetPackage,
        timeout: Duration,
        cancel: &AtomicBool,
        on_log: &mut dyn FnMut(&str),
    ) -> StepRunResult {
        let Some(winget_exe) = self.resolve_program("winget.exe") else {
            return StepRunResult::Failed(UiError::new(
                ErrorCode::CommandNotFound,
                WINGET_UNAVAILABLE_REASON,
            ));
        };
        let args = build_winget_install_args(package);
        let req = StreamingRequest {
            program: winget_exe,
            args,
            env: self.child_env(),
            timeout,
        };
        match self.runner.run_streaming(&req, cancel, on_log) {
            Ok(StreamingOutcome::Exited(code)) if is_winget_success_exit_code(code) => {
                StepRunResult::Success
            }
            Ok(StreamingOutcome::Exited(code)) => {
                let code_label = code
                    .map(|c| c.to_string())
                    .unwrap_or_else(|| "不明".to_string());
                StepRunResult::Failed(UiError::new(
                    ErrorCode::SetupFailed,
                    format!(
                        "winget による {} の導入が失敗しました（終了コード {code_label}）",
                        package.package_id()
                    ),
                ))
            }
            Ok(StreamingOutcome::Cancelled) => StepRunResult::Cancelled,
            Ok(StreamingOutcome::TimedOut { timeout_secs }) => StepRunResult::Failed(UiError::new(
                ErrorCode::Timeout,
                format!("導入がタイムアウトしました（{timeout_secs} 秒）"),
            )),
            Err(err) => StepRunResult::Failed(err.into()),
        }
    }

    fn run_npm(
        &self,
        package: &'static str,
        cancel: &AtomicBool,
        on_log: &mut dyn FnMut(&str),
    ) -> StepRunResult {
        let Some(npm_exe) = self.resolve_program("npm.cmd") else {
            return StepRunResult::Failed(UiError::new(
                ErrorCode::CommandNotFound,
                NPM_UNAVAILABLE_REASON,
            ));
        };
        let args = build_npm_install_args(package);
        let req = StreamingRequest {
            program: npm_exe,
            args,
            env: self.child_env(),
            timeout: self.install_timeout,
        };
        match self.runner.run_streaming(&req, cancel, on_log) {
            Ok(StreamingOutcome::Exited(Some(0))) => StepRunResult::Success,
            Ok(StreamingOutcome::Exited(code)) => {
                let code_label = code
                    .map(|c| c.to_string())
                    .unwrap_or_else(|| "不明".to_string());
                StepRunResult::Failed(UiError::new(
                    ErrorCode::SetupFailed,
                    format!("npm による {package} の導入が失敗しました（終了コード {code_label}）"),
                ))
            }
            Ok(StreamingOutcome::Cancelled) => StepRunResult::Cancelled,
            Ok(StreamingOutcome::TimedOut { timeout_secs }) => StepRunResult::Failed(UiError::new(
                ErrorCode::Timeout,
                format!("導入がタイムアウトしました（{timeout_secs} 秒）"),
            )),
            Err(err) => StepRunResult::Failed(err.into()),
        }
    }

    fn run_reifu_install(
        &self,
        cancel: &AtomicBool,
        on_log: &mut dyn FnMut(&str),
    ) -> StepRunResult {
        let Some(arch) = self.arch else {
            return StepRunResult::Failed(UiError::new(
                ErrorCode::SetupFailed,
                "この CPU アーキテクチャは reifu の自動取得に対応していません",
            ));
        };
        match install_reifu_from_release(
            self.http.as_ref(),
            self.registry.as_ref(),
            self.env.as_ref(),
            arch,
            self.reifu_timeout,
            cancel,
            on_log,
        ) {
            Ok(_) => StepRunResult::Success,
            Err(err) if err.code == ErrorCode::Cancelled => StepRunResult::Cancelled,
            Err(err) => StepRunResult::Failed(err),
        }
    }

    fn run_rust_install(&self, cancel: &AtomicBool, on_log: &mut dyn FnMut(&str)) -> StepRunResult {
        let deadline = Instant::now() + self.install_timeout;
        let timeout_secs = self.install_timeout.as_secs().max(1);
        let remaining_or_timeout = || -> Result<Duration, StepRunResult> {
            deadline
                .checked_duration_since(Instant::now())
                .filter(|d| !d.is_zero())
                .ok_or_else(|| {
                    StepRunResult::Failed(UiError::new(
                        ErrorCode::Timeout,
                        format!("導入がタイムアウトしました（{timeout_secs} 秒）"),
                    ))
                })
        };

        if self.resolve_program("rustup.exe").is_none() {
            let rem = match remaining_or_timeout() {
                Ok(rem) => rem,
                Err(res) => return res,
            };
            on_log("rustup を導入しています...");
            match self.run_winget_package(WingetPackage::Rustup, rem, cancel, on_log) {
                StepRunResult::Success => {
                    let _ = self.refresh_path();
                }
                other => return other,
            }
        }

        if cancel.load(Ordering::Acquire) {
            return StepRunResult::Cancelled;
        }

        let Some(rustup_exe) = self.resolve_program("rustup.exe") else {
            return StepRunResult::Failed(UiError::new(
                ErrorCode::SetupFailed,
                POST_INSTALL_NOT_FOUND_REASON,
            ));
        };

        let rem = match remaining_or_timeout() {
            Ok(rem) => rem,
            Err(res) => return res,
        };
        on_log("Rust の stable ツールチェーンを導入しています...");
        let rustup_req = StreamingRequest {
            program: rustup_exe,
            args: build_rustup_toolchain_args(),
            env: self.child_env(),
            timeout: rem,
        };
        match self.runner.run_streaming(&rustup_req, cancel, on_log) {
            Ok(StreamingOutcome::Exited(Some(0))) => {}
            Ok(StreamingOutcome::Exited(code)) => {
                let code_label = code
                    .map(|c| c.to_string())
                    .unwrap_or_else(|| "不明".to_string());
                return StepRunResult::Failed(UiError::new(
                    ErrorCode::SetupFailed,
                    format!(
                        "rustup によるツールチェーンの導入が失敗しました（終了コード {code_label}）"
                    ),
                ));
            }
            Ok(StreamingOutcome::Cancelled) => return StepRunResult::Cancelled,
            Ok(StreamingOutcome::TimedOut { timeout_secs }) => {
                return StepRunResult::Failed(UiError::new(
                    ErrorCode::Timeout,
                    format!("導入がタイムアウトしました（{timeout_secs} 秒）"),
                ));
            }
            Err(err) => return StepRunResult::Failed(err.into()),
        }

        if cancel.load(Ordering::Acquire) {
            return StepRunResult::Cancelled;
        }

        if !self.check_msvc_tools() {
            let rem = match remaining_or_timeout() {
                Ok(rem) => rem,
                Err(res) => return res,
            };
            on_log("Visual Studio 2022 Build Tools（MSVC C++ ツール）を導入しています...");
            return self.run_winget_package(WingetPackage::VsBuildTools, rem, cancel, on_log);
        }

        StepRunResult::Success
    }

    fn resolve_program(&self, program: &str) -> Option<String> {
        resolve_executable_with(
            program,
            |k| self.env.get_var(k),
            |p| self.env.canonical_file(p),
            |p| self.env.directory_names(p),
        )
        .ok()
        .map(|found| found.path)
    }

    fn resolve_required(&self, configured_path: &str, default: &str) -> Option<String> {
        resolve_required_exe_with(
            configured_path,
            default,
            ErrorCode::CommandNotFound,
            |k| self.env.get_var(k),
            |p| self.env.canonical_file(p),
            |p| self.env.directory_names(p),
        )
        .ok()
        .map(|found| found.path)
    }

    fn read_git_global_config(&self, git_exe: &str, key: GitConfigKey) -> Option<String> {
        let req = ExecRequest {
            program: git_exe.to_string(),
            args: build_git_config_get_args(key),
            cwd: None,
            env: self.child_env(),
            timeout: PROBE_COMMAND_TIMEOUT,
        };
        let out = self.runner.run_capture(&req).ok()?;
        if out.exit_code != Some(0) {
            return None;
        }
        let val = out.stdout.trim();
        (!val.is_empty()).then(|| val.to_string())
    }

    fn run_git_config_set(
        &self,
        git_exe: &str,
        key: GitConfigKey,
        value: &str,
    ) -> Result<(), UiError> {
        let args = build_git_config_set_args(key, value)?;
        let req = ExecRequest {
            program: git_exe.to_string(),
            args,
            cwd: None,
            env: self.child_env(),
            timeout: PROBE_COMMAND_TIMEOUT,
        };
        let out = self.runner.run_capture(&req).map_err(UiError::from)?;
        if out.exit_code == Some(0) {
            Ok(())
        } else {
            let code_label = out
                .exit_code
                .map(|c| c.to_string())
                .unwrap_or_else(|| "不明".to_string());
            let tail = stderr_tail(&out.stderr, STDERR_TAIL_LINES);
            let message = if tail.is_empty() {
                format!(
                    "git config --global {} の設定に失敗しました（終了コード {code_label}）",
                    key.as_str()
                )
            } else {
                format!(
                    "git config --global {} の設定に失敗しました（終了コード {code_label}）\n{tail}",
                    key.as_str()
                )
            };
            Err(UiError::new(ErrorCode::GitFailed, message))
        }
    }

    fn check_msvc_tools(&self) -> bool {
        let Some(vswhere_exe) = self.find_vswhere() else {
            return false;
        };
        let req = ExecRequest {
            program: vswhere_exe,
            args: build_vswhere_args(),
            cwd: None,
            env: self.child_env(),
            timeout: PROBE_COMMAND_TIMEOUT,
        };
        match self.runner.run_capture(&req) {
            Ok(out) => out.exit_code == Some(0) && !out.stdout.trim().is_empty(),
            Err(_) => false,
        }
    }

    fn find_vswhere(&self) -> Option<String> {
        for var in ["ProgramFiles(x86)", "ProgramFiles"] {
            let Some(root) = self.env.get_var(var).filter(|v| is_local_absolute_path(v)) else {
                continue;
            };
            let candidate = Path::new(&root)
                .join("Microsoft Visual Studio")
                .join("Installer")
                .join("vswhere.exe");
            if let Some(found) = self.env.canonical_file(&candidate) {
                return Some(found);
            }
        }
        None
    }

    fn child_env(&self) -> Vec<(String, String)> {
        let mut env = self.env.child_env_overrides();
        env.extend(self.extra_env.iter().cloned());
        env
    }
}
