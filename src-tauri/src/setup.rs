use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use shikiban_core::config::{AgentDef, Config, LauncherKind};
use shikiban_core::error::{ErrorCode, UiError};
use shikiban_core::launch::{plan_agent_for_login, Launcher};
use shikiban_core::path_policy::{resolve_project_dir, FsProbe};
use shikiban_core::setup::{
    installable_missing_required_items, is_setup_agent_id, SetupCheckReport, SetupItemId,
    SetupItemState, SetupItemStatus,
};
use shikiban_infra::exec::resolve_executable;
use shikiban_infra::fs::OsFsProbe;
use shikiban_infra::launch::OsLauncher;
use shikiban_infra::setup::{InstallOutcome, SetupService};
use tauri::{AppHandle, Emitter, Manager, Runtime, State};

use crate::app::{AppRuntime, ManagedRuntime};
use crate::commands::{config_response, run_blocking, LaunchResult};
use crate::error::{lock_error, CommandResult};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetupStateEvent {
    pub revision: u64,
    pub installing_item: Option<SetupItemId>,
    pub queue: Vec<SetupItemId>,
    pub progress: HashMap<SetupItemId, SetupProgress>,
    pub logs: Vec<SetupLogEvent>,
    pub cancelling: bool,
    pub finished: bool,
    pub failed: bool,
    pub report: SetupCheckReport,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetupProgress {
    pub started_at_ms: u64,
    pub last_line: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetupLogEvent {
    pub revision: u64,
    pub item: SetupItemId,
    pub line: String,
}

struct ActiveItem {
    row: SetupItemState,
    cancel: Arc<AtomicBool>,
    identity_revision: u64,
}

#[derive(Default)]
struct SetupRuntimeState {
    report: Option<SetupCheckReport>,
    active: Option<ActiveItem>,
    queue: VecDeque<SetupItemState>,
    progress: HashMap<SetupItemId, SetupProgress>,
    results: HashMap<SetupItemId, SetupItemState>,
    blocked: HashMap<SetupItemId, SetupItemState>,
    logs: VecDeque<SetupLogEvent>,
    revision: u64,
    check_generation: u64,
    identity_revision: u64,
    finished: bool,
    failed: bool,
}

impl SetupRuntimeState {
    fn snapshot(&self) -> Option<SetupStateEvent> {
        let mut report = self.report.clone()?;
        for row in &mut report.items {
            if let Some(result) = self
                .blocked
                .get(&row.id)
                .or_else(|| self.results.get(&row.id))
            {
                row.status = result.status;
                row.reason.clone_from(&result.reason);
            }
        }
        for (request, status) in self
            .queue
            .iter()
            .map(|row| (row, SetupItemStatus::Queued))
            .chain(
                self.active
                    .iter()
                    .map(|active| (&active.row, SetupItemStatus::Installing)),
            )
        {
            if let Some(row) = report.items.iter_mut().find(|row| row.id == request.id) {
                row.status = status;
                row.reason = None;
            } else {
                let mut row = request.clone();
                row.status = status;
                row.reason = None;
                report.items.push(row);
            }
        }
        Some(SetupStateEvent {
            revision: self.revision,
            installing_item: self.active.as_ref().map(|active| active.row.id),
            queue: self.queue.iter().map(|row| row.id).collect(),
            progress: self.progress.clone(),
            logs: self.logs.iter().cloned().collect(),
            cancelling: self
                .active
                .as_ref()
                .is_some_and(|active| active.cancel.load(Ordering::Acquire)),
            finished: self.finished,
            failed: self.failed,
            report,
        })
    }

    fn publish(&mut self, mut emit: impl FnMut(&SetupStateEvent)) {
        self.revision += 1;
        if let Some(event) = self.snapshot() {
            emit(&event);
        }
    }

    fn replace_report(&mut self, report: SetupCheckReport) {
        let still_missing = |id: &SetupItemId, _: &mut SetupItemState| {
            !report
                .items
                .iter()
                .any(|row| row.id == *id && row.status == SetupItemStatus::Ok)
        };
        self.results.retain(still_missing);
        self.blocked.retain(still_missing);
        self.report = Some(report);
    }

    fn start_next(&mut self, service: &SetupService) {
        if let Some(report) = &self.report {
            self.queue.retain(|request| {
                !report
                    .items
                    .iter()
                    .any(|row| row.id == request.id && row.status == SetupItemStatus::Ok)
            });
        }
        self.active = None;
        while let Some(mut row) = self.queue.pop_front() {
            if let Some(notice) = service.background_installer_notice() {
                row.reason = Some(notice);
                self.progress.remove(&row.id);
                self.blocked.insert(row.id, row);
                continue;
            }
            use std::time::{SystemTime, UNIX_EPOCH};
            self.progress.insert(
                row.id,
                SetupProgress {
                    started_at_ms: SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_millis() as u64,
                    last_line: None,
                },
            );
            self.active = Some(ActiveItem {
                row,
                cancel: Arc::new(AtomicBool::new(false)),
                identity_revision: self.identity_revision,
            });
            break;
        }
    }
}

pub struct SetupManager {
    service: Arc<SetupService>,
    state: Mutex<SetupRuntimeState>,
    identity_write: Mutex<()>,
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
            identity_write: Mutex::new(()),
        }
    }

    pub fn service(&self) -> Arc<SetupService> {
        Arc::clone(&self.service)
    }

    pub(crate) fn is_installing(&self) -> CommandResult<bool> {
        Ok(self
            .state
            .lock()
            .map_err(|_| lock_error())?
            .active
            .is_some())
    }

    pub fn snapshot_state(&self) -> CommandResult<Option<SetupStateEvent>> {
        Ok(self.state.lock().map_err(|_| lock_error())?.snapshot())
    }

    fn begin_check(&self) -> CommandResult<u64> {
        let mut state = self.state.lock().map_err(|_| lock_error())?;
        state.check_generation += 1;
        Ok(state.check_generation)
    }

    fn recheck(
        &self,
        config: &Config,
        emit: impl FnMut(&SetupStateEvent),
    ) -> CommandResult<SetupStateEvent> {
        let generation = self.begin_check()?;
        self.service.refresh_path_or_log(config);
        let mut report = self.service.check_all(config);
        report.background_installer_notice = self.service.background_installer_notice();
        self.finish_check(generation, report, emit)
    }

    fn finish_check(
        &self,
        generation: u64,
        report: SetupCheckReport,
        emit: impl FnMut(&SetupStateEvent),
    ) -> CommandResult<SetupStateEvent> {
        let mut state = self.state.lock().map_err(|_| lock_error())?;
        if state.check_generation == generation || state.report.is_none() {
            state.blocked.clear();
            state.replace_report(report);
            state.publish(emit);
        }
        state.snapshot().ok_or_else(lock_error)
    }

    /// Returns true to the caller that starts the worker.
    fn enqueue(
        &self,
        item: Option<SetupItemId>,
        config: &Config,
        emit: impl FnMut(&SetupStateEvent),
    ) -> CommandResult<bool> {
        let initial = if self.snapshot_state()?.is_none() {
            Some(self.service.check_all(config))
        } else {
            None
        };
        let mut state = self.state.lock().map_err(|_| lock_error())?;
        if state.report.is_none() {
            state.report = initial;
        }
        let snapshot = state.snapshot().ok_or_else(lock_error)?;
        let targets = match item {
            Some(SetupItemId::GitIdentity) => {
                return Err(UiError::new(
                    ErrorCode::SetupFailed,
                    "Git の名前とメールアドレスは入力欄から設定してください",
                ))
            }
            Some(id) => vec![id],
            None => installable_missing_required_items(&snapshot.report),
        };
        let was_active = state.active.is_some();
        let mut added = false;
        for row in targets
            .into_iter()
            .filter_map(|id| snapshot.report.items.iter().find(|row| row.id == id))
        {
            if !matches!(
                row.status,
                SetupItemStatus::Missing | SetupItemStatus::Failed
            ) {
                continue;
            }
            state.results.remove(&row.id);
            state.blocked.remove(&row.id);
            state.queue.push_back(row.clone());
            added = true;
        }
        if added {
            if !was_active {
                state.finished = false;
                state.failed = false;
                state.start_next(&self.service);
                // 裏のインストーラーで全件を見送ったときも、drain と同じく完了として扱う。
                state.finished = state.active.is_none();
            }
            state.publish(emit);
        }
        Ok(added && !was_active && state.active.is_some())
    }

    fn cancel(
        &self,
        item: Option<SetupItemId>,
        emit: impl FnMut(&SetupStateEvent),
    ) -> CommandResult<bool> {
        let mut state = self.state.lock().map_err(|_| lock_error())?;
        let changed = if let Some(item) = item {
            let before = state.queue.len();
            state.queue.retain(|row| row.id != item);
            state.queue.len() != before
        } else if let Some(active) = state.active.as_ref() {
            active.cancel.store(true, Ordering::Release);
            state.queue.clear();
            true
        } else {
            false
        };
        if changed {
            state.publish(emit);
        }
        Ok(changed)
    }

    fn record_log(&self, item: SetupItemId, line: &str, mut emit: impl FnMut(&SetupLogEvent)) {
        if let Ok(mut state) = self.state.lock() {
            state.revision += 1;
            let event = SetupLogEvent {
                revision: state.revision,
                item,
                line: line.to_owned(),
            };
            state.progress.entry(item).or_default().last_line = Some(event.line.clone());
            if state.logs.len() == 500 {
                state.logs.pop_front();
            }
            state.logs.push_back(event.clone());
            drop(state);
            emit(&event);
        }
    }

    /// `load_config` は項目ごとに呼び、待ち行列に入れたあとで変わった設定も導入と再確認に使う。
    /// 読めないときは直前の設定で続ける（実行中の印を残さないため）。
    fn drain(
        &self,
        mut config: Config,
        mut load_config: impl FnMut() -> CommandResult<Config>,
        mut on_state: impl FnMut(&SetupStateEvent),
        mut on_log: impl FnMut(&SetupLogEvent),
        mut enable_gemini: impl FnMut() -> CommandResult<Config>,
        mut on_finished: impl FnMut(&Config, CommandResult<InstallOutcome>),
    ) -> CommandResult<()> {
        loop {
            if let Ok(next) = load_config() {
                config = next;
            }
            let (item, cancel, identity_revision) = {
                let state = self.state.lock().map_err(|_| lock_error())?;
                let Some(active) = &state.active else {
                    return Ok(());
                };
                (
                    active.row.id,
                    Arc::clone(&active.cancel),
                    active.identity_revision,
                )
            };
            let mut installed =
                self.service
                    .install_item_with_cancel(item, &config, cancel, &mut |line| {
                        self.record_log(item, line, &mut on_log);
                    });
            let mut enable_error = None;
            if let Ok(outcome) = &mut installed {
                if item == SetupItemId::AgentGemini
                    && !outcome.cancelled
                    && outcome.item.status == SetupItemStatus::Ok
                {
                    match enable_gemini() {
                        Ok(next) => {
                            config = next;
                            outcome.report = self.service.check_all(&config);
                            if let Some(row) =
                                outcome.report.items.iter().find(|row| row.id == item)
                            {
                                outcome.item = row.clone();
                            }
                        }
                        Err(err) => enable_error = Some(err),
                    }
                }
            }
            let done = {
                let mut state = self.state.lock().map_err(|_| lock_error())?;
                state.check_generation += 1;
                match &installed {
                    Ok(outcome) => {
                        let mut report = outcome.report.clone();
                        if state.identity_revision != identity_revision {
                            if let Some(current) = &state.report {
                                copy_git_identity(&mut report, current);
                            }
                        }
                        state.replace_report(report);
                        if outcome.item.status == SetupItemStatus::Failed
                            || (outcome.cancelled && outcome.item.status != SetupItemStatus::Ok)
                        {
                            state.results.insert(item, outcome.item.clone());
                        }
                        if let Some(err) = &enable_error {
                            let mut row = outcome.item.clone();
                            row.reason = Some(err.message.clone());
                            state.results.insert(item, row);
                        }
                        state.failed |= outcome.item.status == SetupItemStatus::Failed
                            || enable_error.is_some();
                    }
                    Err(err) => {
                        let mut row = state.active.as_ref().expect("active item").row.clone();
                        row.status = SetupItemStatus::Failed;
                        row.reason = Some(err.message.clone());
                        state.results.insert(item, row);
                        state.failed = true;
                    }
                }
                state.start_next(&self.service);
                state.finished = state.active.is_none();
                state.publish(&mut on_state);
                state.finished
            };
            on_finished(&config, enable_error.map_or(installed, Err));
            if done {
                return Ok(());
            }
        }
    }
}

fn copy_git_identity(report: &mut SetupCheckReport, source: &SetupCheckReport) {
    use shikiban_core::setup::SetupRequirement;
    report
        .git_identity_name
        .clone_from(&source.git_identity_name);
    report
        .git_identity_email
        .clone_from(&source.git_identity_email);
    if let (Some(target), Some(identity)) = (
        report
            .items
            .iter_mut()
            .find(|row| row.id == SetupItemId::GitIdentity),
        source
            .items
            .iter()
            .find(|row| row.id == SetupItemId::GitIdentity),
    ) {
        *target = identity.clone();
    }
    report.has_missing_required = !report.has_enabled_agent
        || report.items.iter().any(|row| {
            row.requirement == SetupRequirement::Required && row.status != SetupItemStatus::Ok
        });
}

pub(crate) fn require_current_reifu(app: &AppHandle) -> CommandResult<()> {
    let config = snapshot_config(app)?;
    app.state::<SetupManager>()
        .service()
        .require_current_reifu(&config)
}

pub fn schedule_check<R: Runtime>(app: &AppHandle<R>, config: Config) -> CommandResult<()> {
    let generation = app.state::<SetupManager>().begin_check()?;
    crate::updates::schedule_reifu(app, config.clone());
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let manager = app.state::<SetupManager>();
        let report = manager.service.check_all(&config);
        let _ = manager.finish_check(generation, report, |event| {
            let _ = app.emit("setup-state", event);
            let _ = app.emit("setup-checked", &event.report);
        });
    });
    Ok(())
}

#[tauri::command]
pub fn setup_get_status(
    manager: State<'_, SetupManager>,
) -> CommandResult<Option<SetupStateEvent>> {
    manager.snapshot_state()
}

#[tauri::command]
pub async fn setup_check(app: AppHandle) -> CommandResult<SetupStateEvent> {
    run_blocking(move || {
        let config = snapshot_config(&app)?;
        let manager = app.state::<SetupManager>();
        crate::updates::schedule_reifu(&app, config.clone());
        manager.recheck(&config, |event| {
            let _ = app.emit("setup-state", event);
        })
    })
    .await
}

async fn enqueue_install(app: AppHandle, item: Option<SetupItemId>) -> CommandResult<()> {
    run_blocking(move || {
        let config = snapshot_config(&app)?;
        let manager = app.state::<SetupManager>();
        let updates = app.state::<crate::updates::Updates>();
        let queued = {
            let _gate = updates.allow_start()?;
            manager.enqueue(item, &config, |event| {
                let _ = app.emit("setup-state", event);
            })?
        };
        if queued {
            let app = app.clone();
            tauri::async_runtime::spawn_blocking(move || {
                let manager = app.state::<SetupManager>();
                let _ = manager.drain(
                    config,
                    || snapshot_config(&app),
                    |event| {
                        let _ = app.emit("setup-state", event);
                    },
                    |event| {
                        let _ = app.emit("setup-log", event);
                    },
                    || {
                        let managed = app.state::<ManagedRuntime>();
                        let mut runtime = managed.0.lock().map_err(|_| lock_error())?;
                        if enable_installed_gemini(&mut runtime)? {
                            let _ = app.emit("config-changed", config_response(&runtime));
                        }
                        Ok(runtime.config.clone())
                    },
                    |config, _| {
                        let _ = crate::executables::schedule(&app, config.clone());
                    },
                );
            });
        }
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn setup_install_item(item: SetupItemId, app: AppHandle) -> CommandResult<()> {
    enqueue_install(app, Some(item)).await
}

#[tauri::command]
pub async fn setup_install_required(app: AppHandle) -> CommandResult<()> {
    enqueue_install(app, None).await
}

#[tauri::command]
pub fn setup_cancel_install(
    app: AppHandle,
    manager: State<'_, SetupManager>,
) -> CommandResult<bool> {
    manager.cancel(None, |event| {
        let _ = app.emit("setup-state", event);
    })
}

#[tauri::command]
pub fn setup_cancel_queued(
    item: SetupItemId,
    app: AppHandle,
    manager: State<'_, SetupManager>,
) -> CommandResult<bool> {
    manager.cancel(Some(item), |event| {
        let _ = app.emit("setup-state", event);
    })
}

#[tauri::command]
pub async fn setup_set_git_identity(
    name: String,
    email: String,
    app: AppHandle,
) -> CommandResult<SetupStateEvent> {
    run_blocking(move || {
        let config = snapshot_config(&app)?;
        let manager = app.state::<SetupManager>();
        let _write = manager.identity_write.lock().map_err(|_| lock_error())?;
        let report = manager.service.set_git_identity(&config, &name, &email)?;
        let mut state = manager.state.lock().map_err(|_| lock_error())?;
        state.check_generation += 1;
        state.identity_revision += 1;
        if let Some(current) = state.report.as_mut() {
            copy_git_identity(current, &report);
        } else {
            state.replace_report(report);
        }
        state.publish(|event| {
            let _ = app.emit("setup-state", event);
        });
        state.snapshot().ok_or_else(lock_error)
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
fn run_single_install(
    manager: &SetupManager,
    item: SetupItemId,
    config: &Config,
    mut on_state: impl FnMut(&SetupStateEvent),
    on_log: impl FnMut(&SetupLogEvent),
    enable_gemini: impl FnOnce() -> CommandResult<Config>,
) -> CommandResult<InstallOutcome> {
    let mut enable_gemini = Some(enable_gemini);
    let mut result = None;
    assert!(manager.enqueue(Some(item), config, &mut on_state)?);
    manager.drain(
        config.clone(),
        || Ok(config.clone()),
        on_state,
        on_log,
        || enable_gemini.take().unwrap()(),
        |_, outcome| result = Some(outcome),
    )?;
    result.unwrap()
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
    fn queue_runs_in_order_after_failure_and_timeout_with_rechecks_during_installation() {
        use std::sync::mpsc;
        use std::time::Duration;
        use SetupItemId::{AgentAntigravity, AgentCodex, Git, Go, NodeJs, Reifu};

        let tmp = tempdir().unwrap();
        let env = Arc::new(StubEnv::from_root(tmp.path()));
        let bin = tmp.path().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join("winget.exe"), []).unwrap();
        std::fs::write(bin.join("git.exe"), []).unwrap();
        std::fs::write(bin.join("npm.cmd"), []).unwrap();
        env.set("PATH", bin.display().to_string());
        let node_bin = bin.clone();
        let (started_tx, started_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let release_rx = Mutex::new(release_rx);
        let seen = Arc::new(Mutex::new(Vec::new()));
        let recorded = Arc::clone(&seen);
        let registry = Arc::new(StubRegistry::new());
        *registry.user_path.lock().unwrap() = Some(RegPathValue {
            value: bin.display().to_string(),
            kind: shikiban_infra::setup::RegPathKind::RegSz,
        });
        let runner = Arc::new(FakeRunner {
            on_stream: Box::new(move |req, _, log| {
                let package = if req.program.ends_with("npm.cmd") {
                    assert_eq!(req.args, ["install", "-g", "@openai/codex"]);
                    req.args[2].as_str()
                } else {
                    let index = req.args.iter().position(|arg| arg == "--id").unwrap();
                    req.args[index + 1].as_str()
                };
                recorded.lock().unwrap().push(package.to_owned());
                match package {
                    "Google.AntigravityCLI" => {
                        log("Waiting for winget");
                        started_tx.send(()).unwrap();
                        release_rx
                            .lock()
                            .unwrap()
                            .recv_timeout(Duration::from_secs(5))
                            .unwrap();
                        StreamingOutcome::Exited(Some(1))
                    }
                    "@openai/codex" => StreamingOutcome::TimedOut { timeout_secs: 1 },
                    "OpenJS.NodeJS.LTS" => {
                        std::fs::write(node_bin.join("node.exe"), []).unwrap();
                        std::fs::write(node_bin.join("npm.cmd"), []).unwrap();
                        StreamingOutcome::Exited(Some(0))
                    }
                    _ => panic!("unexpected install: {package}"),
                }
            }),
        });
        let manager = SetupManager::with_service(Arc::new(SetupService::with_deps(
            env,
            registry,
            Arc::new(FailingHttp),
            runner,
        )));
        let config = Config::default();
        assert!(manager
            .enqueue(Some(AgentAntigravity), &config, |_| {})
            .unwrap());

        std::thread::scope(|scope| {
            let worker = scope.spawn(|| {
                manager.drain(
                    config.clone(),
                    || Ok(config.clone()),
                    |_| {},
                    |_| {},
                    || unreachable!(),
                    |_, _| {},
                )
            });
            started_rx.recv_timeout(Duration::from_secs(5)).unwrap();
            let state = manager.snapshot_state().unwrap().unwrap();
            assert_eq!(state.installing_item, Some(AgentAntigravity));
            assert!(state.progress[&AgentAntigravity].started_at_ms > 0);
            assert_eq!(
                state.progress[&AgentAntigravity].last_line.as_deref(),
                Some("Waiting for winget")
            );
            assert_eq!(state.logs[0].line, "Waiting for winget");
            for item in [AgentCodex, Go, NodeJs, AgentCodex, AgentAntigravity, Git] {
                assert!(!manager.enqueue(Some(item), &config, |_| {}).unwrap());
            }
            assert!(manager.cancel(Some(Go), |_| {}).unwrap());
            assert!(!manager.cancel(Some(Go), |_| {}).unwrap());
            assert!(!manager.enqueue(None, &config, |_| {}).unwrap());
            assert!(!manager.enqueue(None, &config, |_| {}).unwrap());

            let generation = manager.begin_check().unwrap();
            let checked = manager
                .finish_check(generation, manager.service.check_all(&config), |_| {})
                .unwrap();
            assert_eq!(checked.queue, [AgentCodex, NodeJs, Reifu]);
            let status = |item| {
                checked
                    .report
                    .items
                    .iter()
                    .find(|row| row.id == item)
                    .unwrap()
                    .status
            };
            assert_eq!(status(AgentAntigravity), SetupItemStatus::Installing);
            assert_eq!(status(AgentCodex), SetupItemStatus::Queued);
            assert_eq!(status(NodeJs), SetupItemStatus::Queued);
            assert_eq!(status(Reifu), SetupItemStatus::Queued);
            assert_eq!(status(Go), SetupItemStatus::Missing);
            assert_eq!(status(Git), SetupItemStatus::Ok);
            // Remove reifu so this test exercises only the fake winget runner.
            assert!(manager.cancel(Some(Reifu), |_| {}).unwrap());

            release_tx.send(()).unwrap();
            worker.join().unwrap().unwrap();
        });

        let state = manager.snapshot_state().unwrap().unwrap();
        assert_eq!(
            *seen.lock().unwrap(),
            [
                "Google.AntigravityCLI",
                "@openai/codex",
                "OpenJS.NodeJS.LTS"
            ]
        );
        assert!(state.finished);
        assert!(state.failed);
        assert_eq!(state.installing_item, None);
        assert!(state.queue.is_empty());
        for (item, expected) in [
            (AgentAntigravity, SetupItemStatus::Failed),
            (AgentCodex, SetupItemStatus::Failed),
            (NodeJs, SetupItemStatus::Ok),
        ] {
            assert_eq!(
                state
                    .report
                    .items
                    .iter()
                    .find(|row| row.id == item)
                    .unwrap()
                    .status,
                expected
            );
        }
    }

    #[test]
    fn background_installers_skip_queued_items_and_are_reported_on_recheck() {
        use shikiban_infra::setup::ProcessEntry;
        use std::sync::atomic::AtomicUsize;
        use SetupItemId::{Git, Go, NodeJs};

        let tmp = tempdir().unwrap();
        let env = Arc::new(StubEnv::from_root(tmp.path()));
        let bin = tmp.path().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join("winget.exe"), []).unwrap();
        env.set("PATH", bin.display().to_string());
        let registry = Arc::new(StubRegistry::new());
        *registry.user_path.lock().unwrap() = Some(RegPathValue {
            value: bin.display().to_string(),
            kind: shikiban_infra::setup::RegPathKind::RegSz,
        });
        let scans = Arc::new(AtomicUsize::new(0));
        let list_scans = Arc::clone(&scans);
        let runner = Arc::new(FakeRunner {
            on_stream: Box::new(move |req, _, _| {
                let index = req.args.iter().position(|arg| arg == "--id").unwrap();
                match req.args[index + 1].as_str() {
                    "Git.Git" => std::fs::write(bin.join("git.exe"), []).unwrap(),
                    "OpenJS.NodeJS.LTS" => {
                        std::fs::write(bin.join("node.exe"), []).unwrap();
                        std::fs::write(bin.join("npm.cmd"), []).unwrap();
                    }
                    other => panic!("unexpected install: {other}"),
                }
                StreamingOutcome::Exited(Some(0))
            }),
        });
        let service = SetupService::with_deps(env, registry, Arc::new(FailingHttp), runner)
            .with_process_list(move || match list_scans.fetch_add(1, Ordering::Relaxed) {
                0 => Some(vec![ProcessEntry {
                    name: "winget.exe".into(),
                    parent_pid: std::process::id(),
                }]),
                1 | 3 => Some(vec![ProcessEntry {
                    name: "VS_Installer.EXE".into(),
                    parent_pid: 0,
                }]),
                _ => None,
            });
        let manager = SetupManager::with_service(Arc::new(service));
        let config = Config::default();
        let notice =
            "前の導入が裏で続いています（VS_Installer.EXE）。終わってから『再確認』してください";
        assert!(manager.enqueue(Some(Git), &config, |_| {}).unwrap());
        assert!(!manager.enqueue(Some(Go), &config, |_| {}).unwrap());
        assert!(!manager.enqueue(Some(NodeJs), &config, |_| {}).unwrap());

        manager
            .drain(
                config.clone(),
                || Ok(config.clone()),
                |event| assert_ne!(event.installing_item, Some(Go)),
                |_| {},
                || unreachable!(),
                |_, outcome| assert_eq!(outcome.unwrap().item.status, SetupItemStatus::Ok),
            )
            .unwrap();
        let final_state = manager.snapshot_state().unwrap().unwrap();
        let go = final_state
            .report
            .items
            .iter()
            .find(|row| row.id == Go)
            .unwrap();
        assert_eq!(go.status, SetupItemStatus::Missing);
        assert_eq!(go.reason.as_deref(), Some(notice));
        assert!(final_state.finished);
        assert!(!final_state.failed);
        assert!(final_state.queue.is_empty());

        let checked = manager.recheck(&config, |_| {}).unwrap();
        assert_eq!(
            checked.report.background_installer_notice.as_deref(),
            Some(notice)
        );
        let checked = manager.recheck(&config, |_| {}).unwrap();
        assert_eq!(checked.report.background_installer_notice, None);
        assert_eq!(scans.load(Ordering::Relaxed), 5);
    }

    #[test]
    fn enqueue_marks_the_queue_finished_when_every_item_is_skipped_for_a_background_installer() {
        use shikiban_infra::setup::ProcessEntry;
        use SetupItemId::{Git, Reifu};

        let tmp = tempdir().unwrap();
        let env = Arc::new(StubEnv::from_root(tmp.path()));
        let bin = tmp.path().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join("winget.exe"), []).unwrap();
        env.set("PATH", bin.display().to_string());
        let runner = Arc::new(FakeRunner {
            on_stream: Box::new(|req, _, _| panic!("unexpected install: {:?}", req.args)),
        });
        let service = SetupService::with_deps(
            env,
            Arc::new(StubRegistry::new()),
            Arc::new(FailingHttp),
            runner,
        )
        .with_process_list(|| {
            Some(vec![ProcessEntry {
                name: "rustup-init.exe".into(),
                parent_pid: 0,
            }])
        });
        let manager = SetupManager::with_service(Arc::new(service));
        let config = Config::default();
        let notice =
            "前の導入が裏で続いています（rustup-init.exe）。終わってから『再確認』してください";

        assert!(!manager.enqueue(None, &config, |_| {}).unwrap());
        let state = manager.snapshot_state().unwrap().unwrap();
        assert_eq!(state.installing_item, None);
        assert!(state.queue.is_empty());
        assert!(state.finished);
        assert!(!state.failed);
        for id in [Git, Reifu] {
            let row = state.report.items.iter().find(|row| row.id == id).unwrap();
            assert_eq!(row.status, SetupItemStatus::Missing);
            assert_eq!(row.reason.as_deref(), Some(notice));
        }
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
        *registry.user_path.lock().unwrap() = Some(RegPathValue {
            value: bin_dir.display().to_string(),
            kind: shikiban_infra::setup::RegPathKind::RegSz,
        });
        let seen_packages = Arc::new(Mutex::new(Vec::<String>::new()));
        let seen_clone = Arc::clone(&seen_packages);
        let runner = Arc::new(FakeRunner {
            on_stream: Box::new(move |req, cancel, on_line| {
                if let Some(idx) = req.args.iter().position(|a| a == "--id") {
                    if let Some(pkg) = req.args.get(idx + 1) {
                        seen_clone.lock().unwrap().push(pkg.clone());
                    }
                }
                on_line("cancelled by user");
                assert!(cancel.load(Ordering::Acquire));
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

        let config = Config::default();
        assert!(manager.enqueue(None, &config, |_| {}).unwrap());
        let mut finished_count = 0;
        manager
            .drain(
                config.clone(),
                || Ok(config.clone()),
                |_| {},
                |_| {
                    assert!(manager.cancel(None, |_| {}).unwrap());
                },
                || unreachable!(),
                |_, outcome| {
                    assert!(outcome.unwrap().cancelled);
                    finished_count += 1;
                },
            )
            .unwrap();
        let snapshot = manager.snapshot_state().unwrap().unwrap();
        assert!(snapshot.queue.is_empty());
        let report = snapshot.report;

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

        let generation = manager.begin_check().unwrap();
        let rechecked = manager
            .finish_check(generation, manager.service.check_all(&config), |_| {})
            .unwrap();
        let git = rechecked
            .report
            .items
            .iter()
            .find(|row| row.id == SetupItemId::Git)
            .unwrap();
        assert_eq!(
            git.reason.as_deref(),
            Some(shikiban_core::setup::INSTALL_CANCELLED_REASON)
        );
        assert!(manager
            .enqueue(Some(SetupItemId::Git), &config, |_| {})
            .unwrap());
        let retry = manager.snapshot_state().unwrap().unwrap();
        let git = retry
            .report
            .items
            .iter()
            .find(|row| row.id == SetupItemId::Git)
            .unwrap();
        assert_eq!(git.status, SetupItemStatus::Installing);
        assert_eq!(git.reason, None);

        // A cancellation before the runner starts also leaves a persistent result.
        assert!(manager.cancel(None, |_| {}).unwrap());
        manager
            .drain(
                config.clone(),
                || Ok(config.clone()),
                |_| {},
                |_| {},
                || unreachable!(),
                |_, outcome| {
                    assert!(outcome.unwrap().cancelled);
                },
            )
            .unwrap();
        assert_eq!(seen_packages.lock().unwrap().len(), 1);
        std::fs::write(bin_dir.join("git.exe"), []).unwrap();
        let generation = manager.begin_check().unwrap();
        let rechecked = manager
            .finish_check(generation, manager.service.check_all(&config), |_| {})
            .unwrap();
        let git = rechecked
            .report
            .items
            .iter()
            .find(|row| row.id == SetupItemId::Git)
            .unwrap();
        assert_eq!(git.status, SetupItemStatus::Ok);
        assert_eq!(git.reason, None);
    }

    /// 回帰テスト: 待ち行列のあとの項目は、最初に入れたときの設定ではなく、その時点の設定で導入・再確認する。
    #[test]
    fn queued_items_use_the_config_current_when_each_install_starts() {
        let tmp = tempdir().unwrap();
        let env = Arc::new(StubEnv::from_root(tmp.path()));
        let bin = tmp.path().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join("winget.exe"), []).unwrap();
        env.set("PATH", bin.display().to_string());
        let runner = Arc::new(FakeRunner {
            on_stream: Box::new(|_, _, _| StreamingOutcome::Exited(Some(0))),
        });
        let manager = SetupManager::with_service(Arc::new(SetupService::with_deps(
            env,
            Arc::new(StubRegistry::new()),
            Arc::new(FailingHttp),
            runner,
        )));
        let initial = Config::default();
        let mut codex_disabled = initial.clone();
        codex_disabled
            .agents
            .iter_mut()
            .find(|agent| agent.id == "codex")
            .unwrap()
            .enabled = false;

        assert!(manager
            .enqueue(Some(SetupItemId::Go), &initial, |_| {})
            .unwrap());
        assert!(!manager
            .enqueue(Some(SetupItemId::NodeJs), &initial, |_| {})
            .unwrap());

        let codex_enabled = |report: &SetupCheckReport| {
            report
                .items
                .iter()
                .find(|row| row.id == SetupItemId::AgentCodex)
                .unwrap()
                .enabled
        };
        let loads = RefCell::new(0);
        let mut seen = Vec::new();
        manager
            .drain(
                initial.clone(),
                || {
                    *loads.borrow_mut() += 1;
                    Ok(if *loads.borrow() == 1 {
                        initial.clone()
                    } else {
                        codex_disabled.clone()
                    })
                },
                |_| {},
                |_| {},
                || unreachable!(),
                |config, outcome| {
                    let outcome = outcome.unwrap();
                    seen.push((
                        outcome.item.id,
                        config.agents.iter().any(|a| a.id == "codex" && a.enabled),
                        codex_enabled(&outcome.report),
                    ));
                },
            )
            .unwrap();

        assert_eq!(
            seen,
            [
                (SetupItemId::Go, true, true),
                (SetupItemId::NodeJs, false, false),
            ]
        );
        let state = manager.snapshot_state().unwrap().unwrap();
        assert!(!codex_enabled(&state.report));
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
        assert_eq!(cached.report, received);
    }
}
