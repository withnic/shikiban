use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;
use shikiban_core::config::Config;
use shikiban_core::path_policy::{resolve_project_dir, validate_local_absolute_path};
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
    add_project_in_runtime(&mut guard, &canonical, &now)
}

#[tauri::command]
pub fn remove_project(
    path: String,
    runtime: State<'_, ManagedRuntime>,
) -> CommandResult<ProjectListResponse> {
    validate_local_absolute_path(&path)?;

    let mut guard = runtime.0.lock().map_err(|_| lock_error())?;
    remove_project_in_runtime(&mut guard, &path)
}

#[tauri::command]
pub fn select_project(
    path: String,
    runtime: State<'_, ManagedRuntime>,
) -> CommandResult<ProjectListResponse> {
    validate_local_absolute_path(&path)?;
    let resolved = resolve_project_dir(&path, &OsFsProbe);
    let now = now_utc_rfc3339();

    let mut guard = runtime.0.lock().map_err(|_| lock_error())?;
    select_project_in_runtime(&mut guard, &path, resolved, &now)
}

fn add_project_in_runtime(
    runtime: &mut AppRuntime,
    canonical_path: &str,
    now: &str,
) -> CommandResult<ProjectListResponse> {
    let mut next_state = runtime.state.clone();
    next_state.select_project(canonical_path, now)?;
    runtime.state_store.save(&next_state)?;
    runtime.state = next_state;

    Ok(build_list_response(runtime))
}

fn remove_project_in_runtime(
    runtime: &mut AppRuntime,
    path: &str,
) -> CommandResult<ProjectListResponse> {
    let mut next_state = runtime.state.clone();
    if next_state.remove_project(path) {
        runtime.state_store.save(&next_state)?;
        runtime.state = next_state;
    }

    Ok(build_list_response(runtime))
}

fn select_project_in_runtime(
    runtime: &mut AppRuntime,
    raw_path: &str,
    resolved: CommandResult<String>,
    now: &str,
) -> CommandResult<ProjectListResponse> {
    let target_path = match resolved {
        Ok(canonical) => canonical,
        Err(err) => runtime
            .state
            .find_project(raw_path)
            .map(|existing| existing.path.clone())
            .ok_or(err)?,
    };

    let mut next_state = runtime.state.clone();
    next_state.select_project(&target_path, now)?;
    runtime.state_store.save(&next_state)?;
    runtime.state = next_state;

    Ok(build_list_response(runtime))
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
    use std::fs;

    use shikiban_core::error::ErrorCode;
    use shikiban_core::state::AppState;
    use shikiban_infra::store::{ConfigStore, StateStore};
    use tempfile::tempdir;

    use super::*;

    fn test_runtime(store_dir: &std::path::Path) -> AppRuntime {
        AppRuntime {
            config: Config::default(),
            config_error: None,
            state_warning: None,
            state: AppState::default(),
            config_store: ConfigStore::new(store_dir),
            state_store: StateStore::new(store_dir),
        }
    }

    #[test]
    fn formats_known_utc_timestamps() {
        assert_eq!(format_unix_secs_utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(format_unix_secs_utc(1_700_000_000), "2023-11-14T22:13:20Z");
        assert_eq!(format_unix_secs_utc(1_709_164_800), "2024-02-29T00:00:00Z");
    }

    #[test]
    fn select_allows_existing_missing_registered_project_and_rejects_unknown_missing() {
        let store_dir = tempdir().expect("store dir");
        let proj_dir = tempdir().expect("proj dir");
        let proj_path = resolve_project_dir(proj_dir.path().to_str().unwrap(), &OsFsProbe)
            .expect("resolve project");

        let mut runtime = test_runtime(store_dir.path());
        add_project_in_runtime(&mut runtime, &proj_path, "2026-11-28T07:00:00Z")
            .expect("add project");

        // Remove directory on disk, then re-select the missing registered project
        let gone_path = proj_path.clone();
        drop(proj_dir);
        let resolved = resolve_project_dir(&gone_path, &OsFsProbe);
        assert!(resolved.is_err());

        let list =
            select_project_in_runtime(&mut runtime, &gone_path, resolved, "2026-11-28T08:00:00Z")
                .expect("re-selecting missing registered project succeeds");
        assert_eq!(list.selected.as_deref(), Some(gone_path.as_str()));
        assert_eq!(list.projects.len(), 1);
        assert!(list.projects[0].missing);

        // Selecting an unregistered non-existent path fails cleanly without panicking
        let missing_unreg = r"C:\shikiban_definitely_missing_dir_xyz";
        let resolved_missing = resolve_project_dir(missing_unreg, &OsFsProbe);
        let err = select_project_in_runtime(
            &mut runtime,
            missing_unreg,
            resolved_missing,
            "2026-11-28T08:01:00Z",
        )
        .expect_err("unregistered missing path must fail");
        assert_eq!(err.code, ErrorCode::PathInvalid);

        // Removing the registered project clears selection and leaves disk untouched
        let after_remove =
            remove_project_in_runtime(&mut runtime, &gone_path).expect("remove registered project");
        assert!(after_remove.projects.is_empty());
        assert_eq!(after_remove.selected, None);

        // Removing an already absent path succeeds without creating/corrupting state
        let state_before = fs::read_to_string(runtime.state_store.state_path()).unwrap();
        remove_project_in_runtime(&mut runtime, &gone_path).expect("remove absent project");
        let state_after = fs::read_to_string(runtime.state_store.state_path()).unwrap();
        assert_eq!(state_before, state_after);
    }
}
