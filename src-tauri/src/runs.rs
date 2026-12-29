use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Instant;

use serde::Serialize;
use shikiban_core::error::{ErrorCode, UiError};
use shikiban_core::path_policy::{normalize_path_key, resolve_project_dir};
use shikiban_core::reifu::{RunOptions, RunProgress, RunResult};
use shikiban_infra::fs::OsFsProbe;
use shikiban_infra::reifu_client::{ReifuClient, RunCancel, RUN_CANCEL_GRACE};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::app::ManagedRuntime;
use crate::commands::{require_selected_project, run_blocking, selected_project_target};
use crate::error::{lock_error, CommandResult};
use crate::run_checks::{
    check_gate_approved, check_run_network, prepare_checked_run, recovery_options,
    restore_blocked_report, start_prepared_run, NetworkChoice, RunRecovery,
};

#[derive(Default)]
struct RunRegistry {
    active: HashMap<String, RunCancel>,
    closing: bool,
    network_dismissed: HashSet<String>,
    /// Projects whose start is checking the network or clearing the report outside the locks.
    starting: HashSet<String>,
}

impl RunRegistry {
    fn pending(&self) -> usize {
        self.active.len() + self.starting.len()
    }
}

#[derive(Clone, Default)]
pub struct Runs(Arc<(Mutex<RunRegistry>, Condvar)>);

/// Marks a project as starting until the run is registered or the start fails.
struct StartReservation {
    runs: Runs,
    key: String,
    armed: bool,
}

impl StartReservation {
    /// Returns the reservation and whether the network check was dismissed for the project.
    fn acquire(runs: &Runs, key: &str) -> CommandResult<(Self, bool)> {
        let (lock, _) = &*runs.0;
        let mut registry = lock.lock().map_err(|_| lock_error())?;
        if registry.closing {
            return Err(UiError::new(ErrorCode::Busy, "アプリを終了しています"));
        }
        if registry.active.contains_key(key) || registry.starting.contains(key) {
            return Err(UiError::new(
                ErrorCode::Busy,
                "このプロジェクトではランを実行中です",
            ));
        }
        registry.starting.insert(key.to_owned());
        let dismissed = registry.network_dismissed.contains(key);
        let reservation = Self {
            runs: runs.clone(),
            key: key.to_owned(),
            armed: true,
        };
        Ok((reservation, dismissed))
    }

    /// Releases the reservation while the caller holds the registry lock.
    fn release(mut self, registry: &mut RunRegistry, runs: &Runs) {
        self.armed = false;
        registry.starting.remove(&self.key);
        runs.0 .1.notify_all();
    }
}

impl Drop for StartReservation {
    fn drop(&mut self) {
        if self.armed {
            let (lock, changed) = &*self.runs.0;
            let mut registry = lock.lock().unwrap_or_else(|err| err.into_inner());
            registry.starting.remove(&self.key);
            changed.notify_all();
        }
    }
}

#[derive(Clone, Serialize)]
struct RunUpdate<'a> {
    project: &'a str,
    running: bool,
    progress: &'a RunProgress,
}

/// Registry keys to look up when canceling, or `None` if `project` is not the selected project.
/// The registry is keyed by the canonical path while the UI may show a junction path.
fn cancel_keys(project: &str, selected: &str, canonical: Option<String>) -> Option<Vec<String>> {
    let key = normalize_path_key(project);
    let selected = normalize_path_key(selected);
    if key != selected && canonical.as_ref() != Some(&key) {
        return None;
    }
    let mut keys = vec![key];
    keys.extend(canonical);
    Some(keys)
}

fn needs_confirmation(active_runs: usize, closing: bool) -> bool {
    active_runs > 0 || closing
}

impl Runs {
    pub fn busy(&self) -> CommandResult<bool> {
        let registry = self.0 .0.lock().map_err(|_| lock_error())?;
        Ok(registry.pending() != 0 || registry.closing)
    }

    pub fn is_project_active(&self, canonical_root: &str) -> bool {
        let key = normalize_path_key(canonical_root);
        let Ok(registry) = self.0 .0.lock() else {
            return true;
        };
        registry.active.contains_key(&key) || registry.starting.contains(&key)
    }

    pub fn intercept_close(&self, window: &tauri::Window) -> bool {
        let (lock, _) = &*self.0;
        let mut registry = lock.lock().unwrap_or_else(|err| err.into_inner());
        if !needs_confirmation(registry.pending(), registry.closing) {
            // Block a concurrent IPC start once closing is allowed to proceed.
            registry.closing = true;
            return false;
        }
        if !registry.closing {
            let _ = window.app_handle().emit("reifu-confirm-close", ());
        }
        true
    }
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RunStart {
    ConfirmNetwork,
    ConfirmCodexTrust,
    /// 担当のエージェントが信頼していない（reifu 018）。UI が聞いてから `trust_prompt_handled` で呼び直す。
    ConfirmTrust {
        agents: Vec<String>,
    },
    Started,
}

/// ランの前の信頼の確認の結果。`ask` が空のリストなら、古い reifu で Codex だけを聞く。
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct TrustCheck {
    pub ask: Option<Vec<String>>,
    pub warnings: Vec<String>,
}

/// ランの担当（レビューなしなら実装担当だけ）の信頼を確かめる。`unknown` があれば聞き、`untrusted` は知らせる。
pub(crate) fn run_trust_check(
    client: &ReifuClient,
    executable: &str,
    root: &str,
    options: &RunOptions,
) -> CommandResult<TrustCheck> {
    use shikiban_core::reifu::{AgentTrust, CodexTrust};
    let mut agents = vec![options.implementer.as_str()];
    if !options.no_review {
        if let Some(reviewer) = options.reviewer.as_deref() {
            if !agents.contains(&reviewer) {
                agents.push(reviewer);
            }
        }
    }
    let status = client.status(executable, root)?;
    let mut check = TrustCheck::default();
    if let Some(trust) = status.trust {
        let mut ask = Vec::new();
        for agent in agents {
            match trust.get(agent) {
                Some(AgentTrust::Unknown) => ask.push(agent.to_owned()),
                Some(AgentTrust::Untrusted) => check.warnings.push(format!(
                    "{agent} の設定で、このプロジェクトは信頼しないことになっています"
                )),
                _ => {}
            }
        }
        check.ask = (!ask.is_empty()).then_some(ask);
    } else if agents.contains(&"codex") {
        // Older reifu: only Codex is asked, as in 010.
        match status.codex.map(|codex| codex.trust) {
            Some(CodexTrust::Unknown) => check.ask = Some(Vec::new()),
            Some(CodexTrust::Untrusted) => check.warnings.push(
                "Codex の設定で、このプロジェクトは信頼しないことになっています。rules は効きません"
                    .to_owned(),
            ),
            _ => {}
        }
    }
    Ok(check)
}

#[tauri::command]
pub async fn reifu_run_start(
    project: String,
    options: Option<RunOptions>,
    network: Option<NetworkChoice>,
    recovery: Option<RunRecovery>,
    trust_prompt_handled: Option<bool>,
    app: AppHandle,
) -> CommandResult<RunStart> {
    run_blocking(move || {
        let managed = app.state::<ManagedRuntime>();
        let (client, reifu_path, root) = {
            let runtime = managed.0.lock().map_err(|_| lock_error())?;
            (
                runtime.reifu_client.clone(),
                runtime.config.general.reifu_path.clone(),
                selected_project_target(&runtime, &project)?,
            )
        };
        // Events carry the path the UI uses so that a junction-registered project still matches.
        let shown = project;
        if !std::path::Path::new(&root).join(".reifu.jsonc").is_file() {
            return Err(UiError::new(
                ErrorCode::PathInvalid,
                ".reifu.jsonc が見つかりません",
            ));
        }
        let runs = app.state::<Runs>().inner().clone();
        let key = normalize_path_key(&root);
        // Reserve the project so the reifu calls below can run without holding the locks
        // (the window close handler takes the registry lock on the main thread).
        let updates = app.state::<crate::updates::Updates>();
        let (reservation, dismissed) = {
            let _gate = updates.allow_start()?;
            StartReservation::acquire(&runs, &key)?
        };
        // --timeout needs reifu 017, like the recovery checks.
        let timeout = options
            .as_ref()
            .is_some_and(|o| o.timeout_minutes.is_some());
        if recovery.is_some() || timeout || matches!(network, Some(NetworkChoice::Enable)) {
            crate::setup::require_current_reifu(&app)?;
        }

        let options = if let Some(recovery) = &recovery {
            recovery_options(&client, &reifu_path, &root, recovery)?
        } else {
            options
                .ok_or_else(|| UiError::new(ErrorCode::UnsafeArgument, "ランの設定がありません"))?
        };
        check_gate_approved(&client, &reifu_path, &root)?;
        let Some(options) = check_run_network(
            &client,
            &reifu_path,
            &root,
            &options,
            network,
            dismissed,
            recovery.as_ref(),
        )?
        else {
            return Ok(RunStart::ConfirmNetwork);
        };

        if recovery.is_none() {
            let check = run_trust_check(&client, &reifu_path, &root, &options)?;
            match check.ask {
                Some(agents) if !trust_prompt_handled.unwrap_or(false) => {
                    return Ok(if agents.is_empty() {
                        RunStart::ConfirmCodexTrust
                    } else {
                        RunStart::ConfirmTrust { agents }
                    });
                }
                _ => {}
            }
            for warning in check.warnings {
                let _ = app.emit("codex-trust-warning", warning);
            }
        }

        let options = prepare_checked_run(
            &client,
            &reifu_path,
            &root,
            options,
            network,
            recovery.as_ref(),
        )?;
        let mut runtime = managed.0.lock().map_err(|_| lock_error())?;
        let (lock, _) = &*runs.0;
        let mut registry = lock.lock().map_err(|_| lock_error())?;
        reservation.release(&mut registry, &runs);
        if registry.closing {
            if let Some(recovery) = &recovery {
                restore_blocked_report(&root, recovery)?;
            }
            return Err(UiError::new(ErrorCode::Busy, "アプリを終了しています"));
        }
        // Restores the cleared report itself when reifu fails to start.
        let run = start_prepared_run(&client, &reifu_path, &root, &options, recovery.as_ref())?;
        if matches!(network, Some(NetworkChoice::KeepDisabled)) {
            registry.network_dismissed.insert(key.clone());
        }
        let mut state = runtime.state.clone();
        if recovery.is_none() {
            state.run_defaults.remember(&options);
        }
        let save_warning = match runtime.state_store.save(&state) {
            Ok(()) => {
                runtime.state = state;
                None
            }
            Err(err) => Some(err),
        };

        registry.active.insert(key.clone(), run.cancel_handle());
        drop(registry);
        drop(runtime);

        let mut progress = RunProgress::default();
        let emit = |running, progress: &RunProgress| {
            let _ = app.emit(
                "reifu-run-event",
                RunUpdate {
                    project: &shown,
                    running,
                    progress,
                },
            );
        };
        emit(true, &progress);
        if let Some(warning) = save_warning {
            let _ = app.emit("reifu-run-warning", warning);
        }
        std::thread::spawn(move || {
            let mut last_emit = Instant::now();
            let mut began = false;
            let outcome = run.wait(RUN_CANCEL_GRACE, |event| {
                began |= event.event_type == shikiban_core::reifu::RunEventType::RunStarted;
                let is_log = event.event_type == shikiban_core::reifu::RunEventType::Log;
                progress.apply(&event);
                if !is_log || last_emit.elapsed().as_millis() >= 75 {
                    let _ = app.emit(
                        "reifu-run-event",
                        RunUpdate {
                            project: &shown,
                            running: true,
                            progress: &progress,
                        },
                    );
                    last_emit = Instant::now();
                }
            });
            if let Err(err) = outcome {
                progress.error = Some(err.message);
                if progress.result.is_none()
                    || matches!(
                        progress.result,
                        Some(RunResult::Completed | RunResult::Planned)
                    )
                {
                    progress.result = Some(if err.code == ErrorCode::Timeout {
                        RunResult::TimedOut
                    } else {
                        RunResult::Failed
                    });
                }
            }
            let (lock, changed) = &*runs.0;
            let mut registry = lock.lock().unwrap_or_else(|err| err.into_inner());
            if !began && progress.result != Some(RunResult::Completed) {
                if let Some(recovery) = &recovery {
                    if let Err(err) = restore_blocked_report(&root, recovery) {
                        let message = progress.error.get_or_insert_with(String::new);
                        message.push('\n');
                        message.push_str(&err.message);
                    }
                }
            }
            registry.active.remove(&key);
            let _ = app.emit(
                "reifu-run-event",
                RunUpdate {
                    project: &shown,
                    running: false,
                    progress: &progress,
                },
            );
            changed.notify_all();
        });
        Ok(RunStart::Started)
    })
    .await
}

#[tauri::command]
pub fn reifu_run_cancel(
    project: String,
    runtime: State<'_, ManagedRuntime>,
    runs: State<'_, Runs>,
) -> CommandResult<()> {
    let runtime = runtime.0.lock().map_err(|_| lock_error())?;
    let selected = require_selected_project(&runtime)?;
    drop(runtime);
    // A deleted project can still have a live child process, so canonicalization is optional.
    let canonical = resolve_project_dir(&selected, &OsFsProbe)
        .ok()
        .map(|path| normalize_path_key(&path));
    let keys = cancel_keys(&project, &selected, canonical);
    let Some(keys) = keys else {
        return Err(UiError::new(
            ErrorCode::PathOutsideRoot,
            "選択中のプロジェクトを指定してください",
        ));
    };
    let (lock, _) = &*runs.0;
    let registry = lock.lock().map_err(|_| lock_error())?;
    if let Some(cancel) = keys.iter().find_map(|key| registry.active.get(key)) {
        cancel.cancel();
    }
    Ok(())
}

#[tauri::command]
pub async fn reifu_cancel_and_exit(app: AppHandle) -> CommandResult<()> {
    run_blocking(move || {
        let runs = app.state::<Runs>();
        let (lock, changed) = &*runs.0;
        let mut registry = lock.lock().map_err(|_| lock_error())?;
        registry.closing = true;
        for cancel in registry.active.values() {
            cancel.cancel();
        }
        let (mut registry, _) = changed
            .wait_timeout_while(registry, RUN_CANCEL_GRACE, |r| r.pending() > 0)
            .map_err(|_| lock_error())?;
        let mut failure = None;
        for cancel in registry.active.values() {
            if let Err(error) = cancel.force_kill() {
                failure = Some(error);
            }
        }
        if let Some(error) = failure {
            registry.closing = false;
            return Err(error);
        }
        drop(registry);
        app.state::<crate::chat::Chats>().cancel_all_for_exit();
        app.exit(0);
        Ok(())
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::{cancel_keys, needs_confirmation, Runs, StartReservation};
    use shikiban_core::error::ErrorCode;

    #[test]
    fn start_reservation_blocks_a_second_start_and_counts_for_close_until_released() {
        let runs = Runs::default();
        let (first, dismissed) = StartReservation::acquire(&runs, r"c:\work\app").unwrap();
        assert!(!dismissed);
        let err = StartReservation::acquire(&runs, r"c:\work\app")
            .err()
            .expect("second start is busy");
        assert_eq!(err.code, ErrorCode::Busy);
        assert_eq!(runs.0 .0.lock().unwrap().pending(), 1);
        assert!(StartReservation::acquire(&runs, r"c:\work\other").is_ok());
        // Dropping the other reservation (an early return) releases it.
        assert_eq!(runs.0 .0.lock().unwrap().pending(), 1);

        {
            let mut registry = runs.0 .0.lock().unwrap();
            registry
                .network_dismissed
                .insert(r"c:\work\next".to_owned());
            first.release(&mut registry, &runs);
            assert_eq!(registry.pending(), 0);
        }
        let (_next, dismissed) = StartReservation::acquire(&runs, r"c:\work\next").unwrap();
        assert!(dismissed);

        runs.0 .0.lock().unwrap().closing = true;
        let err = StartReservation::acquire(&runs, r"c:\work\app")
            .err()
            .expect("closing rejects new starts");
        assert_eq!(err.code, ErrorCode::Busy);
    }

    #[test]
    fn cancel_targets_the_selected_project_through_a_junction_path() {
        let canonical = Some(r"d:\real\app".to_owned());
        assert_eq!(
            cancel_keys(r"C:\Work\App\", r"c:\work\app", canonical.clone()),
            Some(vec![r"c:\work\app".to_owned(), r"d:\real\app".to_owned()])
        );
        assert_eq!(
            cancel_keys(r"D:\Real\App", r"C:\work\app", canonical.clone()),
            Some(vec![r"d:\real\app".to_owned(), r"d:\real\app".to_owned()])
        );
        assert_eq!(cancel_keys(r"C:\other", r"C:\work\app", canonical), None);
        assert_eq!(
            cancel_keys(r"C:\work\app", r"C:\work\app", None),
            Some(vec![r"c:\work\app".to_owned()])
        );
    }

    #[test]
    fn active_runs_or_shutdown_prevent_immediate_close() {
        assert!(!needs_confirmation(0, false));
        assert!(needs_confirmation(1, false));
        assert!(needs_confirmation(0, true));
    }
}
