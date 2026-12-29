use std::collections::HashMap;

use serde::Serialize;
use shikiban_core::error::{ErrorCode, UiError};
use shikiban_core::path_policy::{normalize_path_key, resolve_project_dir, FsProbe};
use shikiban_core::reifu::{
    parse_ps_progress, resolve_ps_agent, PhaseLedgerStatus, PhaseListEntry,
};
use shikiban_core::stage::{determine_stage, Stage, StageInput};
use shikiban_infra::fs::OsFsProbe;
use shikiban_infra::git_client::GitClient;
use shikiban_infra::reifu_client::ReifuClient;
use tauri::State;

use crate::app::ManagedRuntime;
use crate::commands::{has_reifu_config_file, known_project_paths, run_blocking};
use crate::error::{lock_error, CommandResult};

/// 基準でないワークツリーにおける基準ブランチとの差（仕様 023 §3.5）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WorktreeDiff {
    pub base_branch: String,
    pub ahead: u32,
    pub behind: u32,
    pub dirty: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProjectOverview {
    pub project: String,
    pub stage: Stage,
    pub stage_label: String,
    pub completed: u32,
    pub total: u32,
    pub phases: Vec<PhaseListEntry>,
    pub worktree: Option<WorktreeDiff>,
    /// 最後のコミットの日時（UNIX 秒）。ワークツリーでない・コミットがないときは `None`。
    pub last_commit_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RunningProcessItem {
    pub project: String,
    pub command: String,
    pub progress: String,
    pub started_at: String,
    pub elapsed_ms: i64,
    pub canceling: bool,
    pub phase: Option<String>,
    pub phase_index: Option<u32>,
    pub phase_total: Option<u32>,
    pub step: Option<String>,
    pub agent: Option<String>,
}

pub(crate) fn resolve_listed_project(
    known_projects: &[String],
    requested: &str,
    probe: &dyn FsProbe,
) -> CommandResult<(String, String)> {
    let canonical = resolve_project_dir(requested, probe)?;
    let req_key = normalize_path_key(&canonical);
    let matched = known_projects.iter().find(|entry| {
        normalize_path_key(entry) == req_key
            || resolve_project_dir(entry, probe)
                .ok()
                .map(|c| normalize_path_key(&c))
                == Some(req_key.clone())
    });
    match matched {
        Some(list_path) => Ok((list_path.clone(), canonical)),
        None => Err(UiError::new(
            ErrorCode::PathInvalid,
            "一覧にないプロジェクトは指定できません",
        )),
    }
}

fn compute_worktree_diff(
    canonical_project: &str,
    git_path: &str,
    git_client: &GitClient,
) -> Option<WorktreeDiff> {
    let base_branch =
        shikiban_infra::worktree::resolve_non_base_worktree_base_branch(canonical_project)?;
    let counts = git_client
        .rev_list_counts(git_path, canonical_project, &base_branch)
        .ok()?;
    let status = git_client
        .status_porcelain(git_path, canonical_project)
        .ok()?;
    Some(WorktreeDiff {
        base_branch,
        ahead: counts.ahead,
        behind: counts.behind,
        dirty: !status.is_empty(),
    })
}

fn execute_get_project_overview(
    known_projects: &[String],
    project: &str,
    reifu_path: &str,
    git_path: &str,
    probe: &dyn FsProbe,
    client: &ReifuClient,
    git_client: &GitClient,
) -> CommandResult<ProjectOverview> {
    let (matched_path, canonical) = resolve_listed_project(known_projects, project, probe)?;
    let worktree = compute_worktree_diff(&canonical, git_path, git_client);
    let last_commit_at = shikiban_infra::worktree::inspect_worktree(&canonical)
        .and_then(|_| git_client.head_commit_time(git_path, &canonical).ok());
    if !has_reifu_config_file(&canonical, probe) {
        let stage_info = determine_stage(&StageInput {
            has_reifu_config: false,
            status: None,
            is_running: client.is_project_running(&canonical),
        })
        .ok_or_else(|| UiError::new(ErrorCode::ReifuFailed, "段階を判定できませんでした"))?;
        return Ok(ProjectOverview {
            project: matched_path,
            stage: stage_info.stage,
            stage_label: stage_info.label,
            completed: 0,
            total: 0,
            phases: Vec::new(),
            worktree,
            last_commit_at,
        });
    }

    let status = client.status(reifu_path, &canonical)?;
    let phase_list = client.phase_list(reifu_path, &canonical)?;
    let stage_info = determine_stage(&StageInput {
        has_reifu_config: true,
        status: Some(&status),
        is_running: client.is_project_running(&canonical),
    })
    .ok_or_else(|| UiError::new(ErrorCode::ReifuFailed, "段階を判定できませんでした"))?;

    let completed = phase_list
        .phases
        .iter()
        .filter(|p| p.status == PhaseLedgerStatus::Completed)
        .count() as u32;
    let total = phase_list.phases.len() as u32;

    Ok(ProjectOverview {
        project: matched_path,
        stage: stage_info.stage,
        stage_label: stage_info.label,
        completed,
        total,
        phases: phase_list.phases,
        worktree,
        last_commit_at,
    })
}

fn execute_list_running(
    known_projects: &[String],
    reifu_path: &str,
    probe: &dyn FsProbe,
    client: &ReifuClient,
) -> CommandResult<Vec<RunningProcessItem>> {
    let mut lookup: HashMap<String, String> = HashMap::new();
    for entry in known_projects {
        lookup
            .entry(normalize_path_key(entry))
            .or_insert_with(|| entry.clone());
        if let Ok(canon) = resolve_project_dir(entry, probe) {
            lookup
                .entry(normalize_path_key(&canon))
                .or_insert_with(|| entry.clone());
        }
    }

    let report = client.ps(reifu_path)?;
    let mut items = Vec::new();
    for proc in report.processes {
        let resolved_dir = resolve_project_dir(&proc.dir, probe).ok();
        let key = resolved_dir
            .as_deref()
            .map(normalize_path_key)
            .unwrap_or_else(|| normalize_path_key(&proc.dir));
        let Some(matched_project) = lookup.get(&key) else {
            continue;
        };

        let parsed = parse_ps_progress(&proc.progress);
        let run_state = if proc.command == "run" {
            let log_dir = resolved_dir.as_deref().unwrap_or(&proc.dir);
            client.latest_run(reifu_path, log_dir).ok()
        } else {
            None
        };
        let agent = resolve_ps_agent(&proc, &parsed, run_state.as_ref());

        items.push(RunningProcessItem {
            project: matched_project.clone(),
            command: proc.command,
            progress: proc.progress,
            started_at: proc.started_at,
            elapsed_ms: proc.elapsed_ms,
            canceling: proc.canceling,
            phase: parsed.phase,
            phase_index: parsed.phase_index,
            phase_total: parsed.phase_total,
            step: parsed.step,
            agent,
        });
    }
    Ok(items)
}

#[tauri::command]
pub async fn get_project_overview(
    project: String,
    runtime: State<'_, ManagedRuntime>,
) -> CommandResult<ProjectOverview> {
    let (known_projects, reifu_path, git_path, reifu_client, git_client) = {
        let guard = runtime.0.lock().map_err(|_| lock_error())?;
        (
            known_project_paths(&guard),
            guard.config.general.reifu_path.clone(),
            guard.config.general.git_path.clone(),
            guard.reifu_client.clone(),
            guard.git_client.clone(),
        )
    };
    run_blocking(move || {
        execute_get_project_overview(
            &known_projects,
            &project,
            &reifu_path,
            &git_path,
            &OsFsProbe,
            &reifu_client,
            &git_client,
        )
    })
    .await
}

#[tauri::command]
pub async fn list_running(
    runtime: State<'_, ManagedRuntime>,
) -> CommandResult<Vec<RunningProcessItem>> {
    let (known_projects, reifu_path, reifu_client) = {
        let guard = runtime.0.lock().map_err(|_| lock_error())?;
        (
            known_project_paths(&guard),
            guard.config.general.reifu_path.clone(),
            guard.reifu_client.clone(),
        )
    };
    run_blocking(move || {
        execute_list_running(&known_projects, &reifu_path, &OsFsProbe, &reifu_client)
    })
    .await
}

#[cfg(test)]
mod tests {
    use std::fs;

    use serde_json::json;
    use tempfile::tempdir;

    use super::*;
    use crate::commands::tests::fake_reifu_executable;

    fn canon_str(path: &std::path::Path) -> String {
        resolve_project_dir(path.to_str().unwrap(), &OsFsProbe).unwrap()
    }

    #[test]
    fn overview_rejects_unlisted_project_with_path_invalid() {
        let tmp = tempdir().unwrap();
        let listed = tmp.path().join("listed");
        let unlisted = tmp.path().join("unlisted");
        fs::create_dir(&listed).unwrap();
        fs::create_dir(&unlisted).unwrap();
        fs::write(listed.join(".reifu.jsonc"), "{}").unwrap();
        fs::write(unlisted.join(".reifu.jsonc"), "{}").unwrap();

        let known = vec![canon_str(&listed)];
        let client = ReifuClient::new();
        let git_client = GitClient::new();
        let err = execute_get_project_overview(
            &known,
            &canon_str(&unlisted),
            fake_reifu_executable(),
            "",
            &OsFsProbe,
            &client,
            &git_client,
        )
        .expect_err("unlisted project must be rejected");
        assert_eq!(err.code, ErrorCode::PathInvalid);
    }

    #[test]
    fn overview_returns_stage_counts_and_not_reifu_without_config() {
        let tmp = tempdir().unwrap();
        let with_cfg = tmp.path().join("with-cfg");
        let without_cfg = tmp.path().join("without-cfg");
        fs::create_dir(&with_cfg).unwrap();
        fs::create_dir(&without_cfg).unwrap();
        fs::write(with_cfg.join(".reifu.jsonc"), "{}").unwrap();

        let with_cfg_str = canon_str(&with_cfg);
        let without_cfg_str = canon_str(&without_cfg);
        let known = vec![with_cfg_str.clone(), without_cfg_str.clone()];
        let client = ReifuClient::new().with_extra_env(vec![(
            "FAKE_REIFU_SCENARIO".into(),
            "status_new_phases".into(),
        )]);
        let git_client = GitClient::new();

        let overview = execute_get_project_overview(
            &known,
            &with_cfg_str,
            fake_reifu_executable(),
            "",
            &OsFsProbe,
            &client,
            &git_client,
        )
        .unwrap();
        assert_eq!(overview.project, with_cfg_str);
        assert_eq!(overview.stage, Stage::Ready);
        assert_eq!(overview.stage_label, "実装待ち");
        assert_eq!(overview.completed, 2);
        assert_eq!(overview.total, 3);
        assert_eq!(overview.phases.len(), 3);
        assert_eq!(overview.worktree, None);

        let no_reifu = execute_get_project_overview(
            &known,
            &without_cfg_str,
            fake_reifu_executable(),
            "",
            &OsFsProbe,
            &client,
            &git_client,
        )
        .unwrap();
        assert_eq!(no_reifu.stage, Stage::NotReifu);
        assert_eq!(no_reifu.stage_label, "reifu 未導入");
        assert_eq!(no_reifu.completed, 0);
        assert_eq!(no_reifu.total, 0);
        assert!(no_reifu.phases.is_empty());
        assert_eq!(no_reifu.worktree, None);
        assert_eq!(no_reifu.last_commit_at, None);
    }

    #[test]
    fn overview_reports_worktree_diff_and_survives_git_failure() {
        let tmp = tempdir().unwrap();
        let repo = tmp.path().join("repo");
        let feat = tmp.path().join("repo-feat");
        fs::create_dir(&repo).unwrap();
        let run_git = |cwd: &std::path::Path, args: &[&str]| {
            let out = std::process::Command::new("git")
                .current_dir(cwd)
                .args(args)
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .env("GIT_CONFIG_GLOBAL", "NUL")
                .env("GIT_AUTHOR_NAME", "Test")
                .env("GIT_AUTHOR_EMAIL", "test@example.invalid")
                .env("GIT_COMMITTER_NAME", "Test")
                .env("GIT_COMMITTER_EMAIL", "test@example.invalid")
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
        };

        run_git(&repo, &["init", "-b", "main"]);
        fs::write(repo.join(".reifu.jsonc"), "{}\n").unwrap();
        run_git(&repo, &["add", "-A"]);
        run_git(&repo, &["commit", "-m", "initial"]);

        run_git(
            &repo,
            &["worktree", "add", "-b", "feat", feat.to_str().unwrap()],
        );
        fs::write(feat.join(".reifu.jsonc"), "{}\n").unwrap();
        fs::write(feat.join("feat1.txt"), "1\n").unwrap();
        run_git(&feat, &["add", "-A"]);
        run_git(&feat, &["commit", "-m", "feat 1"]);
        fs::write(feat.join("feat2.txt"), "2\n").unwrap();
        run_git(&feat, &["add", "-A"]);
        run_git(&feat, &["commit", "-m", "feat 2"]);
        fs::write(feat.join("dirty.txt"), "uncommitted\n").unwrap();

        fs::write(repo.join("main1.txt"), "m1\n").unwrap();
        run_git(&repo, &["add", "-A"]);
        run_git(&repo, &["commit", "-m", "main 1"]);

        let repo_str = canon_str(&repo);
        let feat_str = canon_str(&feat);
        let known = vec![repo_str.clone(), feat_str.clone()];
        let reifu_client = ReifuClient::new().with_extra_env(vec![(
            "FAKE_REIFU_SCENARIO".into(),
            "status_new_phases".into(),
        )]);
        let git_client = crate::commands::tests::isolated_git();

        // 基準ワークツリーでは worktree は None
        let main_overview = execute_get_project_overview(
            &known,
            &repo_str,
            fake_reifu_executable(),
            "",
            &OsFsProbe,
            &reifu_client,
            &git_client,
        )
        .unwrap();
        assert_eq!(main_overview.worktree, None);
        assert_eq!(
            main_overview.last_commit_at,
            git_client.head_commit_time("", &repo_str).ok()
        );
        assert!(main_overview.last_commit_at.is_some());

        // 非基準ワークツリーでは ahead=2, behind=1, dirty=true
        let feat_overview = execute_get_project_overview(
            &known,
            &feat_str,
            fake_reifu_executable(),
            "",
            &OsFsProbe,
            &reifu_client,
            &git_client,
        )
        .unwrap();
        assert_eq!(
            feat_overview.worktree,
            Some(WorktreeDiff {
                base_branch: "main".to_string(),
                ahead: 2,
                behind: 1,
                dirty: true,
            })
        );

        // git が失敗しても概要自体は成功し、worktree だけが None になる
        let failed_git_overview = execute_get_project_overview(
            &known,
            &feat_str,
            fake_reifu_executable(),
            r"C:\shikiban_missing_git_dir\git.exe",
            &OsFsProbe,
            &reifu_client,
            &git_client,
        )
        .unwrap();
        assert_eq!(failed_git_overview.worktree, None);
        assert_eq!(failed_git_overview.stage, Stage::Ready);
        assert_eq!(failed_git_overview.completed, 2);
        assert_eq!(failed_git_overview.total, 3);
    }

    #[test]
    fn list_running_filters_unlisted_enriches_from_logs_and_keeps_items_when_logs_fail() {
        let tmp = tempdir().unwrap();
        let proj_run = tmp.path().join("proj-run");
        let proj_gate = tmp.path().join("proj-gate");
        let proj_feat = tmp.path().join("proj-feat");
        let proj_unlisted = tmp.path().join("proj-unlisted");
        for d in [&proj_run, &proj_gate, &proj_feat, &proj_unlisted] {
            fs::create_dir(d).unwrap();
        }
        let p_run = canon_str(&proj_run);
        let p_gate = canon_str(&proj_gate);
        let p_feat = canon_str(&proj_feat);
        let p_unlisted = canon_str(&proj_unlisted);
        let known = vec![p_run.clone(), p_gate.clone(), p_feat.clone()];

        let ps_json = json!({
            "processes": [
                {
                    "id": "1",
                    "pid": 100,
                    "command": "run",
                    "dir": p_run,
                    "options": ["--agent=codex", "--reviewer=claude"],
                    "progress": "2/5 02_cache (review)",
                    "started_at": "2026-12-29T10:00:00Z",
                    "elapsed_ms": 5000,
                    "canceling": false
                },
                {
                    "id": "2",
                    "pid": 101,
                    "command": "run",
                    "dir": p_gate,
                    "options": ["--agent=codex", "--reviewer=claude"],
                    "progress": "2/5 02_cache (implement_gate)",
                    "started_at": "2026-12-29T10:01:00Z",
                    "elapsed_ms": 2000,
                    "canceling": false
                },
                {
                    "id": "3",
                    "pid": 102,
                    "command": "feature",
                    "dir": p_feat,
                    "options": ["--agent=agy"],
                    "progress": "waiting_input",
                    "started_at": "2026-12-29T10:02:00Z",
                    "elapsed_ms": 8000,
                    "canceling": false
                },
                {
                    "id": "4",
                    "pid": 103,
                    "command": "run",
                    "dir": p_unlisted,
                    "options": ["--agent=claude"],
                    "progress": "1/1 01_init (implement)",
                    "started_at": "2026-12-29T10:03:00Z",
                    "elapsed_ms": 1000,
                    "canceling": false
                }
            ]
        })
        .to_string();

        let logs_json = json!({
            "version": 1,
            "run_id": "r1",
            "started_at": "",
            "updated_at": "",
            "agent": "codex",
            "reviewer": "claude",
            "phases": [
                {
                    "name": "02_cache",
                    "file": "prompts/phases/02_cache.md",
                    "status": "reviewing",
                    "agent": "codex"
                }
            ]
        })
        .to_string();

        let client_ok = ReifuClient::new().with_extra_env(vec![
            ("FAKE_REIFU_PS_JSON".into(), ps_json.clone()),
            ("FAKE_REIFU_LOGS_JSON".into(), logs_json),
        ]);
        let items =
            execute_list_running(&known, fake_reifu_executable(), &OsFsProbe, &client_ok).unwrap();
        assert_eq!(items.len(), 3, "unlisted project must be filtered out");

        assert_eq!(items[0].project, p_run);
        assert_eq!(items[0].phase.as_deref(), Some("02_cache"));
        assert_eq!(items[0].phase_index, Some(2));
        assert_eq!(items[0].phase_total, Some(5));
        assert_eq!(items[0].step.as_deref(), Some("review"));
        assert_eq!(items[0].agent.as_deref(), Some("claude"));

        assert_eq!(items[1].project, p_gate);
        assert_eq!(items[1].step.as_deref(), Some("implement_gate"));
        assert_eq!(items[1].agent, None);

        assert_eq!(items[2].project, p_feat);
        assert_eq!(items[2].command, "feature");
        assert_eq!(items[2].step.as_deref(), Some("waiting_input"));
        assert_eq!(items[2].agent.as_deref(), Some("agy"));

        // When `reifu logs` fails, items must still be kept!
        let client_logs_fail = ReifuClient::new().with_extra_env(vec![
            ("FAKE_REIFU_PS_JSON".into(), ps_json),
            ("FAKE_REIFU_LOGS_FAIL".into(), "1".into()),
        ]);
        let items_fallback = execute_list_running(
            &known,
            fake_reifu_executable(),
            &OsFsProbe,
            &client_logs_fail,
        )
        .unwrap();
        assert_eq!(items_fallback.len(), 3);
        assert_eq!(items_fallback[0].project, p_run);
        assert_eq!(items_fallback[0].step.as_deref(), Some("review"));
        assert_eq!(items_fallback[0].agent.as_deref(), Some("claude"));
        assert_eq!(items_fallback[1].agent, None);
        assert_eq!(items_fallback[2].agent.as_deref(), Some("agy"));
    }
}
