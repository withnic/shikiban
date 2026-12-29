use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use shikiban_core::chat::CHAT_TIMEOUT_SECS;
use shikiban_core::error::{ErrorCode, UiError};
use shikiban_core::launch::{contains_cmd_unsafe_chars, is_batch_script};

#[cfg(windows)]
use crate::exec::CREATE_NO_WINDOW;
use crate::exec::{stderr_tail, ExecError, STDERR_TAIL_LINES};
use crate::launch::build_direct_or_cmd_command;

/// チャット 1 回の既定タイムアウト（仕様 022 §3.6: 30 分）。
pub const CHAT_DEFAULT_TIMEOUT: Duration = Duration::from_secs(CHAT_TIMEOUT_SECS);

const POLL_INTERVAL: Duration = Duration::from_millis(15);
const PIPE_GRACE: Duration = Duration::from_millis(500);
const STDERR_BUFFER_LIMIT: usize = 64 * 1024;
const STDOUT_CHANNEL_BOUND: usize = 128;

/// AI チャットの子プロセス実行リクエスト。
#[derive(Debug, Clone)]
pub struct ChatProcessRequest {
    pub program: String,
    pub args: Vec<String>,
    pub cwd: String,
    pub stdin: String,
    pub env: Vec<(String, String)>,
    pub timeout: Duration,
}

/// AI チャットの子プロセス終了結果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChatProcessOutcome {
    Exited {
        exit_code: Option<i32>,
        stderr_tail: String,
    },
    Canceled,
    TimedOut {
        timeout_secs: u64,
        stderr_tail: String,
    },
}

#[cfg(windows)]
struct JobObject(windows_sys::Win32::Foundation::HANDLE);

#[cfg(windows)]
unsafe impl Send for JobObject {}
#[cfg(windows)]
unsafe impl Sync for JobObject {}

#[cfg(windows)]
impl JobObject {
    fn create_kill_on_close() -> Option<Self> {
        use std::ptr::null;
        use windows_sys::Win32::System::JobObjects::{
            CreateJobObjectW, JobObjectExtendedLimitInformation, SetInformationJobObject,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        };

        let handle = unsafe { CreateJobObjectW(null(), null()) };
        if handle.is_null() {
            return None;
        }
        let job = Self(handle);
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let ok = unsafe {
            SetInformationJobObject(
                job.0,
                JobObjectExtendedLimitInformation,
                (&info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
        };
        if ok == 0 {
            return None;
        }
        Some(job)
    }

    fn assign(&self, child: &Child) -> bool {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::System::JobObjects::AssignProcessToJobObject;

        let proc_handle = child.as_raw_handle();
        let ok = unsafe { AssignProcessToJobObject(self.0, proc_handle.cast()) };
        ok != 0
    }

    fn terminate(&self) {
        use windows_sys::Win32::System::JobObjects::TerminateJobObject;
        unsafe {
            let _ = TerminateJobObject(self.0, 1);
        }
    }
}

#[cfg(windows)]
impl Drop for JobObject {
    fn drop(&mut self) {
        use windows_sys::Win32::Foundation::CloseHandle;
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

struct KillTarget {
    pid: u32,
    #[cfg(windows)]
    job: Option<JobObject>,
}

/// 実行中のチャットプロセスツリーを停止するためのハンドル。
#[derive(Clone)]
pub struct ChatCancel {
    canceled: Arc<AtomicBool>,
    target: Arc<Mutex<Option<KillTarget>>>,
}

impl ChatCancel {
    pub fn is_canceled(&self) -> bool {
        self.canceled.load(Ordering::Acquire)
    }

    /// プロセスツリーごと停止する。複数回呼んでも安全。
    pub fn cancel(&self) {
        self.canceled.store(true, Ordering::Release);
        self.terminate_tree();
    }

    fn terminate_tree(&self) {
        let guard = self.target.lock().unwrap_or_else(|err| err.into_inner());
        let Some(target) = guard.as_ref() else {
            return;
        };
        #[cfg(windows)]
        {
            if let Some(job) = target.job.as_ref() {
                job.terminate();
                return;
            }
            let _ = taskkill_tree(target.pid);
        }
        #[cfg(not(windows))]
        {
            let _ = target.pid;
        }
    }

    fn clear_target(&self) {
        let mut guard = self.target.lock().unwrap_or_else(|err| err.into_inner());
        *guard = None;
    }
}

#[cfg(windows)]
fn taskkill_tree(pid: u32) -> Result<(), std::io::Error> {
    use std::os::windows::process::CommandExt;
    let status = Command::new("taskkill.exe")
        .args(["/PID", &pid.to_string(), "/T", "/F"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .status()?;
    let _ = status;
    Ok(())
}

/// 標準入力の書き込み後に閉じて、stdout / stderr を別スレッドで読むチャット子プロセス。
pub struct ChatProcess {
    child: Option<Child>,
    stdout_rx: mpsc::Receiver<String>,
    stderr_rx: mpsc::Receiver<String>,
    stdout_handle: Option<thread::JoinHandle<()>>,
    stderr_handle: Option<thread::JoinHandle<()>>,
    stdin_handle: Option<thread::JoinHandle<()>>,
    cancel: ChatCancel,
    timeout: Duration,
}

impl ChatProcess {
    pub fn spawn(req: &ChatProcessRequest) -> Result<Self, UiError> {
        let mut cmd = build_chat_command(req)?;
        cmd.current_dir(&req.cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        for (k, v) in &req.env {
            cmd.env(k, v);
        }

        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }

        let mut child = cmd.spawn().map_err(|err| {
            UiError::from(ExecError::SpawnFailed {
                program: req.program.clone(),
                message: err.to_string(),
            })
        })?;

        let pid = child.id();
        #[cfg(windows)]
        let job = JobObject::create_kill_on_close().filter(|j| j.assign(&child));

        let cancel = ChatCancel {
            canceled: Arc::new(AtomicBool::new(false)),
            target: Arc::new(Mutex::new(Some(KillTarget {
                pid,
                #[cfg(windows)]
                job,
            }))),
        };

        // 20,000 文字などの大きな本文でパイプが詰まらないよう、別スレッドで書いてすぐ閉じる。
        let stdin_pipe = child.stdin.take();
        let stdin_bytes = req.stdin.clone().into_bytes();
        let stdin_handle = thread::spawn(move || {
            if let Some(mut stdin) = stdin_pipe {
                let _ = stdin.write_all(&stdin_bytes);
                let _ = stdin.flush();
                drop(stdin);
            }
        });

        let stdout_pipe = child.stdout.take();
        let stderr_pipe = child.stderr.take();

        let (stdout_tx, stdout_rx) = mpsc::sync_channel::<String>(STDOUT_CHANNEL_BOUND);
        let stdout_handle = thread::spawn(move || {
            if let Some(reader) = stdout_pipe {
                pump_stdout_lines(reader, &stdout_tx);
            }
        });

        let (stderr_tx, stderr_rx) = mpsc::channel::<String>();
        let stderr_handle = thread::spawn(move || {
            let tail = read_stderr_tail_buffer(stderr_pipe);
            let _ = stderr_tx.send(tail);
        });

        Ok(Self {
            child: Some(child),
            stdout_rx,
            stderr_rx,
            stdout_handle: Some(stdout_handle),
            stderr_handle: Some(stderr_handle),
            stdin_handle: Some(stdin_handle),
            cancel,
            timeout: req.timeout,
        })
    }

    pub fn cancel_handle(&self) -> ChatCancel {
        self.cancel.clone()
    }

    /// 終了・停止・タイムアウトまで待ち、stdout の各行を `on_stdout_line` へ渡す。
    pub fn wait(
        mut self,
        mut on_stdout_line: impl FnMut(&str),
    ) -> Result<ChatProcessOutcome, UiError> {
        let mut child = self
            .child
            .take()
            .expect("ChatProcess child exists until wait");
        let start = Instant::now();
        let mut stdout_closed = false;

        let outcome = loop {
            if self.cancel.is_canceled() {
                self.terminate_and_reap(&mut child);
                break ChatProcessOutcome::Canceled;
            }

            match child.try_wait() {
                Ok(Some(status)) => {
                    if !stdout_closed {
                        drain_stdout_until_closed(&self.stdout_rx, PIPE_GRACE, &mut on_stdout_line);
                    }
                    let stderr = self.stderr_rx.recv_timeout(PIPE_GRACE).unwrap_or_default();
                    break ChatProcessOutcome::Exited {
                        exit_code: status.code(),
                        stderr_tail: stderr_tail(&stderr, STDERR_TAIL_LINES),
                    };
                }
                Ok(None) => {
                    if start.elapsed() >= self.timeout {
                        self.terminate_and_reap(&mut child);
                        let stderr = self.stderr_rx.recv_timeout(PIPE_GRACE).unwrap_or_default();
                        break ChatProcessOutcome::TimedOut {
                            timeout_secs: self.timeout.as_secs().max(1),
                            stderr_tail: stderr_tail(&stderr, STDERR_TAIL_LINES),
                        };
                    }
                    if stdout_closed {
                        thread::sleep(POLL_INTERVAL);
                        continue;
                    }
                    let remaining = self.timeout.saturating_sub(start.elapsed());
                    let wait = POLL_INTERVAL.min(remaining).max(Duration::from_millis(1));
                    match self.stdout_rx.recv_timeout(wait) {
                        Ok(line) => {
                            on_stdout_line(&line);
                            drain_available(&self.stdout_rx, &mut on_stdout_line);
                        }
                        Err(mpsc::RecvTimeoutError::Disconnected) => {
                            stdout_closed = true;
                        }
                        Err(mpsc::RecvTimeoutError::Timeout) => {}
                    }
                }
                Err(err) => {
                    self.terminate_and_reap(&mut child);
                    self.cancel.clear_target();
                    return Err(UiError::new(
                        ErrorCode::LaunchFailed,
                        format!("プロセスの待機に失敗しました: {err}"),
                    ));
                }
            }
        };

        self.cancel.clear_target();
        if matches!(outcome, ChatProcessOutcome::Exited { .. }) {
            if let Some(h) = self.stdin_handle.take() {
                let _ = h.join();
            }
            if let Some(h) = self.stdout_handle.take() {
                let _ = h.join();
            }
            if let Some(h) = self.stderr_handle.take() {
                let _ = h.join();
            }
        }
        Ok(outcome)
    }

    fn terminate_and_reap(&self, child: &mut Child) {
        self.cancel.terminate_tree();
        if child.try_wait().ok().flatten().is_none() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for ChatProcess {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            self.cancel.cancel();
            if child.try_wait().ok().flatten().is_none() {
                let _ = child.kill();
                let _ = child.wait();
            }
            self.cancel.clear_target();
        }
    }
}

fn build_chat_command(req: &ChatProcessRequest) -> Result<Command, UiError> {
    if is_batch_script(&req.program) {
        if contains_cmd_unsafe_chars(&req.program) {
            return Err(UiError::new(
                ErrorCode::UnsafeArgument,
                format!(
                    "安全でない文字を含むバッチファイルは実行できません: {}",
                    req.program
                ),
            ));
        }
        if contains_cmd_unsafe_chars(&req.cwd) {
            return Err(UiError::new(
                ErrorCode::UnsafeArgument,
                format!(
                    "安全でない文字を含むディレクトリではバッチファイルを実行できません: {}",
                    req.cwd
                ),
            ));
        }
        let mut cmd_args = Vec::with_capacity(req.args.len() + 3);
        cmd_args.push("/d".to_owned());
        cmd_args.push("/c".to_owned());
        cmd_args.push(req.program.clone());
        cmd_args.extend(req.args.iter().cloned());
        return build_direct_or_cmd_command("cmd.exe", &cmd_args);
    }

    let mut cmd = Command::new(&req.program);
    cmd.args(&req.args);
    Ok(cmd)
}

fn pump_stdout_lines<R: Read>(reader: R, tx: &mpsc::SyncSender<String>) {
    let mut buf_reader = BufReader::new(reader);
    let mut buf = Vec::new();
    loop {
        buf.clear();
        match buf_reader.read_until(b'\n', &mut buf) {
            Ok(0) => break,
            Ok(_) => {
                if buf.last() == Some(&b'\n') {
                    buf.pop();
                }
                if buf.last() == Some(&b'\r') {
                    buf.pop();
                }
                let line = String::from_utf8_lossy(&buf).into_owned();
                if tx.send(line).is_err() {
                    return;
                }
            }
            Err(_) => break,
        }
    }
}

fn read_stderr_tail_buffer<R: Read>(reader: Option<R>) -> String {
    let Some(mut r) = reader else {
        return String::new();
    };
    let mut tail = Vec::new();
    let mut chunk = [0u8; 4096];
    while let Ok(count @ 1..) = r.read(&mut chunk) {
        tail.extend_from_slice(&chunk[..count]);
        if tail.len() > STDERR_BUFFER_LIMIT {
            let drain = tail.len() - STDERR_BUFFER_LIMIT;
            tail.drain(..drain);
        }
    }
    String::from_utf8_lossy(&tail).into_owned()
}

fn drain_available(rx: &mpsc::Receiver<String>, on_stdout_line: &mut impl FnMut(&str)) {
    for _ in 0..256 {
        match rx.try_recv() {
            Ok(line) => on_stdout_line(&line),
            Err(_) => break,
        }
    }
}

fn drain_stdout_until_closed(
    rx: &mpsc::Receiver<String>,
    grace: Duration,
    on_stdout_line: &mut impl FnMut(&str),
) {
    let deadline = Instant::now() + grace;
    while let Some(remaining) = deadline.checked_duration_since(Instant::now()) {
        if remaining.is_zero() {
            break;
        }
        match rx.recv_timeout(remaining) {
            Ok(line) => on_stdout_line(&line),
            Err(mpsc::RecvTimeoutError::Disconnected) | Err(mpsc::RecvTimeoutError::Timeout) => {
                break;
            }
        }
    }
}
