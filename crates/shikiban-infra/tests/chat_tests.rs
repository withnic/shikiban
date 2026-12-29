use std::fs;
use std::time::Duration;

use shikiban_infra::chat::{ChatProcess, ChatProcessOutcome, ChatProcessRequest};
use tempfile::tempdir;

#[cfg(windows)]
#[test]
fn cmd_wrapper_writes_and_closes_stdin_and_passes_args() {
    let tmp = tempdir().unwrap();
    let script = tmp.path().join("echo_stdin.cmd");
    // Print first two args and echo stdin until EOF (`findstr "^"` exits once stdin closes).
    fs::write(
        &script,
        "@echo off\r\necho ARG1=%~1\r\necho ARG2=%~2\r\nfindstr \"^\"\r\n",
    )
    .unwrap();

    let req = ChatProcessRequest {
        program: script.to_string_lossy().into_owned(),
        args: vec!["--tools".to_owned(), "Read,Glob,Grep".to_owned()],
        cwd: tmp.path().to_string_lossy().into_owned(),
        stdin: "line-one\nline-two\n".to_owned(),
        env: Vec::new(),
        timeout: Duration::from_secs(10),
    };

    let proc = ChatProcess::spawn(&req).expect("spawn cmd chat process");
    let mut lines = Vec::new();
    let outcome = proc.wait(|line| lines.push(line.to_owned())).unwrap();

    assert!(matches!(
        outcome,
        ChatProcessOutcome::Exited {
            exit_code: Some(0),
            ..
        }
    ));
    assert!(
        lines.contains(&"ARG1=--tools".to_owned()),
        "lines: {lines:?}"
    );
    assert!(
        lines.contains(&"ARG2=Read,Glob,Grep".to_owned()),
        "lines: {lines:?}"
    );
    assert!(lines.contains(&"line-one".to_owned()), "lines: {lines:?}");
    assert!(lines.contains(&"line-two".to_owned()), "lines: {lines:?}");
}

#[cfg(windows)]
#[test]
fn nonzero_exit_reports_code_and_last_20_stderr_lines() {
    let tmp = tempdir().unwrap();
    let script = tmp.path().join("fail_stderr.cmd");
    let mut body = String::from("@echo off\r\n");
    for i in 1..=25 {
        body.push_str(&format!("echo err-line-{i} 1>&2\r\n"));
    }
    body.push_str("exit /b 7\r\n");
    fs::write(&script, body).unwrap();

    let req = ChatProcessRequest {
        program: script.to_string_lossy().into_owned(),
        args: Vec::new(),
        cwd: tmp.path().to_string_lossy().into_owned(),
        stdin: String::new(),
        env: Vec::new(),
        timeout: Duration::from_secs(10),
    };

    let proc = ChatProcess::spawn(&req).expect("spawn fail script");
    let outcome = proc.wait(|_| {}).unwrap();

    match outcome {
        ChatProcessOutcome::Exited {
            exit_code,
            stderr_tail,
        } => {
            assert_eq!(exit_code, Some(7));
            let lines: Vec<&str> = stderr_tail.lines().collect();
            assert_eq!(lines.len(), 20, "stderr tail: {stderr_tail}");
            assert_eq!(lines[0].trim(), "err-line-6");
            assert_eq!(lines[19].trim(), "err-line-25");
        }
        other => panic!("expected Exited, got {other:?}"),
    }
}

#[cfg(windows)]
#[test]
fn cancel_terminates_process_tree_immediately_after_ready_signal() {
    let tmp = tempdir().unwrap();
    let script = tmp.path().join("wait_with_child.cmd");
    let child_pid_file = tmp.path().join("child.alive");
    let marker = child_pid_file.to_string_lossy().into_owned();
    // Emit READY, then spawn a nested child process (`cmd /c "ping -n 30 127.0.0.1 >nul"`).
    fs::write(
        &script,
        format!(
            "@echo off\r\necho READY\r\necho alive>\"{marker}\"\r\ncmd.exe /c \"ping -n 30 127.0.0.1 >nul\"\r\necho SHOULD_NOT_REACH\r\n"
        ),
    )
    .unwrap();

    let req = ChatProcessRequest {
        program: script.to_string_lossy().into_owned(),
        args: Vec::new(),
        cwd: tmp.path().to_string_lossy().into_owned(),
        stdin: String::new(),
        env: Vec::new(),
        timeout: Duration::from_secs(20),
    };

    let proc = ChatProcess::spawn(&req).expect("spawn wait script");
    let cancel = proc.cancel_handle();
    let mut saw_ready = false;
    let mut saw_should_not_reach = false;
    let outcome = proc
        .wait(|line| {
            if line.trim() == "READY" {
                saw_ready = true;
                cancel.cancel();
            } else if line.trim() == "SHOULD_NOT_REACH" {
                saw_should_not_reach = true;
            }
        })
        .unwrap();

    assert!(saw_ready, "must observe READY before cancel");
    assert!(
        !saw_should_not_reach,
        "child must be terminated before continuing"
    );
    assert_eq!(outcome, ChatProcessOutcome::Canceled);
}
