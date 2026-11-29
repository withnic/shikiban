use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Instant;

use serde::Serialize;
use shikiban_core::error::{ErrorCode, UiError};
use shikiban_core::path_policy::{normalize_path_key, resolve_project_dir};
use shikiban_core::reifu::{RunOptions, RunProgress, RunResult};
use shikiban_infra::fs::OsFsProbe;
use shikiban_infra::reifu_client::{RunCancel, RUN_CANCEL_GRACE};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::app::ManagedRuntime;
use crate::commands::{require_selected_project, run_blocking, selected_project_target};
use crate::error::{lock_error, CommandResult};
use crate::run_checks::{
    recovery_options, restore_blocked_report, start_checked_run, NetworkChoice, RunRecovery,
};

#[derive(Default)]
struct RunRegistry {
    active: HashMap<String, RunCancel>,
    closing: bool,
    network_dismissed: HashSet<String>,
}

#[derive(Clone, Default)]
pub struct Runs(Arc<(Mutex<RunRegistry>, Condvar)>);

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
    pub fn intercept_close(&self, window: &tauri::Window) -> bool {
        let (lock, _) = &*self.0;
        let mut registry = lock.lock().unwrap_or_else(|err| err.into_inner());
        if !needs_confirmation(registry.active.len(), registry.closing) {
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
    Started,
}

#[tauri::command]
pub async fn reifu_run_start(
    project: String,
    // The IPC payload uses the core options, including skip_completed.
    options: Option<RunOptions>,
    network: Option<NetworkChoice>,
    recovery: Option<RunRecovery>,
    app: AppHandle,
) -> CommandResult<RunStart> {
    run_blocking(move || {
        let runtime = app.state::<ManagedRuntime>();
        let mut runtime = runtime.0.lock().map_err(|_| lock_error())?;
        let root = selected_project_target(&runtime, &project)?;
        // Events carry the path the UI uses so that a junction-registered project still matches.
        let shown = project;
        if !std::path::Path::new(&root).join(".reifu.jsonc").is_file() {
            return Err(UiError::new(
                ErrorCode::PathInvalid,
                ".reifu.jsonc が見つかりません",
            ));
        }
        let runs = app.state::<Runs>().inner().clone();
        let (lock, _) = &*runs.0;
        let mut registry = lock.lock().map_err(|_| lock_error())?;
        if registry.closing {
            return Err(UiError::new(ErrorCode::Busy, "アプリを終了しています"));
        }
        let key = normalize_path_key(&root);
        if registry.active.contains_key(&key) {
            return Err(UiError::new(
                ErrorCode::Busy,
                "このプロジェクトではランを実行中です",
            ));
        }

        let options = if let Some(recovery) = &recovery {
            recovery_options(
                &runtime.reifu_client,
                &runtime.config.general.reifu_path,
                &root,
                recovery,
            )?
        } else {
            options
                .ok_or_else(|| UiError::new(ErrorCode::UnsafeArgument, "ランの設定がありません"))?
        };
        let Some(run) = start_checked_run(
            &runtime.reifu_client,
            &runtime.config.general.reifu_path,
            &root,
            &options,
            network,
            registry.network_dismissed.contains(&key),
            recovery.as_ref(),
        )?
        else {
            return Ok(RunStart::ConfirmNetwork);
        };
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
            .wait_timeout_while(registry, RUN_CANCEL_GRACE, |r| !r.active.is_empty())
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
        app.exit(0);
        Ok(())
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::{cancel_keys, needs_confirmation};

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
