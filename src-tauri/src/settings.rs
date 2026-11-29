use serde::Deserialize;
use shikiban_core::config::{Config, General, Tree};
use shikiban_core::error::{ErrorCode, UiError};
use shikiban_infra::fs::OsFsProbe;
use tauri::{AppHandle, Emitter, Manager};

use crate::app::{AppRuntime, ManagedRuntime};
use crate::commands::{config_response, run_blocking, ConfigResponse};
use crate::error::{lock_error, CommandResult};

#[derive(Deserialize)]
pub struct SettingsInput {
    general: General,
    tree: Tree,
    enabled_agents: Vec<String>,
    enabled_editors: Vec<String>,
}

impl SettingsInput {
    fn into_config(self, current: &Config) -> CommandResult<Config> {
        if self
            .enabled_agents
            .iter()
            .any(|id| !current.agents.iter().any(|a| &a.id == id))
            || self
                .enabled_editors
                .iter()
                .any(|id| !current.editors.iter().any(|e| &e.id == id))
        {
            return Err(UiError::new(
                ErrorCode::ConfigInvalid,
                "エージェントまたはエディターの設定が変更されました。再読み込みしてください",
            ));
        }
        let mut config = current.clone();
        config.general = self.general;
        config.tree = self.tree;
        for agent in &mut config.agents {
            agent.enabled = self.enabled_agents.contains(&agent.id);
        }
        for editor in &mut config.editors {
            editor.enabled = self.enabled_editors.contains(&editor.id);
        }
        Ok(config)
    }
}

pub(crate) fn ensure_config_can_be_saved(runtime: &AppRuntime) -> CommandResult<()> {
    if let Some(error) = &runtime.config_error {
        return Err(UiError::new(
            ErrorCode::ConfigInvalid,
            format!("設定を修正して再読み込みしてください。{error}"),
        ));
    }
    // Saving merges the form onto the loaded configuration, so edits made in the file
    // after the last reload would be silently lost.
    if runtime.config_store.clone().load(&OsFsProbe)? != runtime.config {
        return Err(UiError::new(
            ErrorCode::ConfigInvalid,
            "設定ファイルが外部で変更されています。再読み込みしてから保存してください",
        ));
    }
    Ok(())
}

fn apply_settings(
    runtime: &mut AppRuntime,
    settings: SettingsInput,
    on_changed: impl FnOnce(&ConfigResponse),
) -> CommandResult<ConfigResponse> {
    ensure_config_can_be_saved(runtime)?;
    let config = settings.into_config(&runtime.config)?;
    runtime.config_store.save(&config, &OsFsProbe)?;
    runtime.config = config;
    let response = config_response(runtime);
    on_changed(&response);
    Ok(response)
}

#[tauri::command]
pub async fn save_config(settings: SettingsInput, app: AppHandle) -> CommandResult<ConfigResponse> {
    run_blocking(move || {
        let managed = app.state::<ManagedRuntime>();
        let mut runtime = managed.0.lock().map_err(|_| lock_error())?;
        let response = apply_settings(&mut runtime, settings, |response| {
            let _ = app.emit("config-changed", response);
        })?;
        crate::executables::schedule(&app, response.config.clone())?;
        if app.try_state::<crate::setup::SetupManager>().is_some() {
            crate::setup::schedule_check(&app, response.config.clone())?;
        }
        Ok(response)
    })
    .await
}

fn reload(runtime: &mut AppRuntime) -> ConfigResponse {
    match runtime.config_store.load(&OsFsProbe) {
        Ok(config) => {
            runtime.config = config;
            runtime.config_error = None;
        }
        Err(err) => runtime.config_error = Some(err.message),
    }
    config_response(runtime)
}

fn reload_and_detect<R: tauri::Runtime>(
    runtime: &mut AppRuntime,
    app: &AppHandle<R>,
) -> CommandResult<ConfigResponse> {
    let response = reload(runtime);
    let _ = app.emit("config-changed", &response);
    crate::executables::schedule(app, response.config.clone())?;
    if app.try_state::<crate::setup::SetupManager>().is_some() {
        crate::setup::schedule_check(app, response.config.clone())?;
    }
    Ok(response)
}

#[tauri::command]
pub async fn reload_config(app: AppHandle) -> CommandResult<ConfigResponse> {
    run_blocking(move || {
        let managed = app.state::<ManagedRuntime>();
        let mut runtime = managed.0.lock().map_err(|_| lock_error())?;
        reload_and_detect(&mut runtime, &app)
    })
    .await
}

#[tauri::command]
pub async fn open_config_file(app: AppHandle) -> CommandResult<()> {
    run_blocking(move || {
        let managed = app.state::<ManagedRuntime>();
        let runtime = managed.0.lock().map_err(|_| lock_error())?;
        let path = runtime.config_store.config_path();
        if !path
            .try_exists()
            .map_err(|err| UiError::new(ErrorCode::StorageFailed, err.to_string()))?
        {
            runtime.config_store.save(&runtime.config, &OsFsProbe)?;
        }
        drop(runtime);
        shikiban_infra::launch::open_with_default_app(&path)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use shikiban_core::config::LauncherKind;
    use shikiban_infra::git_client::GitClient;
    use shikiban_infra::reifu_client::ReifuClient;
    use shikiban_infra::store::{ConfigStore, StateStore};

    fn runtime(dir: &std::path::Path) -> AppRuntime {
        AppRuntime {
            config: Config::default(),
            config_error: None,
            state_warning: None,
            state: Default::default(),
            config_store: ConfigStore::new(dir),
            state_store: StateStore::new(dir),
            reifu_client: ReifuClient::new(),
            git_client: GitClient::new(),
        }
    }

    fn input() -> SettingsInput {
        SettingsInput {
            general: General {
                launcher: LauncherKind::Console,
                ..General::default()
            },
            tree: Tree {
                hidden: vec!["cache".into()],
            },
            enabled_agents: vec!["codex".into()],
            enabled_editors: vec!["zed".into()],
        }
    }

    #[test]
    fn settings_round_trip_updates_runtime_and_publishes_the_configuration() {
        let tmp = tempfile::tempdir().unwrap();
        let mut runtime = runtime(tmp.path());
        let mut published = None;
        let saved = apply_settings(&mut runtime, input(), |response| {
            published = Some(response.config.clone());
        })
        .unwrap();
        assert_eq!(published, Some(saved.config.clone()));
        assert_eq!(runtime.config, saved.config);
        assert_eq!(runtime.config.general.launcher, LauncherKind::Console);
        assert_eq!(runtime.config.tree.hidden, ["cache"]);
        assert_eq!(
            runtime
                .config
                .agents
                .iter()
                .filter(|a| a.enabled)
                .map(|a| a.id.as_str())
                .collect::<Vec<_>>(),
            ["codex"]
        );
        assert_eq!(
            runtime
                .config
                .editors
                .iter()
                .filter(|e| e.enabled)
                .map(|e| e.id.as_str())
                .collect::<Vec<_>>(),
            ["zed"]
        );
        assert_eq!(runtime.config.prompts, Config::default().prompts);
        assert_eq!(reload(&mut runtime).config, saved.config);
    }

    #[test]
    fn rejects_invalid_settings_and_protects_an_externally_broken_file() {
        let tmp = tempfile::tempdir().unwrap();
        let mut runtime = runtime(tmp.path());
        let mut invalid = input();
        invalid.general.reifu_path = "relative.exe".into();
        let error = apply_settings(&mut runtime, invalid, |_| {
            panic!("invalid settings published")
        })
        .unwrap_err();
        assert_eq!(error.code, ErrorCode::ConfigInvalid);
        assert!(error.message.contains("general.reifu_path"));
        assert_eq!(runtime.config, Config::default());

        let path = runtime.config_store.config_path();
        std::fs::write(&path, "broken = [").unwrap();
        let error = apply_settings(&mut runtime, input(), |_| {
            panic!("broken settings published")
        })
        .unwrap_err();
        assert_eq!(error.code, ErrorCode::ConfigInvalid);
        assert!(reload(&mut runtime).config_error.is_some());
        assert!(apply_settings(&mut runtime, input(), |_| panic!(
            "broken settings published"
        ))
        .is_err());
        assert_eq!(std::fs::read_to_string(path).unwrap(), "broken = [");
    }

    #[test]
    fn refuses_to_overwrite_edits_made_in_the_file_since_the_last_reload() {
        let tmp = tempfile::tempdir().unwrap();
        let mut runtime = runtime(tmp.path());
        apply_settings(&mut runtime, input(), |_| {}).unwrap();
        let path = runtime.config_store.config_path();
        let edited = std::fs::read_to_string(&path)
            .unwrap()
            .replace("launcher = \"console\"", "launcher = \"windows_terminal\"");
        assert!(edited.contains("windows_terminal"));
        std::fs::write(&path, &edited).unwrap();

        let mut changed = input();
        changed.tree.hidden = vec!["target".into()];
        let error = apply_settings(&mut runtime, changed, |_| {
            panic!("stale settings published")
        })
        .unwrap_err();
        assert_eq!(error.code, ErrorCode::ConfigInvalid);
        assert!(error.message.contains("再読み込み"));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), edited);

        let reloaded = reload(&mut runtime);
        assert_eq!(
            reloaded.config.general.launcher,
            LauncherKind::WindowsTerminal
        );
        let mut changed = input();
        changed.general.launcher = LauncherKind::WindowsTerminal;
        changed.tree.hidden = vec!["target".into()];
        let saved = apply_settings(&mut runtime, changed, |_| {}).unwrap();
        assert_eq!(saved.config.tree.hidden, ["target"]);
    }
    #[cfg(windows)]
    #[test]
    fn startup_and_reload_publish_executable_detections() {
        use crate::executables::{schedule, DetectionGeneration};
        use serde_json::{json, Value};
        use std::sync::mpsc;
        use std::time::Duration;
        use tauri::Listener;

        let tmp = tempfile::tempdir().unwrap();
        let mut runtime = runtime(tmp.path());
        let fake_git = tmp.path().join("git.exe");
        let fake_reifu = tmp.path().join("reifu.exe");
        std::fs::write(&fake_git, []).unwrap();
        std::fs::write(&fake_reifu, []).unwrap();
        let git = dunce_path(&fake_git);
        let reifu = dunce_path(&fake_reifu);
        runtime.config.general.git_path = git.clone();
        runtime.config.general.reifu_path = reifu;
        // Use absolute paths for every enabled tool so the test never probes host PATH.
        for agent in &mut runtime.config.agents {
            agent.command[0] = tmp.path().join("missing.exe").display().to_string();
        }
        for editor in &mut runtime.config.editors {
            editor.command[0] = git.clone();
        }
        runtime
            .config_store
            .save(&runtime.config, &OsFsProbe)
            .unwrap();

        let app = tauri::test::mock_app();
        app.manage(DetectionGeneration::default());
        let (tx, rx) = mpsc::channel();
        app.listen("executables-detected", move |event| {
            tx.send(serde_json::from_str::<Vec<Value>>(event.payload()).unwrap())
                .unwrap();
        });
        let read = || rx.recv_timeout(Duration::from_secs(5)).unwrap();
        schedule(app.handle(), runtime.config.clone()).unwrap();
        let startup = read();
        assert_eq!(
            startup[1],
            json!({
                "kind": "git", "id": "git", "name": "Git", "status": "found",
                "path": git, "source": "config",
            })
        );
        assert!(startup.iter().any(|row| row["kind"] == "agent"
            && row["status"] == "not_found"
            && row["source"].is_null()
            && row["path"].is_null()));
        assert!(startup
            .iter()
            .any(|row| row["kind"] == "editor" && row["status"] == "found"));

        let mut edited = runtime.config.clone();
        for editor in &mut edited.editors {
            editor.enabled = false;
        }
        runtime.config_store.save(&edited, &OsFsProbe).unwrap();
        reload_and_detect(&mut runtime, app.handle()).unwrap();
        let reloaded = read();
        assert!(!reloaded.iter().any(|row| row["kind"] == "editor"));
        assert_eq!(reloaded[1], startup[1]);
    }

    #[cfg(windows)]
    fn dunce_path(path: &std::path::Path) -> String {
        use shikiban_core::path_policy::FsProbe;
        OsFsProbe.canonicalize(path.to_str().unwrap()).unwrap()
    }
}
