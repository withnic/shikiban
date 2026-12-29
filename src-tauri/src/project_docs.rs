use shikiban_infra::project_docs::{
    list_project_docs as infra_list_project_docs, read_project_doc as infra_read_project_doc,
    ProjectDocsListing,
};
use tauri::State;

use crate::app::ManagedRuntime;
use crate::commands::{require_selected_project, run_blocking};
use crate::error::{lock_error, CommandResult};

#[tauri::command]
pub async fn list_project_docs(
    active_phase: Option<String>,
    runtime: State<'_, ManagedRuntime>,
) -> CommandResult<ProjectDocsListing> {
    let selected = {
        let guard = runtime.0.lock().map_err(|_| lock_error())?;
        require_selected_project(&guard)?
    };
    run_blocking(move || infra_list_project_docs(&selected, active_phase.as_deref())).await
}

#[tauri::command]
pub async fn read_project_doc(
    path: String,
    runtime: State<'_, ManagedRuntime>,
) -> CommandResult<String> {
    let selected = {
        let guard = runtime.0.lock().map_err(|_| lock_error())?;
        require_selected_project(&guard)?
    };
    run_blocking(move || infra_read_project_doc(&selected, &path)).await
}
