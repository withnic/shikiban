use std::sync::{Arc, Mutex};

use shikiban_core::config::Config;
use shikiban_core::state::AppState;
use shikiban_infra::exec::ProjectBusyTracker;
use shikiban_infra::fs::OsFsProbe;
use shikiban_infra::git_client::GitClient;
use shikiban_infra::reifu_client::ReifuClient;
use shikiban_infra::store::{ConfigStore, StateStore};
use tauri::Manager;

use crate::commands;

pub struct AppRuntime {
    pub config: Config,
    pub config_error: Option<String>,
    pub state_warning: Option<String>,
    pub state: AppState,
    pub config_store: ConfigStore,
    pub state_store: StateStore,
    pub reifu_client: ReifuClient,
    pub git_client: GitClient,
}

pub struct ManagedRuntime(pub Mutex<AppRuntime>);

pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.show();
                let _ = window.set_focus();
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(crate::updates::Updates::default())
        .manage(crate::runs::Runs::default())
        .manage(crate::chat::Chats::default())
        .manage(crate::executables::DetectionGeneration::default())
        .manage(crate::setup::SetupManager::default())
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                if window.state::<crate::runs::Runs>().intercept_close(window) {
                    api.prevent_close();
                } else {
                    window.state::<crate::chat::Chats>().cancel_all_for_exit();
                }
            }
        })
        .setup(|app| {
            let base_dir = app
                .path()
                .config_dir()
                .map_err(|err| format!("設定ディレクトリ（%APPDATA%）を解決できません: {err}"))?;
            let app_dir = base_dir.join("shikiban");

            let mut config_store = ConfigStore::new(&app_dir);
            let (config, config_error) = match config_store.load(&OsFsProbe) {
                Ok(cfg) => (cfg, None),
                Err(err) => (Config::default(), Some(err.message)),
            };

            app.state::<crate::setup::SetupManager>()
                .service()
                .refresh_path_or_log(&config);
            if let Some(window) = app.get_webview_window("main") {
                window.set_title(&format!("shikiban v{}", app.package_info().version))?;
            }

            let state_store = StateStore::new(&app_dir);
            let mut state_load = state_store.load();
            // 登録後に bare 構成へ組み替えたプロジェクトは、既定のワークツリーに付け替える。
            // 保存に失敗しても、次の起動でまた付け替えるので続ける。
            if state_load
                .state
                .relocate_projects(shikiban_infra::fs::relocate_bare_project_path)
                && state_load.warning.is_none()
            {
                let _ = state_store.save(&state_load.state);
            }

            let busy_tracker = Arc::new(ProjectBusyTracker::new());
            let reifu_client = ReifuClient::with_busy_tracker(Arc::clone(&busy_tracker));
            let git_client = GitClient::with_busy_tracker(busy_tracker);

            app.manage(ManagedRuntime(Mutex::new(AppRuntime {
                config: config.clone(),
                config_error,
                state_warning: state_load.warning,
                state: state_load.state,
                config_store,
                state_store,
                reifu_client,
                git_client,
            })));

            crate::executables::schedule(app.handle(), config.clone())?;
            crate::setup::schedule_check(app.handle(), config)?;
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let _ = crate::updates::check_shikiban_update(handle).await;
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_config,
            commands::list_projects,
            commands::add_project,
            commands::remove_project,
            commands::select_project,
            commands::create_feature_worktree,
            commands::preview_worktree_merge,
            commands::merge_worktree,
            commands::preview_worktree_removal,
            commands::remove_worktree,
            commands::launch_agent,
            commands::open_in_editor,
            commands::list_dir,
            commands::get_project_status,
            crate::overview::get_project_overview,
            crate::overview::list_running,
            crate::chat::chat_send,
            crate::chat::chat_cancel,
            crate::chat::chat_reset,
            crate::project_docs::list_project_docs,
            crate::project_docs::read_project_doc,
            commands::reifu_sync,
            commands::reifu_link,
            commands::list_presets,
            commands::check_setup_target,
            commands::preview_setup,
            commands::apply_setup,
            commands::git_init,
            commands::commit_preview,
            commands::commit_apply,
            commands::set_default_agent,
            crate::run_checks::reifu_codex_trust_status,
            crate::run_checks::reifu_clear_limit,
            crate::run_checks::reifu_trust_codex,
            crate::run_checks::reifu_agent_trust_status,
            crate::commands::preset_recommendation,
            crate::commands::preset_apply,
            crate::commands::add_phase0_references,
            crate::project_commands::project_commands,
            crate::project_commands::run_project_command,
            crate::project_commands::project_installer,
            crate::project_commands::open_project_installer_folder,
            crate::project_commands::project_icon,
            crate::project_commands::replace_app_icon,
            crate::run_checks::reifu_trust_agents,
            crate::run_checks::reifu_investigate,
            crate::run_checks::reifu_scan_unpushed,
            crate::runs::reifu_run_start,
            crate::runs::reifu_run_cancel,
            crate::runs::reifu_cancel_and_exit,
            crate::settings::save_config,
            crate::settings::reload_config,
            crate::executables::detect_executables,
            crate::settings::open_config_file,
            crate::updates::get_update_notices,
            crate::updates::check_shikiban_update,
            crate::updates::skip_update,
            crate::updates::apply_update,
            crate::setup::setup_get_status,
            crate::setup::setup_check,
            crate::setup::setup_install_item,
            crate::setup::setup_install_required,
            crate::setup::setup_cancel_install,
            crate::setup::setup_cancel_queued,
            crate::setup::setup_set_git_identity,
            crate::setup::setup_launch_agent,
        ])
        .run(tauri::generate_context!())?;

    Ok(())
}
