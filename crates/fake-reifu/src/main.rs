use std::env;
use std::fs;
use std::io::{self, Read, Write};
use std::process::ExitCode;
use std::thread;
use std::time::Duration;

use serde_json::{json, Value};

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();

    if let Ok(path) = env::var("FAKE_REIFU_ARGS_FILE") {
        if !path.is_empty() {
            if let Ok(serialized) = serde_json::to_string_pretty(&args) {
                let _ = fs::write(&path, serialized);
            }
        }
    }

    if let Ok(path) = env::var("FAKE_REIFU_ARGS_LOG_FILE") {
        if !path.is_empty() {
            if let Ok(serialized) = serde_json::to_string(&args) {
                if let Ok(mut file) = fs::OpenOptions::new().create(true).append(true).open(&path) {
                    let _ = writeln!(file, "{serialized}");
                }
            }
        }
    }

    let scenario = env::var("FAKE_REIFU_SCENARIO").unwrap_or_else(|_| "ok".to_string());
    let sleep_ms = env::var("FAKE_REIFU_SLEEP_MS")
        .ok()
        .and_then(|s| s.parse::<u64>().ok());

    match scenario.as_str() {
        "hang" => {
            thread::sleep(Duration::from_millis(sleep_ms.unwrap_or(30_000)));
            return ExitCode::SUCCESS;
        }
        "delay" => {
            thread::sleep(Duration::from_millis(sleep_ms.unwrap_or(400)));
        }
        "bad_json" => {
            println!("{{not valid json");
            return ExitCode::SUCCESS;
        }
        "fail" | "exit_1" => {
            eprintln!("error: simulated reifu failure");
            eprintln!("detail: invalid configuration or I/O failure");
            return ExitCode::from(1);
        }
        "heavy_stderr_fail" => {
            write_heavy_stderr();
            return ExitCode::from(1);
        }
        "heavy_stderr" => {
            write_heavy_stderr();
        }
        _ => {}
    }

    let effective_scenario = match scenario.as_str() {
        "delay" | "heavy_stderr" => "ok",
        other => other,
    };

    let Some(subcmd) = args.first().map(String::as_str) else {
        eprintln!("usage: fake-reifu <preset|new|init|status|sync|link|run> ...");
        return ExitCode::from(1);
    };

    match subcmd {
        "version" => handle_version(&args, effective_scenario),
        "help" if args.get(1).is_some_and(|arg| arg == "version") => {
            println!("Usage: reifu version --json");
            if effective_scenario != "old_version" {
                println!("  -check");
            }
            ExitCode::SUCCESS
        }
        "update" if has_flag(&args, "--json") => {
            if effective_scenario == "update_error" {
                eprintln!("この場所の reifu は更新できません");
                return ExitCode::from(1);
            }
            let updated = effective_scenario != "up_to_date";
            let to = if updated { "0.21.1" } else { "0.21.0" };
            println!(
                "{}",
                json!({"from": "0.21.0", "to": to, "updated": updated, "path": "reifu.exe"})
            );
            ExitCode::SUCCESS
        }
        "preset" => handle_preset(&args),
        "new" => handle_setup("new", &args, effective_scenario),
        "init" => handle_setup("init", &args, effective_scenario),
        "sandbox" => handle_network(&args, effective_scenario),
        "scan" => handle_scan(&args, effective_scenario),
        "logs" => handle_logs(&args, effective_scenario),
        "ps" => handle_ps(&args, effective_scenario),
        "phase" => handle_phase(&args, effective_scenario),
        "status" => handle_status(&args, effective_scenario),
        "codex" => handle_codex_trust(&args),
        "trust" => handle_agent_trust(&args),
        "limits" => handle_limits_clear(&args),
        "sync" => handle_sync(&args, effective_scenario),
        "link" => handle_link(&args, effective_scenario),
        "worktree" => handle_worktree(&args, effective_scenario),
        "run" => handle_run(&args, effective_scenario, sleep_ms),
        other => {
            eprintln!("unknown subcommand: {other}");
            ExitCode::from(1)
        }
    }
}

fn handle_version(args: &[String], scenario: &str) -> ExitCode {
    let current = match scenario {
        "old_version" | "old_update_supported" => "0.19.0",
        _ => "0.21.0",
    };
    if has_flag(args, "--check") {
        if scenario == "check_error" || scenario == "old_version" {
            eprintln!("確かめられませんでした");
            return ExitCode::from(1);
        }
        let available = scenario != "up_to_date";
        let latest = if available { "0.21.1" } else { current };
        println!(
            "{}",
            json!({"current": current, "latest": latest, "update_available": available,
            "url": "https://github.com/withnic/reifu/releases/tag/v0.21.1", "comparable": true})
        );
    } else {
        println!("{}", json!({"version": current}));
    }
    ExitCode::SUCCESS
}

fn write_heavy_stderr() {
    let mut err = io::BufWriter::new(io::stderr());
    for i in 1..=4000 {
        let _ = writeln!(
            err,
            "stderr-line-{i:04}: diagnostic payload padding to exceed pipe buffer sizes safely"
        );
    }
    let _ = err.flush();
}

fn find_flag_value<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
    args.windows(2)
        .find(|w| w[0] == flag)
        .map(|w| w[1].as_str())
}

fn has_flag(args: &[String], flag: &str) -> bool {
    args.iter().any(|a| a == flag)
}

fn target_dir(args: &[String]) -> String {
    args.get(1)
        .filter(|s| !s.starts_with('-'))
        .cloned()
        .unwrap_or_else(|| r"C:\projects\sample".to_string())
}

fn handle_preset(args: &[String]) -> ExitCode {
    if args.get(1).map(String::as_str) == Some("apply") {
        return handle_preset_apply(args);
    }
    if args.get(1).map(String::as_str) != Some("list") {
        eprintln!("expected `preset list`");
        return ExitCode::from(1);
    }
    let mut presets = json!([
        { "name": "rust-cli", "source": "builtin" },
        { "name": "go-cli", "source": "builtin" },
        { "name": "ts-app", "source": "user" }
    ]);
    // `FAKE_REIFU_MORE_PRESETS` adds minimal and ts-electron (011's preset switch).
    if env::var_os("FAKE_REIFU_MORE_PRESETS").is_some() {
        if let Some(list) = presets.as_array_mut() {
            list.push(json!({ "name": "minimal", "source": "builtin" }));
            list.push(json!({ "name": "ts-electron", "source": "builtin" }));
        }
    }
    println!("{presets}");
    ExitCode::SUCCESS
}

/// `preset apply <name> <dir> --json`。`.reifu.jsonc` の `project.preset` を書き換える。
/// `FAKE_REIFU_PRESET_APPLY` が `fail` なら Exit 1、`unsynced` なら書き換えて `synced: false` で Exit 2。
fn handle_preset_apply(args: &[String]) -> ExitCode {
    let (Some(preset), Some(root)) = (args.get(2), args.get(3)) else {
        eprintln!("expected preset apply <name> <dir> --json");
        return ExitCode::from(1);
    };
    if !has_flag(args, "--json") {
        eprintln!("expected preset apply <name> <dir> --json");
        return ExitCode::from(1);
    }
    if let Ok(path) = env::var("FAKE_REIFU_ARGS_FILE") {
        let _ = fs::write(path, json!(args).to_string());
    }
    let mode = env::var("FAKE_REIFU_PRESET_APPLY").unwrap_or_default();
    if mode == "fail" {
        eprintln!(".reifu.jsonc の検査に通りません");
        return ExitCode::from(1);
    }
    let config = std::path::Path::new(root).join(".reifu.jsonc");
    let previous = fs::read_to_string(&config)
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .and_then(|value| value["project"]["preset"].as_str().map(str::to_owned));
    if fs::write(&config, json!({"project": {"preset": preset}}).to_string()).is_err() {
        eprintln!("cannot write .reifu.jsonc");
        return ExitCode::from(1);
    }
    let synced = mode != "unsynced";
    println!(
        "{}",
        json!({"preset": preset, "previous": previous, "changed": true,
               "files": [".gitignore", ".reifu.jsonc", "AGENTS.md"], "skipped": ["prompts/add_feature.md"],
               "synced": synced, "backup_path": ".reifu.jsonc.bak"})
    );
    ExitCode::from(if synced { 0 } else { 2 })
}

fn handle_setup(command: &str, args: &[String], scenario: &str) -> ExitCode {
    let root = target_dir(args);
    let preset = find_flag_value(args, "--preset").unwrap_or("rust-cli");
    let dry_run = has_flag(args, "--dry-run");
    if scenario == "setup_files" && !dry_run {
        let dir = std::path::Path::new(&root);
        let result = if command == "new" {
            fs::create_dir(dir)
        } else {
            Ok(())
        };
        if let Err(err) = result.and_then(|()| fs::write(dir.join(".reifu.jsonc"), "{}\n")) {
            eprintln!("fake setup failed: {err}");
            return ExitCode::FAILURE;
        }
    }
    let warnings = if scenario == "warnings" {
        vec![
            "既存の .claude/settings.json のフック設定が更新されます",
            "手動で編集された項目があります",
        ]
    } else {
        Vec::new()
    };

    let report = json!({
        "command": command,
        "root": root,
        "preset": preset,
        "dry_run": dry_run,
        "files": [
            ".reifu.jsonc",
            "AGENTS.md",
            "docs/design/01_project_overview.md",
            "prompts/phase0.md"
        ],
        "links": [
            { "target": "CLAUDE.md", "status": if dry_run { "MISSING" } else { "OK" }, "mode": "hard" },
            { "target": "GEMINI.md", "status": if dry_run { "MISSING" } else { "OK" }, "mode": "hard" }
        ],
        "changed_paths": [
            ".claude/settings.json",
            ".codex/config.toml",
            ".gemini/settings.json"
        ],
        "warnings": warnings
    });
    println!("{report}");
    ExitCode::SUCCESS
}

fn handle_status(args: &[String], scenario: &str) -> ExitCode {
    let root = target_dir(args);
    let (state_missing, has_issues, blocked, git_repo, git_dirty, phases, latest_run): (
        bool,
        bool,
        bool,
        bool,
        bool,
        Vec<&str>,
        Option<Value>,
    ) = match scenario {
        "status_not_reifu" => (true, false, false, true, false, vec![], None),
        "status_no_git" => (false, false, false, false, false, vec![], None),
        "status_design_pending" => (false, false, false, true, false, vec![], None),
        "status_uncommitted" => (false, false, false, true, true, vec!["01_foundation"], None),
        "status_ready" => (
            false,
            false,
            false,
            true,
            false,
            vec!["01_foundation", "02_launch"],
            None,
        ),
        "status_ready_partial" => (
            false,
            false,
            false,
            true,
            false,
            vec!["01_foundation", "02_launch"],
            Some(json!({
                "run_id": "20261128T080000Z-partial",
                "started_at": "2026-11-28T08:00:00Z",
                "updated_at": "2026-11-28T08:15:00Z",
                "status": "implementing",
                "completed": 1,
                "total": 2
            })),
        ),
        "status_blocked" => (
            false,
            false,
            true,
            true,
            false,
            vec!["01_foundation", "02_launch"],
            Some(json!({
                "run_id": "20261128T080000Z-blocked",
                "started_at": "2026-11-28T08:00:00Z",
                "updated_at": "2026-11-28T08:20:00Z",
                "status": "blocked",
                "completed": 1,
                "total": 2
            })),
        ),
        "status_failed" => (
            false,
            false,
            false,
            true,
            false,
            vec!["01_foundation", "02_launch"],
            Some(json!({
                "run_id": "20261128T080000Z-failed",
                "started_at": "2026-11-28T08:00:00Z",
                "updated_at": "2026-11-28T08:25:00Z",
                "status": "failed",
                "completed": 1,
                "total": 2
            })),
        ),
        "status_done" | "status_new_phases" => (
            false,
            false,
            false,
            true,
            false,
            vec!["01_foundation", "02_launch"],
            Some(json!({
                "run_id": "20261128T080000Z-done",
                "started_at": "2026-11-28T08:00:00Z",
                "updated_at": "2026-11-28T08:40:00Z",
                "status": "completed",
                "completed": 2,
                "total": 2
            })),
        ),
        "warnings" => (false, true, false, true, false, vec!["01_foundation"], None),
        _ => (
            false,
            false,
            false,
            true,
            false,
            vec!["01_foundation", "02_launch"],
            None,
        ),
    };

    let mut runner = json!({
        "blocked": blocked,
        "git_repo": git_repo,
        "git_dirty": git_dirty,
        "phases": phases,
        "agents": [
            { "name": "claude", "available": true, "is_custom": false, "executable": r"C:\Tools\claude.exe" },
            { "name": "codex", "available": true, "is_custom": false, "executable": r"C:\Tools\codex.exe" }
        ]
    });
    if scenario == "status_new_phases" {
        runner["phases"] = json!(["01_foundation", "02_launch", "03_new"]);
        runner["pending_phases"] = json!(["03_new"]);
    }
    if let Some(run) = latest_run {
        runner["latest_run"] = run;
    }

    let claude_target_status = if scenario == "warnings" {
        "DRIFTED"
    } else {
        "IN_SYNC"
    };

    let mut report = json!({
        "root": root,
        "env": "windows",
        "state_missing": state_missing,
        "has_issues": has_issues,
        "links": [
            { "target": "CLAUDE.md", "status": "OK", "mode": "hard" },
            { "target": "GEMINI.md", "status": "OK", "mode": "hard" }
        ],
        "targets": {
            "claude": { "path": ".claude/settings.json", "status": claude_target_status },
            "codex": { "path": ".codex/config.toml", "status": "IN_SYNC" },
            "gemini": { "path": ".gemini/settings.json", "status": "SKIPPED" }
        },
        "runner": runner
    });

    if matches!(
        scenario,
        "network_off" | "network_on" | "network_drift" | "recovery"
    ) {
        let synced = std::path::Path::new(&root)
            .join(".fake-network-on")
            .is_file();
        report["sandbox"] = json!({"mode": "workspace-write", "network_access": scenario == "network_on" || synced});
    }
    if let Some(trust) = codex_trust(&root) {
        report["codex"] = json!({ "trust": trust });
    }
    if let Some(limits) = agent_limits() {
        report["agent_limits"] = limits;
    }
    if let Some(trust) = agent_trust(&root) {
        report["trust"] = Value::Object(trust);
    }
    if let Ok(preset) = env::var("FAKE_REIFU_RECOMMENDED_PRESET") {
        report["recommended_preset"] = json!(preset);
    }
    if let Ok(gate) = env::var("FAKE_REIFU_GATE") {
        // `approved` / `unapproved`: an npm run test:e2e gate (reifu 017).
        let steps = json!({"gate_steps": [["npm", "run", "test:e2e"]], "gate_retries": 9, "gate_timeout": "15m0s"});
        report["gate"] = json!({"gate": steps, "is_approved": gate == "approved"});
    }
    println!("{report}");
    ExitCode::SUCCESS
}

fn handle_network(args: &[String], scenario: &str) -> ExitCode {
    if args.get(1).map(String::as_str) != Some("network")
        || args.get(2).map(String::as_str) != Some("on")
        || !has_flag(args, "--json")
    {
        eprintln!("expected sandbox network on <dir> --json");
        return ExitCode::from(1);
    }
    if scenario == "network_drift" {
        println!(
            "{}",
            json!({"network_access": true, "changed": true, "synced": false})
        );
        eprintln!("sync conflict");
        return ExitCode::from(2);
    }
    if matches!(scenario, "network_off" | "recovery") {
        fs::write(std::path::Path::new(&args[3]).join(".fake-network-on"), "").unwrap();
    }
    let changed = scenario != "network_on";
    println!(
        "{}",
        json!({"network_access": true, "changed": changed, "synced": changed})
    );
    ExitCode::SUCCESS
}

fn handle_scan(args: &[String], scenario: &str) -> ExitCode {
    if !has_flag(args, "--json") || scenario == "scan_error" {
        eprintln!("cannot find an upstream or default branch");
        return ExitCode::from(1);
    }
    let unpushed = has_flag(args, "--unpushed");
    let found = matches!(
        scenario,
        "scan_found" | "secret_failure" | "run_secret_scan"
    );
    let mut report = json!({
        "target": if unpushed { "unpushed" } else { "worktree" },
        "commits": if unpushed { 4 } else { 0 },
        "errors": u8::from(found), "warnings": 0, "findings": []
    });
    if unpushed {
        report["range"] = json!("origin/main..HEAD");
    }
    if found {
        let mut finding = json!({
            "rule": "email", "severity": "error", "path": "docs/example.md", "line": 12,
            "masked": "<email>", "value": "synthetic-unmasked-value"
        });
        if unpushed {
            finding["commit"] = json!("b1108f0");
        }
        report["findings"] = json!([finding]);
    }
    println!("{report}");
    ExitCode::from(if found { 2 } else { 0 })
}

fn handle_logs(args: &[String], scenario: &str) -> ExitCode {
    if has_flag(args, "--json") {
        if env::var("FAKE_REIFU_LOGS_FAIL")
            .ok()
            .is_some_and(|v| !v.is_empty())
        {
            eprintln!("logs unavailable");
            return ExitCode::from(1);
        }
        if let Ok(raw) = env::var("FAKE_REIFU_LOGS_JSON") {
            if !raw.is_empty() {
                println!("{raw}");
                return ExitCode::SUCCESS;
            }
        }
        let error = (scenario == "secret_failure").then_some(
            "秘密情報か個人情報が見つかったので、コミットしていません（1 error, 0 warning）",
        );
        println!(
            "{}",
            json!({
                "version": 1, "run_id": "demo-run", "started_at": "", "updated_at": "",
                "agent": "codex", "reviewer": "claude",
                "phases": [
                    {"name": "01_foundation", "file": "prompts/phases/01_foundation.md", "status": "completed"},
                    if scenario == "timeout" {
                        json!({"name": "02_launch", "file": "prompts/phases/02_launch.md", "status": "failed",
                               "error": "implement with \"codex\": step timed out after 30m0s (context deadline exceeded); resume with a longer --timeout",
                               "failure_kind": "timeout", "timeout": "30m0s", "resume_step": "implement"})
                    } else if scenario == "gate_failed" {
                        json!({"name": "02_launch", "file": "prompts/phases/02_launch.md", "status": "failed",
                               "error": "gate \"npm run test:e2e\" failed (exit code 1) after 9 fix attempts",
                               "failure_kind": "gate_failed", "gate_command": "npm run test:e2e", "gate_attempts": 9,
                               "resume_step": "implement_commit"})
                    } else if scenario == "review_failed" {
                        json!({"name": "02_launch", "file": "prompts/phases/02_launch.md", "status": "failed",
                               "error": "the review did not pass (verdict: fail): Phase 2 は未完了です。; see .reifu/runs/demo-run/02_launch_review.md",
                               "failure_kind": "review_failed", "review_verdict": "fail", "resume_step": "review"})
                    } else if scenario == "usage_limit" {
                        json!({"name": "02_launch", "file": "prompts/phases/02_launch.md", "status": "failed",
                               "error": "implement with \"codex\": codex hit its usage limit; try again after 2026-11-29T14:30:00Z",
                               "failure_kind": "usage_limit", "limit_agent": "codex", "limit_until": "2026-11-29T14:30:00Z"})
                    } else {
                        json!({"name": "02_launch", "file": "prompts/phases/02_launch.md",
                               "status": if scenario == "recovery" { "blocked" } else { "failed" }, "error": error})
                    }
                ]
            })
        );
        return ExitCode::SUCCESS;
    }
    if find_flag_value(args, "--phase") != Some("02_launch")
        || find_flag_value(args, "--run") != Some("demo-run")
    {
        eprintln!("unexpected log selector");
        return ExitCode::from(1);
    }
    if let Ok(log) = env::var("FAKE_REIFU_PHASE_LOG") {
        println!("{log}");
    }
    ExitCode::SUCCESS
}

fn handle_ps(args: &[String], _scenario: &str) -> ExitCode {
    if !has_flag(args, "--json") {
        eprintln!("expected ps --json");
        return ExitCode::from(1);
    }
    if let Ok(raw) = env::var("FAKE_REIFU_PS_JSON") {
        if !raw.is_empty() {
            println!("{raw}");
            return ExitCode::SUCCESS;
        }
    }
    println!("{}", json!({ "processes": [] }));
    ExitCode::SUCCESS
}

fn handle_phase(args: &[String], scenario: &str) -> ExitCode {
    if args.get(1).map(String::as_str) != Some("list") || !has_flag(args, "--json") {
        eprintln!("expected phase list [dir] --json");
        return ExitCode::from(1);
    }
    let root = args
        .get(2)
        .filter(|s| !s.starts_with('-'))
        .cloned()
        .unwrap_or_else(|| r"C:\projects\sample".to_string());
    if let Ok(raw) = env::var("FAKE_REIFU_PHASE_LIST_JSON") {
        if !raw.is_empty() {
            println!("{raw}");
            return ExitCode::SUCCESS;
        }
    }
    let phases: Vec<Value> = match scenario {
        "status_done" => vec![
            json!({ "name": "01_foundation", "status": "completed" }),
            json!({ "name": "02_launch", "status": "completed" }),
        ],
        "status_new_phases" => vec![
            json!({ "name": "01_foundation", "status": "completed" }),
            json!({ "name": "02_launch", "status": "completed" }),
            json!({ "name": "03_new", "status": "pending" }),
        ],
        "status_ready_partial" | "status_blocked" | "status_failed" => vec![
            json!({ "name": "01_foundation", "status": "completed" }),
            json!({ "name": "02_launch", "status": "pending" }),
        ],
        "status_design_pending" | "status_no_git" | "status_not_reifu" => vec![],
        _ => vec![
            json!({ "name": "01_foundation", "status": "pending" }),
            json!({ "name": "02_launch", "status": "pending" }),
        ],
    };
    println!("{}", json!({ "root": root, "phases": phases }));
    ExitCode::SUCCESS
}

fn handle_sync(args: &[String], scenario: &str) -> ExitCode {
    let root = target_dir(args);
    let dry_run = has_flag(args, "--dry-run");

    if env::var("FAKE_REIFU_SYNC_FAIL")
        .ok()
        .is_some_and(|v| !v.is_empty())
    {
        eprintln!("error: simulated sync failure");
        return ExitCode::from(1);
    }
    if !dry_run
        && env::var("FAKE_REIFU_SYNC_DIRTY")
            .ok()
            .is_some_and(|v| !v.is_empty())
    {
        let _ = fs::write(
            std::path::Path::new(&root).join("sync-dirty.txt"),
            "dirty\n",
        );
    }

    let (changed_paths, warnings, claude_status, exit_code) = match scenario {
        "warnings" => (
            vec![".claude/settings.json", ".codex/config.toml"],
            vec![
                "hooks.verify_command が変更されます: cargo test -> reifu hook verify",
                "claude の設定が手動変更されています（DRIFTED）",
            ],
            "MASTER_UPDATED",
            0u8,
        ),
        "sync_drift" => (
            vec![".claude/settings.json"],
            vec!["外部変更（DRIFTED）が検出されました"],
            "DRIFTED",
            2u8,
        ),
        _ => (vec![".claude/settings.json"], vec![], "IN_SYNC", 0u8),
    };

    let report = json!({
        "root": root,
        "dry_run": dry_run,
        "state_missing": false,
        "changed_paths": changed_paths,
        "warnings": warnings,
        "targets": {
            "claude": { "path": ".claude/settings.json", "status": claude_status },
            "codex": { "path": ".codex/config.toml", "status": "IN_SYNC" }
        },
        "skills": []
    });
    println!("{report}");
    ExitCode::from(exit_code)
}

fn handle_link(args: &[String], scenario: &str) -> ExitCode {
    let root = target_dir(args);
    let check = has_flag(args, "--check");
    let force = has_flag(args, "--force");

    if env::var("FAKE_REIFU_LINK_FAIL")
        .ok()
        .is_some_and(|v| !v.is_empty())
    {
        eprintln!("error: simulated link failure");
        return ExitCode::from(1);
    }
    if force
        && env::var("FAKE_REIFU_LINK_DIRTY")
            .ok()
            .is_some_and(|v| !v.is_empty())
    {
        let _ = fs::write(
            std::path::Path::new(&root).join("link-dirty.txt"),
            "dirty\n",
        );
    }

    let (has_issues, claude_status, gemini_status, exit_code) =
        if scenario == "link_issues" && check {
            (true, "DIFFERENT", "MISSING", 3u8)
        } else {
            (false, "OK", "OK", 0u8)
        };

    let mode = if force { "hard" } else { "auto" };

    let report = json!({
        "root": root,
        "mode": mode,
        "check": check,
        "has_issues": has_issues,
        "links": [
            { "target": "CLAUDE.md", "status": claude_status, "mode": "hard" },
            { "target": "GEMINI.md", "status": gemini_status, "mode": "hard" }
        ],
        "skills": []
    });
    println!("{report}");
    ExitCode::from(exit_code)
}

fn strip_verbatim_prefix(path: &std::path::Path) -> String {
    let s = path.to_string_lossy().into_owned();
    if let Some(rest) = s.strip_prefix(r"\\?\") {
        if !rest.to_ascii_uppercase().starts_with(r"UNC\") {
            return rest.to_string();
        }
    }
    s
}

fn handle_worktree(args: &[String], scenario: &str) -> ExitCode {
    match args.get(1).map(String::as_str) {
        Some("add") => handle_worktree_add(args, scenario),
        Some("remove") => handle_worktree_remove(args, scenario),
        _ => {
            eprintln!("expected worktree <add|remove> --json ...");
            ExitCode::from(1)
        }
    }
}

fn handle_worktree_remove(args: &[String], scenario: &str) -> ExitCode {
    if !has_flag(args, "--json") {
        eprintln!("expected worktree remove --json [--delete-branch] [--dry-run] <name>");
        return ExitCode::from(1);
    }
    if has_flag(args, "--force") || has_flag(args, "-force") {
        eprintln!("error: --force is not allowed");
        return ExitCode::from(1);
    }
    let dry_run = has_flag(args, "--dry-run") || has_flag(args, "-dry-run");
    let delete_branch = has_flag(args, "--delete-branch") || has_flag(args, "-delete-branch");
    let name = args[2..]
        .iter()
        .rfind(|arg| !arg.starts_with('-'))
        .map(String::as_str);
    let Some(name) = name else {
        eprintln!("missing worktree <name>");
        return ExitCode::from(1);
    };

    let mode = env::var("FAKE_REIFU_WORKTREE_REMOVE")
        .ok()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| scenario.to_string());

    if mode == "fail" {
        eprintln!("error: failed to remove worktree");
        eprintln!("detail: folder is locked or busy");
        return ExitCode::from(1);
    }
    if mode == "wrong_path" {
        let wrong_path = env::var("FAKE_REIFU_WORKTREE_WRONG_PATH")
            .unwrap_or_else(|_| r"C:\unrelated\folder".to_string());
        println!(
            "{}",
            json!({
                "path": wrong_path,
                "branch": name,
                "dry_run": dry_run,
                "branch_deleted": false
            })
        );
        return ExitCode::SUCCESS;
    }
    if mode == "wrong_branch" {
        let wrong_branch = env::var("FAKE_REIFU_WORKTREE_WRONG_BRANCH")
            .unwrap_or_else(|_| "wrong-branch".to_string());
        let Ok(cwd) = env::current_dir() else {
            eprintln!("cannot determine current directory");
            return ExitCode::from(1);
        };
        let target = cwd
            .parent()
            .map(|p| {
                let direct = p.join(name);
                if direct.exists() {
                    direct
                } else {
                    p.join("worktrees").join(name)
                }
            })
            .unwrap_or_else(|| cwd.join(name));
        let canon = fs::canonicalize(&target)
            .map(|p| strip_verbatim_prefix(&p))
            .unwrap_or_else(|_| target.to_string_lossy().into_owned());
        println!(
            "{}",
            json!({
                "path": canon,
                "branch": wrong_branch,
                "dry_run": dry_run,
                "branch_deleted": false
            })
        );
        return ExitCode::SUCCESS;
    }

    let Ok(cwd) = env::current_dir() else {
        eprintln!("cannot determine current directory");
        return ExitCode::from(1);
    };
    let Some(parent) = cwd.parent() else {
        eprintln!("cannot determine parent directory");
        return ExitCode::from(1);
    };
    let direct = parent.join(name);
    let nested = parent.join("worktrees").join(name);
    let dest = if direct.exists() {
        direct
    } else if nested.exists() {
        nested
    } else {
        eprintln!("worktree not found: {name}");
        return ExitCode::from(1);
    };
    let canon_dest = fs::canonicalize(&dest)
        .map(|p| strip_verbatim_prefix(&p))
        .unwrap_or_else(|_| dest.to_string_lossy().into_owned());
    let git_exe = env::var("FAKE_REIFU_GIT_PATH")
        .ok()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "git".to_string());

    let branch = std::process::Command::new(&git_exe)
        .args(["-C", &canon_dest, "symbolic-ref", "--short", "HEAD"])
        .output()
        .ok()
        .filter(|out| out.status.success())
        .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_string())
        .filter(|s| !s.is_empty());

    if dry_run {
        println!(
            "{}",
            json!({
                "path": canon_dest,
                "branch": branch,
                "dry_run": true,
                "branch_deleted": false
            })
        );
        return ExitCode::SUCCESS;
    }

    let rm_out = std::process::Command::new(&git_exe)
        .current_dir(&cwd)
        .args(["worktree", "remove", &canon_dest])
        .output();
    match rm_out {
        Ok(out) if out.status.success() => {}
        Ok(out) => {
            eprintln!("{}", String::from_utf8_lossy(&out.stderr).trim());
            return ExitCode::from(1);
        }
        Err(err) => {
            eprintln!("failed to run git worktree remove: {err}");
            return ExitCode::from(1);
        }
    }

    let mut branch_deleted = false;
    if delete_branch {
        if let Some(ref b) = branch {
            let br_out = std::process::Command::new(&git_exe)
                .current_dir(&cwd)
                .args(["branch", "-d", b])
                .output();
            match br_out {
                Ok(out) if out.status.success() => {
                    branch_deleted = true;
                }
                Ok(out) => {
                    eprintln!("{}", String::from_utf8_lossy(&out.stderr).trim());
                    return ExitCode::from(1);
                }
                Err(err) => {
                    eprintln!("failed to run git branch -d: {err}");
                    return ExitCode::from(1);
                }
            }
        }
    }

    println!(
        "{}",
        json!({
            "path": canon_dest,
            "branch": branch,
            "dry_run": false,
            "branch_deleted": branch_deleted
        })
    );
    ExitCode::SUCCESS
}

fn handle_worktree_add(args: &[String], scenario: &str) -> ExitCode {
    if !has_flag(args, "--json") {
        eprintln!("expected worktree add --json --from <ref> <name>");
        return ExitCode::from(1);
    }
    let Some(from_ref) = find_flag_value(args, "--from") else {
        eprintln!("missing --from <ref>");
        return ExitCode::from(1);
    };
    let mut skip_next = false;
    let mut name: Option<&str> = None;
    for arg in &args[2..] {
        if skip_next {
            skip_next = false;
            continue;
        }
        if matches!(
            arg.as_str(),
            "--from"
                | "-from"
                | "-b"
                | "--branch"
                | "-branch"
                | "--path"
                | "-path"
                | "--editor"
                | "-editor"
        ) {
            skip_next = true;
            continue;
        }
        if arg.starts_with('-') {
            continue;
        }
        name = Some(arg.as_str());
    }
    let Some(name) = name else {
        eprintln!("missing worktree <name>");
        return ExitCode::from(1);
    };

    let mode = env::var("FAKE_REIFU_WORKTREE_ADD")
        .ok()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| scenario.to_string());

    if mode == "fail_not_created" {
        eprintln!("error: failed to create worktree");
        eprintln!("detail: simulated worktree creation failure");
        return ExitCode::from(1);
    }
    if mode == "wrong_path" || mode == "wrong_path_exit_1" {
        let wrong_path = env::var("FAKE_REIFU_WORKTREE_WRONG_PATH")
            .unwrap_or_else(|_| r"C:\unrelated\folder".to_string());
        println!(
            "{}",
            json!({
                "path": wrong_path,
                "branch": name,
                "linked": true,
                "synced": true
            })
        );
        return ExitCode::from(if mode == "wrong_path_exit_1" { 1 } else { 0 });
    }

    let Ok(cwd) = env::current_dir() else {
        eprintln!("cannot determine current directory");
        return ExitCode::from(1);
    };
    let Some(parent) = cwd.parent() else {
        eprintln!("cannot determine parent directory");
        return ExitCode::from(1);
    };
    let dest = if env::var("FAKE_REIFU_WORKTREE_SUBDIR").ok().as_deref() == Some("worktrees") {
        let dir = parent.join("worktrees");
        let _ = fs::create_dir_all(&dir);
        dir.join(name)
    } else {
        parent.join(name)
    };
    let dest_str = dest.to_string_lossy().into_owned();
    let git_exe = env::var("FAKE_REIFU_GIT_PATH")
        .ok()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "git".to_string());
    let output = std::process::Command::new(git_exe)
        .current_dir(&cwd)
        .args(["worktree", "add", "-b", name, &dest_str, from_ref])
        .output();
    match output {
        Ok(out) if out.status.success() => {}
        Ok(out) => {
            eprintln!("{}", String::from_utf8_lossy(&out.stderr).trim());
            return ExitCode::from(1);
        }
        Err(err) => {
            eprintln!("failed to run git worktree add: {err}");
            return ExitCode::from(1);
        }
    }

    let canon_dest = fs::canonicalize(&dest)
        .map(|p| strip_verbatim_prefix(&p))
        .unwrap_or(dest_str);

    if mode == "link_fail" {
        println!(
            "{}",
            json!({
                "path": canon_dest,
                "branch": name,
                "linked": false,
                "synced": false
            })
        );
        eprintln!("error: link failed: CLAUDE.md already exists as a regular file");
        return ExitCode::from(1);
    }

    println!(
        "{}",
        json!({
            "path": canon_dest,
            "branch": name,
            "linked": true,
            "synced": true
        })
    );
    ExitCode::SUCCESS
}

fn emit_event(val: &Value) {
    println!("{val}");
    let _ = io::stdout().flush();
}

fn handle_run(args: &[String], scenario: &str, sleep_ms: Option<u64>) -> ExitCode {
    if has_flag(args, "--skip-completed") {
        eprintln!("flag provided but not defined: --skip-completed");
        return ExitCode::from(1);
    }
    if has_flag(args, "--implementer") {
        eprintln!("flag provided but not defined: --implementer");
        return ExitCode::from(1);
    }
    if has_flag(args, "--review") && has_flag(args, "--no-review") {
        eprintln!("--review and --no-review are mutually exclusive");
        return ExitCode::from(1);
    }
    if has_flag(args, "--resume") && (has_flag(args, "--review") || has_flag(args, "--no-review")) {
        eprintln!("resume cannot be combined with --review or --no-review");
        return ExitCode::from(1);
    }
    if has_flag(args, "--resume") && has_flag(args, "--force") {
        eprintln!("cannot combine --resume with --force");
        return ExitCode::from(1);
    }

    let agent = find_flag_value(args, "--agent").unwrap_or("codex");
    let reviewer = find_flag_value(args, "--reviewer").unwrap_or("");
    // 0.21 はレビューなしが既定。`--reviewer` だけではレビューしない。
    let no_review = !has_flag(args, "--review");
    let dry_run = has_flag(args, "--dry-run");

    if scenario == "recovery" || env::var_os("FAKE_REIFU_REQUIRE_NETWORK").is_some() {
        let root = target_dir(args);
        let root = std::path::Path::new(&root);
        if !root.join(".fake-network-on").is_file()
            || (scenario == "recovery"
                && (!has_flag(args, "--resume") || root.join("BLOCKED_REPORT.md").exists()))
        {
            eprintln!("expected network on before run and cleared report before resume");
            return ExitCode::from(1);
        }
    }
    if scenario == "run_new_phase" && has_flag(args, "--resume") {
        eprintln!("expected run without --resume");
        return ExitCode::from(1);
    }

    if scenario == "run_bad_json" {
        println!("invalid NDJSON");
        let mut input = Vec::new();
        let _ = io::stdin().read_to_end(&mut input);
        if let Ok(path) = env::var("FAKE_REIFU_EOF_FILE") {
            let _ = std::fs::write(path, "EOF");
        }
        return ExitCode::from(2);
    }

    if scenario == "schema_v2" {
        emit_event(&json!({
            "schema_version": 2,
            "type": "run_started",
            "timestamp": "2026-11-28T09:00:00Z",
            "run_id": "20261128T090000Z-v2",
            "elapsed_ms": 0
        }));
        let mut input = Vec::new();
        let _ = io::stdin().read_to_end(&mut input);
        if let Ok(path) = env::var("FAKE_REIFU_EOF_FILE") {
            let _ = std::fs::write(path, "EOF");
        }
        return ExitCode::from(2);
    }

    if dry_run {
        emit_event(&json!({
            "schema_version": 1,
            "type": "run_plan",
            "timestamp": "2026-11-28T09:00:00Z",
            "elapsed_ms": 0,
            "plan": {
                "agent": { "name": agent, "argv": [agent], "is_custom": false },
                "state": {
                    "version": 1,
                    "run_id": "dry-run",
                    "started_at": "2026-11-28T09:00:00Z",
                    "updated_at": "2026-11-28T09:00:00Z",
                    "agent": agent,
                    "reviewer": reviewer,
                    "no_review": no_review,
                    "no_commit": false,
                    "run_dir": ".reifu/runs/dry-run",
                    "phases": []
                }
            }
        }));
        return ExitCode::SUCCESS;
    }

    let run_id = "20261128T090000Z-fake";

    match scenario {
        "run_secret_scan" => {
            for (kind, extra) in [
                (
                    "secret_scan_failed",
                    json!({"step": "implement_commit", "errors": 1, "warnings": 0, "rule_counts": {"email": 1}}),
                ),
                ("phase_failed", json!({"status": "failed"})),
                ("run_failed", json!({"status": "failed"})),
            ] {
                let mut event = json!({
                    "schema_version": 1, "timestamp": "2026-11-28T09:00:10Z",
                    "run_id": "demo-run", "type": kind, "phase": "02_launch"
                });
                event
                    .as_object_mut()
                    .unwrap()
                    .extend(extra.as_object().unwrap().clone());
                emit_event(&event);
            }
            ExitCode::from(2)
        }
        "run_blocked" => {
            emit_event(&json!({
                "schema_version": 1,
                "type": "run_started",
                "timestamp": "2026-11-28T09:00:00Z",
                "run_id": run_id,
                "elapsed_ms": 0
            }));
            emit_event(&json!({
                "schema_version": 1,
                "type": "phase_started",
                "timestamp": "2026-11-28T09:00:01Z",
                "phase": "01_foundation",
                "phase_index": 1,
                "phase_total": 2,
                "step": "implement",
                "elapsed_ms": 0
            }));
            emit_event(&json!({
                "schema_version": 1,
                "type": "phase_failed",
                "timestamp": "2026-11-28T09:00:10Z",
                "phase": "01_foundation",
                "phase_index": 1,
                "phase_total": 2,
                "status": "blocked",
                "error": "BLOCKED_REPORT.md was generated",
                "elapsed_ms": 9000
            }));
            emit_event(&json!({
                "schema_version": 1,
                "type": "run_failed",
                "timestamp": "2026-11-28T09:00:10Z",
                "run_id": run_id,
                "status": "blocked",
                "error": "BLOCKED_REPORT.md was generated",
                "elapsed_ms": 0
            }));
            ExitCode::from(2)
        }
        "run_cancel_on_eof" => {
            emit_event(&json!({
                "schema_version": 1,
                "type": "run_started",
                "timestamp": "2026-11-28T09:00:00Z",
                "run_id": run_id,
                "elapsed_ms": 0
            }));
            emit_event(&json!({
                "schema_version": 1,
                "type": "phase_started",
                "timestamp": "2026-11-28T09:00:01Z",
                "phase": "01_foundation",
                "phase_index": 1,
                "phase_total": 1,
                "step": "implement",
                "elapsed_ms": 0
            }));
            emit_event(&json!({
                "schema_version": 1,
                "type": "step_started",
                "timestamp": "2026-11-28T09:00:01Z",
                "phase": "01_foundation",
                "phase_index": 1,
                "phase_total": 1,
                "step": "implement",
                "agent": agent,
                "elapsed_ms": 0
            }));
            // Wait until stdin hits EOF
            let mut buf = Vec::new();
            let _ = io::stdin().read_to_end(&mut buf);
            emit_event(&json!({
                "schema_version": 1,
                "type": "run_failed",
                "timestamp": "2026-11-28T09:00:05Z",
                "run_id": run_id,
                "status": "failed",
                "error": "context canceled",
                "elapsed_ms": 0
            }));
            ExitCode::from(2)
        }
        "run_hang_on_eof" => {
            emit_event(&json!({
                "schema_version": 1,
                "type": "run_started",
                "timestamp": "2026-11-28T09:00:00Z",
                "run_id": run_id,
                "elapsed_ms": 0
            }));
            thread::sleep(Duration::from_millis(sleep_ms.unwrap_or(30_000)));
            ExitCode::from(2)
        }
        _ => {
            let (phase, phase_index, phase_total, log) = if scenario == "run_new_phase" {
                ("03_new", 3, 3, "implementing phase 03")
            } else if scenario == "recovery" {
                ("02_launch", 2, 2, "implementing phase 02")
            } else {
                ("01_foundation", 1, 1, "implementing phase 01")
            };
            emit_event(&json!({
                "schema_version": 1,
                "type": "run_started",
                "timestamp": "2026-11-28T09:00:00Z",
                "run_id": run_id,
                "elapsed_ms": 0
            }));
            emit_event(&json!({
                "schema_version": 1,
                "type": "phase_started",
                "timestamp": "2026-11-28T09:00:01Z",
                "phase": phase,
                "phase_index": phase_index,
                "phase_total": phase_total,
                "step": "implement",
                "elapsed_ms": 0
            }));
            emit_event(&json!({
                "schema_version": 1,
                "type": "step_started",
                "timestamp": "2026-11-28T09:00:01Z",
                "phase": phase,
                "phase_index": phase_index,
                "phase_total": phase_total,
                "step": "implement",
                "agent": agent,
                "elapsed_ms": 0
            }));
            emit_event(&json!({
                "schema_version": 1,
                "type": "log",
                "timestamp": "2026-11-28T09:00:02Z",
                "phase": phase,
                "phase_index": phase_index,
                "phase_total": phase_total,
                "step": "implement",
                "agent": agent,
                "text": log,
                "elapsed_ms": 0
            }));
            emit_event(&json!({
                "schema_version": 1,
                "type": "heartbeat",
                "timestamp": "2026-11-28T09:00:03Z",
                "phase": phase,
                "phase_index": phase_index,
                "phase_total": phase_total,
                "step": "implement",
                "agent": agent,
                "elapsed_ms": 2000
            }));
            emit_event(&json!({
                "schema_version": 1,
                "type": "commit",
                "timestamp": "2026-11-28T09:00:04Z",
                "phase": phase,
                "phase_index": phase_index,
                "phase_total": phase_total,
                "step": "implement_commit",
                "commit": "abc1234",
                "elapsed_ms": 0
            }));
            emit_event(&json!({
                "schema_version": 1,
                "type": "step_completed",
                "timestamp": "2026-11-28T09:00:04Z",
                "phase": phase,
                "phase_index": phase_index,
                "phase_total": phase_total,
                "step": "implement",
                "agent": agent,
                "commit": "abc1234",
                "elapsed_ms": 3000
            }));
            emit_event(&json!({
                "schema_version": 1,
                "type": "phase_completed",
                "timestamp": "2026-11-28T09:00:05Z",
                "phase": phase,
                "phase_index": phase_index,
                "phase_total": phase_total,
                "status": "completed",
                "elapsed_ms": 4000
            }));
            emit_event(&json!({
                "schema_version": 1,
                "type": "run_completed",
                "timestamp": "2026-11-28T09:00:05Z",
                "run_id": run_id,
                "status": "completed",
                "elapsed_ms": 0
            }));
            ExitCode::SUCCESS
        }
    }
}

/// `FAKE_REIFU_CODEX_TRUST`（`trusted`・`untrusted`・`unknown`）で `status --json` の `codex.trust` を返す。
/// `codex trust` で登録したあと（`<root>/.fake-codex-trusted` がある）は `trusted`。
/// `FAKE_REIFU_AGENT_LIMITS` は、上限の JSON（`{"codex":{...}}`）を置いたファイルのパス。
/// `FAKE_REIFU_GATE`（`approved`・`unapproved`）で `status --json` に `npm run test:e2e` のゲートを返す。
fn agent_limits() -> Option<Value> {
    let path = env::var("FAKE_REIFU_AGENT_LIMITS").ok()?;
    let limits: Value = serde_json::from_str(&fs::read_to_string(path).ok()?).ok()?;
    limits
        .as_object()
        .is_some_and(|limits| !limits.is_empty())
        .then_some(limits)
}

fn handle_limits_clear(args: &[String]) -> ExitCode {
    let (Some("clear"), Some(agent)) = (args.get(1).map(String::as_str), args.get(2)) else {
        eprintln!("expected limits clear <agent> --json");
        return ExitCode::from(1);
    };
    if !has_flag(args, "--json") {
        eprintln!("expected limits clear <agent> --json");
        return ExitCode::from(1);
    }
    let mut cleared = false;
    if let Ok(path) = env::var("FAKE_REIFU_AGENT_LIMITS") {
        let mut limits: Value = fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_else(|| json!({}));
        if let Some(map) = limits.as_object_mut() {
            cleared = map.remove(agent).is_some();
        }
        if fs::write(&path, limits.to_string()).is_err() {
            eprintln!("cannot write the limits file");
            return ExitCode::from(1);
        }
    }
    println!("{}", json!({"agent": agent, "cleared": cleared}));
    ExitCode::SUCCESS
}

/// `FAKE_REIFU_AGENT_TRUST`（`{"claude":"unknown",...}`）で `status --json` の `trust` を返す（reifu 018）。
/// `reifu trust` で登録したエージェント（`<root>/.fake-trusted-<agent>` がある）は `trusted`。
fn agent_trust(root: &str) -> Option<serde_json::Map<String, Value>> {
    let text = env::var("FAKE_REIFU_AGENT_TRUST").ok()?;
    let Value::Object(mut trust) = serde_json::from_str(&text).ok()? else {
        return None;
    };
    for (agent, value) in trust.iter_mut() {
        if std::path::Path::new(root)
            .join(format!(".fake-trusted-{agent}"))
            .is_file()
        {
            *value = json!("trusted");
        }
    }
    Some(trust)
}

/// `trust <dir> --agent a,b --json`。`untrusted` のものと、`FAKE_REIFU_TRUST_FAIL` の名前のものは失敗する。
fn handle_agent_trust(args: &[String]) -> ExitCode {
    let (Some(root), Some(agents)) = (args.get(1), find_flag_value(args, "--agent")) else {
        eprintln!("expected trust <dir> --agent <agents> --json");
        return ExitCode::from(1);
    };
    if !has_flag(args, "--json") {
        eprintln!("expected trust <dir> --agent <agents> --json");
        return ExitCode::from(1);
    }
    if let Ok(path) = env::var("FAKE_REIFU_ARGS_FILE") {
        let _ = fs::write(path, json!(args).to_string());
    }
    let current = agent_trust(root).unwrap_or_default();
    let fail = env::var("FAKE_REIFU_TRUST_FAIL").unwrap_or_default();
    let mut failed = false;
    let results: Vec<Value> = agents
        .split(',')
        .map(|agent| {
            let config_path = format!(r"C:\Users\demo\.{agent}.json");
            if current.get(agent).and_then(Value::as_str) == Some("untrusted") {
                failed = true;
                return json!({"agent": agent, "trust": "untrusted", "changed": false, "config_path": config_path,
                              "error": format!("{agent} の設定でこのプロジェクトは信頼しないことになっています")});
            }
            if fail.split(',').any(|name| name == agent) {
                failed = true;
                return json!({"agent": agent, "trust": "unknown", "changed": false, "config_path": config_path,
                              "error": "書いた信頼が消えました。Claude Code を閉じてからやり直してください"});
            }
            let marker = std::path::Path::new(root).join(format!(".fake-trusted-{agent}"));
            let changed = !marker.is_file();
            if fs::write(&marker, "").is_err() {
                failed = true;
                return json!({"agent": agent, "trust": "unknown", "error": "cannot write the trust marker"});
            }
            json!({"agent": agent, "trust": "trusted", "changed": changed, "config_path": config_path})
        })
        .collect();
    println!("{}", json!({ "agents": results }));
    ExitCode::from(if failed { 1 } else { 0 })
}

fn codex_trust(root: &str) -> Option<String> {
    let trust = env::var("FAKE_REIFU_CODEX_TRUST").ok()?;
    if std::path::Path::new(root)
        .join(".fake-codex-trusted")
        .is_file()
    {
        return Some("trusted".into());
    }
    Some(trust)
}

fn handle_codex_trust(args: &[String]) -> ExitCode {
    let (Some("trust"), Some(root)) = (args.get(1).map(String::as_str), args.get(2)) else {
        eprintln!("expected codex trust <dir> --json");
        return ExitCode::from(1);
    };
    if !has_flag(args, "--json") {
        eprintln!("expected codex trust <dir> --json");
        return ExitCode::from(1);
    }
    let config_path = r"C:\Users\demo\.codex\config.toml";
    if codex_trust(root).as_deref() == Some("untrusted") {
        println!(
            "{}",
            json!({"trust": "untrusted", "changed": false, "config_path": config_path})
        );
        eprintln!("Codex の設定でこのプロジェクトは信頼しないことになっています");
        return ExitCode::from(1);
    }
    let marker = std::path::Path::new(root).join(".fake-codex-trusted");
    let changed = !marker.is_file();
    if fs::write(&marker, "").is_err() {
        eprintln!("cannot write the trust marker");
        return ExitCode::from(1);
    }
    println!(
        "{}",
        json!({"trust": "trusted", "changed": changed, "config_path": config_path})
    );
    ExitCode::SUCCESS
}
