use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use shikiban_core::config::{AgentDef, Config, LauncherKind};
use shikiban_core::error::{ErrorCode, UiError};
use shikiban_core::launch::{plan_agent_for_login, Launcher};
use shikiban_core::path_policy::{resolve_project_dir, FsProbe};
use shikiban_core::setup::{
    installable_missing_required_items, is_setup_agent_id, setup_item_spec, InstallMethod,
    SetupCheckReport, SetupItemId, SetupItemStatus,
};
use shikiban_infra::exec::resolve_executable;
use shikiban_infra::fs::OsFsProbe;
use shikiban_infra::launch::OsLauncher;
use shikiban_infra::setup::{InstallOutcome, SetupService};
use tauri::{AppHandle, Emitter, Manager, Runtime, State};

use crate::app::{AppRuntime, ManagedRuntime};
use crate::commands::{config_response, run_blocking, LaunchResult};
use crate::error::{lock_error, CommandResult};

/// セットアップ画面へ送る導入状態の変化イベント（005 §3.2・§3.3）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetupStateEvent {
    pub installing_item: Option<SetupItemId>,
    pub batch_running: bool,
    pub report: SetupCheckReport,
}

/// セットアップ導入時の 1 行分のログイベント（005 §3.3）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetupLogEvent {
    pub item: SetupItemId,
    pub line: String,
}

#[derive(Default)]
struct SetupRuntimeState {
    latest_report: Option<SetupCheckReport>,
    installing_item: Option<SetupItemId>,
    batch_running: bool,
    batch_cancel: Option<Arc<AtomicBool>>,
    check_generation: u64,
}

/// セットアップ確認・導入・中止の状態を保持する Tauri マネージド状態。
pub struct SetupManager {
    service: Arc<SetupService>,
    state: Mutex<SetupRuntimeState>,
}

impl Default for SetupManager {
    fn default() -> Self {
        Self::new()
    }
}

impl SetupManager {
    pub fn new() -> Self {
        Self::with_service(Arc::new(SetupService::new()))
    }

    pub fn with_service(service: Arc<SetupService>) -> Self {
        Self {
            service,
            state: Mutex::new(SetupRuntimeState::default()),
        }
    }

    pub fn service(&self) -> Arc<SetupService> {
        Arc::clone(&self.service)
    }

    pub fn snapshot_state(&self) -> CommandResult<Option<SetupStateEvent>> {
        let guard = self.state.lock().map_err(|_| lock_error())?;
        Ok(guard.latest_report.clone().map(|report| SetupStateEvent {
            installing_item: guard.installing_item,
            batch_running: guard.batch_running,
            report,
        }))
    }

    pub fn cancel_install(&self) -> CommandResult<bool> {
        let batch_cancelled = {
            let guard = self.state.lock().map_err(|_| lock_error())?;
            if let Some(flag) = guard.batch_cancel.as_ref() {
                flag.store(true, Ordering::Release);
                true
            } else {
                false
            }
        };
        let item_cancelled = self.service.cancel_install();
        Ok(batch_cancelled || item_cancelled)
    }

    fn begin_check(&self) -> CommandResult<u64> {
        let mut guard = self.state.lock().map_err(|_| lock_error())?;
        if guard.installing_item.is_some() || guard.batch_running {
            return Err(UiError::new(
                ErrorCode::Busy,
                "導入の実行中は再確認できません",
            ));
        }
        guard.check_generation += 1;
        Ok(guard.check_generation)
    }

    fn begin_background_check(&self) -> CommandResult<Option<u64>> {
        let mut guard = self.state.lock().map_err(|_| lock_error())?;
        if guard.installing_item.is_some() || guard.batch_running {
            return Ok(None);
        }
        guard.check_generation += 1;
        Ok(Some(guard.check_generation))
    }

    fn finish_check(&self, generation: u64, report: &SetupCheckReport) -> CommandResult<bool> {
        let mut guard = self.state.lock().map_err(|_| lock_error())?;
        if guard.installing_item.is_some()
            || guard.batch_running
            || guard.check_generation != generation
        {
            return Ok(false);
        }
        guard.latest_report = Some(report.clone());
        Ok(true)
    }

    fn begin_single_install(&self, item: SetupItemId) -> CommandResult<Option<SetupCheckReport>> {
        let mut guard = self.state.lock().map_err(|_| lock_error())?;
        if guard.installing_item.is_some() || guard.batch_running {
            return Err(UiError::new(ErrorCode::Busy, "別の項目を導入中です"));
        }
        guard.installing_item = Some(item);
        guard.batch_running = false;
        guard.batch_cancel = None;
        Ok(guard.latest_report.clone())
    }

    fn begin_batch_install(&self) -> CommandResult<Arc<AtomicBool>> {
        let mut guard = self.state.lock().map_err(|_| lock_error())?;
        if guard.installing_item.is_some() || guard.batch_running {
            return Err(UiError::new(ErrorCode::Busy, "別の項目を導入中です"));
        }
        let cancel = Arc::new(AtomicBool::new(false));
        guard.installing_item = None;
        guard.batch_running = true;
        guard.batch_cancel = Some(Arc::clone(&cancel));
        Ok(cancel)
    }

    fn set_active_item(&self, item: Option<SetupItemId>, report: Option<SetupCheckReport>) {
        if let Ok(mut guard) = self.state.lock() {
            guard.installing_item = item;
            if let Some(rep) = report {
                guard.latest_report = Some(rep);
            }
        }
    }

    fn finish_install(&self, report: Option<SetupCheckReport>) {
        if let Ok(mut guard) = self.state.lock() {
            guard.installing_item = None;
            guard.batch_running = false;
            guard.batch_cancel = None;
            if let Some(rep) = report {
                guard.latest_report = Some(rep);
            }
        }
    }
}

struct InstallStateResetGuard<'a> {
    manager: &'a SetupManager,
    disarmed: bool,
}

impl<'a> InstallStateResetGuard<'a> {
    fn new(manager: &'a SetupManager) -> Self {
        Self {
            manager,
            disarmed: false,
        }
    }

    fn disarm(&mut self) {
        self.disarmed = true;
    }
}

impl Drop for InstallStateResetGuard<'_> {
    fn drop(&mut self) {
        if !self.disarmed {
            self.manager.finish_install(None);
        }
    }
}

/// 起動時や設定変更時にバックグラウンドで全項目を確認し、結果を UI へ送る（起動を待たせない）。
pub fn schedule_check<R: Runtime>(app: &AppHandle<R>, config: Config) -> CommandResult<()> {
    let manager = app.state::<SetupManager>();
    let Some(generation) = manager.begin_background_check()? else {
        return Ok(());
    };
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let manager = app.state::<SetupManager>();
        let service = manager.service();
        let report = service.check_all(&config);
        if let Ok(true) = manager.finish_check(generation, &report) {
            let _ = app.emit("setup-checked", &report);
        }
    });
    Ok(())
}

/// 直近のセットアップ確認・導入状態を返す（起動時の確認が先に終わっていた場合の取りこぼし防止）。
#[tauri::command]
pub fn setup_get_status(
    manager: State<'_, SetupManager>,
) -> CommandResult<Option<SetupStateEvent>> {
    manager.snapshot_state()
}

/// 全項目を確認し、結果をキャッシュして UI へ通知する。
#[tauri::command]
pub async fn setup_check(app: AppHandle) -> CommandResult<SetupCheckReport> {
    run_blocking(move || {
        let config = snapshot_config(&app)?;
        let manager = app.state::<SetupManager>();
        let generation = manager.begin_check()?;
        let service = manager.service();
        let report = service.check_all(&config);
        if manager.finish_check(generation, &report)? {
            let _ = app.emit("setup-checked", &report);
            let _ = app.emit(
                "setup-state",
                SetupStateEvent {
                    installing_item: None,
                    batch_running: false,
                    report: report.clone(),
                },
            );
        }
        Ok(report)
    })
    .await
}

/// 指定した 1 項目を導入する（項目の種類 `SetupItemId` のみを受け取る）。
#[tauri::command]
pub async fn setup_install_item(
    item: SetupItemId,
    app: AppHandle,
) -> CommandResult<InstallOutcome> {
    run_blocking(move || {
        let config = snapshot_config(&app)?;
        let manager = app.state::<SetupManager>();
        let outcome = run_single_install(
            &manager,
            item,
            &config,
            |state_event| {
                let _ = app.emit("setup-state", state_event);
            },
            |log_event| {
                let _ = app.emit("setup-log", log_event);
            },
            || {
                let managed = app.state::<ManagedRuntime>();
                let mut runtime = managed.0.lock().map_err(|_| lock_error())?;
                if enable_installed_gemini(&mut runtime)? {
                    let _ = app.emit("config-changed", config_response(&runtime));
                }
                Ok(runtime.config.clone())
            },
        )?;
        let config = snapshot_config(&app)?;
        let _ = app.emit("setup-checked", &outcome.report);
        let _ = crate::executables::schedule(&app, config);
        Ok(outcome)
    })
    .await
}

/// 足りない必須項目を表の上から順に 1 つずつ導入する（005 §3.3）。
#[tauri::command]
pub async fn setup_install_required(app: AppHandle) -> CommandResult<SetupCheckReport> {
    run_blocking(move || {
        let config = snapshot_config(&app)?;
        let manager = app.state::<SetupManager>();
        let report = run_batch_required_install(
            &manager,
            &config,
            |state_event| {
                let _ = app.emit("setup-state", state_event);
            },
            |log_event| {
                let _ = app.emit("setup-log", log_event);
            },
            || {
                let _ = crate::executables::schedule(&app, config.clone());
            },
        )?;
        let _ = app.emit("setup-checked", &report);
        let _ = crate::executables::schedule(&app, config);
        Ok(report)
    })
    .await
}

/// 実行中の導入（単体・まとめて）に中止を送る。
#[tauri::command]
pub fn setup_cancel_install(manager: State<'_, SetupManager>) -> CommandResult<bool> {
    manager.cancel_install()
}

/// Git のグローバルな `user.name` と `user.email` を設定して全項目を再確認する（005 §3.5）。
#[tauri::command]
pub async fn setup_set_git_identity(
    name: String,
    email: String,
    app: AppHandle,
) -> CommandResult<SetupCheckReport> {
    run_blocking(move || {
        let config = snapshot_config(&app)?;
        let manager = app.state::<SetupManager>();
        let generation = manager.begin_check()?;
        let service = manager.service();
        let report = service.set_git_identity(&config, &name, &email)?;
        if manager.finish_check(generation, &report)? {
            let _ = app.emit("setup-checked", &report);
            let _ = app.emit(
                "setup-state",
                SetupStateEvent {
                    installing_item: None,
                    batch_running: false,
                    report: report.clone(),
                },
            );
        }
        Ok(report)
    })
    .await
}

/// 見つかったエージェントをログイン用に `%USERPROFILE%`・最初の指示なしで起動する（005 §3.8）。
/// UI からはエージェントの ID だけを受け取り、パスや引数は受け取らない。
#[tauri::command]
pub fn setup_launch_agent(
    agent_id: String,
    runtime: State<'_, ManagedRuntime>,
) -> CommandResult<LaunchResult> {
    let (agent, launcher_kind) = {
        let guard = runtime.0.lock().map_err(|_| lock_error())?;
        prepare_setup_agent_login(&guard.config, &agent_id)?
    };

    execute_setup_agent_login_launch(
        &agent,
        launcher_kind,
        &|key| std::env::var(key).ok(),
        &OsFsProbe,
        &resolve_executable,
        &OsLauncher,
    )
}

fn snapshot_config<R: Runtime>(app: &AppHandle<R>) -> CommandResult<Config> {
    let managed = app.state::<ManagedRuntime>();
    let guard = managed.0.lock().map_err(|_| lock_error())?;
    Ok(guard.config.clone())
}

fn enable_installed_gemini(runtime: &mut AppRuntime) -> CommandResult<bool> {
    let mut config = runtime.config.clone();
    let gemini = config
        .agents
        .iter_mut()
        .find(|agent| agent.id == "gemini")
        .ok_or_else(|| UiError::new(ErrorCode::ConfigInvalid, "Gemini の定義が見つかりません"))?;
    if gemini.enabled {
        return Ok(false);
    }
    crate::settings::ensure_config_can_be_saved(runtime)?;
    gemini.enabled = true;
    runtime.config_store.save(&config, &OsFsProbe)?;
    runtime.config = config;
    Ok(true)
}

fn mark_item_installing(report: &SetupCheckReport, item: SetupItemId) -> SetupCheckReport {
    let mut next = report.clone();
    if let Some(row) = next.items.iter_mut().find(|row| row.id == item) {
        row.status = SetupItemStatus::Installing;
        row.reason = None;
    }
    next
}

fn apply_prior_batch_failures(
    report: &mut SetupCheckReport,
    failures: &HashMap<SetupItemId, String>,
) {
    for (id, reason) in failures {
        if let Some(row) = report.items.iter_mut().find(|row| row.id == *id) {
            if row.status != SetupItemStatus::Ok {
                row.status = SetupItemStatus::Failed;
                row.reason = Some(reason.clone());
            }
        }
    }
}

fn run_single_install(
    manager: &SetupManager,
    item: SetupItemId,
    config: &Config,
    mut on_state: impl FnMut(&SetupStateEvent),
    mut on_log: impl FnMut(&SetupLogEvent),
    enable_gemini: impl FnOnce() -> CommandResult<Config>,
) -> CommandResult<InstallOutcome> {
    if setup_item_spec(item).install == InstallMethod::GitIdentityForm {
        return Err(UiError::new(
            ErrorCode::SetupFailed,
            "Git の名前とメールアドレスは入力欄から設定してください",
        ));
    }

    let cached_report = manager.begin_single_install(item)?;
    let mut reset_guard = InstallStateResetGuard::new(manager);
    let service = manager.service();

    let base_report = cached_report.unwrap_or_else(|| service.check_all(config));
    let installing_report = mark_item_installing(&base_report, item);
    manager.set_active_item(Some(item), Some(installing_report.clone()));
    on_state(&SetupStateEvent {
        installing_item: Some(item),
        batch_running: false,
        report: installing_report,
    });

    let mut outcome = match service.install_item(item, config, &mut |line| {
        on_log(&SetupLogEvent {
            item,
            line: line.to_string(),
        });
    }) {
        Ok(outcome) => outcome,
        Err(err) => {
            // 「導入中」の印を残さないよう、導入前の確認結果に戻して UI へ通知する。
            manager.finish_install(Some(base_report.clone()));
            reset_guard.disarm();
            on_state(&SetupStateEvent {
                installing_item: None,
                batch_running: false,
                report: base_report,
            });
            return Err(err);
        }
    };

    // 行から Gemini を入れたら設定で有効にする（006 §3.2）。
    if item == SetupItemId::AgentGemini
        && !outcome.cancelled
        && outcome.item.status == SetupItemStatus::Ok
    {
        match enable_gemini() {
            Ok(next_config) => {
                outcome.report = service.check_all(&next_config);
                if let Some(row) = outcome.report.items.iter().find(|row| row.id == item) {
                    outcome.item = row.clone();
                }
            }
            Err(err) => {
                // 導入自体は済んでいるので、導入前ではなく導入後の確認結果を残してから失敗を返す。
                manager.finish_install(Some(outcome.report.clone()));
                reset_guard.disarm();
                on_state(&SetupStateEvent {
                    installing_item: None,
                    batch_running: false,
                    report: outcome.report,
                });
                return Err(err);
            }
        }
    }

    manager.finish_install(Some(outcome.report.clone()));
    reset_guard.disarm();
    on_state(&SetupStateEvent {
        installing_item: None,
        batch_running: false,
        report: outcome.report.clone(),
    });
    Ok(outcome)
}

fn run_batch_required_install(
    manager: &SetupManager,
    config: &Config,
    mut on_state: impl FnMut(&SetupStateEvent),
    mut on_log: impl FnMut(&SetupLogEvent),
    mut on_item_finished: impl FnMut(),
) -> CommandResult<SetupCheckReport> {
    let cancel = manager.begin_batch_install()?;
    let mut reset_guard = InstallStateResetGuard::new(manager);
    let service = manager.service();

    let mut current_report = service.check_all(config);
    let targets = installable_missing_required_items(&current_report);
    let mut prior_failures: HashMap<SetupItemId, String> = HashMap::new();

    for item in targets {
        if cancel.load(Ordering::Acquire) {
            break;
        }
        let installing_report = mark_item_installing(&current_report, item);
        manager.set_active_item(Some(item), Some(installing_report.clone()));
        on_state(&SetupStateEvent {
            installing_item: Some(item),
            batch_running: true,
            report: installing_report,
        });

        let outcome = match service.install_item(item, config, &mut |line| {
            on_log(&SetupLogEvent {
                item,
                line: line.to_string(),
            });
        }) {
            Ok(outcome) => outcome,
            Err(err) => {
                // 「導入中」の印を残さないよう、直前の確認結果に戻して UI へ通知する。
                manager.finish_install(Some(current_report.clone()));
                reset_guard.disarm();
                on_state(&SetupStateEvent {
                    installing_item: None,
                    batch_running: false,
                    report: current_report,
                });
                return Err(err);
            }
        };
        on_item_finished();

        if outcome.item.status == SetupItemStatus::Failed {
            if let Some(reason) = outcome.item.reason.clone() {
                prior_failures.insert(item, reason);
            }
        } else {
            prior_failures.remove(&item);
        }

        current_report = outcome.report;
        apply_prior_batch_failures(&mut current_report, &prior_failures);
        manager.set_active_item(None, Some(current_report.clone()));
        on_state(&SetupStateEvent {
            installing_item: None,
            batch_running: true,
            report: current_report.clone(),
        });

        if outcome.cancelled || cancel.load(Ordering::Acquire) {
            break;
        }
    }

    manager.finish_install(Some(current_report.clone()));
    reset_guard.disarm();
    on_state(&SetupStateEvent {
        installing_item: None,
        batch_running: false,
        report: current_report.clone(),
    });
    Ok(current_report)
}

fn prepare_setup_agent_login(
    config: &Config,
    agent_id: &str,
) -> CommandResult<(AgentDef, LauncherKind)> {
    if !is_setup_agent_id(agent_id) {
        return Err(UiError::new(
            ErrorCode::CommandNotFound,
            format!("セットアップ対象のエージェント '{agent_id}' が見つかりません"),
        ));
    }
    let agent = config
        .agents
        .iter()
        .find(|a| a.id == agent_id)
        .cloned()
        .ok_or_else(|| {
            UiError::new(
                ErrorCode::CommandNotFound,
                format!("エージェント '{agent_id}' の定義が見つかりません"),
            )
        })?;
    Ok((agent, config.general.launcher))
}

fn execute_setup_agent_login_launch(
    agent: &AgentDef,
    launcher_kind: LauncherKind,
    get_env: &dyn Fn(&str) -> Option<String>,
    probe: &dyn FsProbe,
    resolver: &dyn Fn(&str) -> CommandResult<String>,
    launcher: &dyn Launcher,
) -> CommandResult<LaunchResult> {
    let raw_user_profile = get_env("USERPROFILE").ok_or_else(|| {
        UiError::new(
            ErrorCode::PathInvalid,
            "%USERPROFILE% が設定されていないため起動できません",
        )
    })?;
    let user_profile = resolve_project_dir(&raw_user_profile, probe)?;

    let head = agent
        .command
        .first()
        .ok_or_else(|| UiError::new(ErrorCode::LaunchFailed, "エージェントのコマンドが空です"))?;
    let resolved_program = resolver(head)?;
    let wt_available = launcher.is_wt_available();

    let plan = plan_agent_for_login(
        agent,
        &resolved_program,
        &user_profile,
        launcher_kind,
        wt_available,
    )?;
    launcher.launch(&plan)?;

    Ok(LaunchResult {
        name: agent.name.clone(),
        cwd: plan.cwd,
        mode: plan.mode,
    })
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::path::Path;
    use std::sync::{Arc, Mutex};

    use shikiban_core::launch::{LaunchMode, LaunchPlan};
    use shikiban_core::setup::{SetupItemId, SetupItemStatus};
    use shikiban_infra::exec::{ExecError, ExecOutput, ExecRequest};
    use shikiban_infra::setup::{
        HttpClient, HttpResponse, PathRegistry, RegPathValue, SetupCommandRunner, SetupEnv,
        SetupService, StreamingOutcome, StreamingRequest,
    };
    use tempfile::tempdir;

    use super::*;

    struct RecordingLauncher {
        wt_available: bool,
        launched: RefCell<Vec<LaunchPlan>>,
    }

    impl RecordingLauncher {
        fn new(wt_available: bool) -> Self {
            Self {
                wt_available,
                launched: RefCell::new(Vec::new()),
            }
        }
    }

    impl Launcher for RecordingLauncher {
        fn is_wt_available(&self) -> bool {
            self.wt_available
        }

        fn launch(&self, plan: &LaunchPlan) -> Result<(), UiError> {
            self.launched.borrow_mut().push(plan.clone());
            Ok(())
        }
    }

    struct StubEnv {
        vars: Mutex<HashMap<String, String>>,
    }

    impl StubEnv {
        fn from_root(root: &Path) -> Self {
            let mut vars = HashMap::new();
            let local = root.join("local");
            let appdata = root.join("appdata");
            let profile = root.join("profile");
            let pf = root.join("pf");
            let pf86 = root.join("pf86");
            for dir in [&local, &appdata, &profile, &pf, &pf86] {
                std::fs::create_dir_all(dir).unwrap();
            }
            vars.insert("LOCALAPPDATA".into(), local.display().to_string());
            vars.insert("APPDATA".into(), appdata.display().to_string());
            vars.insert("USERPROFILE".into(), profile.display().to_string());
            vars.insert("ProgramFiles".into(), pf.display().to_string());
            vars.insert("ProgramFiles(x86)".into(), pf86.display().to_string());
            vars.insert("PATH".into(), String::new());
            vars.insert("PATHEXT".into(), ".EXE;.CMD;.BAT".into());
            Self {
                vars: Mutex::new(vars),
            }
        }

        fn set(&self, key: &str, val: String) {
            self.vars.lock().unwrap().insert(key.into(), val);
        }
    }

    impl SetupEnv for StubEnv {
        fn get_var(&self, name: &str) -> Option<String> {
            self.vars.lock().unwrap().get(name).cloned()
        }

        fn set_path(&self, new_path: &str) {
            self.vars
                .lock()
                .unwrap()
                .insert("PATH".into(), new_path.to_string());
        }

        fn canonical_file(&self, path: &Path) -> Option<String> {
            if path.is_file() {
                OsFsProbe.canonicalize(path.to_str()?).ok()
            } else {
                None
            }
        }

        fn dir_exists(&self, path: &str) -> bool {
            Path::new(path).is_dir()
        }

        fn directory_names(&self, _path: &Path) -> Vec<String> {
            Vec::new()
        }
    }

    struct StubRegistry {
        user_path: Mutex<Option<RegPathValue>>,
        vars: Mutex<HashMap<String, String>>,
    }

    impl StubRegistry {
        fn new() -> Self {
            Self {
                user_path: Mutex::new(None),
                vars: Mutex::new(HashMap::new()),
            }
        }
    }

    impl PathRegistry for StubRegistry {
        fn nonempty_environment_value(&self, name: &str) -> Option<bool> {
            self.vars
                .lock()
                .unwrap()
                .get(name)
                .map(|value| !value.is_empty())
        }

        fn read_machine_path(&self) -> Result<Option<RegPathValue>, UiError> {
            Ok(None)
        }

        fn read_user_path(&self) -> Result<Option<RegPathValue>, UiError> {
            Ok(self.user_path.lock().unwrap().clone())
        }

        fn write_user_path(&self, value: &RegPathValue) -> Result<(), UiError> {
            *self.user_path.lock().unwrap() = Some(value.clone());
            Ok(())
        }

        fn broadcast_environment_change(&self) -> Result<(), UiError> {
            Ok(())
        }
    }

    struct FailingHttp;
    impl HttpClient for FailingHttp {
        fn get(
            &self,
            url: &str,
            _timeout: std::time::Duration,
            _max_bytes: usize,
        ) -> Result<HttpResponse, UiError> {
            Err(UiError::new(
                ErrorCode::SetupFailed,
                format!("unexpected http request in test: {url}"),
            ))
        }
    }

    type StreamHandler = dyn Fn(&StreamingRequest, &AtomicBool, &mut dyn FnMut(&str)) -> StreamingOutcome
        + Send
        + Sync;

    struct FakeRunner {
        on_stream: Box<StreamHandler>,
    }

    impl SetupCommandRunner for FakeRunner {
        fn run_capture(&self, _req: &ExecRequest) -> Result<ExecOutput, ExecError> {
            Ok(ExecOutput {
                exit_code: Some(1),
                stdout: String::new(),
                stderr: String::new(),
            })
        }

        fn run_streaming(
            &self,
            req: &StreamingRequest,
            cancel: &AtomicBool,
            on_line: &mut dyn FnMut(&str),
        ) -> Result<StreamingOutcome, ExecError> {
            Ok((self.on_stream)(req, cancel, on_line))
        }
    }

    #[test]
    fn setup_launch_agent_uses_userprofile_cwd_and_passes_no_initial_prompt() {
        let tmp = tempdir().unwrap();
        let profile = resolve_project_dir(tmp.path().to_str().unwrap(), &OsFsProbe).unwrap();

        let config = Config::default();
        let (agent, launcher_kind) = prepare_setup_agent_login(&config, "gemini").unwrap();
        let launcher = RecordingLauncher::new(true);
        let resolver = |_: &str| Ok(r"C:\Tools\gemini.exe".to_string());

        let result = execute_setup_agent_login_launch(
            &agent,
            launcher_kind,
            &|key| (key == "USERPROFILE").then(|| profile.clone()),
            &OsFsProbe,
            &resolver,
            &launcher,
        )
        .expect("login launch succeeds");

        assert_eq!(result.name, "Gemini");
        assert_eq!(result.cwd, profile);
        assert_eq!(result.mode, LaunchMode::WindowsTerminal);

        let plans = launcher.launched.borrow();
        assert_eq!(plans.len(), 1);
        assert_eq!(plans[0].program, "wt.exe");
        assert_eq!(plans[0].cwd, profile);
        // 最初の指示（-i や prompt 文字列）が含まれず、実行ファイルパスで終わること。
        assert_eq!(
            plans[0].args,
            vec![
                "-w",
                "0",
                "new-tab",
                "--title",
                "Gemini",
                "-d",
                &profile,
                r"C:\Tools\gemini.exe",
            ]
        );
        assert!(!plans[0].args.iter().any(|a| a.contains("phase0")));
        assert!(!plans[0].args.iter().any(|a| a == "-i"));

        // コンソールフォールバックでも %USERPROFILE%・引数なし。
        let console_launcher = RecordingLauncher::new(false);
        let console_res = execute_setup_agent_login_launch(
            &agent,
            LauncherKind::Console,
            &|key| (key == "USERPROFILE").then(|| profile.clone()),
            &OsFsProbe,
            &resolver,
            &console_launcher,
        )
        .expect("console login launch succeeds");
        assert_eq!(console_res.mode, LaunchMode::Console);
        assert_eq!(console_res.cwd, profile);
        let console_plans = console_launcher.launched.borrow();
        assert_eq!(console_plans[0].program, r"C:\Tools\gemini.exe");
        assert!(console_plans[0].args.is_empty());
    }

    #[test]
    fn setup_launch_agent_rejects_non_setup_agent_ids_and_paths() {
        let config = Config::default();
        for invalid in [
            "unknown",
            r"C:\Windows\System32\calc.exe",
            "claude --dangerously-skip-permissions",
            "../claude",
            "",
        ] {
            let err = prepare_setup_agent_login(&config, invalid).unwrap_err();
            assert_eq!(err.code, ErrorCode::CommandNotFound, "id={invalid}");
        }
    }

    /// セキュリティテスト: セットアップ導入 IPC は `SetupItemId` のみを受け取り、
    /// winget ID・パス・任意引数の文字列はデシリアライズ段階で拒否される。
    #[test]
    fn security_setup_ipc_payloads_reject_arbitrary_winget_ids_paths_and_args() {
        #[derive(Debug, Deserialize)]
        #[serde(deny_unknown_fields)]
        struct InstallItemPayload {
            item: SetupItemId,
        }

        #[derive(Debug, Deserialize)]
        #[serde(deny_unknown_fields, rename_all = "camelCase")]
        struct LaunchAgentPayload {
            agent_id: String,
        }

        let ok: InstallItemPayload = serde_json::from_str(r#"{"item":"git"}"#).unwrap();
        assert_eq!(ok.item, SetupItemId::Git);

        for malicious in [
            r#"{"item":"Git.Git"}"#,
            r#"{"item":"Evil.Package"}"#,
            r#"{"item":"C:\\Windows\\System32\\cmd.exe"}"#,
            r#"{"item":"git","wingetId":"Evil.Package"}"#,
            r#"{"item":"git","args":["--override","calc.exe"]}"#,
            r#"{"item":"git","path":"C:\\evil"}"#,
        ] {
            assert!(
                serde_json::from_str::<InstallItemPayload>(malicious).is_err(),
                "must reject: {malicious}"
            );
        }

        // ログイン起動 IPC は agentId のみを受け取り、dir / cwd / prompt / args は渡せない。
        let launch_ok: LaunchAgentPayload =
            serde_json::from_str(r#"{"agentId":"claude"}"#).unwrap();
        assert_eq!(launch_ok.agent_id, "claude");

        for malicious_launch in [
            r#"{"agentId":"claude","dir":"C:\\Windows"}"#,
            r#"{"agentId":"claude","cwd":"C:\\Windows"}"#,
            r#"{"agentId":"claude","prompt":"phase0"}"#,
            r#"{"agentId":"claude","args":["/c","calc.exe"]}"#,
        ] {
            assert!(
                serde_json::from_str::<LaunchAgentPayload>(malicious_launch).is_err(),
                "must reject: {malicious_launch}"
            );
        }
    }

    #[test]
    fn gemini_setup_rechecks_environment_and_installs_without_exposing_the_key() {
        const MARKER: &str = "test-gemini-key-that-must-stay-private";
        let tmp = tempdir().unwrap();
        let env = Arc::new(StubEnv::from_root(tmp.path()));
        let registry = Arc::new(StubRegistry::new());
        let npm_dir = tmp.path().join("appdata").join("npm");
        std::fs::create_dir_all(&npm_dir).unwrap();
        let npm = npm_dir.join("npm.cmd");
        std::fs::write(&npm, []).unwrap();
        env.set("PATH", npm_dir.display().to_string());
        let gemini_shim = npm_dir.join("gemini.cmd");
        let runner = Arc::new(FakeRunner {
            on_stream: Box::new(move |req, _cancel, on_line| {
                assert_eq!(Path::new(&req.program), npm);
                assert_eq!(req.args, ["install", "-g", "@google/gemini-cli"]);
                assert!(req.env.iter().all(|(_, value)| !value.contains(MARKER)));
                std::fs::write(&gemini_shim, []).unwrap();
                on_line("Gemini CLI installed");
                StreamingOutcome::Exited(Some(0))
            }),
        });
        let service = Arc::new(SetupService::with_deps(
            env.clone(),
            registry.clone(),
            Arc::new(FailingHttp),
            runner,
        ));
        let manager = SetupManager::with_service(Arc::clone(&service));
        let config = Config::default();
        let visible = || {
            service
                .check_all(&config)
                .items
                .iter()
                .any(|row| row.id == SetupItemId::AgentGemini)
        };

        assert!(!visible());
        for key in ["GEMINI_API_KEY", "GOOGLE_API_KEY"] {
            env.set(key, String::new());
            assert!(!visible(), "empty {key}");
            env.set(key, MARKER.into());
            assert!(visible(), "nonempty {key}");
            assert!(!format!("{:?}", service.probe(&config)).contains(MARKER));
            env.set(key, String::new());
        }
        assert!(!visible());
        registry
            .vars
            .lock()
            .unwrap()
            .insert("GOOGLE_API_KEY".into(), MARKER.into());
        assert!(visible());
        registry
            .vars
            .lock()
            .unwrap()
            .insert("GOOGLE_API_KEY".into(), String::new());
        assert!(!visible());
        registry
            .vars
            .lock()
            .unwrap()
            .insert("GEMINI_API_KEY".into(), MARKER.into());
        assert!(visible());

        let mut runtime = AppRuntime {
            config: config.clone(),
            config_error: None,
            state_warning: None,
            state: Default::default(),
            config_store: shikiban_infra::store::ConfigStore::new(tmp.path()),
            state_store: shikiban_infra::store::StateStore::new(tmp.path()),
            reifu_client: shikiban_infra::reifu_client::ReifuClient::new(),
            git_client: shikiban_infra::git_client::GitClient::new(),
        };
        let mut states = Vec::new();
        let mut logs = Vec::new();
        let outcome = run_single_install(
            &manager,
            SetupItemId::AgentGemini,
            &config,
            |event| states.push(event.clone()),
            |event| logs.push(event.clone()),
            || {
                assert!(enable_installed_gemini(&mut runtime)?);
                Ok(runtime.config.clone())
            },
        )
        .unwrap();
        assert_eq!(outcome.item.status, SetupItemStatus::Ok);
        assert!(outcome.item.enabled);
        assert_eq!(states.len(), 2);
        assert_eq!(states[0].installing_item, Some(SetupItemId::AgentGemini));
        assert_eq!(states[1].report, outcome.report);
        assert_eq!(logs.len(), 1);
        assert_eq!(logs[0].line, "Gemini CLI installed");
        let saved = runtime.config_store.load(&OsFsProbe).unwrap();
        assert_eq!(saved, runtime.config);
        assert!(saved
            .agents
            .iter()
            .any(|agent| agent.id == "gemini" && agent.enabled));
        assert!(!serde_json::to_string(&outcome).unwrap().contains(MARKER));
        assert!(!serde_json::to_string(&states).unwrap().contains(MARKER));
        assert!(!serde_json::to_string(&logs).unwrap().contains(MARKER));
        assert!(!serde_json::to_string(&manager.snapshot_state().unwrap())
            .unwrap()
            .contains(MARKER));
    }

    #[test]
    fn gemini_install_keeps_post_install_report_when_enabling_fails() {
        let tmp = tempdir().unwrap();
        let env = Arc::new(StubEnv::from_root(tmp.path()));
        let npm_dir = tmp.path().join("appdata").join("npm");
        std::fs::create_dir_all(&npm_dir).unwrap();
        std::fs::write(npm_dir.join("npm.cmd"), []).unwrap();
        env.set("PATH", npm_dir.display().to_string());
        env.set("GEMINI_API_KEY", "present".into());
        let gemini_shim = npm_dir.join("gemini.cmd");
        let runner = Arc::new(FakeRunner {
            on_stream: Box::new(move |_req, _cancel, _on_line| {
                std::fs::write(&gemini_shim, []).unwrap();
                StreamingOutcome::Exited(Some(0))
            }),
        });
        let service = Arc::new(SetupService::with_deps(
            env,
            Arc::new(StubRegistry::new()),
            Arc::new(FailingHttp),
            runner,
        ));
        let manager = SetupManager::with_service(service);
        let config = Config::default();

        let mut states = Vec::new();
        let err = run_single_install(
            &manager,
            SetupItemId::AgentGemini,
            &config,
            |event| states.push(event.clone()),
            |_| {},
            || {
                Err(UiError::new(
                    ErrorCode::ConfigInvalid,
                    "設定ファイルが外部で変更されています",
                ))
            },
        )
        .unwrap_err();
        assert_eq!(err.code, ErrorCode::ConfigInvalid);

        // 導入は済んでいるので、導入前（未導入）の結果に戻さない。
        let gemini_status = |report: &SetupCheckReport| {
            report
                .items
                .iter()
                .find(|row| row.id == SetupItemId::AgentGemini)
                .map(|row| row.status)
        };
        let last = states.last().unwrap();
        assert_eq!(last.installing_item, None);
        assert_eq!(gemini_status(&last.report), Some(SetupItemStatus::Ok));
        let cached = manager.snapshot_state().unwrap().unwrap();
        assert_eq!(cached.installing_item, None);
        assert_eq!(gemini_status(&cached.report), Some(SetupItemStatus::Ok));
    }

    #[test]
    fn single_install_emits_installing_logs_and_post_install_state() {
        let tmp = tempdir().unwrap();
        let env = Arc::new(StubEnv::from_root(tmp.path()));
        let bin_dir = tmp.path().join("bin");
        std::fs::create_dir_all(&bin_dir).unwrap();
        let winget_exe = bin_dir.join("winget.exe");
        std::fs::write(&winget_exe, []).unwrap();
        env.set("PATH", bin_dir.display().to_string());

        let registry = Arc::new(StubRegistry::new());
        let reg_for_runner = Arc::clone(&registry);
        let git_dest_dir = tmp.path().join("git_bin");
        let runner = Arc::new(FakeRunner {
            on_stream: Box::new(move |req, _cancel, on_line| {
                assert!(req.args.contains(&"Git.Git".to_string()));
                on_line("Downloading Git...");
                on_line("Installed Git");
                std::fs::create_dir_all(&git_dest_dir).unwrap();
                std::fs::write(git_dest_dir.join("git.exe"), []).unwrap();
                *reg_for_runner.user_path.lock().unwrap() = Some(RegPathValue {
                    value: git_dest_dir.display().to_string(),
                    kind: shikiban_infra::setup::RegPathKind::RegSz,
                });
                StreamingOutcome::Exited(Some(0))
            }),
        });

        let service = Arc::new(SetupService::with_deps(
            env,
            registry,
            Arc::new(FailingHttp),
            runner,
        ));
        let manager = SetupManager::with_service(service);

        let mut states = Vec::new();
        let mut logs = Vec::new();
        let outcome = run_single_install(
            &manager,
            SetupItemId::Git,
            &Config::default(),
            |ev| states.push(ev.clone()),
            |ev| logs.push(ev.clone()),
            || unreachable!("Git install does not enable Gemini"),
        )
        .expect("install succeeds");

        assert_eq!(outcome.item.status, SetupItemStatus::Ok);
        assert_eq!(states.len(), 2);
        assert_eq!(states[0].installing_item, Some(SetupItemId::Git));
        assert_eq!(
            states[0]
                .report
                .items
                .iter()
                .find(|i| i.id == SetupItemId::Git)
                .unwrap()
                .status,
            SetupItemStatus::Installing
        );
        assert_eq!(states[1].installing_item, None);
        assert_eq!(
            states[1]
                .report
                .items
                .iter()
                .find(|i| i.id == SetupItemId::Git)
                .unwrap()
                .status,
            SetupItemStatus::Ok
        );
        assert_eq!(
            logs.iter().map(|l| l.line.as_str()).collect::<Vec<_>>(),
            vec!["Downloading Git...", "Installed Git"]
        );
    }

    /// 回帰テスト: 導入がエラーで終わっても、行や状態に「導入中」が残らず、終わった状態が UI に届く。
    #[test]
    fn single_install_error_clears_installing_state_and_notifies_ui() {
        use std::sync::mpsc;

        let tmp = tempdir().unwrap();
        let env = Arc::new(StubEnv::from_root(tmp.path()));
        let bin_dir = tmp.path().join("bin");
        std::fs::create_dir_all(&bin_dir).unwrap();
        std::fs::write(bin_dir.join("winget.exe"), []).unwrap();
        env.set("PATH", bin_dir.display().to_string());

        // 別スレッドの導入を runner の中で止めておき、サービスの導入枠を埋める。
        let (started_tx, started_rx) = mpsc::channel::<()>();
        let (release_tx, release_rx) = mpsc::channel::<()>();
        let started_tx = Mutex::new(started_tx);
        let release_rx = Mutex::new(release_rx);
        let runner = Arc::new(FakeRunner {
            on_stream: Box::new(move |_req, _cancel, _on_line| {
                started_tx.lock().unwrap().send(()).unwrap();
                release_rx.lock().unwrap().recv().unwrap();
                StreamingOutcome::Exited(Some(1))
            }),
        });
        let service = Arc::new(SetupService::with_deps(
            env,
            Arc::new(StubRegistry::new()),
            Arc::new(FailingHttp),
            runner,
        ));
        let manager = SetupManager::with_service(Arc::clone(&service));

        let blocker = {
            let service = Arc::clone(&service);
            std::thread::spawn(move || {
                service
                    .install_item(SetupItemId::Go, &Config::default(), &mut |_| {})
                    .unwrap();
            })
        };
        started_rx.recv().unwrap();

        let mut states = Vec::new();
        let err = run_single_install(
            &manager,
            SetupItemId::Git,
            &Config::default(),
            |ev| states.push(ev.clone()),
            |_| {},
            || unreachable!("Git install does not enable Gemini"),
        )
        .unwrap_err();
        release_tx.send(()).unwrap();
        blocker.join().unwrap();

        assert_eq!(err.code, ErrorCode::Busy);
        let last = states.last().expect("final state event is emitted");
        assert_eq!(last.installing_item, None);
        assert!(!last.batch_running);
        assert!(last
            .report
            .items
            .iter()
            .all(|i| i.status != SetupItemStatus::Installing));

        let cached = manager.snapshot_state().unwrap().expect("cached report");
        assert_eq!(cached.installing_item, None);
        assert!(cached
            .report
            .items
            .iter()
            .all(|i| i.status != SetupItemStatus::Installing));
    }

    #[test]
    fn batch_required_install_runs_in_table_order_and_stops_when_cancelled() {
        let tmp = tempdir().unwrap();
        let env = Arc::new(StubEnv::from_root(tmp.path()));
        let bin_dir = tmp.path().join("bin");
        std::fs::create_dir_all(&bin_dir).unwrap();
        std::fs::write(bin_dir.join("winget.exe"), []).unwrap();
        env.set("PATH", bin_dir.display().to_string());

        let registry = Arc::new(StubRegistry::new());
        let seen_packages = Arc::new(Mutex::new(Vec::<String>::new()));
        let seen_clone = Arc::clone(&seen_packages);
        let runner = Arc::new(FakeRunner {
            on_stream: Box::new(move |req, _cancel, on_line| {
                if let Some(idx) = req.args.iter().position(|a| a == "--id") {
                    if let Some(pkg) = req.args.get(idx + 1) {
                        seen_clone.lock().unwrap().push(pkg.clone());
                    }
                }
                on_line("cancelled by user");
                StreamingOutcome::Cancelled
            }),
        });

        let service = Arc::new(SetupService::with_deps(
            env,
            registry,
            Arc::new(FailingHttp),
            runner,
        ));
        let manager = SetupManager::with_service(service);

        let mut finished_count = 0usize;
        let report = run_batch_required_install(
            &manager,
            &Config::default(),
            |_ev| {},
            |_log| {},
            || finished_count += 1,
        )
        .expect("batch completes gracefully on cancel");

        // Git が中止されたら reifu に進まず即座に止まる（FailingHttp は呼ばれない）。
        assert_eq!(*seen_packages.lock().unwrap(), vec!["Git.Git".to_string()]);
        assert_eq!(finished_count, 1);
        let git_row = report
            .items
            .iter()
            .find(|i| i.id == SetupItemId::Git)
            .unwrap();
        assert!(git_row
            .reason
            .as_deref()
            .unwrap_or("")
            .contains("中止しました"));
    }

    #[cfg(windows)]
    #[test]
    fn schedule_check_publishes_setup_checked_event_and_caches_snapshot() {
        use std::sync::mpsc;
        use std::time::Duration;
        use tauri::Listener;

        let tmp = tempdir().unwrap();
        let env = Arc::new(StubEnv::from_root(tmp.path()));
        let registry = Arc::new(StubRegistry::new());
        let runner = Arc::new(FakeRunner {
            on_stream: Box::new(|_, _, _| StreamingOutcome::Exited(Some(0))),
        });
        let service = Arc::new(SetupService::with_deps(
            env,
            registry,
            Arc::new(FailingHttp),
            runner,
        ));
        let manager = SetupManager::with_service(service);

        let app = tauri::test::mock_app();
        app.manage(manager);
        let (tx, rx) = mpsc::channel();
        app.listen("setup-checked", move |event| {
            let report: SetupCheckReport = serde_json::from_str(event.payload()).unwrap();
            tx.send(report).unwrap();
        });

        schedule_check(app.handle(), Config::default()).unwrap();
        let received = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(received.has_missing_required);

        let cached = app
            .state::<SetupManager>()
            .snapshot_state()
            .unwrap()
            .expect("cached after startup check");
        assert_eq!(cached.installing_item, None);
        assert!(!cached.batch_running);
        assert_eq!(cached.report, received);
    }
}
