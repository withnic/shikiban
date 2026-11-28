use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;
use shikiban_core::config::Config;
use shikiban_core::path_policy::{resolve_project_dir, validate_local_absolute_path, FsProbe};
use shikiban_core::state::{build_project_list, ProjectListItem};
use shikiban_infra::fs::{discover_workspace_projects, OsFsProbe};
use tauri::State;

use crate::app::{AppRuntime, ManagedRuntime};
use crate::error::{lock_error, CommandResult};

#[derive(Debug, Clone, Serialize)]
pub struct ConfigResponse {
    pub config: Config,
    pub config_error: Option<String>,
    pub state_warning: Option<String>,
    pub config_path: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProjectListResponse {
    pub projects: Vec<ProjectListItem>,
    pub selected: Option<String>,
}

#[tauri::command]
pub fn get_config(runtime: State<'_, ManagedRuntime>) -> CommandResult<ConfigResponse> {
    let guard = runtime.0.lock().map_err(|_| lock_error())?;
    Ok(ConfigResponse {
        config: guard.config.clone(),
        config_error: guard.config_error.clone(),
        state_warning: guard.state_warning.clone(),
        config_path: guard
            .config_store
            .config_path()
            .to_string_lossy()
            .into_owned(),
    })
}

#[tauri::command]
pub fn list_projects(runtime: State<'_, ManagedRuntime>) -> CommandResult<ProjectListResponse> {
    let guard = runtime.0.lock().map_err(|_| lock_error())?;
    Ok(build_list_response(&guard))
}

#[tauri::command]
pub fn add_project(
    path: String,
    runtime: State<'_, ManagedRuntime>,
) -> CommandResult<ProjectListResponse> {
    let canonical = resolve_project_dir(&path, &OsFsProbe)?;
    let now = now_utc_rfc3339();

    let mut guard = runtime.0.lock().map_err(|_| lock_error())?;
    let mut next_state = guard.state.clone();
    next_state.select_project(&canonical, &now)?;
    guard.state_store.save(&next_state)?;
    guard.state = next_state;

    Ok(build_list_response(&guard))
}

#[tauri::command]
pub fn remove_project(
    path: String,
    runtime: State<'_, ManagedRuntime>,
) -> CommandResult<ProjectListResponse> {
    let mut guard = runtime.0.lock().map_err(|_| lock_error())?;
    let mut next_state = guard.state.clone();
    next_state.remove_project(&path);
    guard.state_store.save(&next_state)?;
    guard.state = next_state;

    Ok(build_list_response(&guard))
}

#[tauri::command]
pub fn select_project(
    path: String,
    runtime: State<'_, ManagedRuntime>,
) -> CommandResult<ProjectListResponse> {
    validate_local_absolute_path(&path)?;
    let now = now_utc_rfc3339();

    let mut guard = runtime.0.lock().map_err(|_| lock_error())?;
    let target_path = if OsFsProbe.is_dir(&path) {
        resolve_project_dir(&path, &OsFsProbe)?
    } else if let Some(existing) = guard.state.find_project(&path) {
        existing.path.clone()
    } else {
        return Err(resolve_project_dir(&path, &OsFsProbe).expect_err("path must be invalid"));
    };

    let mut next_state = guard.state.clone();
    next_state.select_project(&target_path, &now)?;
    guard.state_store.save(&next_state)?;
    guard.state = next_state;

    Ok(build_list_response(&guard))
}

fn build_list_response(runtime: &AppRuntime) -> ProjectListResponse {
    let workspace_paths = discover_workspace_projects(&runtime.config.general.workspace_dirs);
    let projects = build_project_list(&runtime.state, &workspace_paths, &OsFsProbe);
    ProjectListResponse {
        projects,
        selected: runtime.state.selected.clone(),
    }
}

fn now_utc_rfc3339() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format_unix_secs_utc(secs)
}

fn format_unix_secs_utc(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let hour = rem / 3_600;
    let min = (rem % 3_600) / 60;
    let sec = rem % 60;
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{min:02}:{sec:02}Z")
}

/// Howard Hinnant's civil_from_days algorithm (days since 1970-01-01 UTC).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(m <= 2);
    (year, m as u32, d as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_known_utc_timestamps() {
        assert_eq!(format_unix_secs_utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(format_unix_secs_utc(1_700_000_000), "2023-11-14T22:13:20Z");
        assert_eq!(format_unix_secs_utc(1_709_164_800), "2024-02-29T00:00:00Z");
    }
}
