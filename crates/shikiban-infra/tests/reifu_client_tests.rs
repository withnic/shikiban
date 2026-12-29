use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::Duration;

use shikiban_core::error::ErrorCode;
use shikiban_core::reifu::LinkAction;
use shikiban_core::stage::{determine_stage, Stage, StageInput};
use shikiban_infra::exec::ProjectBusyTracker;
use shikiban_infra::reifu_client::{resolve_reifu_with_env, ReifuClient, ReifuTimeouts};
use tempfile::tempdir;

fn fake_reifu_exe() -> &'static str {
    static BIN: OnceLock<String> = OnceLock::new();
    BIN.get_or_init(|| {
        let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(|p| p.parent())
            .expect("workspace root")
            .to_path_buf();

        let output = Command::new(env!("CARGO"))
            .args(["build", "-p", "fake-reifu", "--message-format=json"])
            .current_dir(&workspace_root)
            .output()
            .expect("failed to run cargo build -p fake-reifu");

        assert!(
            output.status.success(),
            "cargo build -p fake-reifu failed:\n{}",
            String::from_utf8_lossy(&output.stderr)
        );

        let stdout = String::from_utf8_lossy(&output.stdout);
        for line in stdout.lines() {
            let Ok(val) = serde_json::from_str::<serde_json::Value>(line) else {
                continue;
            };
            if val.get("reason").and_then(|v| v.as_str()) == Some("compiler-artifact")
                && val.pointer("/target/name").and_then(|v| v.as_str()) == Some("fake-reifu")
            {
                if let Some(exe) = val.get("executable").and_then(|v| v.as_str()) {
                    return exe.to_string();
                }
            }
        }
        panic!("fake-reifu executable path was not found in cargo build output");
    })
}

fn read_recorded_args(path: &std::path::Path) -> Vec<String> {
    let raw = fs::read_to_string(path).expect("read FAKE_REIFU_ARGS_FILE");
    serde_json::from_str(&raw).expect("parse recorded args JSON")
}

fn client_with_scenario(scenario: &str, args_file: Option<&std::path::Path>) -> ReifuClient {
    let mut env = vec![("FAKE_REIFU_SCENARIO".to_string(), scenario.to_string())];
    if let Some(path) = args_file {
        env.push((
            "FAKE_REIFU_ARGS_FILE".to_string(),
            path.to_string_lossy().into_owned(),
        ));
    }
    ReifuClient::new().with_extra_env(env)
}

#[test]
fn preset_list_new_init_status_sync_and_link_work_with_fake_reifu() {
    let tmp = tempdir().expect("tempdir");
    let args_file = tmp.path().join("args.json");
    let project_dir = r"C:\Users\me\projects\demo";
    let bin = fake_reifu_exe();

    // preset list
    let client = client_with_scenario("ok", Some(&args_file));
    let presets = client.preset_list(bin).expect("preset_list");
    assert_eq!(presets.len(), 3);
    assert_eq!(presets[0].name, "rust-cli");
    assert_eq!(
        read_recorded_args(&args_file),
        vec!["preset", "list", "--json"]
    );

    // new --dry-run
    let setup_dry = client
        .new_project(bin, project_dir, "rust-cli", true)
        .expect("new dry-run");
    assert_eq!(setup_dry.command, "new");
    assert!(setup_dry.dry_run);
    assert_eq!(
        read_recorded_args(&args_file),
        vec![
            "new",
            project_dir,
            "--preset",
            "rust-cli",
            "--dry-run",
            "--json"
        ]
    );

    // new apply
    let setup_apply = client
        .new_project(bin, project_dir, "rust-cli", false)
        .expect("new apply");
    assert!(!setup_apply.dry_run);
    assert_eq!(
        read_recorded_args(&args_file),
        vec!["new", project_dir, "--preset", "rust-cli", "--json"]
    );

    // init --dry-run
    let init_dry = client
        .init_project(bin, project_dir, "go-cli", true)
        .expect("init dry-run");
    assert_eq!(init_dry.command, "init");
    assert_eq!(init_dry.preset, "go-cli");
    assert!(init_dry.dry_run);
    assert_eq!(
        read_recorded_args(&args_file),
        vec![
            "init",
            project_dir,
            "--preset",
            "go-cli",
            "--dry-run",
            "--json"
        ]
    );

    // status
    let status = client.status(bin, project_dir).expect("status");
    assert_eq!(status.root, project_dir);
    assert!(status.runner.git_repo);
    assert_eq!(
        read_recorded_args(&args_file),
        vec!["status", project_dir, "--json"]
    );

    // sync --dry-run (warnings)
    let warn_client = client_with_scenario("warnings", Some(&args_file));
    let sync_dry = warn_client
        .sync(bin, project_dir, true)
        .expect("sync dry-run with warnings");
    assert!(sync_dry.dry_run);
    assert_eq!(sync_dry.warnings.len(), 2);
    assert_eq!(
        read_recorded_args(&args_file),
        vec!["sync", project_dir, "--dry-run", "--json"]
    );

    // sync apply (normal)
    let sync_apply = client.sync(bin, project_dir, false).expect("sync apply");
    assert!(!sync_apply.dry_run);
    assert_eq!(
        read_recorded_args(&args_file),
        vec!["sync", project_dir, "--json"]
    );

    // sync Exit 2 (DRIFTED) はエラーではなく結果として返る
    let drift_client = client_with_scenario("sync_drift", Some(&args_file));
    let sync_drift = drift_client
        .sync(bin, project_dir, false)
        .expect("sync Exit 2 must return SyncReport");
    assert_eq!(sync_drift.targets["claude"].status, "DRIFTED");
    assert!(!sync_drift.warnings.is_empty());

    // link --check Exit 3 でも結果を読める
    let link_issues_client = client_with_scenario("link_issues", Some(&args_file));
    let link_check = link_issues_client
        .link(bin, project_dir, LinkAction::Check)
        .expect("link --check Exit 3 must return LinkCommandReport");
    assert!(link_check.check);
    assert!(link_check.has_issues);
    assert_eq!(link_check.links[0].status, "DIFFERENT");
    assert_eq!(
        read_recorded_args(&args_file),
        vec!["link", project_dir, "--check", "--json"]
    );

    // link --force
    let link_force = link_issues_client
        .link(bin, project_dir, LinkAction::Force)
        .expect("link --force");
    assert!(!link_force.has_issues);
    assert_eq!(
        read_recorded_args(&args_file),
        vec!["link", project_dir, "--force", "--json"]
    );
}

#[test]
fn status_stage_scenarios_map_to_expected_stages() {
    let bin = fake_reifu_exe();
    let project_dir = r"C:\Users\me\projects\stages";
    let cases = [
        ("status_no_git", true, Stage::NoGit),
        ("status_design_pending", true, Stage::DesignPending),
        ("status_uncommitted", true, Stage::Uncommitted),
        ("status_ready", true, Stage::Ready),
        ("status_ready_partial", true, Stage::Ready),
        ("status_blocked", true, Stage::Blocked),
        ("status_failed", true, Stage::Blocked),
        ("status_done", true, Stage::Done),
    ];

    for (scenario, has_cfg, expected) in cases {
        let client = client_with_scenario(scenario, None);
        let report = client.status(bin, project_dir).expect("status scenario");
        let stage = determine_stage(&StageInput {
            has_reifu_config: has_cfg,
            status: Some(&report),
            is_running: false,
        })
        .expect("stage determined");
        assert_eq!(stage.stage, expected, "scenario={scenario}");
    }
}

#[test]
fn handles_bad_json_nonzero_exit_timeout_and_heavy_stderr() {
    let bin = fake_reifu_exe();
    let project_dir = r"C:\Users\me\projects\errors";

    // 壊れた JSON -> reifu_bad_output
    let bad_json = client_with_scenario("bad_json", None);
    let err = bad_json
        .status(bin, project_dir)
        .expect_err("bad_json must fail");
    assert_eq!(err.code, ErrorCode::ReifuBadOutput);

    // Exit 1 -> reifu_failed (stderr を含む)
    let fail = client_with_scenario("fail", None);
    let err = fail.status(bin, project_dir).expect_err("exit 1 must fail");
    assert_eq!(err.code, ErrorCode::ReifuFailed);
    assert!(err.message.contains("simulated reifu failure"));

    // タイムアウト -> timeout
    let hang = ReifuClient::new()
        .with_timeouts(ReifuTimeouts {
            setup: Duration::from_millis(250),
            standard: Duration::from_millis(250),
        })
        .with_extra_env(vec![
            ("FAKE_REIFU_SCENARIO".to_string(), "hang".to_string()),
            ("FAKE_REIFU_SLEEP_MS".to_string(), "10000".to_string()),
        ]);
    let err = hang
        .sync(bin, project_dir, true)
        .expect_err("hang must time out");
    assert_eq!(err.code, ErrorCode::Timeout);

    // stderr 大量出力でデッドロックせずに完了する
    let heavy_ok = client_with_scenario("heavy_stderr", None);
    let report = heavy_ok
        .status(bin, project_dir)
        .expect("heavy stderr must not deadlock");
    assert_eq!(report.root, project_dir);

    // stderr 大量出力 + Exit 1 は末尾 20 行に絞られる
    let heavy_fail = client_with_scenario("heavy_stderr_fail", None);
    let err = heavy_fail
        .sync(bin, project_dir, false)
        .expect_err("heavy stderr fail must return error");
    assert_eq!(err.code, ErrorCode::ReifuFailed);
    assert!(err.message.contains("stderr-line-4000"));
    assert!(err.message.contains("stderr-line-3981"));
    assert!(!err.message.contains("stderr-line-3980"));
    assert!(!err.message.contains("stderr-line-0001"));
}

#[test]
fn enforces_busy_per_project_while_allowing_status_and_other_projects() {
    let bin = fake_reifu_exe().to_string();
    let tracker = Arc::new(ProjectBusyTracker::new());

    let slow_client = ReifuClient::with_busy_tracker(Arc::clone(&tracker)).with_extra_env(vec![
        ("FAKE_REIFU_SCENARIO".to_string(), "delay".to_string()),
        ("FAKE_REIFU_SLEEP_MS".to_string(), "700".to_string()),
    ]);
    let fast_client = ReifuClient::with_busy_tracker(Arc::clone(&tracker))
        .with_extra_env(vec![("FAKE_REIFU_SCENARIO".to_string(), "ok".to_string())]);

    let proj_a = r"C:\Users\me\projects\alpha";
    let proj_b = r"C:\Users\me\projects\beta";

    let bin_for_thread = bin.clone();
    let handle = thread::spawn(move || slow_client.sync(&bin_for_thread, proj_a, true));

    // スレッドが busy ロックを取るまで少し待つ
    for _ in 0..50 {
        if tracker.is_busy(proj_a) {
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }
    assert!(tracker.is_busy(proj_a), "slow sync should hold busy lock");

    // 同じプロジェクトへの別操作（大文字小文字違い含む）は busy
    let busy_err = fast_client
        .link(&bin, r"c:\users\me\projects\ALPHA", LinkAction::Check)
        .expect_err("overlapping op on same project must return busy");
    assert_eq!(busy_err.code, ErrorCode::Busy);

    // 同じプロジェクトでも status は並行実行できる
    let status_res = fast_client
        .status(&bin, proj_a)
        .expect("status must bypass busy lock");
    assert_eq!(status_res.root, proj_a);

    // 別プロジェクトへの操作は並行実行できる
    let other_res = fast_client
        .sync(&bin, proj_b, true)
        .expect("op on different project must succeed");
    assert_eq!(other_res.root, proj_b);

    // 最初の操作が完了するとロックが解放される
    let first_res = handle.join().expect("thread join").expect("slow sync ok");
    assert!(first_res.dry_run);
    assert!(!tracker.is_busy(proj_a));

    fast_client
        .sync(&bin, proj_a, false)
        .expect("subsequent op after release must succeed");
}

#[test]
fn reports_reifu_not_found_when_missing() {
    let err = resolve_reifu_with_env("", Some(""), Some(".EXE"))
        .expect_err("empty PATH must fail with reifu_not_found");
    assert_eq!(err.code, ErrorCode::ReifuNotFound);

    let err_missing =
        resolve_reifu_with_env(r"C:\definitely_missing_dir_xyz\reifu.exe", None, None)
            .expect_err("missing configured path must fail with reifu_not_found");
    assert_eq!(err_missing.code, ErrorCode::ReifuNotFound);

    let client = ReifuClient::new();
    let err_client = client
        .status(
            r"C:\definitely_missing_dir_xyz\reifu.exe",
            r"C:\Users\me\projects\demo",
        )
        .expect_err("client call with missing binary must fail");
    assert_eq!(err_client.code, ErrorCode::ReifuNotFound);

    // .cmd / .bat や UNC パスは reifu_not_found として拒否される（.exe のみ許可）
    let tmp = tempdir().expect("tempdir");
    let fake_cmd = tmp.path().join("reifu.cmd");
    fs::write(&fake_cmd, "@echo off\r\n").unwrap();
    assert_eq!(
        resolve_reifu_with_env(fake_cmd.to_str().unwrap(), None, None)
            .unwrap_err()
            .code,
        ErrorCode::ReifuNotFound
    );
    assert_eq!(
        resolve_reifu_with_env(r"\\server\share\reifu.exe", None, None)
            .unwrap_err()
            .code,
        ErrorCode::ReifuNotFound
    );
}

fn run_options() -> shikiban_core::reifu::RunOptions {
    shikiban_core::reifu::RunOptions {
        implementer: "codex".into(),
        reviewer: Some("claude".into()),
        no_review: false,
        resume: true,
        allow_dirty: false,
        notify: false,
        timeout_minutes: None,
        phase: None,
    }
}

#[test]
fn receives_ordered_run_events_and_drains_large_stderr() {
    use shikiban_core::reifu::RunEventType::*;

    let tmp = tempdir().unwrap();
    let project = tmp.path().to_str().unwrap();
    let args_file = tmp.path().join("args.json");
    let client = client_with_scenario("heavy_stderr", Some(&args_file));
    let run = client
        .start_run(fake_reifu_exe(), project, &run_options())
        .unwrap();
    let mut events = Vec::new();
    run.wait(Duration::from_secs(1), |event| events.push(event))
        .unwrap();
    assert_eq!(
        events.iter().map(|e| e.event_type).collect::<Vec<_>>(),
        [
            RunStarted,
            PhaseStarted,
            StepStarted,
            Log,
            Heartbeat,
            Commit,
            StepCompleted,
            PhaseCompleted,
            RunCompleted
        ],
    );
    assert_eq!(events[2].agent.as_deref(), Some("codex"));
    assert_eq!(events[3].text.as_deref(), Some("implementing phase 01"));
    assert_eq!(events[4].elapsed_ms, 2000);
    assert_eq!(
        read_recorded_args(&args_file),
        [
            "run",
            project,
            "--agent",
            "codex",
            "--reviewer",
            "claude",
            "--resume",
            "--stream-json",
            "--cancel-on-stdin-eof"
        ],
    );
    assert!(!client.is_project_running(project));
}

#[test]
fn run_cancel_closes_stdin_and_busy_is_project_scoped() {
    use shikiban_core::reifu::{RunProgress, RunResult};

    let a = tempdir().unwrap();
    let b = tempdir().unwrap();
    let a = a.path().to_str().unwrap();
    let b = b.path().to_str().unwrap();
    let client = client_with_scenario("run_cancel_on_eof", None);
    let bin = fake_reifu_exe();
    let run_a = client.start_run(bin, a, &run_options()).unwrap();
    assert!(client.is_project_running(a));
    let Err(error) = client.start_run(bin, a, &run_options()) else {
        panic!("duplicate run");
    };
    assert_eq!(error.code, ErrorCode::Busy);
    assert_eq!(client.sync(bin, a, true).unwrap_err().code, ErrorCode::Busy);
    let run_b = client.start_run(bin, b, &run_options()).unwrap();
    assert!(client.is_project_running(b));
    let cancel_a = run_a.cancel_handle();
    let mut progress = RunProgress::default();
    run_a
        .wait(Duration::from_secs(2), |event| {
            if event.event_type == shikiban_core::reifu::RunEventType::StepStarted {
                cancel_a.cancel();
            }
            progress.apply(&event);
        })
        .unwrap();
    assert_eq!(progress.result, Some(RunResult::Canceled));
    assert!(!client.is_project_running(a));
    assert!(client.is_project_running(b));
    run_b.cancel_handle().cancel();
    run_b.wait(Duration::from_secs(2), |_| {}).unwrap();
}

#[test]
fn forcibly_terminates_a_run_that_ignores_eof() {
    let project = tempdir().unwrap();
    let project = project.path().to_str().unwrap();
    let client = client_with_scenario("run_hang_on_eof", None);
    let run = client
        .start_run(fake_reifu_exe(), project, &run_options())
        .unwrap();
    let cancel = run.cancel_handle();
    let started = std::time::Instant::now();
    let error = run
        .wait(Duration::from_millis(80), |_| cancel.cancel())
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Timeout);
    assert!(started.elapsed() < Duration::from_secs(3));
    assert!(!client.is_project_running(project));
}

#[test]
fn invalid_ndjson_closes_stdin_and_releases_busy() {
    let tmp = tempdir().unwrap();
    let project = tmp.path().to_str().unwrap();
    for scenario in ["run_bad_json", "schema_v2"] {
        let marker = tmp.path().join(scenario);
        let client = ReifuClient::new().with_extra_env(vec![
            ("FAKE_REIFU_SCENARIO".into(), scenario.into()),
            (
                "FAKE_REIFU_EOF_FILE".into(),
                marker.to_string_lossy().into_owned(),
            ),
        ]);
        let run = client
            .start_run(fake_reifu_exe(), project, &run_options())
            .unwrap();
        let error = run
            .wait(Duration::from_secs(2), |_| {
                panic!("invalid event delivered")
            })
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::ReifuBadOutput);
        assert_eq!(fs::read_to_string(marker).unwrap(), "EOF");
        assert!(!client.is_project_running(project));
    }
}

#[test]
fn nonzero_run_exits_report_blocked_or_stderr() {
    use shikiban_core::reifu::{RunProgress, RunResult};
    let tmp = tempdir().unwrap();
    let project = tmp.path().to_str().unwrap();
    let run = client_with_scenario("run_blocked", None)
        .start_run(fake_reifu_exe(), project, &run_options())
        .unwrap();
    let mut progress = RunProgress::default();
    run.wait(Duration::from_secs(1), |event| progress.apply(&event))
        .unwrap();
    assert_eq!(progress.result, Some(RunResult::Blocked));

    let run = client_with_scenario("heavy_stderr_fail", None)
        .start_run(fake_reifu_exe(), project, &run_options())
        .unwrap();
    let error = run
        .wait(Duration::from_secs(1), |_| panic!("unexpected event"))
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::ReifuFailed);
    assert!(error.message.contains("stderr-line-4000"));
    assert!(!error.message.contains("stderr-line-3980"));
}

#[test]
fn starts_only_the_new_phase_without_skip_completed_and_passes_force_for_phase() {
    use shikiban_core::reifu::PhaseTarget;
    use shikiban_core::reifu::RunEventType::{PhaseStarted, RunCompleted};
    use shikiban_core::stage::{determine_stage, Stage, StageInput};

    let tmp = tempdir().unwrap();
    let project = tmp.path().to_str().unwrap();
    let bin = fake_reifu_exe();
    let status = client_with_scenario("status_new_phases", None)
        .status(bin, project)
        .unwrap();
    assert_eq!(status.runner.pending_phases, Some(vec!["03_new".into()]));
    let stage = determine_stage(&StageInput {
        has_reifu_config: true,
        status: Some(&status),
        is_running: false,
    })
    .unwrap();
    assert_eq!(stage.stage, Stage::Ready);
    assert_eq!(stage.description, "新しいフェーズ: 03_new");

    let args_file = tmp.path().join("args.json");
    let client = client_with_scenario("run_new_phase", Some(&args_file));
    let options = shikiban_core::reifu::RunOptions {
        resume: false,
        ..run_options()
    };
    let run = client.start_run(bin, project, &options).unwrap();
    let mut events = Vec::new();
    run.wait(Duration::from_secs(1), |event| events.push(event))
        .unwrap();
    let started: Vec<_> = events
        .iter()
        .filter(|event| event.event_type == PhaseStarted)
        .map(|event| event.phase.as_deref().unwrap())
        .collect();
    assert_eq!(started, ["03_new"]);
    assert_eq!(events.last().unwrap().event_type, RunCompleted);
    assert_eq!(
        read_recorded_args(&args_file),
        [
            "run",
            project,
            "--agent",
            "codex",
            "--review",
            "--reviewer",
            "claude",
            "--stream-json",
            "--cancel-on-stdin-eof"
        ],
    );

    let phase_opts = shikiban_core::reifu::RunOptions {
        resume: false,
        phase: Some(PhaseTarget {
            name: "03_new".into(),
            only: true,
        }),
        ..run_options()
    };
    let run = client.start_run(bin, project, &phase_opts).unwrap();
    run.wait(Duration::from_secs(1), |_| {}).unwrap();
    assert_eq!(
        read_recorded_args(&args_file),
        [
            "run",
            project,
            "--agent",
            "codex",
            "--review",
            "--reviewer",
            "claude",
            "--phase",
            "03_new",
            "--force",
            "--stream-json",
            "--cancel-on-stdin-eof"
        ],
    );

    // fake-reifu rejects deprecated 0.19 flags
    for bad_flag in ["--skip-completed", "--implementer"] {
        let output = std::process::Command::new(bin)
            .args(["run", project, bad_flag, "codex"])
            .output()
            .unwrap();
        assert!(!output.status.success(), "expected {bad_flag} to fail");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains(bad_flag), "stderr={stderr}");
    }
}

#[test]
fn ps_and_phase_list_work_with_fake_reifu() {
    use shikiban_core::reifu::PhaseLedgerStatus;

    let tmp = tempdir().expect("tempdir");
    let args_file = tmp.path().join("args.json");
    let project_dir = r"C:\Users\me\projects\demo";
    let bin = fake_reifu_exe();

    let ps_json = serde_json::json!({
        "processes": [{
            "schema_version": 1,
            "id": "p1",
            "pid": 4242,
            "command": "run",
            "dir": project_dir,
            "options": ["--agent=agy", "--no-review"],
            "progress": "2/5 02_cache (implement)",
            "started_at": "2026-12-29T11:00:00Z",
            "elapsed_ms": 12000,
            "canceling": false
        }]
    })
    .to_string();

    let client = ReifuClient::new().with_extra_env(vec![
        ("FAKE_REIFU_SCENARIO".into(), "status_new_phases".into()),
        (
            "FAKE_REIFU_ARGS_FILE".into(),
            args_file.to_string_lossy().into_owned(),
        ),
        ("FAKE_REIFU_PS_JSON".into(), ps_json),
    ]);

    let ps = client.ps(bin).expect("ps");
    assert_eq!(ps.processes.len(), 1);
    assert_eq!(ps.processes[0].command, "run");
    assert_eq!(ps.processes[0].progress, "2/5 02_cache (implement)");
    assert_eq!(read_recorded_args(&args_file), vec!["ps", "--json"]);

    let phases = client.phase_list(bin, project_dir).expect("phase_list");
    assert_eq!(phases.phases.len(), 3);
    assert_eq!(phases.phases[0].status, PhaseLedgerStatus::Completed);
    assert_eq!(phases.phases[2].status, PhaseLedgerStatus::Pending);
    assert_eq!(
        read_recorded_args(&args_file),
        vec!["phase", "list", project_dir, "--json"]
    );
}
