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
