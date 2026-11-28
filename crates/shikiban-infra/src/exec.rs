use std::env;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use shikiban_core::error::{ErrorCode, UiError};
use shikiban_core::path_policy::{has_control_chars, is_local_absolute_path, is_unc_path};

/// 単発コマンド実行エラー時の stderr 末尾行数（02 §5.2）。
pub const STDERR_TAIL_LINES: usize = 20;

/// タイムアウト強制終了後にパイプ読み取りスレッドの終了を待つ猶予時間。
/// 孫プロセスがパイプハンドルを継承していても無期限にハングしないようにする。
const TIMEOUT_PIPE_GRACE: Duration = Duration::from_millis(500);

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const DEFAULT_PATHEXT: &str = ".COM;.EXE;.BAT;.CMD";

/// 単発子プロセスの実行リクエスト（Phase 3 の reifu / Git 共通土台）。
#[derive(Debug, Clone)]
pub struct ExecRequest {
    pub program: String,
    pub args: Vec<String>,
    pub cwd: Option<String>,
    pub env: Vec<(String, String)>,
    pub timeout: Duration,
}

/// 単発子プロセスの実行結果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecOutput {
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

/// 単発子プロセス実行のエラー。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ExecError {
    #[error("プロセスの起動に失敗しました（{program}）: {message}")]
    SpawnFailed { program: String, message: String },
    #[error("操作がタイムアウトしました（{timeout_secs} 秒）")]
    Timeout {
        timeout_secs: u64,
        stderr_tail: String,
    },
    #[error("プロセスの待機に失敗しました: {0}")]
    WaitFailed(String),
}

impl From<ExecError> for UiError {
    fn from(err: ExecError) -> Self {
        match &err {
            ExecError::Timeout { stderr_tail, .. } => {
                let msg = if stderr_tail.is_empty() {
                    err.to_string()
                } else {
                    format!("{err}\n{stderr_tail}")
                };
                UiError::new(ErrorCode::Timeout, msg)
            }
            ExecError::SpawnFailed { .. } | ExecError::WaitFailed(_) => {
                UiError::new(ErrorCode::LaunchFailed, err.to_string())
            }
        }
    }
}

/// 現在の環境変数 `PATH` / `PATHEXT` を使って実行ファイルを解決する。
pub fn resolve_executable(program: &str) -> Result<String, UiError> {
    let path_env = env::var("PATH").ok();
    let pathext_env = env::var("PATHEXT").ok();
    resolve_executable_with_env(program, path_env.as_deref(), pathext_env.as_deref())
}

/// 指定された `PATH` / `PATHEXT` 文字列を使って実行ファイルを解決する（テストで環境変数を汚さないための API）。
pub fn resolve_executable_with_env(
    program: &str,
    path_env: Option<&str>,
    pathext_env: Option<&str>,
) -> Result<String, UiError> {
    if program.is_empty() || has_control_chars(program) || is_unc_path(program) {
        return Err(command_not_found(program));
    }

    let exts = parse_pathext(pathext_env);

    // パス区切りを含む場合は絶対パスとして直接確認（相対パスは拒否）。
    if program.contains('\\') || program.contains('/') {
        if !is_local_absolute_path(program) {
            return Err(command_not_found(program));
        }
        return resolve_in_direct_path(Path::new(program), &exts)
            .ok_or_else(|| command_not_found(program));
    }

    if program == "." || program == ".." || program.contains(':') {
        return Err(command_not_found(program));
    }

    let Some(path_str) = path_env else {
        return Err(command_not_found(program));
    };

    let has_exec_ext = has_executable_extension(Path::new(program), &exts);

    for dir in env::split_paths(path_str) {
        let Some(dir_str) = dir.to_str() else {
            continue;
        };
        // UNC や相対パス（`.` 等）にはファイルシステムアクセス自体を行わない。
        if !is_local_absolute_path(dir_str) || is_unc_path(dir_str) {
            continue;
        }
        if has_exec_ext {
            let candidate = dir.join(program);
            if let Some(canon) = canonical_local_file(&candidate) {
                return Ok(canon);
            }
        }
        for ext in &exts {
            let candidate = dir.join(format!("{program}{ext}"));
            if let Some(canon) = canonical_local_file(&candidate) {
                return Ok(canon);
            }
        }
    }

    Err(command_not_found(program))
}

fn has_executable_extension(path: &Path, exts: &[String]) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    let dotted = format!(".{ext}");
    exts.iter().any(|e| e.eq_ignore_ascii_case(&dotted))
        || matches!(
            ext.to_ascii_lowercase().as_str(),
            "exe" | "cmd" | "bat" | "com"
        )
}

fn resolve_in_direct_path(path: &Path, exts: &[String]) -> Option<String> {
    if has_executable_extension(path, exts) {
        if let Some(canon) = canonical_local_file(path) {
            return Some(canon);
        }
    }
    let base = path.as_os_str().to_string_lossy();
    for ext in exts {
        let candidate = PathBuf::from(format!("{base}{ext}"));
        if let Some(canon) = canonical_local_file(&candidate) {
            return Some(canon);
        }
    }
    None
}

fn canonical_local_file(path: &Path) -> Option<String> {
    if !path.is_file() {
        return None;
    }
    let canon = dunce::canonicalize(path).ok()?;
    if !canon.is_file() {
        return None;
    }
    let s = canon.to_str()?;
    if !is_local_absolute_path(s) || is_unc_path(s) {
        return None;
    }
    Some(s.to_string())
}

fn parse_pathext(pathext_env: Option<&str>) -> Vec<String> {
    let raw = pathext_env
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(DEFAULT_PATHEXT);
    let mut exts = Vec::new();
    for part in raw.split(';') {
        let trimmed = part.trim();
        if trimmed.is_empty() {
            continue;
        }
        let normalized = if trimmed.starts_with('.') {
            trimmed.to_string()
        } else {
            format!(".{trimmed}")
        };
        if !exts
            .iter()
            .any(|e: &String| e.eq_ignore_ascii_case(&normalized))
        {
            exts.push(normalized);
        }
    }
    if exts.is_empty() {
        DEFAULT_PATHEXT
            .split(';')
            .map(ToString::to_string)
            .collect()
    } else {
        exts
    }
}

fn command_not_found(program: &str) -> UiError {
    UiError::new(
        ErrorCode::CommandNotFound,
        format!("実行ファイル '{program}' が見つかりません"),
    )
}

/// 単発の子プロセスを `CREATE_NO_WINDOW` で起動し、stdout / stderr を並行読み取りして完了を待つ。
/// タイムアウト超過時はプロセスを強制終了し、`ExecError::Timeout` を返す。
pub fn run_command(req: &ExecRequest) -> Result<ExecOutput, ExecError> {
    let mut cmd = Command::new(&req.program);
    cmd.args(&req.args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    if let Some(cwd) = &req.cwd {
        cmd.current_dir(cwd);
    }
    for (k, v) in &req.env {
        cmd.env(k, v);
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

    let (stdout_tx, stdout_rx) = mpsc::channel();
    let (stderr_tx, stderr_rx) = mpsc::channel();

    let stdout_handle = thread::spawn(move || {
        let _ = stdout_tx.send(read_all_lossy(stdout_pipe));
    });
    let stderr_handle = thread::spawn(move || {
        let _ = stderr_tx.send(read_all_lossy(stderr_pipe));
    });

    let start = Instant::now();
    let poll_interval = Duration::from_millis(15);

    let exit_status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Ok(None) => {
                if start.elapsed() >= req.timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    break Err(());
                }
                let remaining = req.timeout.saturating_sub(start.elapsed());
                thread::sleep(poll_interval.min(remaining).max(Duration::from_millis(1)));
            }
            Err(err) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = stdout_rx.recv_timeout(TIMEOUT_PIPE_GRACE);
                let _ = stderr_rx.recv_timeout(TIMEOUT_PIPE_GRACE);
                return Err(ExecError::WaitFailed(err.to_string()));
            }
        }
    };

    match exit_status {
        Ok(status) => {
            let stdout = stdout_rx.recv().unwrap_or_default();
            let stderr = stderr_rx.recv().unwrap_or_default();
            let _ = stdout_handle.join();
            let _ = stderr_handle.join();
            Ok(ExecOutput {
                exit_code: status.code(),
                stdout,
                stderr,
            })
        }
        Err(()) => {
            let stderr = stderr_rx
                .recv_timeout(TIMEOUT_PIPE_GRACE)
                .unwrap_or_default();
            let _ = stdout_rx.recv_timeout(Duration::from_millis(50));
            Err(ExecError::Timeout {
                timeout_secs: req.timeout.as_secs().max(1),
                stderr_tail: stderr_tail(&stderr, STDERR_TAIL_LINES),
            })
        }
    }
}

fn read_all_lossy<R: Read>(reader: Option<R>) -> String {
    let Some(mut r) = reader else {
        return String::new();
    };
    let mut buf = Vec::new();
    let _ = r.read_to_end(&mut buf);
    String::from_utf8_lossy(&buf).into_owned()
}

/// `stderr` の末尾最大 `max_lines` 行を LF 結合で返す。
pub fn stderr_tail(stderr: &str, max_lines: usize) -> String {
    if max_lines == 0 || stderr.is_empty() {
        return String::new();
    }
    let lines: Vec<&str> = stderr.lines().collect();
    let start = lines.len().saturating_sub(max_lines);
    lines[start..].join("\n")
}
