use std::sync::Mutex;

use serde::Serialize;
use shikiban_core::config::Config;
use shikiban_core::error::{ErrorCode, UiError};
use shikiban_infra::exec::{resolve_executable_details, ExecutableSource, ResolvedExecutable};
use shikiban_infra::git_client::resolve_git_details;
use shikiban_infra::reifu_client::resolve_reifu_details;
use tauri::{AppHandle, Emitter, Manager, Runtime};

use crate::app::ManagedRuntime;
use crate::commands::run_blocking;
use crate::error::{lock_error, CommandResult};

#[derive(Default)]
pub struct DetectionGeneration(Mutex<u64>);

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Reifu,
    Git,
    Agent,
    Editor,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
enum Status {
    Found,
    NotFound,
}

#[derive(Clone, Serialize)]
struct Detection {
    kind: Kind,
    id: String,
    name: String,
    status: Status,
    path: Option<String>,
    source: Option<ExecutableSource>,
}

fn publish_detections(
    config: &Config,
    resolve: impl Fn(Kind, &str) -> Result<ResolvedExecutable, UiError>,
    emit: impl FnOnce(&str, Vec<Detection>) -> CommandResult<()>,
) -> CommandResult<()> {
    let mut results = Vec::new();
    let mut add = |kind, id: &str, name: &str, command| {
        let found = resolve(kind, command).ok();
        results.push(Detection {
            kind,
            id: id.into(),
            name: name.into(),
            status: if found.is_some() {
                Status::Found
            } else {
                Status::NotFound
            },
            source: found.as_ref().map(|value| value.source),
            path: found.map(|value| value.path),
        });
    };
    add(Kind::Reifu, "reifu", "reifu", &config.general.reifu_path);
    add(Kind::Git, "git", "Git", &config.general.git_path);
    for agent in config.agents.iter().filter(|agent| agent.enabled) {
        add(Kind::Agent, &agent.id, &agent.name, &agent.command[0]);
    }
    for editor in config.editors.iter().filter(|editor| editor.enabled) {
        add(Kind::Editor, &editor.id, &editor.name, &editor.command[0]);
    }
    emit("executables-detected", results)
}

fn next_generation<R: Runtime>(app: &AppHandle<R>) -> CommandResult<u64> {
    let state = app.state::<DetectionGeneration>();
    let mut generation = state.0.lock().map_err(|_| lock_error())?;
    *generation += 1;
    Ok(*generation)
}

fn detect<R: Runtime>(app: &AppHandle<R>, config: &Config, generation: u64) -> CommandResult<()> {
    publish_detections(
        config,
        |kind, command| match kind {
            Kind::Reifu => resolve_reifu_details(command),
            Kind::Git => resolve_git_details(command),
            Kind::Agent | Kind::Editor => resolve_executable_details(command),
        },
        |event, results| {
            let state = app.state::<DetectionGeneration>();
            let current = state.0.lock().map_err(|_| lock_error())?;
            if *current == generation {
                app.emit(event, results)
                    .map_err(|error| UiError::new(ErrorCode::StorageFailed, error.to_string()))?;
            }
            Ok(())
        },
    )
}

pub fn schedule<R: Runtime>(app: &AppHandle<R>, config: Config) -> CommandResult<()> {
    let generation = next_generation(app)?;
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || detect(&app, &config, generation));
    Ok(())
}

#[tauri::command]
pub async fn detect_executables(app: AppHandle) -> CommandResult<()> {
    run_blocking(move || {
        let (config, generation) = {
            let managed = app.state::<ManagedRuntime>();
            let runtime = managed.0.lock().map_err(|_| lock_error())?;
            (runtime.config.clone(), next_generation(&app)?)
        };
        detect(&app, &config, generation)
    })
    .await
}
