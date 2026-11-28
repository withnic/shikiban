//! `console` / `detached_gui` 起動と `exec::run_command` の実プロセス結合テスト。
//!
//! テストバイナリ自身をヘルパーとして起動するため `harness = false` とし、
//! 先頭引数に応じた即終了モードを提供する（画面にコンソールウィンドウを残さない）。

use std::env;
use std::fs;
use std::io::Write;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use shikiban_core::config::{AgentDef, EditorDef, LauncherKind, Prompts};
use shikiban_core::launch::{plan_agent, plan_editor, Launcher, PromptKind};
use shikiban_infra::exec::{run_command, stderr_tail, ExecError, ExecRequest, STDERR_TAIL_LINES};
use shikiban_infra::launch::OsLauncher;
use tempfile::tempdir;

fn main() {
    let args: Vec<String> = env::args().collect();
    if let Some(mode) = args.get(1).map(String::as_str) {
        match mode {
            "__shikiban_probe__" => {
                run_probe_mode(&args[2..]);
                return;
            }
            "__shikiban_sleep__" => {
                thread::sleep(Duration::from_secs(10));
                return;
            }
            "__shikiban_spam__" => {
                run_spam_mode();
                return;
            }
            _ => {}
        }
    }

    test_console_launch_exe_passes_cwd_and_args();
    test_console_launch_cmd_with_spaces_and_default_prompt();
    test_detached_gui_editor_launch_passes_project_path();
    test_exec_timeout_kills_child_and_returns_timeout_error();
    test_exec_large_stderr_and_stdout_do_not_deadlock_and_tail_20();
}

/// 自身の cwd と受け取った引数を一時ファイルに JSON で書いて即終了する。
fn run_probe_mode(rest: &[String]) {
    let out_file = rest.first().expect("probe requires output file path");
    let cwd = env::current_dir()
        .expect("current_dir")
        .to_string_lossy()
        .into_owned();
    let payload = serde_json::json!({
        "cwd": cwd,
        "args": &rest[1..],
    });
    let tmp = format!("{out_file}.tmp");
    fs::write(&tmp, payload.to_string()).expect("write probe tmp");
    fs::rename(&tmp, out_file).expect("rename probe output");
}

/// stdout と stderr に大量の出力（各パイプバッファ 64KB を大きく超える量）を交互に書く。
fn run_spam_mode() {
    let mut stdout = std::io::stdout().lock();
    let mut stderr = std::io::stderr().lock();
    let pad = "x".repeat(256);
    for i in 1..=1000 {
        let _ = writeln!(stdout, "out-{i:04}-{pad}");
        let _ = writeln!(stderr, "err-{i:04}-{pad}");
    }
    let _ = stdout.flush();
    let _ = stderr.flush();
}

fn wait_for_file(path: &Path, timeout: Duration) -> String {
    let start = Instant::now();
    while start.elapsed() < timeout {
        if path.exists() {
            if let Ok(content) = fs::read_to_string(path) {
                if !content.is_empty() {
                    return content;
                }
            }
        }
        thread::sleep(Duration::from_millis(20));
    }
    panic!(
        "timed out waiting for probe output file: {}",
        path.display()
    );
}

fn canonical_str(path: &Path) -> String {
    dunce::canonicalize(path)
        .expect("canonicalize")
        .to_string_lossy()
        .into_owned()
}

fn test_console_launch_exe_passes_cwd_and_args() {
    let self_exe = canonical_str(&env::current_exe().expect("current_exe"));
    let project_dir = tempdir().expect("project");
    let sub_dir = project_dir.path().join("sub folder");
    fs::create_dir(&sub_dir).unwrap();

    let out_dir = tempdir().expect("out");
    let out_file = out_dir.path().join("exe_probe.json");

    let root_str = canonical_str(project_dir.path());
    let sub_str = canonical_str(&sub_dir);
    let out_str = out_file.to_string_lossy().into_owned();

    let agent = AgentDef {
        id: "probe".to_string(),
        name: "Probe".to_string(),
        command: vec![
            "probe".to_string(),
            "__shikiban_probe__".to_string(),
            out_str,
            "arg with spaces".to_string(),
            "a&b;c".to_string(),
        ],
        prompt_args: vec!["-i".to_string(), "{prompt}".to_string()],
        enabled: true,
    };

    let prompts = Prompts::default();
    let plan = plan_agent(
        &agent,
        Some(PromptKind::Phase0),
        &prompts,
        &self_exe,
        &root_str,
        &sub_str,
        LauncherKind::Console,
        false,
    )
    .expect("plan_agent for exe");

    OsLauncher.launch(&plan).expect("launch console exe");

    let text = wait_for_file(&out_file, Duration::from_secs(10));
    let val: serde_json::Value = serde_json::from_str(&text).expect("parse probe json");

    let actual_cwd = canonical_str(Path::new(val["cwd"].as_str().unwrap()));
    assert_eq!(actual_cwd.to_lowercase(), sub_str.to_lowercase());
    assert_eq!(
        val["args"],
        serde_json::json!(["arg with spaces", "a&b;c", "-i", prompts.phase0])
    );
}

fn test_console_launch_cmd_with_spaces_and_default_prompt() {
    let self_exe = canonical_str(&env::current_exe().expect("current_exe"));
    let bin_root = tempdir().expect("bin root");
    let bin_dir = bin_root.path().join("bin with spaces");
    fs::create_dir(&bin_dir).unwrap();

    let project_dir = tempdir().expect("project");
    let work_dir = project_dir.path().join("dir with spaces");
    fs::create_dir(&work_dir).unwrap();

    let out_dir = tempdir().expect("out");
    let out_file = out_dir.path().join("cmd_probe.json");

    // 空白を含むパスに置いた .cmd ラッパーが自身の引数と cwd をテストバイナリへ引き継ぐ
    let cmd_path = bin_dir.join("agent wrapper.cmd");
    let cmd_body = format!(
        "@echo off\r\n\"{self_exe}\" __shikiban_probe__ \"{}\" %*\r\n",
        out_file.display()
    );
    fs::write(&cmd_path, cmd_body).unwrap();

    let root_str = canonical_str(project_dir.path());
    let work_str = canonical_str(&work_dir);
    let cmd_str = canonical_str(&cmd_path);

    let agent = AgentDef {
        id: "cmd-agent".to_string(),
        name: "Cmd Agent".to_string(),
        command: vec![
            "agent".to_string(),
            "--model=sonnet".to_string(),
            "a,b".to_string(),
        ],
        prompt_args: vec!["-i".to_string(), "{prompt}".to_string()],
        enabled: true,
    };

    let prompts = Prompts::default();
    let plan = plan_agent(
        &agent,
        Some(PromptKind::AddFeature),
        &prompts,
        &cmd_str,
        &root_str,
        &work_str,
        LauncherKind::Console,
        false,
    )
    .expect("plan_agent for .cmd with spaces");

    OsLauncher.launch(&plan).expect("launch console .cmd");

    let text = wait_for_file(&out_file, Duration::from_secs(10));
    let val: serde_json::Value = serde_json::from_str(&text).expect("parse cmd probe json");

    let actual_cwd = canonical_str(Path::new(val["cwd"].as_str().unwrap()));
    assert_eq!(actual_cwd.to_lowercase(), work_str.to_lowercase());
    assert_eq!(
        val["args"],
        serde_json::json!(["--model=sonnet", "a,b", "-i", prompts.add_feature])
    );
}

fn test_detached_gui_editor_launch_passes_project_path() {
    let self_exe = canonical_str(&env::current_exe().expect("current_exe"));
    let project_dir = tempdir().expect("project");
    let out_dir = tempdir().expect("out");
    let out_file = out_dir.path().join("editor_probe.json");

    let root_str = canonical_str(project_dir.path());
    let out_str = out_file.to_string_lossy().into_owned();

    let editor = EditorDef {
        id: "probe-editor".to_string(),
        name: "Probe Editor".to_string(),
        command: vec![
            "editor".to_string(),
            "__shikiban_probe__".to_string(),
            out_str,
            "--reuse".to_string(),
        ],
        enabled: true,
    };

    let plan = plan_editor(&editor, &self_exe, &root_str).expect("plan_editor");
    OsLauncher.launch(&plan).expect("launch editor");

    let text = wait_for_file(&out_file, Duration::from_secs(10));
    let val: serde_json::Value = serde_json::from_str(&text).expect("parse editor probe json");
    assert_eq!(val["args"], serde_json::json!(["--reuse", root_str]));
}

fn test_exec_timeout_kills_child_and_returns_timeout_error() {
    let self_exe = canonical_str(&env::current_exe().expect("current_exe"));
    let req = ExecRequest {
        program: self_exe,
        args: vec!["__shikiban_sleep__".to_string()],
        cwd: None,
        env: vec![],
        timeout: Duration::from_millis(250),
    };

    let start = Instant::now();
    let err = run_command(&req).expect_err("sleeping process must time out");
    let elapsed = start.elapsed();

    assert!(
        matches!(err, ExecError::Timeout { .. }),
        "expected Timeout, got {err:?}"
    );
    assert!(
        elapsed < Duration::from_secs(5),
        "timeout took too long: {elapsed:?}"
    );
}

fn test_exec_large_stderr_and_stdout_do_not_deadlock_and_tail_20() {
    let self_exe = canonical_str(&env::current_exe().expect("current_exe"));
    let req = ExecRequest {
        program: self_exe,
        args: vec!["__shikiban_spam__".to_string()],
        cwd: None,
        env: vec![],
        timeout: Duration::from_secs(10),
    };

    let output = run_command(&req).expect("large output should complete without deadlock");
    assert_eq!(output.exit_code, Some(0));
    assert_eq!(output.stdout.lines().count(), 1000);
    assert_eq!(output.stderr.lines().count(), 1000);

    let tail = stderr_tail(&output.stderr, STDERR_TAIL_LINES);
    let tail_lines: Vec<&str> = tail.lines().collect();
    assert_eq!(tail_lines.len(), 20);
    assert!(tail_lines[0].starts_with("err-0981-"));
    assert!(tail_lines[19].starts_with("err-1000-"));
}
