use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use shikiban_core::launch::{contains_cmd_unsafe_chars, is_batch_script};

#[cfg(windows)]
use crate::exec::CREATE_NO_WINDOW;
use crate::exec::{run_command_without_env, ExecError, ExecOutput, ExecRequest};
use crate::launch::build_direct_or_cmd_command;

const POLL_INTERVAL: Duration = Duration::from_millis(15);
const PIPE_GRACE: Duration = Duration::from_millis(500);
const MAX_DRAIN_LINES_PER_TICK: usize = 256;
const MAX_LINE_BYTES: usize = 64 * 1024;

/// 行単位の出力ストリーミング付き子プロセス実行リクエスト。
#[derive(Debug, Clone)]
pub struct StreamingRequest {
    pub program: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub timeout: Duration,
}

/// ストリーミング実行の終了状態。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamingOutcome {
    Exited(Option<i32>),
    Cancelled,
    TimedOut { timeout_secs: u64 },
}

/// セットアップ時の子プロセス実行を抽象化する trait（テストで差し替え可能）。
pub trait SetupCommandRunner: Send + Sync {
    /// 短い確認・設定コマンドを実行して stdout / stderr をまとめて受け取る。
    fn run_capture(&self, req: &ExecRequest) -> Result<ExecOutput, ExecError>;

    /// 長時間の導入コマンドを実行し、行単位で `on_line` へ渡しながら中止・タイムアウトに対応する。
    fn run_streaming(
        &self,
        req: &StreamingRequest,
        cancel: &AtomicBool,
        on_line: &mut dyn FnMut(&str),
    ) -> Result<StreamingOutcome, ExecError>;
}

/// 実 OS の子プロセスを起動する `SetupCommandRunner` 実装。
#[derive(Debug, Default, Clone, Copy)]
pub struct OsSetupCommandRunner;

impl SetupCommandRunner for OsSetupCommandRunner {
    fn run_capture(&self, req: &ExecRequest) -> Result<ExecOutput, ExecError> {
        run_command_without_env(req, &super::GEMINI_API_KEY_NAMES)
    }

    fn run_streaming(
        &self,
        req: &StreamingRequest,
        cancel: &AtomicBool,
        on_line: &mut dyn FnMut(&str),
    ) -> Result<StreamingOutcome, ExecError> {
        if cancel.load(Ordering::Acquire) {
            return Ok(StreamingOutcome::Cancelled);
        }

        let mut cmd = build_streaming_command(req)?;
        cmd.stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        for (k, v) in &req.env {
            cmd.env(k, v);
        }

        // セットアップの子プロセスの出力を画面に流すため、API キーは継承させない。
        for name in super::GEMINI_API_KEY_NAMES {
            cmd.env_remove(name);
        }

        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }

        let mut child = cmd.spawn().map_err(|err| ExecError::SpawnFailed {
            program: req.program.clone(),
            message: err.to_string(),
        })?;

        let stdout_pipe = child.stdout.take();
        let stderr_pipe = child.stderr.take();
        let (line_tx, line_rx) = mpsc::channel::<String>();

        let out_tx = line_tx.clone();
        let stdout_handle = thread::spawn(move || {
            if let Some(reader) = stdout_pipe {
                pump_lines(reader, &out_tx);
            }
        });
        let err_tx = line_tx.clone();
        let stderr_handle = thread::spawn(move || {
            if let Some(reader) = stderr_pipe {
                pump_lines(reader, &err_tx);
            }
        });
        drop(line_tx);

        let start = Instant::now();

        let outcome = loop {
            drain_available_lines(&line_rx, on_line);

            if cancel.load(Ordering::Acquire) {
                let _ = child.kill();
                let _ = child.wait();
                break StreamingOutcome::Cancelled;
            }

            match child.try_wait() {
                Ok(Some(status)) => break StreamingOutcome::Exited(status.code()),
                Ok(None) => {
                    if start.elapsed() >= req.timeout {
                        let _ = child.kill();
                        let _ = child.wait();
                        break StreamingOutcome::TimedOut {
                            timeout_secs: req.timeout.as_secs().max(1),
                        };
                    }
                    let remaining = req.timeout.saturating_sub(start.elapsed());
                    let wait = POLL_INTERVAL.min(remaining).max(Duration::from_millis(1));
                    if let Ok(line) = line_rx.recv_timeout(wait) {
                        on_line(&line);
                    }
                }
                Err(err) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(ExecError::WaitFailed(err.to_string()));
                }
            }
        };

        match outcome {
            StreamingOutcome::Exited(_) => {
                for line in line_rx {
                    on_line(&line);
                }
                let _ = stdout_handle.join();
                let _ = stderr_handle.join();
            }
            StreamingOutcome::Cancelled | StreamingOutcome::TimedOut { .. } => {
                // 孫プロセスがパイプを保持していても無期限に待たないよう上限時間を設けて回収する。
                let grace_deadline = Instant::now() + PIPE_GRACE;
                while let Some(rem) = grace_deadline.checked_duration_since(Instant::now()) {
                    if rem.is_zero() {
                        break;
                    }
                    match line_rx.recv_timeout(rem) {
                        Ok(line) => on_line(&line),
                        Err(mpsc::RecvTimeoutError::Disconnected)
                        | Err(mpsc::RecvTimeoutError::Timeout) => break,
                    }
                }
            }
        }

        Ok(outcome)
    }
}

fn build_streaming_command(req: &StreamingRequest) -> Result<Command, ExecError> {
    if is_batch_script(&req.program) {
        if contains_cmd_unsafe_chars(&req.program) {
            return Err(ExecError::SpawnFailed {
                program: req.program.clone(),
                message: "安全でない文字を含むバッチファイルは実行できません".to_string(),
            });
        }
        let mut cmd_args = Vec::with_capacity(req.args.len() + 3);
        cmd_args.push("/d".to_string());
        cmd_args.push("/c".to_string());
        cmd_args.push(req.program.clone());
        cmd_args.extend(req.args.iter().cloned());
        return build_direct_or_cmd_command("cmd.exe", &cmd_args).map_err(|err| {
            ExecError::SpawnFailed {
                program: req.program.clone(),
                message: err.message,
            }
        });
    }

    let mut cmd = Command::new(&req.program);
    cmd.args(&req.args);
    Ok(cmd)
}

fn drain_available_lines(rx: &mpsc::Receiver<String>, on_line: &mut dyn FnMut(&str)) {
    for _ in 0..MAX_DRAIN_LINES_PER_TICK {
        match rx.try_recv() {
            Ok(line) => on_line(&line),
            Err(_) => break,
        }
    }
}

/// パイプから `\n` / `\r\n` / `\r` 区切りで行を読み取り、UTF-8（不正バイトは置換）で送信する。
fn pump_lines<R: Read>(mut reader: R, tx: &mpsc::Sender<String>) {
    let mut chunk = [0u8; 4096];
    let mut pending = Vec::new();
    let mut prev_cr = false;

    loop {
        let read_len = match reader.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => n,
            Err(_) => break,
        };

        for &byte in &chunk[..read_len] {
            if prev_cr && byte == b'\n' {
                prev_cr = false;
                continue;
            }
            prev_cr = false;

            if byte == b'\n' || byte == b'\r' {
                let line = String::from_utf8_lossy(&pending).into_owned();
                pending.clear();
                if tx.send(line).is_err() {
                    return;
                }
                if byte == b'\r' {
                    prev_cr = true;
                }
            } else {
                pending.push(byte);
                if pending.len() >= MAX_LINE_BYTES {
                    let line = String::from_utf8_lossy(&pending).into_owned();
                    pending.clear();
                    if tx.send(line).is_err() {
                        return;
                    }
                }
            }
        }
    }

    if !pending.is_empty() {
        let line = String::from_utf8_lossy(&pending).into_owned();
        let _ = tx.send(line);
    }
}
