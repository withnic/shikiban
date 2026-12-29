use shikiban_core::error::ErrorCode;
use shikiban_core::reifu::{
    args_init, args_link, args_new, args_preset_list, args_run, args_status, args_sync,
    args_worktree_add, args_worktree_remove, classify_exit_code, parse_link_report, parse_presets,
    parse_run_event_line, parse_setup_report, parse_status_report, parse_sync_report,
    parse_worktree_add_report, parse_worktree_remove_report, validate_agent_name, LinkAction,
    PhaseStatus, ReifuCommandKind, ReifuExitOutcome, RunEvent, RunEventType, RunOptions,
    RunProgress, RunResult, RUN_EVENT_SCHEMA_VERSION,
};

const SAMPLE_DIR: &str = r"C:\Users\me\projects\sample";

#[test]
fn builds_preset_new_init_status_sync_link_args() {
    assert_eq!(args_preset_list(), vec!["preset", "list", "--json"]);

    assert_eq!(
        args_new(SAMPLE_DIR, "rust-cli", false).unwrap(),
        vec!["new", SAMPLE_DIR, "--preset", "rust-cli", "--json"]
    );
    assert_eq!(
        args_new(SAMPLE_DIR, "rust-cli", true).unwrap(),
        vec![
            "new",
            SAMPLE_DIR,
            "--preset",
            "rust-cli",
            "--dry-run",
            "--json"
        ]
    );

    assert_eq!(
        args_init(SAMPLE_DIR, "go-cli", false).unwrap(),
        vec!["init", SAMPLE_DIR, "--preset", "go-cli", "--json"]
    );
    assert_eq!(
        args_init(SAMPLE_DIR, "go-cli", true).unwrap(),
        vec![
            "init",
            SAMPLE_DIR,
            "--preset",
            "go-cli",
            "--dry-run",
            "--json"
        ]
    );

    assert_eq!(
        args_status(SAMPLE_DIR).unwrap(),
        vec!["status", SAMPLE_DIR, "--json"]
    );

    assert_eq!(
        args_sync(SAMPLE_DIR, false).unwrap(),
        vec!["sync", SAMPLE_DIR, "--json"]
    );
    assert_eq!(
        args_sync(SAMPLE_DIR, true).unwrap(),
        vec!["sync", SAMPLE_DIR, "--dry-run", "--json"]
    );

    assert_eq!(
        args_link(SAMPLE_DIR, LinkAction::Check).unwrap(),
        vec!["link", SAMPLE_DIR, "--check", "--json"]
    );
    assert_eq!(
        args_link(SAMPLE_DIR, LinkAction::Repair).unwrap(),
        vec!["link", SAMPLE_DIR, "--json"]
    );
    assert_eq!(
        args_link(SAMPLE_DIR, LinkAction::Force).unwrap(),
        vec!["link", SAMPLE_DIR, "--force", "--json"]
    );
}

#[test]
fn builds_run_args_that_start_from_a_chosen_phase() {
    use shikiban_core::reifu::PhaseTarget;
    let mut options = RunOptions {
        implementer: "codex".to_string(),
        reviewer: None,
        no_review: false,
        resume: false,
        allow_dirty: false,
        notify: false,
        timeout_minutes: None,
        phase: Some(PhaseTarget {
            name: "03_timer".into(),
            only: false,
        }),
    };
    let tail = |args: Vec<String>| args[5..8].to_vec();
    assert_eq!(
        tail(args_run(SAMPLE_DIR, &options).unwrap()),
        ["--from", "03_timer", "--force"]
    );
    options.phase.as_mut().unwrap().only = true;
    assert_eq!(
        tail(args_run(SAMPLE_DIR, &options).unwrap()),
        ["--phase", "03_timer", "--force"]
    );
    // フェーズ名は引数になるので、先頭が - の名前や区切り文字は拒否する。
    for bad in ["", "-x", "--resume", "a b", "../x", "a;b"] {
        options.phase.as_mut().unwrap().name = bad.into();
        assert_eq!(
            args_run(SAMPLE_DIR, &options).unwrap_err().code,
            ErrorCode::UnsafeArgument,
            "{bad}"
        );
    }
    options.phase.as_mut().unwrap().name = "03_timer".into();
    options.resume = true;
    assert_eq!(
        args_run(SAMPLE_DIR, &options).unwrap_err().code,
        ErrorCode::UnsafeArgument
    );
}

#[test]
fn builds_run_args_for_all_option_combinations() {
    let minimal = RunOptions {
        implementer: "codex".to_string(),
        reviewer: None,
        no_review: false,
        resume: false,
        allow_dirty: false,
        notify: false,
        timeout_minutes: None,
        phase: None,
    };
    let minimal_args = args_run(SAMPLE_DIR, &minimal).unwrap();
    assert_eq!(
        minimal_args,
        vec![
            "run",
            SAMPLE_DIR,
            "--agent",
            "codex",
            "--review",
            "--stream-json",
            "--cancel-on-stdin-eof"
        ]
    );
    assert!(!minimal_args
        .iter()
        .any(|a| a == "--force" || a == "--skip-completed"));

    let same_reviewer = RunOptions {
        reviewer: Some(minimal.implementer.clone()),
        ..minimal
    };
    assert_eq!(
        args_run(SAMPLE_DIR, &same_reviewer).unwrap(),
        [
            "run",
            SAMPLE_DIR,
            "--agent",
            "codex",
            "--review",
            "--reviewer",
            "codex",
            "--stream-json",
            "--cancel-on-stdin-eof"
        ]
    );

    let with_reviewer_and_flags = RunOptions {
        implementer: "claude".to_string(),
        reviewer: Some("codex_2-beta".to_string()),
        no_review: false,
        resume: true,
        allow_dirty: true,
        notify: true,
        timeout_minutes: None,
        phase: None,
    };
    let resume_args = args_run(SAMPLE_DIR, &with_reviewer_and_flags).unwrap();
    assert_eq!(
        resume_args,
        vec![
            "run",
            SAMPLE_DIR,
            "--agent",
            "claude",
            "--reviewer",
            "codex_2-beta",
            "--resume",
            "--allow-dirty",
            "--notify",
            "--stream-json",
            "--cancel-on-stdin-eof"
        ]
    );
    assert!(!resume_args.iter().any(|a| a == "--force"));

    let no_review = RunOptions {
        implementer: "agy".to_string(),
        reviewer: None,
        no_review: true,
        resume: false,
        allow_dirty: false,
        notify: false,
        timeout_minutes: None,
        phase: None,
    };
    let no_review_args = args_run(SAMPLE_DIR, &no_review).unwrap();
    assert_eq!(
        no_review_args,
        vec![
            "run",
            SAMPLE_DIR,
            "--agent",
            "agy",
            "--no-review",
            "--stream-json",
            "--cancel-on-stdin-eof"
        ]
    );
    assert!(!no_review_args.iter().any(|a| a == "--force"));

    // 再開は前回のレビューの有無を引き継ぐ。どちらのフラグも付けると reifu が拒否する。
    let resumed = RunOptions {
        resume: true,
        ..no_review
    };
    let resumed_args = args_run(SAMPLE_DIR, &resumed).unwrap();
    assert!(!resumed_args
        .iter()
        .any(|a| a == "--review" || a == "--no-review"));
}

#[test]
fn rejects_invalid_agent_names_and_conflicting_run_options() {
    assert!(validate_agent_name("a").is_ok());
    assert!(validate_agent_name("A9_agent-01").is_ok());
    assert!(validate_agent_name(&"a".repeat(64)).is_ok());

    for invalid in [
        "",
        "-claude",
        "_claude",
        "claude code",
        "claude;calc",
        "claude&calc",
        "claude.exe",
        "日本語",
        "claude\n",
        &"a".repeat(65),
    ] {
        let err = validate_agent_name(invalid).expect_err("invalid agent name must fail");
        assert_eq!(err.code, ErrorCode::NameInvalid, "input={invalid:?}");
    }

    let bad_impl = RunOptions {
        implementer: "--evil".to_string(),
        reviewer: None,
        no_review: false,
        resume: false,
        allow_dirty: false,
        notify: false,
        timeout_minutes: None,
        phase: None,
    };
    assert_eq!(
        args_run(SAMPLE_DIR, &bad_impl).unwrap_err().code,
        ErrorCode::NameInvalid
    );

    let bad_rev = RunOptions {
        implementer: "claude".to_string(),
        reviewer: Some("".to_string()),
        no_review: false,
        resume: false,
        allow_dirty: false,
        notify: false,
        timeout_minutes: None,
        phase: None,
    };
    assert_eq!(
        args_run(SAMPLE_DIR, &bad_rev).unwrap_err().code,
        ErrorCode::NameInvalid
    );

    let conflict = RunOptions {
        implementer: "claude".to_string(),
        reviewer: Some("codex".to_string()),
        no_review: true,
        resume: false,
        allow_dirty: false,
        notify: false,
        timeout_minutes: None,
        phase: None,
    };
    assert_eq!(
        args_run(SAMPLE_DIR, &conflict).unwrap_err().code,
        ErrorCode::UnsafeArgument
    );

    // 不正パスと不正プリセット名も拒否
    assert_eq!(
        args_status(r"\\server\share").unwrap_err().code,
        ErrorCode::PathInvalid
    );
    for bad_preset in ["--evil", "", "a/b", r"a\b", "../escape", "rust cli"] {
        assert_eq!(
            args_new(SAMPLE_DIR, bad_preset, false).unwrap_err().code,
            ErrorCode::NameInvalid,
            "preset={bad_preset:?}"
        );
    }
}

#[test]
fn parses_status_report_from_reference_example_and_ignores_unknown_fields() {
    let json = r#"{
        "root": "C:\\abs\\path\\to\\project",
        "env": "windows",
        "state_missing": false,
        "has_issues": false,
        "future_field": { "nested": true },
        "links": [{ "target": "CLAUDE.md", "status": "OK", "mode": "hard", "extra": 123 }],
        "skills": [{ "target": ".claude/skills/my-skill", "status": "OK", "mode": "junction" }],
        "targets": {
            "claude": { "path": ".claude/settings.json", "status": "IN_SYNC" },
            "codex": { "path": ".codex/config.toml", "status": "IN_SYNC" },
            "gemini": { "path": ".gemini/settings.json", "status": "SKIPPED" }
        },
        "runner": {
            "blocked": false,
            "git_repo": true,
            "git_dirty": false,
            "phases": ["01_foundation", "02_launch_and_tree"],
            "agents": [{ "name": "claude", "available": true, "is_custom": false, "executable": "C:\\path\\to\\claude.exe" }],
            "latest_run": {
                "run_id": "20261128T084719Z-2b1934b00ac63c8b",
                "started_at": "2026-11-28T08:47:19Z",
                "updated_at": "2026-11-28T09:31:20Z",
                "status": "failed",
                "completed": 2,
                "total": 5,
                "unknown_summary_field": "ignored"
            },
            "unknown_runner_field": 42
        }
    }"#;

    let report = parse_status_report(json).expect("parse status report");
    assert_eq!(report.root, r"C:\abs\path\to\project");
    assert!(!report.state_missing);
    assert!(!report.has_issues);
    assert_eq!(report.links.len(), 1);
    assert_eq!(report.skills.len(), 1);
    assert_eq!(report.targets.len(), 3);
    assert_eq!(report.targets["claude"].status, "IN_SYNC");
    assert!(report.runner.git_repo);
    assert!(!report.runner.git_dirty);
    assert_eq!(report.runner.phases.len(), 2);
    assert_eq!(report.runner.agents[0].name, "claude");
    let latest = report.runner.latest_run.expect("latest_run");
    assert_eq!(latest.status, PhaseStatus::Failed);
    assert_eq!(latest.completed, 2);
    assert_eq!(latest.total, 5);
}

#[test]
fn parses_presets_setup_sync_link_reports() {
    let presets = parse_presets(r#"[{"name":"rust-cli","source":"builtin","x":1}]"#).unwrap();
    assert_eq!(presets.len(), 1);
    assert_eq!(presets[0].name, "rust-cli");

    let setup = parse_setup_report(
        r#"{
            "command": "new",
            "root": "C:\\p",
            "preset": "rust-cli",
            "dry_run": true,
            "files": [".reifu.jsonc"],
            "links": [{"target":"CLAUDE.md","status":"MISSING"}],
            "changed_paths": [".claude/settings.json"],
            "warnings": ["hook changed"],
            "extra": "ok"
        }"#,
    )
    .unwrap();
    assert!(setup.dry_run);
    assert_eq!(setup.warnings, vec!["hook changed"]);

    let sync = parse_sync_report(
        r#"{
            "root": "C:\\p",
            "dry_run": true,
            "state_missing": false,
            "changed_paths": [".claude/settings.json"],
            "warnings": ["verify_command changed"],
            "targets": {"claude": {"path": ".claude/settings.json", "status": "DRIFTED"}},
            "skills": null
        }"#,
    )
    .unwrap();
    assert!(sync.dry_run);
    assert_eq!(sync.targets["claude"].status, "DRIFTED");
    assert!(sync.skills.is_empty());

    let link = parse_link_report(
        r#"{
            "root": "C:\\p",
            "mode": "auto",
            "check": true,
            "has_issues": true,
            "links": [{"target":"CLAUDE.md","status":"DIFFERENT","mode":"hard"}],
            "skills": []
        }"#,
    )
    .unwrap();
    assert!(link.has_issues);
    assert_eq!(link.links[0].status, "DIFFERENT");
}

#[test]
fn parses_run_events_and_handles_unknown_types_and_bad_schema() {
    let line = r#"{"schema_version":1,"type":"phase_failed","timestamp":"2026-11-28T09:00:00Z","phase":"01_foundation","phase_index":1,"phase_total":3,"status":"blocked","error":"stopped","denied_commands":["git push"],"elapsed_ms":1234,"extra_field":"ignored"}"#;
    let ev = parse_run_event_line(line).expect("parse phase_failed");
    assert_eq!(ev.schema_version, RUN_EVENT_SCHEMA_VERSION);
    assert_eq!(ev.event_type, RunEventType::PhaseFailed);
    assert_eq!(ev.status, Some(PhaseStatus::Blocked));
    assert_eq!(ev.denied_commands, vec!["git push"]);

    // 未知の type は Other になる
    let unknown_type = r#"{"schema_version":1,"type":"future_event_kind","timestamp":"2026-11-28T09:00:00Z","elapsed_ms":0}"#;
    let ev_other = parse_run_event_line(unknown_type).expect("parse unknown type");
    assert_eq!(ev_other.event_type, RunEventType::Other);

    // 未知の status も PhaseStatus::Other になる
    let unknown_status = r#"{"schema_version":1,"type":"phase_completed","timestamp":"2026-11-28T09:00:00Z","status":"future_status","elapsed_ms":0}"#;
    let ev_status = parse_run_event_line(unknown_status).expect("parse unknown status");
    assert_eq!(ev_status.status, Some(PhaseStatus::Other));

    // schema_version: 2 は reifu_bad_output
    let v2 = r#"{"schema_version":2,"type":"run_started","timestamp":"2026-11-28T09:00:00Z","elapsed_ms":0}"#;
    let err_v2 = parse_run_event_line(v2).expect_err("schema_version 2 must fail");
    assert_eq!(err_v2.code, ErrorCode::ReifuBadOutput);

    // 壊れた行・空行も reifu_bad_output
    assert_eq!(
        parse_run_event_line("{broken").unwrap_err().code,
        ErrorCode::ReifuBadOutput
    );
    assert_eq!(
        parse_run_event_line("   ").unwrap_err().code,
        ErrorCode::ReifuBadOutput
    );
    assert_eq!(
        parse_status_report("{broken").unwrap_err().code,
        ErrorCode::ReifuBadOutput
    );
}

#[test]
fn classifies_exit_codes_according_to_reifu_spec() {
    assert_eq!(
        classify_exit_code(ReifuCommandKind::Status, Some(0), "").unwrap(),
        ReifuExitOutcome::Success
    );
    assert_eq!(
        classify_exit_code(ReifuCommandKind::Sync, Some(2), "").unwrap(),
        ReifuExitOutcome::ResultNotice
    );
    assert_eq!(
        classify_exit_code(ReifuCommandKind::Run, Some(2), "").unwrap(),
        ReifuExitOutcome::ResultNotice
    );
    assert_eq!(
        classify_exit_code(ReifuCommandKind::LinkCheck, Some(3), "").unwrap(),
        ReifuExitOutcome::LinkIssues
    );

    // 想定外の終了コードは reifu_failed
    let err1 = classify_exit_code(ReifuCommandKind::Status, Some(1), "boom").unwrap_err();
    assert_eq!(err1.code, ErrorCode::ReifuFailed);
    assert!(err1.message.contains("boom"));

    assert_eq!(
        classify_exit_code(ReifuCommandKind::Status, Some(2), "")
            .unwrap_err()
            .code,
        ErrorCode::ReifuFailed
    );
    assert_eq!(
        classify_exit_code(ReifuCommandKind::LinkApply, Some(3), "")
            .unwrap_err()
            .code,
        ErrorCode::ReifuFailed
    );
    assert_eq!(
        classify_exit_code(ReifuCommandKind::Sync, None, "")
            .unwrap_err()
            .code,
        ErrorCode::ReifuFailed
    );
}

fn progress_event(kind: &str, fields: serde_json::Value) -> RunEvent {
    let mut json = serde_json::json!({
        "schema_version": 1,
        "type": kind,
        "timestamp": "2026-11-28T09:00:00Z",
        "elapsed_ms": 0,
    });
    json.as_object_mut()
        .unwrap()
        .extend(fields.as_object().unwrap().clone());
    parse_run_event_line(&json.to_string()).unwrap()
}

fn progress_state() -> serde_json::Value {
    serde_json::json!({
        "version": 1,
        "run_id": "example",
        "started_at": "",
        "updated_at": "",
        "implementer": "codex",
        "reviewer": "claude",
        "phases": [
            {"file":"01.md","name":"01","status":"completed"},
            {"file":"02.md","name":"02","status":"implemented"}
        ]
    })
}

#[test]
fn reduces_resumed_steps_heartbeat_and_completion() {
    use serde_json::json;

    let mut progress = RunProgress::default();
    progress.apply(&progress_event(
        "run_started",
        json!({"state": progress_state()}),
    ));
    assert_eq!(
        progress.phases,
        [
            ("01".into(), PhaseStatus::Completed),
            ("02".into(), PhaseStatus::Implemented)
        ]
    );
    progress.apply(&progress_event(
        "phase_started",
        json!({"phase":"02","phase_index":2,"phase_total":2}),
    ));
    progress.apply(&progress_event(
        "commit",
        json!({"phase":"02","step":"implement_commit"}),
    ));
    assert_eq!(progress.agent.as_deref(), Some("codex"));
    progress.apply(&progress_event(
        "step_completed",
        json!({"phase":"02","step":"review_commit","elapsed_ms":12}),
    ));
    assert_eq!(progress.step.as_deref(), Some("review_commit"));
    assert_eq!(progress.agent.as_deref(), Some("claude"));
    progress.apply(&progress_event(
        "heartbeat",
        json!({"elapsed_ms":4321,"timestamp":"2026-11-28T09:00:10Z"}),
    ));
    assert_eq!(progress.elapsed_ms, 4321);
    assert_eq!(
        progress.last_heartbeat.as_deref(),
        Some("2026-11-28T09:00:10Z")
    );
    progress.apply(&progress_event(
        "phase_completed",
        json!({"phase":"02","elapsed_ms":5000}),
    ));
    progress.apply(&progress_event("run_completed", json!({})));
    assert_eq!((progress.phase_index, progress.phase_total), (2, 2));
    assert_eq!(progress.phases[1].1, PhaseStatus::Completed);
    assert_eq!(progress.result, Some(RunResult::Completed));
    assert_eq!(progress.elapsed_ms, 5000);
}

#[test]
fn classifies_terminal_results_and_loads_plan() {
    use serde_json::json;
    for (status, message, expected) in [
        ("blocked", "BLOCKED_REPORT.md", RunResult::Blocked),
        ("failed", "step: context canceled", RunResult::Canceled),
        (
            "failed",
            "step: context deadline exceeded",
            RunResult::TimedOut,
        ),
        ("failed", "launch failed", RunResult::Failed),
    ] {
        let mut progress = RunProgress::default();
        progress.apply(&progress_event(
            "run_failed",
            json!({"status":status,"error":message}),
        ));
        assert_eq!(progress.result, Some(expected));
        assert_eq!(progress.error.as_deref(), Some(message));
    }
    let mut progress = RunProgress::default();
    progress.apply(&progress_event(
        "run_plan",
        json!({"plan":{
            "implementer": {"name":"codex"}, "state": progress_state()
        }}),
    ));
    assert_eq!(progress.result, Some(RunResult::Planned));
    assert_eq!(progress.phase_total, 2);
}

#[test]
fn keeps_only_last_500_log_lines_and_ignores_future_events() {
    use serde_json::json;
    let mut progress = RunProgress::default();
    for i in 0..251 {
        progress.apply(&progress_event(
            "log",
            json!({"text":format!("{i}a\r\n{i}b")}),
        ));
    }
    progress.apply(&progress_event(
        "future_event",
        json!({"text":"discard","phase":"unknown"}),
    ));
    assert_eq!(progress.logs.len(), 500);
    assert_eq!(progress.logs.front().map(String::as_str), Some("1a"));
    assert_eq!(progress.logs.back().map(String::as_str), Some("250b"));
    assert_eq!(progress.phase, None);

    progress.apply(&progress_event("log", json!({"text":"tail\r\n"})));
    assert_eq!(progress.logs.len(), 500);
    assert_eq!(progress.logs.back().map(String::as_str), Some("tail"));
    assert_eq!(progress.logs.front().map(String::as_str), Some("1b"));
}

#[test]
fn parses_pending_phases_with_legacy_status_compatibility() {
    for (field, expected) in [
        (
            r#""pending_phases":["05_x_clipboard"]"#,
            Some(vec!["05_x_clipboard".into()]),
        ),
        (r#""pending_phases":[]"#, Some(vec![])),
        ("", None),
    ] {
        let payload = format!(r#"{{"root":"C:/demo","runner":{{{field}}}}}"#);
        assert_eq!(
            parse_status_report(&payload).unwrap().runner.pending_phases,
            expected
        );
    }
}

#[test]
fn parses_020_and_legacy_agent_keys_for_run_started_run_plan_and_logs() {
    use shikiban_core::reifu::{parse_run_event_line, parse_run_state, RunEventType};

    // reifu 0.20 形式（agent キー）
    let started_020 = r#"{
        "schema_version": 1,
        "type": "run_started",
        "timestamp": "2026-12-29T10:00:00Z",
        "run_id": "run-020",
        "unknown_top_field": true,
        "state": {
            "version": 1,
            "run_id": "run-020",
            "started_at": "2026-12-29T10:00:00Z",
            "updated_at": "2026-12-29T10:00:00Z",
            "agent": "claude",
            "reviewer": "codex",
            "extra_state_field": 123,
            "phases": [
                { "file": "prompts/phases/01_init.md", "name": "01_init", "status": "completed", "agent": "claude" }
            ]
        }
    }"#;
    let ev = parse_run_event_line(started_020).unwrap();
    assert_eq!(ev.event_type, RunEventType::RunStarted);
    let st = ev.state.as_ref().unwrap();
    assert_eq!(st.agent, "claude");
    assert_eq!(st.phases[0].agent.as_deref(), Some("claude"));
    let mut progress = RunProgress::default();
    progress.apply(&ev);
    let progress_json = serde_json::to_value(&progress).unwrap();
    assert_eq!(progress_json["implementer"], "claude");

    let plan_020 = r#"{
        "schema_version": 1,
        "type": "run_plan",
        "timestamp": "2026-12-29T10:00:00Z",
        "plan": {
            "agent": { "name": "codex", "argv": ["codex"], "is_custom": false },
            "state": {
                "version": 1,
                "run_id": "plan-020",
                "started_at": "",
                "updated_at": "",
                "agent": "codex",
                "phases": []
            }
        }
    }"#;
    let plan_ev = parse_run_event_line(plan_020).unwrap();
    assert_eq!(plan_ev.plan.as_ref().unwrap().agent.name, "codex");
    assert_eq!(plan_ev.plan.as_ref().unwrap().state.agent, "codex");

    let logs_020 = r#"{
        "version": 1,
        "run_id": "logs-020",
        "started_at": "",
        "updated_at": "",
        "agent": "agy",
        "reviewer": "claude",
        "phases": [
            { "file": "prompts/phases/01.md", "name": "01", "status": "failed", "agent": "agy" }
        ]
    }"#;
    let state_020 = parse_run_state(logs_020).unwrap();
    assert_eq!(state_020.agent, "agy");
    assert_eq!(state_020.phases[0].agent.as_deref(), Some("agy"));

    // 旧形式（implementer / implement_agent キー）
    let started_legacy = r#"{
        "schema_version": 1,
        "type": "run_started",
        "timestamp": "2026-11-28T10:00:00Z",
        "state": {
            "version": 1,
            "run_id": "run-old",
            "started_at": "",
            "updated_at": "",
            "implementer": "codex",
            "phases": [
                { "file": "prompts/phases/01.md", "name": "01", "status": "completed", "implement_agent": "codex" }
            ]
        }
    }"#;
    let legacy_ev = parse_run_event_line(started_legacy).unwrap();
    assert_eq!(legacy_ev.state.as_ref().unwrap().agent, "codex");
    assert_eq!(
        legacy_ev.state.as_ref().unwrap().phases[0].agent.as_deref(),
        Some("codex")
    );

    let plan_legacy = r#"{
        "schema_version": 1,
        "type": "run_plan",
        "timestamp": "2026-11-28T10:00:00Z",
        "plan": {
            "implementer": { "name": "claude", "argv": ["claude"], "is_custom": false },
            "state": {
                "version": 1,
                "run_id": "plan-old",
                "started_at": "",
                "updated_at": "",
                "implementer": "claude",
                "phases": []
            }
        }
    }"#;
    let legacy_plan_ev = parse_run_event_line(plan_legacy).unwrap();
    assert_eq!(legacy_plan_ev.plan.as_ref().unwrap().agent.name, "claude");
    assert_eq!(legacy_plan_ev.plan.as_ref().unwrap().state.agent, "claude");

    let logs_legacy = r#"{
        "version": 1,
        "run_id": "logs-old",
        "started_at": "",
        "updated_at": "",
        "implementer": "claude",
        "phases": [
            { "file": "prompts/phases/01.md", "name": "01", "status": "blocked", "implement_agent": "claude" }
        ]
    }"#;
    let state_legacy = parse_run_state(logs_legacy).unwrap();
    assert_eq!(state_legacy.agent, "claude");
    assert_eq!(state_legacy.phases[0].agent.as_deref(), Some("claude"));
}

#[test]
fn handles_run_failed_before_run_started_and_unknown_events() {
    use serde_json::json;
    use shikiban_core::reifu::RunResult;

    let mut progress = RunProgress::default();
    progress.apply(&progress_event(
        "totally_new_event",
        json!({"unknown": {"nested": 1}}),
    ));
    assert_eq!(progress.result, None);
    progress.apply(&progress_event(
        "run_failed",
        json!({"error": "failed before start", "extra": true}),
    ));
    assert_eq!(progress.result, Some(RunResult::Failed));
    assert_eq!(progress.error.as_deref(), Some("failed before start"));
}

#[test]
fn checks_network_prompt_for_all_supported_presets() {
    use shikiban_core::reifu::{network_prompt_needed, SandboxStatus};

    let minimal = r#"{"root":"C:/p","env":"windows","state_missing":false,"has_issues":false,"links":[],"skills":[],"targets":{},"runner":{}}"#;
    let mut status = parse_status_report(minimal).unwrap();
    status.sandbox = Some(SandboxStatus {
        network_access: false,
    });
    for preset in [
        "go-cli",
        "go-library",
        "go-wails",
        "kotlin-android",
        "python-uv",
        "rust-cli",
        "rust-rune",
        "rust-tauri",
        "ts-web",
        "ts-electron",
    ] {
        assert!(
            network_prompt_needed(Some(preset), &status),
            "expected network prompt for {preset}"
        );
    }
    assert!(!network_prompt_needed(Some("minimal"), &status));
    assert!(!network_prompt_needed(Some("custom-unknown"), &status));
    assert!(!network_prompt_needed(None, &status));
}

#[test]
fn builds_timeout_run_args_and_rejects_other_minutes() {
    let mut options = RunOptions {
        implementer: "codex".into(),
        reviewer: None,
        no_review: false,
        resume: true,
        allow_dirty: true,
        notify: false,
        timeout_minutes: Some(90),
        phase: None,
    };
    let args = args_run(SAMPLE_DIR, &options).unwrap();
    assert_eq!(
        args[args.len() - 4..],
        ["--timeout", "90m", "--stream-json", "--cancel-on-stdin-eof"]
    );
    for minutes in [0, 30, 45, 121, 1440] {
        options.timeout_minutes = Some(minutes);
        assert_eq!(
            args_run(SAMPLE_DIR, &options).unwrap_err().code,
            ErrorCode::UnsafeArgument,
            "minutes={minutes}"
        );
    }
}

#[test]
fn gate_steps_show_the_command_and_attempt_without_an_agent() {
    use serde_json::json;

    let mut progress = RunProgress::default();
    progress.apply(&progress_event(
        "run_started",
        json!({"state": progress_state()}),
    ));
    progress.apply(&progress_event(
        "step_started",
        json!({"phase":"02","step":"implement_gate","gate_command":"npm run test:e2e","attempt":2}),
    ));
    assert_eq!(progress.step.as_deref(), Some("implement_gate"));
    assert_eq!(progress.agent, None);
    assert_eq!(progress.gate_command.as_deref(), Some("npm run test:e2e"));
    assert_eq!(progress.gate_attempt, Some(2));
    progress.apply(&progress_event(
        "step_started",
        json!({"phase":"02","step":"implement_gate_fix"}),
    ));
    assert_eq!(progress.agent.as_deref(), Some("codex"));
    assert_eq!(progress.gate_command, None);
    progress.apply(&progress_event(
        "step_started",
        json!({"phase":"02","step":"review_gate","gate_command":"npm run test:e2e","attempt":1}),
    ));
    assert_eq!(progress.agent, None);
    assert_eq!(progress.gate_attempt, Some(1));
}

#[test]
fn parses_gate_status() {
    let minimal = r#"{"root":"C:/p","env":"windows","state_missing":false,"has_issues":true,"links":[],"skills":[],"targets":{},"runner":{}}"#;
    let mut json: serde_json::Value = serde_json::from_str(minimal).unwrap();
    assert_eq!(parse_status_report(&json.to_string()).unwrap().gate, None);
    json["gate"] = serde_json::json!({
        "gate": {"gate_steps": [["npm","run","test:e2e"],["npm","test"]], "gate_retries": 9, "gate_timeout": "15m0s"},
        "is_approved": false
    });
    let gate = parse_status_report(&json.to_string())
        .unwrap()
        .gate
        .unwrap();
    assert!(!gate.is_approved);
    assert_eq!(gate.gate.gate_retries, 9);
    assert_eq!(gate.gate.commands(), "npm run test:e2e、npm test");
}

#[test]
fn parses_agent_trust_and_the_trust_report() {
    use shikiban_core::reifu::{AgentTrust, TrustReport};
    let minimal = r#"{"root":"C:/p","env":"windows","state_missing":false,"has_issues":true,"links":[],"skills":[],"targets":{},"runner":{}}"#;
    let mut json: serde_json::Value = serde_json::from_str(minimal).unwrap();
    assert_eq!(parse_status_report(&json.to_string()).unwrap().trust, None);
    json["trust"] = serde_json::json!({
        "claude": "trusted", "codex": "untrusted", "gemini": "not_required", "agy": "unknown", "other": "later_value"
    });
    let trust = parse_status_report(&json.to_string())
        .unwrap()
        .trust
        .unwrap();
    assert_eq!(trust["claude"], AgentTrust::Trusted);
    assert_eq!(trust["codex"], AgentTrust::Untrusted);
    assert_eq!(trust["gemini"], AgentTrust::NotRequired);
    assert_eq!(trust["agy"], AgentTrust::Unknown);
    assert_eq!(
        trust["other"],
        AgentTrust::Unknown,
        "unknown values are unknown"
    );

    let report: TrustReport = serde_json::from_str(
        r#"{"agents":[{"agent":"claude","trust":"unknown","changed":false,"config_path":"C:/u/.claude.json","error":"Claude Code を閉じてからやり直してください"},{"agent":"codex","trust":"trusted","changed":true,"config_path":"C:/u/.codex/config.toml","backup_path":"C:/u/.codex/config.toml.reifu-backup"}]}"#,
    )
    .unwrap();
    assert_eq!(report.agents.len(), 2);
    assert!(report.agents[0].error.is_some());
    assert!(report.agents[1].changed);
    assert_eq!(
        classify_exit_code(ReifuCommandKind::Trust, Some(1), "").unwrap(),
        ReifuExitOutcome::ResultNotice
    );
    assert!(classify_exit_code(ReifuCommandKind::Status, Some(1), "").is_err());
}

#[test]
fn reads_a_run_without_review_from_the_state() {
    use serde_json::json;
    let mut progress = RunProgress::default();
    progress.apply(&progress_event(
        "run_started",
        json!({"state": progress_state()}),
    ));
    assert!(!progress.no_review);
    let mut state = progress_state();
    state["no_review"] = json!(true);
    progress.apply(&progress_event("run_started", json!({"state": state})));
    assert!(progress.no_review);
    let shown = serde_json::to_value(&progress).unwrap();
    assert_eq!(
        (
            &shown["implementer"],
            &shown["reviewer"],
            &shown["no_review"]
        ),
        (&json!("codex"), &json!("claude"), &json!(true))
    );
}

#[test]
fn inserts_a_log_heading_when_the_phase_step_or_agent_changes() {
    use serde_json::json;
    let mut progress = RunProgress::default();
    let step = |phase: &str, step: &str, agent: &str| json!({"phase": phase, "step": step, "agent": agent});
    // 出力がまだなくても、ステップの始まりで見出しが出る。
    progress.apply(&progress_event(
        "step_started",
        step("04_alerts", "implement", "claude"),
    ));
    let mut log = step("04_alerts", "implement", "claude");
    log["text"] = json!("line 1\nline 2\n");
    progress.apply(&progress_event("log", log.clone()));
    progress.apply(&progress_event("log", log));
    progress.apply(&progress_event(
        "step_started",
        step("04_alerts", "review", "codex"),
    ));
    progress.apply(&progress_event(
        "step_started",
        json!({"phase": "04_alerts", "step": "review_gate"}),
    ));
    progress.apply(&progress_event("log", json!({"text": "no source"})));
    assert_eq!(
        progress.logs.iter().map(String::as_str).collect::<Vec<_>>(),
        [
            "── 04_alerts / implement / claude ──",
            "line 1",
            "line 2",
            "line 1",
            "line 2",
            "── 04_alerts / review / codex ──",
            "── 04_alerts / review_gate ──",
            "no source",
        ]
    );
}

#[test]
fn builds_ps_and_phase_list_args_and_rejects_invalid_paths() {
    use shikiban_core::reifu::{args_phase_list, args_ps};

    assert_eq!(args_ps(), vec!["ps", "--json"]);
    assert_eq!(
        args_phase_list(SAMPLE_DIR).unwrap(),
        vec!["phase", "list", SAMPLE_DIR, "--json"]
    );
    assert_eq!(
        args_phase_list("relative/path").unwrap_err().code,
        ErrorCode::PathInvalid
    );
    assert_eq!(
        args_phase_list(r"\\server\share\proj").unwrap_err().code,
        ErrorCode::PathInvalid
    );
}

#[test]
fn parses_ps_report_and_phase_list_including_null_and_unknown_status() {
    use shikiban_core::reifu::{parse_phase_list, parse_ps_report, PhaseLedgerStatus};

    let ps = parse_ps_report(
        r#"{"processes":[{"schema_version":1,"id":"abc","pid":1234,"command":"run","dir":"C:\\work\\app","options":["--agent=agy","--no-review"],"progress":"2/5 02_cache (implement)","started_at":"2026-12-29T11:00:00Z","canceling":false,"elapsed_ms":42000}]}"#,
    )
    .unwrap();
    assert_eq!(ps.processes.len(), 1);
    assert_eq!(ps.processes[0].command, "run");
    assert_eq!(ps.processes[0].dir, r"C:\work\app");
    assert_eq!(ps.processes[0].options, vec!["--agent=agy", "--no-review"]);
    assert_eq!(ps.processes[0].progress, "2/5 02_cache (implement)");
    assert_eq!(ps.processes[0].elapsed_ms, 42000);

    let ps_null = parse_ps_report(r#"{"processes":null}"#).unwrap();
    assert!(ps_null.processes.is_empty());

    let list = parse_phase_list(
        r#"{"root":"C:\\work\\app","phases":[{"name":"01_init","status":"completed"},{"name":"02_cache","status":"pending"},{"name":"03_future","status":"archived"}]}"#,
    )
    .unwrap();
    assert_eq!(list.phases.len(), 3);
    assert_eq!(list.phases[0].status, PhaseLedgerStatus::Completed);
    assert_eq!(list.phases[1].status, PhaseLedgerStatus::Pending);
    assert_eq!(list.phases[2].status, PhaseLedgerStatus::Other);

    let list_null = parse_phase_list(r#"{"root":"C:\\work\\app","phases":null}"#).unwrap();
    assert!(list_null.phases.is_empty());
}

#[test]
fn decomposes_ps_progress_for_normal_gate_waiting_and_unknown_shapes() {
    use shikiban_core::reifu::{parse_ps_progress, ParsedPsProgress};

    assert_eq!(
        parse_ps_progress("2/5 02_cache (implement)"),
        ParsedPsProgress {
            phase: Some("02_cache".into()),
            phase_index: Some(2),
            phase_total: Some(5),
            step: Some("implement".into()),
        }
    );
    assert_eq!(
        parse_ps_progress("2/5 02_cache (implement_gate)"),
        ParsedPsProgress {
            phase: Some("02_cache".into()),
            phase_index: Some(2),
            phase_total: Some(5),
            step: Some("implement_gate".into()),
        }
    );
    assert_eq!(
        parse_ps_progress("2/5 02_cache (review_gate)"),
        ParsedPsProgress {
            phase: Some("02_cache".into()),
            phase_index: Some(2),
            phase_total: Some(5),
            step: Some("review_gate".into()),
        }
    );
    assert_eq!(
        parse_ps_progress("waiting_input"),
        ParsedPsProgress {
            phase: None,
            phase_index: None,
            phase_total: None,
            step: Some("waiting_input".into()),
        }
    );
    assert_eq!(
        parse_ps_progress("1/2 01_spec (waiting_input)"),
        ParsedPsProgress {
            phase: Some("01_spec".into()),
            phase_index: Some(1),
            phase_total: Some(2),
            step: Some("waiting_input".into()),
        }
    );
    for unknown in [
        "",
        "   ",
        "preparing workspace",
        "0/5 p (step)",
        "2/0 p (step)",
        "1/2",
    ] {
        assert_eq!(
            parse_ps_progress(unknown),
            ParsedPsProgress::default(),
            "{unknown:?}"
        );
    }
}

#[test]
fn resolves_ps_agent_for_run_gate_logs_missing_and_non_run_commands() {
    use shikiban_core::reifu::{
        parse_ps_progress, resolve_ps_agent, PhaseRunRecord, PsProcess, RunState,
    };

    let make_proc = |command: &str, options: &[&str], progress: &str| PsProcess {
        id: "id".into(),
        pid: 1,
        command: command.into(),
        dir: SAMPLE_DIR.into(),
        options: options.iter().map(|s| (*s).to_string()).collect(),
        progress: progress.into(),
        started_at: String::new(),
        elapsed_ms: 0,
        canceling: false,
    };
    let make_state = |agent: &str, reviewer: &str, phases: Vec<PhaseRunRecord>| RunState {
        version: 1,
        run_id: "r1".into(),
        started_at: String::new(),
        updated_at: String::new(),
        agent: agent.into(),
        reviewer: reviewer.into(),
        no_review: reviewer.is_empty(),
        no_commit: false,
        notify: None,
        run_dir: String::new(),
        phases,
    };
    let make_phase = |name: &str, status: PhaseStatus, agent: Option<&str>| PhaseRunRecord {
        file: format!("prompts/phases/{name}.md"),
        name: name.into(),
        status,
        agent: agent.map(str::to_owned),
        base_commit: None,
        review_base: None,
        commit_base: None,
        implement_commit: None,
        review_commit: None,
        implement_log: String::new(),
        review_report: String::new(),
        commands_log: None,
        denied_commands: vec![],
        duration_ms: 0,
        implement_diff: None,
        resume_step: None,
        error: None,
        failure_kind: None,
        limit_agent: None,
        limit_until: None,
        gate_attempts: 0,
        gate_command: None,
        timeout: None,
    };

    // run + logs implementing: phase agent wins over run agent
    let proc_impl = make_proc("run", &["--agent=agy"], "2/5 02_cache (implement)");
    let state_phase_agent = make_state(
        "codex",
        "claude",
        vec![make_phase(
            "02_cache",
            PhaseStatus::Implementing,
            Some("agy"),
        )],
    );
    assert_eq!(
        resolve_ps_agent(
            &proc_impl,
            &parse_ps_progress(&proc_impl.progress),
            Some(&state_phase_agent)
        )
        .as_deref(),
        Some("agy")
    );

    // run + logs implementing: falls back to run agent when phase agent is None
    let state_run_agent = make_state(
        "codex",
        "claude",
        vec![make_phase("02_cache", PhaseStatus::Implementing, None)],
    );
    assert_eq!(
        resolve_ps_agent(
            &proc_impl,
            &parse_ps_progress(&proc_impl.progress),
            Some(&state_run_agent)
        )
        .as_deref(),
        Some("codex")
    );

    // run + logs reviewing -> reviewer
    let proc_rev = make_proc(
        "run",
        &["--agent=codex", "--reviewer=claude"],
        "2/5 02_cache (review)",
    );
    let state_rev = make_state(
        "codex",
        "claude",
        vec![make_phase(
            "02_cache",
            PhaseStatus::Reviewing,
            Some("codex"),
        )],
    );
    assert_eq!(
        resolve_ps_agent(
            &proc_rev,
            &parse_ps_progress(&proc_rev.progress),
            Some(&state_rev)
        )
        .as_deref(),
        Some("claude")
    );

    // run + *_gate -> always None even if logs say implementing/reviewing
    for gate_progress in [
        "2/5 02_cache (implement_gate)",
        "2/5 02_cache (review_gate)",
    ] {
        let proc_gate = make_proc(
            "run",
            &["--agent=codex", "--reviewer=claude"],
            gate_progress,
        );
        assert_eq!(
            resolve_ps_agent(
                &proc_gate,
                &parse_ps_progress(&proc_gate.progress),
                Some(&state_rev)
            ),
            None
        );
    }

    // run + logs missing -> fallback to options
    assert_eq!(
        resolve_ps_agent(&proc_impl, &parse_ps_progress(&proc_impl.progress), None).as_deref(),
        Some("agy")
    );
    assert_eq!(
        resolve_ps_agent(&proc_rev, &parse_ps_progress(&proc_rev.progress), None).as_deref(),
        Some("claude")
    );
    let proc_no_opts = make_proc("run", &[], "2/5 02_cache (implement)");
    assert_eq!(
        resolve_ps_agent(
            &proc_no_opts,
            &parse_ps_progress(&proc_no_opts.progress),
            None
        ),
        None
    );

    // non-run commands -> --agent= from options, or None
    for cmd in ["feature", "spec review", "lessons extract"] {
        let with_agent = make_proc(cmd, &["--agent=claude"], "waiting_input");
        assert_eq!(
            resolve_ps_agent(&with_agent, &parse_ps_progress(&with_agent.progress), None)
                .as_deref(),
            Some("claude")
        );
        let without_agent = make_proc(cmd, &[], "");
        assert_eq!(
            resolve_ps_agent(
                &without_agent,
                &parse_ps_progress(&without_agent.progress),
                None
            ),
            None
        );
    }
}

#[test]
fn builds_and_parses_worktree_add_args_and_report() {
    assert_eq!(
        args_worktree_add("main", "feat-1").unwrap(),
        vec!["worktree", "add", "--json", "--from", "main", "feat-1"]
    );
    assert_eq!(
        args_worktree_add("-bad", "feat-1").unwrap_err().code,
        ErrorCode::UnsafeArgument
    );
    assert_eq!(
        args_worktree_add("main", "main").unwrap_err().code,
        ErrorCode::NameInvalid
    );
    assert_eq!(
        args_worktree_add("main", "-feat").unwrap_err().code,
        ErrorCode::NameInvalid
    );

    let ok = parse_worktree_add_report(
        r#"{"path":"C:\\hub\\feat-1","branch":"feat-1","linked":true,"synced":true}"#,
    )
    .unwrap();
    assert_eq!(ok.path, r"C:\hub\feat-1");
    assert_eq!(ok.branch.as_deref(), Some("feat-1"));
    assert!(ok.linked);
    assert!(ok.synced);

    let unlinked =
        parse_worktree_add_report(r#"{"path":"C:\\hub\\feat-2","linked":false,"synced":false}"#)
            .unwrap();
    assert_eq!(unlinked.path, r"C:\hub\feat-2");
    assert_eq!(unlinked.branch, None);
    assert!(!unlinked.linked);
    assert!(!unlinked.synced);

    assert_eq!(
        parse_worktree_add_report("{not json").unwrap_err().code,
        ErrorCode::ReifuBadOutput
    );
}

#[test]
fn builds_and_parses_worktree_remove_args_without_force() {
    let dry = args_worktree_remove("feat-1", true).unwrap();
    assert_eq!(
        dry,
        vec![
            "worktree",
            "remove",
            "--json",
            "--delete-branch",
            "--dry-run",
            "feat-1"
        ]
    );
    assert!(!dry.iter().any(|a| a == "--force" || a == "-force"));

    let real = args_worktree_remove("feat-1", false).unwrap();
    assert_eq!(
        real,
        vec!["worktree", "remove", "--json", "--delete-branch", "feat-1"]
    );
    assert!(!real.iter().any(|a| a == "--force" || a == "-force"));

    for bad in ["", "-feat", "--force", "..", ".", "a/b", r"a\b", "a\nb"] {
        assert_eq!(
            args_worktree_remove(bad, true).unwrap_err().code,
            ErrorCode::UnsafeArgument,
            "bad={bad:?}"
        );
    }

    let report = parse_worktree_remove_report(
        r#"{"path":"C:\\hub\\feat-1","branch":"feat-1","dry_run":true,"branch_deleted":false}"#,
    )
    .unwrap();
    assert_eq!(report.path, r"C:\hub\feat-1");
    assert_eq!(report.branch.as_deref(), Some("feat-1"));
    assert!(report.dry_run);
    assert!(!report.branch_deleted);
}
