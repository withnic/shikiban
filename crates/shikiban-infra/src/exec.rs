use std::collections::HashMap;
use std::env;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use shikiban_core::error::{ErrorCode, UiError};
use shikiban_core::executables::{goland_version, known_locations, InstallLocation};
use shikiban_core::path_policy::{has_control_chars, is_local_absolute_path, normalize_path_key};

/// 単発コマンド実行エラー時の stderr 末尾行数（02 §5.2）。
pub const STDERR_TAIL_LINES: usize = 20;

/// タイムアウト強制終了後にパイプ読み取りスレッドの終了を待つ猶予時間。
/// 孫プロセスがパイプハンドルを継承していても無期限にハングしないようにする。
const TIMEOUT_PIPE_GRACE: Duration = Duration::from_millis(500);

#[cfg(windows)]
pub(crate) const CREATE_NO_WINDOW: u32 = 0x0800_0000;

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

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ExecutableSource {
    Config,
    Path,
    Known,
}

#[derive(Debug, PartialEq, Eq)]
pub struct ResolvedExecutable {
    pub path: String,
    pub source: ExecutableSource,
}

pub fn resolve_executable(program: &str) -> Result<String, UiError> {
    resolve_executable_details(program).map(|found| found.path)
}

pub fn resolve_executable_details(program: &str) -> Result<ResolvedExecutable, UiError> {
    resolve_executable_with(
        program,
        |key| env::var(key).ok(),
        canonical_local_file,
        read_directory_names,
    )
}

pub(crate) fn resolve_required_exe(
    configured_path: &str,
    default: &str,
    error_code: ErrorCode,
    get_env: impl Fn(&str) -> Option<String>,
) -> Result<ResolvedExecutable, UiError> {
    resolve_required_exe_with(
        configured_path,
        default,
        error_code,
        get_env,
        canonical_local_file,
        read_directory_names,
    )
}

pub(crate) fn resolve_required_exe_with(
    configured_path: &str,
    default: &str,
    error_code: ErrorCode,
    get_env: impl Fn(&str) -> Option<String>,
    canonical_file: impl Fn(&Path) -> Option<String>,
    directory_names: impl Fn(&Path) -> Vec<String>,
) -> Result<ResolvedExecutable, UiError> {
    let configured_path = configured_path.trim();
    let program = if configured_path.is_empty() {
        default
    } else {
        configured_path
    };
    let is_exe = |path: &Path| {
        path.extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
    };
    let result = if configured_path.is_empty()
        || (is_local_absolute_path(program) && is_exe(Path::new(program)))
    {
        resolve_executable_with(
            program,
            get_env,
            |path| canonical_file(path).filter(|path| is_exe(Path::new(path))),
            directory_names,
        )
    } else {
        Err(command_not_found(program, &[]))
    };
    result.map_err(|err| UiError::new(error_code, err.message))
}

/// PATH/PATHEXT だけを差し替える既存の API。絶対パスの拡張子補完にも対応する。
pub fn resolve_executable_with_env(
    program: &str,
    path_env: Option<&str>,
    pathext_env: Option<&str>,
) -> Result<String, UiError> {
    resolve_executable_with(
        program,
        |key| match key {
            "PATH" => path_env.map(str::to_owned),
            "PATHEXT" => pathext_env.map(str::to_owned),
            _ => None,
        },
        canonical_local_file,
        read_directory_names,
    )
    .map(|found| found.path)
}

/// 環境とファイルシステムを差し替えて解決する。ファイルの確認は通常ファイルの
/// 正規化済みローカルパスを返し、ディレクトリの列挙は直下の名前だけを返す。
pub fn resolve_executable_with(
    program: &str,
    get_env: impl Fn(&str) -> Option<String>,
    canonical_file: impl Fn(&Path) -> Option<String>,
    directory_names: impl Fn(&Path) -> Vec<String>,
) -> Result<ResolvedExecutable, UiError> {
    let mut searched = Vec::new();
    if program.is_empty() || has_control_chars(program) {
        return Err(command_not_found(program, &searched));
    }

    if program.contains(['\\', '/']) {
        if is_local_absolute_path(program) {
            searched.push(program.to_owned());
            let path = Path::new(program);
            let config = |path| ResolvedExecutable {
                path,
                source: ExecutableSource::Config,
            };
            if has_executable_extension(path, &[]) {
                if let Some(path) = canonical_file(path) {
                    return Ok(config(path));
                }
                return Err(command_not_found(program, &searched));
            }
            // 拡張子のない絶対パス（または PATHEXT にだけある拡張子）は、そのパス自身と
            // PATHEXT を足した名前だけを確かめる（以前の解決と同じ。別の場所は探さない）。
            let exts = parse_pathext(get_env("PATHEXT").as_deref());
            if has_executable_extension(path, &exts) {
                if let Some(path) = canonical_file(path) {
                    return Ok(config(path));
                }
            }
            if path.extension().is_none() {
                for ext in &exts {
                    let candidate = format!("{program}{ext}");
                    if let Some(path) = canonical_file(Path::new(&candidate)) {
                        return Ok(config(path));
                    }
                }
            }
        }
        return Err(command_not_found(program, &searched));
    }
    if program == "." || program == ".." || program.contains(':') {
        return Err(command_not_found(program, &searched));
    }

    let exts = parse_pathext(get_env("PATHEXT").as_deref());
    let mut names = Vec::new();
    if has_executable_extension(Path::new(program), &exts) {
        names.push(program.to_owned());
    }
    names.extend(exts.iter().map(|ext| format!("{program}{ext}")));

    if let Some(path) = get_env("PATH") {
        for dir in env::split_paths(&path) {
            if !dir.to_str().is_some_and(is_local_absolute_path) {
                continue;
            }
            searched.push(format!("PATH: {}", dir.display()));
            for name in &names {
                if let Some(path) = canonical_file(&dir.join(name)) {
                    return Ok(ResolvedExecutable {
                        path,
                        source: ExecutableSource::Path,
                    });
                }
            }
        }
    }

    for location in known_locations(program) {
        let (variable, relative) = match location {
            InstallLocation::File(variable, relative) => (*variable, *relative),
            InstallLocation::VersionedGoLand => ("ProgramFiles", "JetBrains"),
        };
        let Some(root) = get_env(variable).filter(|root| is_local_absolute_path(root)) else {
            continue;
        };
        let candidate = Path::new(&root).join(relative);
        match location {
            InstallLocation::File(..) => {
                searched.push(candidate.display().to_string());
                if let Some(found) = known_file(&candidate, &canonical_file) {
                    return Ok(found);
                }
            }
            InstallLocation::VersionedGoLand => {
                searched.push(
                    candidate
                        .join("GoLand */bin/goland64.exe")
                        .display()
                        .to_string(),
                );
                let mut versions: Vec<_> = directory_names(&candidate)
                    .into_iter()
                    .filter_map(|name| Some((goland_version(&name)?, name)))
                    .collect();
                versions.sort_unstable_by(|left, right| right.cmp(left));
                for (_, name) in versions {
                    if let Some(found) = known_file(
                        &candidate.join(name).join("bin/goland64.exe"),
                        &canonical_file,
                    ) {
                        return Ok(found);
                    }
                }
            }
        }
    }

    Err(command_not_found(program, &searched))
}

fn known_file(
    path: &Path,
    canonical_file: impl Fn(&Path) -> Option<String>,
) -> Option<ResolvedExecutable> {
    let path = canonical_file(path)?;
    let ext = Path::new(&path).extension()?.to_str()?;
    (ext.eq_ignore_ascii_case("exe") || ext.eq_ignore_ascii_case("cmd")).then_some(
        ResolvedExecutable {
            path,
            source: ExecutableSource::Known,
        },
    )
}

pub(crate) fn read_directory_names(path: &Path) -> Vec<String> {
    std::fs::read_dir(path)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter_map(|entry| entry.file_name().into_string().ok())
        .collect()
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

pub(crate) fn canonical_local_file(path: &Path) -> Option<String> {
    if path.is_file() {
        if let Ok(canon) = dunce::canonicalize(path) {
            if canon.is_file() {
                if let Some(s) = canon.to_str().filter(|s| is_local_absolute_path(s)) {
                    return Some(s.to_string());
                }
            }
        }
    }
    #[cfg(windows)]
    {
        canonical_windows_app_exec_alias(path)
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// Windows の App Execution Alias（`winget.exe` や `wt.exe` 等の `IO_REPARSE_TAG_APPEXECLINK`）を
/// 安全に解決する。通常ファイルと同様に `CreateFileW` で開けないため `dunce::canonicalize` が
/// 失敗するが、`FindFirstFileW` で厳密に `IO_REPARSE_TAG_APPEXECLINK` かつディレクトリでないことを
/// 確かめ、親ディレクトリを正規化してローカル絶対パスであることを検証する。
#[cfg(windows)]
fn canonical_windows_app_exec_alias(path: &Path) -> Option<String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::Storage::FileSystem::{
        FindClose, FindFirstFileW, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT,
        WIN32_FIND_DATAW,
    };

    const IO_REPARSE_TAG_APPEXECLINK: u32 = 0x8000_001B;

    let raw = path.to_str()?;
    if raw.starts_with(r"\\") || raw.contains(['*', '?', '\0']) {
        return None;
    }

    let parent = path.parent()?;
    let file_name = path.file_name()?.to_str()?;
    if file_name.is_empty() || file_name.contains(['\\', '/', '*', '?', '\0']) {
        return None;
    }

    let canon_parent = dunce::canonicalize(parent).ok()?;
    if !canon_parent.is_dir() {
        return None;
    }
    let canon_parent_str = canon_parent.to_str()?;
    if !is_local_absolute_path(canon_parent_str) {
        return None;
    }

    let candidate = canon_parent.join(file_name);
    let wide: Vec<u16> = candidate.as_os_str().encode_wide().chain([0]).collect();

    let mut data: WIN32_FIND_DATAW = unsafe { std::mem::zeroed() };
    let handle = unsafe { FindFirstFileW(wide.as_ptr(), &mut data) };
    if handle == INVALID_HANDLE_VALUE {
        return None;
    }
    unsafe {
        FindClose(handle);
    }

    let is_dir = (data.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY) != 0;
    let is_reparse = (data.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT) != 0;
    if is_dir || !is_reparse || data.dwReserved0 != IO_REPARSE_TAG_APPEXECLINK {
        return None;
    }

    let actual_name_len = data
        .cFileName
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(data.cFileName.len());
    let actual_name = String::from_utf16(&data.cFileName[..actual_name_len]).ok()?;
    if !actual_name.eq_ignore_ascii_case(file_name) {
        return None;
    }

    let resolved = canon_parent.join(actual_name);
    let resolved_str = resolved.to_str()?;
    is_local_absolute_path(resolved_str).then(|| resolved_str.to_string())
}

fn parse_pathext(pathext_env: Option<&str>) -> Vec<String> {
    let raw = pathext_env
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(DEFAULT_PATHEXT);
    let mut exts = Vec::new();
    for part in raw.split(';') {
        let trimmed = part.trim();
        if !trimmed
            .trim_start_matches('.')
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric())
            || trimmed.trim_start_matches('.').is_empty()
        {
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

fn command_not_found(program: &str, searched: &[String]) -> UiError {
    UiError::new(
        ErrorCode::CommandNotFound,
        format!("実行ファイル '{program}' が見つかりません。探した場所: {}。設定で絶対パスを指定できます", if searched.is_empty() { "なし".into() } else { searched.join("、") }),
    )
}

/// 単発の子プロセスを `CREATE_NO_WINDOW` で起動し、stdout / stderr を並行読み取りして完了を待つ。
/// タイムアウト超過時はプロセスを強制終了し、`ExecError::Timeout` を返す。
pub fn run_command(req: &ExecRequest) -> Result<ExecOutput, ExecError> {
    run_command_without_env(req, &[])
}

pub(crate) fn run_command_without_env(
    req: &ExecRequest,
    excluded_vars: &[&str],
) -> Result<ExecOutput, ExecError> {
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

    for name in excluded_vars {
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

/// プロジェクト単位の排他実行対象（02 §4.3、Phase 5 の `Run` にも対応）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveOp {
    SingleOp(&'static str),
    Run,
}

impl ActiveOp {
    pub fn label(self) -> &'static str {
        match self {
            Self::SingleOp(name) => name,
            Self::Run => "reifu run",
        }
    }
}

/// プロジェクト単位の同時実行制御（`status` を除く単発操作と `run` の重複を `busy` で防ぐ）。
#[derive(Debug, Default)]
pub struct ProjectBusyTracker {
    active: Mutex<HashMap<String, ActiveOp>>,
}

/// プロジェクト操作ロックの RAII ガード。ドロップ時に自動解放する。
#[derive(Debug)]
pub struct BusyLease {
    tracker: Arc<ProjectBusyTracker>,
    key: String,
}

impl Drop for BusyLease {
    fn drop(&mut self) {
        if let Ok(mut map) = self.tracker.active.lock() {
            map.remove(&self.key);
        }
    }
}

impl ProjectBusyTracker {
    pub fn new() -> Self {
        Self::default()
    }

    /// プロジェクトに対する排他ロックを取得する。すでに別操作が実行中なら `ErrorCode::Busy`。
    pub fn try_acquire(
        self: &Arc<Self>,
        project_dir: &str,
        op: ActiveOp,
    ) -> Result<BusyLease, UiError> {
        let key = normalize_path_key(project_dir);
        let mut map = self.active.lock().map_err(|_| {
            UiError::new(
                ErrorCode::StorageFailed,
                "操作状態ロックの取得に失敗しました",
            )
        })?;
        if let Some(existing) = map.get(&key) {
            return Err(UiError::new(
                ErrorCode::Busy,
                format!(
                    "このプロジェクトでは別の操作（{}）を実行中です",
                    existing.label()
                ),
            ));
        }
        map.insert(key.clone(), op);
        Ok(BusyLease {
            tracker: Arc::clone(self),
            key,
        })
    }

    /// 2 つのプロジェクトに対する排他ロックを正規化キー順でまとめて取得する（デッドロック回避）。
    pub fn try_acquire_pair(
        self: &Arc<Self>,
        dir_a: &str,
        dir_b: &str,
        op: ActiveOp,
    ) -> Result<(BusyLease, BusyLease), UiError> {
        let key_a = normalize_path_key(dir_a);
        let key_b = normalize_path_key(dir_b);
        if key_a == key_b {
            return Err(UiError::new(
                ErrorCode::PathInvalid,
                "対象と基準ワークツリーが同じです",
            ));
        }
        let (first_key, second_key) = if key_a < key_b {
            (key_a, key_b)
        } else {
            (key_b, key_a)
        };
        let mut map = self.active.lock().map_err(|_| {
            UiError::new(
                ErrorCode::StorageFailed,
                "操作状態ロックの取得に失敗しました",
            )
        })?;
        for k in [&first_key, &second_key] {
            if let Some(existing) = map.get(k) {
                return Err(UiError::new(
                    ErrorCode::Busy,
                    format!(
                        "このプロジェクトまたは基準ワークツリーでは別の操作（{}）を実行中です",
                        existing.label()
                    ),
                ));
            }
        }
        map.insert(first_key.clone(), op);
        map.insert(second_key.clone(), op);
        Ok((
            BusyLease {
                tracker: Arc::clone(self),
                key: first_key,
            },
            BusyLease {
                tracker: Arc::clone(self),
                key: second_key,
            },
        ))
    }

    pub fn active_op(&self, project_dir: &str) -> Option<ActiveOp> {
        let key = normalize_path_key(project_dir);
        self.active
            .lock()
            .ok()
            .and_then(|map| map.get(&key).copied())
    }

    pub fn is_busy(&self, project_dir: &str) -> bool {
        self.active_op(project_dir).is_some()
    }

    pub fn is_running(&self, project_dir: &str) -> bool {
        self.active_op(project_dir) == Some(ActiveOp::Run)
    }
}

#[cfg(all(test, windows))]
mod detection_tests {
    use super::*;
    use std::{fs, path::PathBuf};

    fn fake_file(root: &Path, relative: &str) -> PathBuf {
        let path = root.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, []).unwrap();
        path
    }

    fn resolve(program: &str, vars: &[(&str, &Path)]) -> Result<ResolvedExecutable, UiError> {
        resolve_executable_with(
            program,
            |key| {
                vars.iter()
                    .find(|(name, _)| *name == key)
                    .map(|(_, path)| path.display().to_string())
            },
            canonical_local_file,
            read_directory_names,
        )
    }

    #[test]
    fn explicit_path_is_the_only_candidate() {
        let tmp = tempfile::tempdir().unwrap();
        let path = fake_file(tmp.path(), "goland.exe");
        let program = path.to_str().unwrap();
        let search = || {
            resolve_executable_with(
                program,
                |key| panic!("unexpected environment lookup: {key}"),
                |candidate| {
                    assert_eq!(candidate, path);
                    canonical_local_file(candidate)
                },
                |_| panic!("unexpected directory listing"),
            )
        };
        assert_eq!(search().unwrap().source, ExecutableSource::Config);
        fs::remove_file(&path).unwrap();
        fake_file(tmp.path(), "goland.exe.cmd");
        let error = search().unwrap_err();
        assert_eq!(error.code, ErrorCode::CommandNotFound);
        assert!(error.message.contains(program));
    }

    #[test]
    fn extensionless_absolute_path_appends_pathext_in_production_resolver() {
        let tmp = tempfile::tempdir().unwrap();
        let program_files = tmp.path().join("ProgramFiles");
        fake_file(&program_files, "Git/cmd/git.exe");
        let base = tmp.path().join("tools").join("goland64");
        let program = base.to_str().unwrap();
        let vars = [("ProgramFiles", program_files.as_path())];
        let error = resolve(program, &vars).unwrap_err();
        assert_eq!(error.code, ErrorCode::CommandNotFound);

        let exe = fake_file(tmp.path(), "tools/goland64.exe");
        let found = resolve(program, &vars).unwrap();
        assert_eq!(found.source, ExecutableSource::Config);
        assert_eq!(found.path, canonical_local_file(&exe).unwrap());
    }

    #[test]
    fn path_precedes_known_and_each_resolution_reads_the_filesystem() {
        let tmp = tempfile::tempdir().unwrap();
        let path_dir = tmp.path().join("path");
        let program_files = tmp.path().join("ProgramFiles");
        let path_git = fake_file(&path_dir, "git.exe");
        let known_git = fake_file(&program_files, "Git/cmd/git.exe");
        let vars = [
            ("PATH", path_dir.as_path()),
            ("ProgramFiles", program_files.as_path()),
        ];
        let found = resolve("git.exe", &vars).unwrap();
        assert_eq!(found.source, ExecutableSource::Path);
        assert_eq!(found.path, canonical_local_file(&path_git).unwrap());

        fs::remove_file(path_git).unwrap();
        let found = resolve("git.exe", &vars).unwrap();
        assert_eq!(found.source, ExecutableSource::Known);
        assert_eq!(found.path, canonical_local_file(&known_git).unwrap());

        fs::remove_file(&known_git).unwrap();
        fs::create_dir(&known_git).unwrap();
        fake_file(&program_files, "Git/cmd/git.txt");
        let error = resolve("git.exe", &vars).unwrap_err();
        assert_eq!(error.code, ErrorCode::CommandNotFound);
        assert!(error.message.contains(path_dir.to_str().unwrap()));
        assert!(error.message.contains(known_git.to_str().unwrap()));
        assert!(error.message.contains("設定で絶対パスを指定できます"));
    }

    #[test]
    fn goland_checks_toolbox_before_sorting_valid_versions_numerically() {
        let tmp = tempfile::tempdir().unwrap();
        let program_files = tmp.path().join("ProgramFiles");
        let local_app_data = tmp.path().join("LOCALAPPDATA");
        for version in ["GoLand 2025.2", "GoLand 2026.3.0.1", "GoLand", "GoLand x.y"] {
            fake_file(
                &program_files,
                &format!("JetBrains/{version}/bin/goland64.exe"),
            );
        }
        let newest = fake_file(&program_files, "JetBrains/GoLand 2026.10/bin/goland64.exe");
        let toolbox = fake_file(&local_app_data, "JetBrains/Toolbox/scripts/goland.cmd");
        let vars = [
            ("ProgramFiles", program_files.as_path()),
            ("LOCALAPPDATA", local_app_data.as_path()),
        ];
        assert_eq!(
            resolve("goland", &vars).unwrap().path,
            canonical_local_file(&toolbox).unwrap()
        );
        fs::remove_file(toolbox).unwrap();
        assert_eq!(
            resolve("goland", &vars).unwrap().path,
            canonical_local_file(&newest).unwrap()
        );
        fs::remove_file(newest).unwrap();
        let older = resolve("goland", &vars).unwrap();
        assert!(older.path.contains("GoLand 2026.3.0.1"));
    }

    #[test]
    fn missing_unc_and_relative_search_roots_are_never_probed() {
        for root in [None, Some(r"\\server\share"), Some(r".\relative")] {
            let error = resolve_executable_with(
                "goland",
                |key| match key {
                    "ProgramFiles" | "LOCALAPPDATA" | "PATH" => root.map(str::to_owned),
                    _ => None,
                },
                |path| panic!("unexpected file probe: {path:?}"),
                |path| panic!("unexpected directory probe: {path:?}"),
            )
            .unwrap_err();
            assert_eq!(error.code, ErrorCode::CommandNotFound);
        }
    }
}
