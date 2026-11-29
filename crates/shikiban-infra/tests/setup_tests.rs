use std::collections::HashMap;
use std::fs;
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::json;
use shikiban_core::config::Config;
use shikiban_core::error::{ErrorCode, UiError};
use shikiban_core::setup::{
    ReifuArch, SetupItemId, SetupItemStatus, POST_INSTALL_NOT_FOUND_REASON,
    REIFU_LATEST_RELEASE_URL, VS_BUILD_TOOLS_OVERRIDE,
};
use shikiban_infra::exec::{
    resolve_executable_with, ExecError, ExecOutput, ExecRequest, ExecutableSource,
};
use shikiban_infra::setup::{
    append_dir_to_user_path, extract_reifu_exe_from_zip, install_reifu_from_release,
    refresh_process_path, sha256_hex, HttpClient, HttpResponse, OsSetupCommandRunner, PathRegistry,
    RegPathKind, RegPathValue, SetupCommandRunner, SetupEnv, SetupService, StreamingOutcome,
    StreamingRequest,
};
use tempfile::tempdir;
use zip::write::SimpleFileOptions;
use zip::ZipWriter;

fn fake_winget_exe() -> &'static str {
    static BIN: OnceLock<String> = OnceLock::new();
    BIN.get_or_init(|| {
        let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(|p| p.parent())
            .expect("workspace root")
            .to_path_buf();

        let output = Command::new(env!("CARGO"))
            .args(["build", "-p", "fake-winget", "--message-format=json"])
            .current_dir(&workspace_root)
            .output()
            .expect("failed to run cargo build -p fake-winget");

        assert!(
            output.status.success(),
            "cargo build -p fake-winget failed:\n{}",
            String::from_utf8_lossy(&output.stderr)
        );

        let stdout = String::from_utf8_lossy(&output.stdout);
        for line in stdout.lines() {
            let Ok(val) = serde_json::from_str::<serde_json::Value>(line) else {
                continue;
            };
            if val.get("reason").and_then(|v| v.as_str()) == Some("compiler-artifact")
                && val.pointer("/target/name").and_then(|v| v.as_str()) == Some("fake-winget")
            {
                if let Some(exe) = val.get("executable").and_then(|v| v.as_str()) {
                    return exe.to_string();
                }
            }
        }
        panic!("fake-winget executable path was not found in cargo build output");
    })
}

fn create_file(root: &Path, relative: &str, bytes: &[u8]) -> PathBuf {
    let path = root.join(relative);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, bytes).unwrap();
    path
}

fn make_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut buf = Cursor::new(Vec::new());
    {
        let mut writer = ZipWriter::new(&mut buf);
        let options = SimpleFileOptions::default();
        for (name, content) in entries {
            writer.start_file(*name, options).unwrap();
            writer.write_all(content).unwrap();
        }
        writer.finish().unwrap();
    }
    buf.into_inner()
}

/// テスト用の隔離された環境（実プロセスの PATH・環境変数・Program Files に一切触れない）。
struct IsolatedEnv {
    vars: Mutex<HashMap<String, String>>,
}

impl IsolatedEnv {
    fn from_root(root: &Path) -> Self {
        let local_app_data = root.join("LOCALAPPDATA");
        let app_data = root.join("APPDATA");
        let user_profile = root.join("USERPROFILE");
        let program_files = root.join("ProgramFiles");
        let program_files_x86 = root.join("ProgramFilesX86");
        for dir in [
            &local_app_data,
            &app_data,
            &user_profile,
            &program_files,
            &program_files_x86,
        ] {
            fs::create_dir_all(dir).unwrap();
        }

        let mut map = HashMap::new();
        map.insert(
            "LOCALAPPDATA".into(),
            local_app_data.to_string_lossy().into_owned(),
        );
        map.insert("APPDATA".into(), app_data.to_string_lossy().into_owned());
        map.insert(
            "USERPROFILE".into(),
            user_profile.to_string_lossy().into_owned(),
        );
        map.insert(
            "ProgramFiles".into(),
            program_files.to_string_lossy().into_owned(),
        );
        map.insert(
            "ProgramFiles(x86)".into(),
            program_files_x86.to_string_lossy().into_owned(),
        );
        map.insert("SystemRoot".into(), r"C:\FakeWindows".into());
        map.insert("PATH".into(), String::new());
        Self {
            vars: Mutex::new(map),
        }
    }

    fn current_path(&self) -> String {
        self.get_var("PATH").unwrap_or_default()
    }
}

impl SetupEnv for IsolatedEnv {
    fn get_var(&self, key: &str) -> Option<String> {
        let map = self.vars.lock().unwrap();
        map.iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(key))
            .map(|(_, v)| v.clone())
    }

    fn set_path(&self, new_path: &str) {
        self.vars
            .lock()
            .unwrap()
            .insert("PATH".into(), new_path.to_string());
    }

    fn dir_exists(&self, path: &str) -> bool {
        Path::new(path).is_dir()
    }

    fn canonical_file(&self, path: &Path) -> Option<String> {
        if !path.is_file() {
            return None;
        }
        let canon = dunce::canonicalize(path).ok()?;
        canon
            .is_file()
            .then(|| canon.to_string_lossy().into_owned())
    }

    fn directory_names(&self, path: &Path) -> Vec<String> {
        fs::read_dir(path)
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .filter_map(|e| e.file_name().into_string().ok())
            .collect()
    }
}

/// テスト用の偽レジストリ（本物の HKLM / HKCU に触れない）。
#[derive(Default)]
struct FakeRegistry {
    machine_path: Mutex<Option<RegPathValue>>,
    user_path: Mutex<Option<RegPathValue>>,
    broadcast_count: AtomicUsize,
}

impl FakeRegistry {
    fn with_paths(machine: Option<RegPathValue>, user: Option<RegPathValue>) -> Self {
        Self {
            machine_path: Mutex::new(machine),
            user_path: Mutex::new(user),
            broadcast_count: AtomicUsize::new(0),
        }
    }

    fn user_value(&self) -> Option<RegPathValue> {
        self.user_path.lock().unwrap().clone()
    }

    fn broadcasts(&self) -> usize {
        self.broadcast_count.load(Ordering::SeqCst)
    }
}

impl PathRegistry for FakeRegistry {
    fn read_machine_path(&self) -> Result<Option<RegPathValue>, UiError> {
        Ok(self.machine_path.lock().unwrap().clone())
    }

    fn read_user_path(&self) -> Result<Option<RegPathValue>, UiError> {
        Ok(self.user_path.lock().unwrap().clone())
    }

    fn write_user_path(&self, value: &RegPathValue) -> Result<(), UiError> {
        *self.user_path.lock().unwrap() = Some(value.clone());
        Ok(())
    }

    fn broadcast_environment_change(&self) -> Result<(), UiError> {
        self.broadcast_count.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}

/// テスト用の偽 HTTP クライアント（本物の GitHub に繋がず、呼び出し URL を記録する）。
#[derive(Default)]
struct FakeHttpClient {
    routes: Mutex<HashMap<String, HttpResponse>>,
    requested_urls: Mutex<Vec<String>>,
}

impl FakeHttpClient {
    fn add_route(&self, url: &str, response: HttpResponse) {
        self.routes
            .lock()
            .unwrap()
            .insert(url.to_string(), response);
    }

    fn requested(&self) -> Vec<String> {
        self.requested_urls.lock().unwrap().clone()
    }
}

impl HttpClient for FakeHttpClient {
    fn get(
        &self,
        url: &str,
        _timeout: Duration,
        max_bytes: usize,
    ) -> Result<HttpResponse, UiError> {
        self.requested_urls.lock().unwrap().push(url.to_string());
        let resp = self
            .routes
            .lock()
            .unwrap()
            .get(url)
            .cloned()
            .ok_or_else(|| {
                UiError::new(ErrorCode::SetupFailed, format!("unexpected URL: {url}"))
            })?;
        if resp.body.len() > max_bytes {
            return Err(UiError::new(
                ErrorCode::SetupFailed,
                "response body exceeded max_bytes",
            ));
        }
        Ok(resp)
    }
}

type CaptureHandler = Box<dyn Fn(&ExecRequest) -> Result<ExecOutput, ExecError> + Send + Sync>;
type StreamingHandler = Box<
    dyn Fn(
            &StreamingRequest,
            &AtomicBool,
            &mut dyn FnMut(&str),
        ) -> Result<StreamingOutcome, ExecError>
        + Send
        + Sync,
>;

/// テスト用の偽コマンドランナー（`git config` / `vswhere` / `rustup` / `npm` 等の差し替え用）。
struct FakeCommandRunner {
    capture_calls: Mutex<Vec<(String, Vec<String>)>>,
    streaming_calls: Mutex<Vec<(String, Vec<String>)>>,
    capture_handler: CaptureHandler,
    streaming_handler: StreamingHandler,
}

impl FakeCommandRunner {
    fn new(
        capture_handler: impl Fn(&ExecRequest) -> Result<ExecOutput, ExecError> + Send + Sync + 'static,
        streaming_handler: impl Fn(
                &StreamingRequest,
                &AtomicBool,
                &mut dyn FnMut(&str),
            ) -> Result<StreamingOutcome, ExecError>
            + Send
            + Sync
            + 'static,
    ) -> Self {
        Self {
            capture_calls: Mutex::new(Vec::new()),
            streaming_calls: Mutex::new(Vec::new()),
            capture_handler: Box::new(capture_handler),
            streaming_handler: Box::new(streaming_handler),
        }
    }
}

impl SetupCommandRunner for FakeCommandRunner {
    fn run_capture(&self, req: &ExecRequest) -> Result<ExecOutput, ExecError> {
        self.capture_calls
            .lock()
            .unwrap()
            .push((req.program.clone(), req.args.clone()));
        (self.capture_handler)(req)
    }

    fn run_streaming(
        &self,
        req: &StreamingRequest,
        cancel: &AtomicBool,
        on_line: &mut dyn FnMut(&str),
    ) -> Result<StreamingOutcome, ExecError> {
        self.streaming_calls
            .lock()
            .unwrap()
            .push((req.program.clone(), req.args.clone()));
        (self.streaming_handler)(req, cancel, on_line)
    }
}

#[test]
fn known_locations_resolve_all_new_tools_in_isolated_temp_dirs() {
    let tmp = tempdir().unwrap();
    let env = IsolatedEnv::from_root(tmp.path());

    let local = PathBuf::from(env.get_var("LOCALAPPDATA").unwrap());
    let profile = PathBuf::from(env.get_var("USERPROFILE").unwrap());
    let pf = PathBuf::from(env.get_var("ProgramFiles").unwrap());

    let cargo = create_file(&profile, ".cargo/bin/cargo.exe", b"");
    let rustup = create_file(&profile, ".cargo/bin/rustup.exe", b"");
    let go = create_file(&pf, "Go/bin/go.exe", b"");
    let node = create_file(&pf, "nodejs/node.exe", b"");
    let npm = create_file(&pf, "nodejs/npm.cmd", b"");
    let wt = create_file(&local, "Microsoft/WindowsApps/wt.exe", b"");
    let winget = create_file(&local, "Microsoft/WindowsApps/winget.exe", b"");
    let reifu_go = create_file(&profile, "go/bin/reifu.exe", b"old");
    let reifu_local = create_file(&local, "Programs/reifu/reifu.exe", b"new");

    let resolve = |program: &str| {
        resolve_executable_with(
            program,
            |k| env.get_var(k),
            |p| env.canonical_file(p),
            |p| env.directory_names(p),
        )
        .unwrap()
    };

    for (cmd, expected) in [
        ("cargo", &cargo),
        ("rustup", &rustup),
        ("go", &go),
        ("node", &node),
        ("npm", &npm),
        ("wt", &wt),
        ("wt.exe", &wt),
        ("winget", &winget),
        ("winget.exe", &winget),
    ] {
        let found = resolve(cmd);
        assert_eq!(found.source, ExecutableSource::Known, "for {cmd}");
        assert_eq!(
            found.path,
            env.canonical_file(expected).unwrap(),
            "for {cmd}"
        );
    }

    // reifu は %LOCALAPPDATA%\Programs\reifu\reifu.exe が %USERPROFILE%\go\bin\reifu.exe より優先される
    let found_reifu = resolve("reifu");
    assert_eq!(found_reifu.source, ExecutableSource::Known);
    assert_eq!(found_reifu.path, env.canonical_file(&reifu_local).unwrap());

    fs::remove_file(&reifu_local).unwrap();
    let fallback_reifu = resolve("reifu");
    assert_eq!(fallback_reifu.path, env.canonical_file(&reifu_go).unwrap());
}

#[test]
fn check_all_and_set_git_identity_use_injected_probes_and_commands() {
    let tmp = tempdir().unwrap();
    let env = Arc::new(IsolatedEnv::from_root(tmp.path()));
    let pf = PathBuf::from(env.get_var("ProgramFiles").unwrap());
    let pf86 = PathBuf::from(env.get_var("ProgramFiles(x86)").unwrap());
    let profile = PathBuf::from(env.get_var("USERPROFILE").unwrap());
    let local = PathBuf::from(env.get_var("LOCALAPPDATA").unwrap());

    create_file(&pf, "Git/cmd/git.exe", b"");
    create_file(&local, "Programs/reifu/reifu.exe", b"");
    create_file(&profile, ".cargo/bin/cargo.exe", b"");
    create_file(&profile, ".cargo/bin/rustup.exe", b"");
    create_file(&pf86, "Microsoft Visual Studio/Installer/vswhere.exe", b"");
    create_file(&local, "Microsoft/WindowsApps/winget.exe", b"");
    create_file(&local, "agy/bin/agy.exe", b"");

    let git_name = Arc::new(Mutex::new(Option::<String>::None));
    let git_email = Arc::new(Mutex::new(Option::<String>::None));
    let msvc_installed = Arc::new(AtomicBool::new(false));
    let git_writes = Arc::new(Mutex::new(Vec::new()));
    let writes_ref = Arc::clone(&git_writes);

    let name_ref = Arc::clone(&git_name);
    let email_ref = Arc::clone(&git_email);
    let msvc_ref = Arc::clone(&msvc_installed);

    let runner = Arc::new(FakeCommandRunner::new(
        move |req| {
            let prog = req.program.to_ascii_lowercase();
            if prog.ends_with("vswhere.exe") {
                let stdout = if msvc_ref.load(Ordering::SeqCst) {
                    r"C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools".to_string()
                } else {
                    String::new()
                };
                return Ok(ExecOutput {
                    exit_code: Some(0),
                    stdout,
                    stderr: String::new(),
                });
            }
            if prog.ends_with("git.exe") {
                if req.args == ["config", "--global", "--get", "user.name"] {
                    return match name_ref.lock().unwrap().clone() {
                        Some(v) => Ok(ExecOutput {
                            exit_code: Some(0),
                            stdout: format!("{v}\n"),
                            stderr: String::new(),
                        }),
                        None => Ok(ExecOutput {
                            exit_code: Some(1),
                            stdout: String::new(),
                            stderr: String::new(),
                        }),
                    };
                }
                if req.args == ["config", "--global", "--get", "user.email"] {
                    return match email_ref.lock().unwrap().clone() {
                        Some(v) => Ok(ExecOutput {
                            exit_code: Some(0),
                            stdout: format!("{v}\n"),
                            stderr: String::new(),
                        }),
                        None => Ok(ExecOutput {
                            exit_code: Some(1),
                            stdout: String::new(),
                            stderr: String::new(),
                        }),
                    };
                }
                if req.args.len() == 4
                    && req.args[0] == "config"
                    && req.args[1] == "--global"
                    && req.args[2] == "user.name"
                {
                    writes_ref.lock().unwrap().push(req.args.clone());
                    *name_ref.lock().unwrap() = Some(req.args[3].clone());
                    return Ok(ExecOutput {
                        exit_code: Some(0),
                        stdout: String::new(),
                        stderr: String::new(),
                    });
                }
                if req.args.len() == 4
                    && req.args[0] == "config"
                    && req.args[1] == "--global"
                    && req.args[2] == "user.email"
                {
                    writes_ref.lock().unwrap().push(req.args.clone());
                    *email_ref.lock().unwrap() = Some(req.args[3].clone());
                    return Ok(ExecOutput {
                        exit_code: Some(0),
                        stdout: String::new(),
                        stderr: String::new(),
                    });
                }
            }
            if req.program.ends_with("reifu.exe") && req.args == ["version", "--json"] {
                return Ok(ExecOutput {
                    exit_code: Some(0),
                    stdout: r#"{"version":"0.10.0"}"#.into(),
                    stderr: String::new(),
                });
            }
            panic!("unexpected capture command: {} {:?}", req.program, req.args);
        },
        |_req, _cancel, _on_line| Ok(StreamingOutcome::Exited(Some(0))),
    ));

    let service = SetupService::with_deps(
        env,
        Arc::new(FakeRegistry::default()),
        Arc::new(FakeHttpClient::default()),
        runner,
    );

    let config = Config::default();
    let initial = service.check_all(&config);
    assert!(initial.has_missing_required);
    assert_eq!(
        initial
            .items
            .iter()
            .find(|i| i.id == SetupItemId::GitIdentity)
            .unwrap()
            .status,
        SetupItemStatus::Missing
    );
    assert_eq!(
        initial
            .items
            .iter()
            .find(|i| i.id == SetupItemId::Rust)
            .unwrap()
            .status,
        SetupItemStatus::Missing
    );
    assert_eq!(
        initial
            .items
            .iter()
            .find(|i| i.id == SetupItemId::AgentAntigravity)
            .unwrap()
            .status,
        SetupItemStatus::Ok
    );

    // Git の名前・メールアドレスを設定すると必須が満たされる
    let after_git = service
        .set_git_identity(&config, "  Alice  ", "  alice@users.noreply.github.com ")
        .unwrap();
    assert!(!after_git.has_missing_required);
    assert_eq!(after_git.git_identity_name.as_deref(), Some("Alice"));
    assert_eq!(
        after_git.git_identity_email.as_deref(),
        Some("alice@users.noreply.github.com")
    );

    let changed = service
        .set_git_identity(&config, "Bob", "you@example.com")
        .unwrap();
    assert_eq!(changed.git_identity_name.as_deref(), Some("Bob"));
    assert_eq!(
        changed.git_identity_email.as_deref(),
        Some("you@example.com")
    );
    assert_eq!(
        *git_writes.lock().unwrap(),
        [
            ["config", "--global", "user.name", "Alice"],
            [
                "config",
                "--global",
                "user.email",
                "alice@users.noreply.github.com"
            ],
            ["config", "--global", "user.name", "Bob"],
            ["config", "--global", "user.email", "you@example.com"],
        ]
    );
    let unchanged = service
        .set_git_identity(&config, " Bob ", "you@example.com")
        .unwrap();
    assert_eq!(changed, unchanged);
    assert_eq!(git_writes.lock().unwrap().len(), 4);

    // vswhere が MSVC ツールを返すようになると Rust も ok になる
    msvc_installed.store(true, Ordering::SeqCst);
    let after_msvc = service.check_all(&config);
    assert_eq!(
        after_msvc
            .items
            .iter()
            .find(|i| i.id == SetupItemId::Rust)
            .unwrap()
            .status,
        SetupItemStatus::Ok
    );
}

#[test]
fn user_path_append_preserves_reg_type_and_handles_dedup_and_trailing_semicolon() {
    let tmp = tempdir().unwrap();
    let env = IsolatedEnv::from_root(tmp.path());
    let target = format!(r"{}\Programs\reifu", env.get_var("LOCALAPPDATA").unwrap());

    // REG_SZ を保つ・末尾の `;` を二重にしない
    let reg_sz = FakeRegistry::with_paths(
        None,
        Some(RegPathValue {
            value: r"C:\Tools;".into(),
            kind: RegPathKind::RegSz,
        }),
    );
    assert!(append_dir_to_user_path(&reg_sz, &env, &target).unwrap());
    let written = reg_sz.user_value().unwrap();
    assert_eq!(written.kind, RegPathKind::RegSz);
    assert_eq!(written.value, format!(r"C:\Tools;{target}"));
    assert_eq!(reg_sz.broadcasts(), 1);

    // すでに含まれていれば書き換えず WM_SETTINGCHANGE も送らない
    assert!(!append_dir_to_user_path(&reg_sz, &env, &target).unwrap());
    assert_eq!(reg_sz.broadcasts(), 1);

    // REG_EXPAND_SZ を保ち、%LOCALAPPDATA% 表記の重複も検出する
    let reg_expand = FakeRegistry::with_paths(
        None,
        Some(RegPathValue {
            value: r"%LOCALAPPDATA%\Programs\reifu".into(),
            kind: RegPathKind::RegExpandSz,
        }),
    );
    assert!(!append_dir_to_user_path(&reg_expand, &env, &target).unwrap());
    assert_eq!(reg_expand.broadcasts(), 0);
    assert_eq!(
        reg_expand.user_value().unwrap().kind,
        RegPathKind::RegExpandSz
    );

    // 未設定なら REG_EXPAND_SZ で新規作成
    let reg_empty = FakeRegistry::default();
    assert!(append_dir_to_user_path(&reg_empty, &env, &target).unwrap());
    let created = reg_empty.user_value().unwrap();
    assert_eq!(created.kind, RegPathKind::RegExpandSz);
    assert_eq!(created.value, target);
    assert_eq!(reg_empty.broadcasts(), 1);
}

#[test]
fn refresh_process_path_joins_machine_then_user_expands_vars_and_adds_existing_cargo_npm() {
    let tmp = tempdir().unwrap();
    let env = IsolatedEnv::from_root(tmp.path());
    let cargo_bin = PathBuf::from(env.get_var("USERPROFILE").unwrap()).join(r".cargo\bin");
    let npm_bin = PathBuf::from(env.get_var("APPDATA").unwrap()).join("npm");
    fs::create_dir_all(&cargo_bin).unwrap();
    fs::create_dir_all(&npm_bin).unwrap();

    let reg = FakeRegistry::with_paths(
        Some(RegPathValue {
            value: r"%SystemRoot%\System32;C:\MachineTools".into(),
            kind: RegPathKind::RegExpandSz,
        }),
        Some(RegPathValue {
            value: r"%LOCALAPPDATA%\Programs\reifu".into(),
            kind: RegPathKind::RegExpandSz,
        }),
    );

    let updated = refresh_process_path(&reg, &env).unwrap();
    assert_eq!(env.current_path(), updated);
    let parts: Vec<&str> = updated.split(';').collect();
    assert_eq!(parts[0], r"C:\FakeWindows\System32");
    assert_eq!(parts[1], r"C:\MachineTools");
    assert_eq!(
        parts[2],
        format!(r"{}\Programs\reifu", env.get_var("LOCALAPPDATA").unwrap())
    );
    assert_eq!(parts[3], cargo_bin.to_string_lossy());
    assert_eq!(parts[4], npm_bin.to_string_lossy());
}

/// `PATH` を読めない偽レジストリ（受け継いだ `PATH` を残すことの確認用）。
struct FailingReadRegistry;

impl PathRegistry for FailingReadRegistry {
    fn read_machine_path(&self) -> Result<Option<RegPathValue>, UiError> {
        Err(UiError::new(
            ErrorCode::ConfigInvalid,
            "machine PATH unavailable",
        ))
    }

    fn read_user_path(&self) -> Result<Option<RegPathValue>, UiError> {
        Ok(None)
    }

    fn write_user_path(&self, _value: &RegPathValue) -> Result<(), UiError> {
        unreachable!("refresh must not write the registry")
    }

    fn broadcast_environment_change(&self) -> Result<(), UiError> {
        unreachable!("refresh must not broadcast")
    }
}

fn path_service(env: Arc<IsolatedEnv>, registry: Arc<dyn PathRegistry>) -> SetupService {
    SetupService::with_deps(
        env,
        registry,
        Arc::new(FakeHttpClient::default()),
        Arc::new(FakeCommandRunner::new(
            |req| panic!("unexpected capture command: {} {:?}", req.program, req.args),
            |_req, _cancel, _on_line| Ok(StreamingOutcome::Exited(Some(0))),
        )),
    )
}

#[test]
fn refresh_for_config_replaces_stale_inherited_path_and_adds_known_agent_dirs_once() {
    let tmp = tempdir().unwrap();
    let env = Arc::new(IsolatedEnv::from_root(tmp.path()));
    // 受け継いだ PATH は Node.js と npm を入れる前の古い値（010 §1）。
    env.set_path(r"C:\Stale");
    let node_dir = PathBuf::from(env.get_var("ProgramFiles").unwrap()).join("nodejs");
    fs::create_dir_all(&node_dir).unwrap();
    let npm_bin = PathBuf::from(env.get_var("APPDATA").unwrap()).join("npm");
    create_file(&npm_bin, "codex.cmd", b"");
    let agy = create_file(
        Path::new(&env.get_var("LOCALAPPDATA").unwrap()),
        "agy/bin/agy.exe",
        b"",
    );
    let agy_dir = dunce::canonicalize(agy.parent().unwrap())
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let registry = Arc::new(FakeRegistry::with_paths(
        Some(RegPathValue {
            value: format!(r"%SystemRoot%\System32;{}", node_dir.display()),
            kind: RegPathKind::RegExpandSz,
        }),
        None,
    ));
    let service = path_service(env.clone(), registry);
    let config = Config::default();
    assert!(config
        .agents
        .iter()
        .any(|agent| agent.command.first().map(String::as_str) == Some("agy")));

    let first = service.refresh_path_for_config(&config).unwrap();
    assert_eq!(env.current_path(), first);
    let parts: Vec<&str> = first.split(';').collect();
    assert!(!parts.contains(&r"C:\Stale"), "{first}");
    assert_eq!(parts[0], r"C:\FakeWindows\System32");
    assert_eq!(parts[1], node_dir.to_string_lossy());
    assert!(
        parts.contains(&npm_bin.to_string_lossy().as_ref()),
        "{first}"
    );
    assert_eq!(
        parts
            .iter()
            .filter(|part| part.eq_ignore_ascii_case(&agy_dir))
            .count(),
        1,
        "{first}"
    );
    assert_eq!(parts.last().copied(), Some(agy_dir.as_str()), "{first}");
    // npm の codex.cmd は組み立てた PATH で見つかるので、同じフォルダーは足さない。
    assert_eq!(
        parts
            .iter()
            .filter(|part| part.eq_ignore_ascii_case(&npm_bin.to_string_lossy()))
            .count(),
        1,
        "{first}"
    );

    let second = service.refresh_path_for_config(&config).unwrap();
    assert_eq!(second, first);
}

#[test]
fn refresh_for_config_keeps_inherited_path_when_registry_cannot_be_read() {
    let tmp = tempdir().unwrap();
    let env = Arc::new(IsolatedEnv::from_root(tmp.path()));
    env.set_path(r"C:\Inherited");
    let service = path_service(env.clone(), Arc::new(FailingReadRegistry));
    assert!(service.refresh_path_for_config(&Config::default()).is_err());
    service.refresh_path_or_log(&Config::default());
    assert_eq!(env.current_path(), r"C:\Inherited");
}

#[test]
fn reifu_download_verifies_checksum_extracts_only_reifu_exe_and_handles_redirects() {
    let tmp = tempdir().unwrap();
    let env = IsolatedEnv::from_root(tmp.path());
    let reg = FakeRegistry::with_paths(
        None,
        Some(RegPathValue {
            value: r"C:\Existing".into(),
            kind: RegPathKind::RegExpandSz,
        }),
    );
    let http = Arc::new(FakeHttpClient::default());

    let exe_payload = b"MZ-fake-reifu-binary";
    let zip_bytes = make_zip(&[
        ("README.md", b"# reifu"),
        ("LICENSE", b"MIT"),
        ("reifu.exe", exe_payload),
    ]);
    let sha = sha256_hex(&zip_bytes);

    let zip_url =
        "https://github.com/withnic/reifu/releases/download/v1.2.3/reifu_1.2.3_windows_amd64.zip";
    let redirected_zip_url = "https://objects.githubusercontent.com/releases/reifu.zip";
    let checksums_url = "https://github.com/withnic/reifu/releases/download/v1.2.3/checksums.txt";
    let redirected_checksums_url =
        "https://release-assets.githubusercontent.com/releases/checksums.txt";

    let release_json = json!({
        "tag_name": "v1.2.3",
        "assets": [
            { "name": "reifu_1.2.3_windows_amd64.zip", "browser_download_url": zip_url },
            { "name": "reifu_1.2.3_windows_arm64.zip", "browser_download_url": "https://github.com/withnic/reifu/releases/download/v1.2.3/reifu_1.2.3_windows_arm64.zip" },
            { "name": "checksums.txt", "browser_download_url": checksums_url }
        ]
    })
    .to_string();

    http.add_route(
        REIFU_LATEST_RELEASE_URL,
        HttpResponse {
            status: 200,
            location: None,
            body: release_json.clone().into_bytes(),
        },
    );
    http.add_route(
        checksums_url,
        HttpResponse {
            status: 302,
            location: Some(redirected_checksums_url.into()),
            body: Vec::new(),
        },
    );
    http.add_route(
        redirected_checksums_url,
        HttpResponse {
            status: 200,
            location: None,
            body: format!("{sha}  reifu_1.2.3_windows_amd64.zip\n").into_bytes(),
        },
    );
    http.add_route(
        zip_url,
        HttpResponse {
            status: 302,
            location: Some(redirected_zip_url.into()),
            body: Vec::new(),
        },
    );
    http.add_route(
        redirected_zip_url,
        HttpResponse {
            status: 200,
            location: None,
            body: zip_bytes,
        },
    );

    let cancel = AtomicBool::new(false);
    let mut logs = Vec::new();
    let installed_path = install_reifu_from_release(
        http.as_ref(),
        &reg,
        &env,
        ReifuArch::Amd64,
        Duration::from_secs(60),
        &cancel,
        &mut |line| logs.push(line.to_string()),
    )
    .expect("reifu install should succeed");

    let expected_dir = PathBuf::from(env.get_var("LOCALAPPDATA").unwrap()).join(r"Programs\reifu");
    let expected_exe = expected_dir.join("reifu.exe");
    assert_eq!(PathBuf::from(&installed_path), expected_exe);
    assert_eq!(fs::read(&expected_exe).unwrap(), exe_payload);
    // ほかのファイル（README.md / LICENSE / .tmp）は置かれていない
    let dir_entries: Vec<String> = fs::read_dir(&expected_dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    assert_eq!(dir_entries, vec!["reifu.exe"]);

    // ユーザー PATH に追加され WM_SETTINGCHANGE が送られている
    let user_path = reg.user_value().unwrap();
    assert_eq!(user_path.kind, RegPathKind::RegExpandSz);
    assert!(user_path
        .value
        .ends_with(&expected_dir.to_string_lossy().into_owned()));
    assert_eq!(reg.broadcasts(), 1);
    assert!(!logs.is_empty());

    let legacy_exe = tmp.path().join("reifu.exe");
    fs::write(&legacy_exe, b"MZ-old-reifu").unwrap();
    let runner = FakeCommandRunner::new(
        move |request| {
            let stdout = match request.args.as_slice() {
                [command, flag] if command == "version" && flag == "--json" => {
                    let data = fs::read(&request.program).unwrap();
                    if data == exe_payload {
                        json!({"version": "1.2.3"}).to_string()
                    } else {
                        assert_eq!(data, b"MZ-old-reifu");
                        json!({"version": "0.8.9"}).to_string()
                    }
                }
                [command, target] if command == "help" && target == "version" => {
                    "version --json".into()
                }
                other => panic!("unexpected command: {other:?}"),
            };
            Ok(ExecOutput {
                exit_code: Some(0),
                stdout,
                stderr: String::new(),
            })
        },
        |_, _, _| panic!("unexpected streaming request"),
    );
    let reg = Arc::new(reg);
    let service =
        SetupService::with_deps(Arc::new(env), reg.clone(), http.clone(), Arc::new(runner))
            .with_arch(ReifuArch::Amd64);
    let mut config = Config::default();
    config.general.reifu_path = legacy_exe.to_string_lossy().into_owned();
    let checked = service.check_reifu_update(&config).unwrap();
    assert!(checked.required);
    http.add_route(
        REIFU_LATEST_RELEASE_URL,
        HttpResponse {
            status: 200,
            location: None,
            body: release_json
                .replace(r#""tag_name":"v1.2.3""#, r#""tag_name":"v0.8.8""#)
                .into_bytes(),
        },
    );
    assert!(service
        .update_reifu(&config)
        .unwrap_err()
        .message
        .contains("以上の配布物を確認"));
    assert_eq!(fs::read(&legacy_exe).unwrap(), b"MZ-old-reifu");
    http.add_route(
        REIFU_LATEST_RELEASE_URL,
        HttpResponse {
            status: 200,
            location: None,
            body: release_json.into_bytes(),
        },
    );
    http.add_route(
        redirected_checksums_url,
        HttpResponse {
            status: 200,
            location: None,
            body: format!("{}  reifu_1.2.3_windows_amd64.zip\n", "0".repeat(64)).into_bytes(),
        },
    );
    assert!(service
        .update_reifu(&config)
        .unwrap_err()
        .message
        .contains("SHA-256"));
    assert_eq!(fs::read(&legacy_exe).unwrap(), b"MZ-old-reifu");
    http.add_route(
        redirected_checksums_url,
        HttpResponse {
            status: 200,
            location: None,
            body: format!("{sha}  reifu_1.2.3_windows_amd64.zip\n").into_bytes(),
        },
    );
    assert_eq!(
        service.update_reifu(&config).unwrap(),
        "reifu を v1.2.3 に更新しました"
    );
    assert_eq!(fs::read(&legacy_exe).unwrap(), exe_payload);
    assert_eq!(reg.broadcasts(), 1);
}

#[test]
fn reifu_download_rejects_bad_checksum_missing_checksums_disallowed_redirect_and_bad_zip() {
    // 1. チェックサム不一致は何も置かずに失敗
    {
        let tmp = tempdir().unwrap();
        let env = IsolatedEnv::from_root(tmp.path());
        let reg = FakeRegistry::default();
        let http = FakeHttpClient::default();

        let zip_bytes = make_zip(&[("reifu.exe", b"binary")]);
        let zip_url =
            "https://github.com/withnic/reifu/releases/download/v1/reifu_1_windows_amd64.zip";
        let checksums_url = "https://github.com/withnic/reifu/releases/download/v1/checksums.txt";
        http.add_route(
            REIFU_LATEST_RELEASE_URL,
            HttpResponse {
                status: 200,
                location: None,
                body: json!({
                    "assets": [
                        { "name": "reifu_1_windows_amd64.zip", "browser_download_url": zip_url },
                        { "name": "checksums.txt", "browser_download_url": checksums_url }
                    ]
                })
                .to_string()
                .into_bytes(),
            },
        );
        http.add_route(
            checksums_url,
            HttpResponse {
                status: 200,
                location: None,
                body: format!("{}  reifu_1_windows_amd64.zip\n", "0".repeat(64)).into_bytes(),
            },
        );
        http.add_route(
            zip_url,
            HttpResponse {
                status: 200,
                location: None,
                body: zip_bytes,
            },
        );

        let err = install_reifu_from_release(
            &http,
            &reg,
            &env,
            ReifuArch::Amd64,
            Duration::from_secs(30),
            &AtomicBool::new(false),
            &mut |_| {},
        )
        .unwrap_err();
        assert_eq!(err.code, ErrorCode::SetupFailed);
        assert!(err.message.contains("チェックサム"));
        let dest_exe =
            PathBuf::from(env.get_var("LOCALAPPDATA").unwrap()).join(r"Programs\reifu\reifu.exe");
        assert!(!dest_exe.exists());
        assert_eq!(reg.broadcasts(), 0);
    }

    // 2. 許可していないホストへのリダイレクトはアクセス前に拒否する
    {
        let tmp = tempdir().unwrap();
        let env = IsolatedEnv::from_root(tmp.path());
        let reg = FakeRegistry::default();
        let http = FakeHttpClient::default();

        let zip_url =
            "https://github.com/withnic/reifu/releases/download/v1/reifu_1_windows_amd64.zip";
        let checksums_url = "https://github.com/withnic/reifu/releases/download/v1/checksums.txt";
        http.add_route(
            REIFU_LATEST_RELEASE_URL,
            HttpResponse {
                status: 200,
                location: None,
                body: json!({
                    "assets": [
                        { "name": "reifu_1_windows_amd64.zip", "browser_download_url": zip_url },
                        { "name": "checksums.txt", "browser_download_url": checksums_url }
                    ]
                })
                .to_string()
                .into_bytes(),
            },
        );
        http.add_route(
            checksums_url,
            HttpResponse {
                status: 302,
                location: Some("https://evil.example.com/checksums.txt".into()),
                body: Vec::new(),
            },
        );

        let err = install_reifu_from_release(
            &http,
            &reg,
            &env,
            ReifuArch::Amd64,
            Duration::from_secs(30),
            &AtomicBool::new(false),
            &mut |_| {},
        )
        .unwrap_err();
        assert_eq!(err.code, ErrorCode::SetupFailed);
        assert!(
            !http
                .requested()
                .iter()
                .any(|u| u.contains("evil.example.com")),
            "disallowed redirect target must never be contacted"
        );
    }

    // 3. zip 内の `..`（reifu.exe より後ろにある場合も含む）や絶対パス、サイズ上限超過を拒否する
    let traversal_zip = make_zip(&[("../evil.exe", b"x"), ("reifu.exe", b"ok")]);
    assert!(extract_reifu_exe_from_zip(&traversal_zip, 1024).is_err());

    let trailing_traversal_zip = make_zip(&[("reifu.exe", b"ok"), ("sub/../../evil.exe", b"x")]);
    assert!(extract_reifu_exe_from_zip(&trailing_traversal_zip, 1024).is_err());

    let absolute_zip = make_zip(&[("/abs/reifu.exe", b"x"), ("reifu.exe", b"ok")]);
    assert!(extract_reifu_exe_from_zip(&absolute_zip, 1024).is_err());

    let drive_zip = make_zip(&[(r"C:\reifu.exe", b"x")]);
    assert!(extract_reifu_exe_from_zip(&drive_zip, 1024).is_err());

    let oversized_zip = make_zip(&[("reifu.exe", &[0u8; 2048])]);
    assert!(extract_reifu_exe_from_zip(&oversized_zip, 1024).is_err());

    // 4. checksums.txt がリリースにない・対象項目がない場合は何も置かずに失敗
    {
        let tmp = tempdir().unwrap();
        let env = IsolatedEnv::from_root(tmp.path());
        let reg = FakeRegistry::default();
        let http = FakeHttpClient::default();

        let zip_url =
            "https://github.com/withnic/reifu/releases/download/v1/reifu_1_windows_amd64.zip";
        let checksums_url = "https://github.com/withnic/reifu/releases/download/v1/checksums.txt";
        http.add_route(
            REIFU_LATEST_RELEASE_URL,
            HttpResponse {
                status: 200,
                location: None,
                body: json!({
                    "assets": [
                        { "name": "reifu_1_windows_amd64.zip", "browser_download_url": zip_url },
                        { "name": "checksums.txt", "browser_download_url": checksums_url }
                    ]
                })
                .to_string()
                .into_bytes(),
            },
        );
        http.add_route(
            checksums_url,
            HttpResponse {
                status: 200,
                location: None,
                body: format!("{}  other_file.zip\n", "a".repeat(64)).into_bytes(),
            },
        );

        let err = install_reifu_from_release(
            &http,
            &reg,
            &env,
            ReifuArch::Amd64,
            Duration::from_secs(30),
            &AtomicBool::new(false),
            &mut |_| {},
        )
        .unwrap_err();
        assert_eq!(err.code, ErrorCode::SetupFailed);
        let dest_exe =
            PathBuf::from(env.get_var("LOCALAPPDATA").unwrap()).join(r"Programs\reifu\reifu.exe");
        assert!(!dest_exe.exists());
        assert_eq!(reg.broadcasts(), 0);
    }
}

#[test]
fn install_flow_with_fake_winget_verifies_args_recheck_already_installed_and_missing_after_success()
{
    let tmp = tempdir().unwrap();
    let env = Arc::new(IsolatedEnv::from_root(tmp.path()));
    let local = PathBuf::from(env.get_var("LOCALAPPDATA").unwrap());
    let pf = PathBuf::from(env.get_var("ProgramFiles").unwrap());

    // fake-winget を隔離した %LOCALAPPDATA%\Microsoft\WindowsApps\winget.exe に配置
    let winget_dest = local.join(r"Microsoft\WindowsApps\winget.exe");
    fs::create_dir_all(winget_dest.parent().unwrap()).unwrap();
    fs::copy(fake_winget_exe(), &winget_dest).unwrap();

    let go_dest = pf.join(r"Go\bin\go.exe");
    let args_file = tmp.path().join("winget_args.json");
    let reg = Arc::new(FakeRegistry::with_paths(
        Some(RegPathValue {
            value: r"C:\MachineBin".into(),
            kind: RegPathKind::RegExpandSz,
        }),
        Some(RegPathValue {
            value: r"C:\UserBin".into(),
            kind: RegPathKind::RegExpandSz,
        }),
    ));

    // 1. 正常導入: Go を入れて PATH を取り直し、再確認で ok になる
    let service = SetupService::with_deps(
        Arc::clone(&env) as Arc<dyn SetupEnv>,
        Arc::clone(&reg) as Arc<dyn PathRegistry>,
        Arc::new(FakeHttpClient::default()),
        Arc::new(OsSetupCommandRunner),
    )
    .with_extra_env(vec![
        ("FAKE_WINGET_SCENARIO".into(), "ok".into()),
        (
            "FAKE_WINGET_ARGS_FILE".into(),
            args_file.to_string_lossy().into_owned(),
        ),
        (
            "FAKE_WINGET_CREATE_FILE".into(),
            go_dest.to_string_lossy().into_owned(),
        ),
    ]);

    let config = Config::default();
    let mut logs = Vec::new();
    let outcome = service
        .install_item(SetupItemId::Go, &config, &mut |line| {
            logs.push(line.to_string())
        })
        .unwrap();

    assert!(!outcome.cancelled);
    assert_eq!(outcome.item.status, SetupItemStatus::Ok);
    assert!(logs.iter().any(|l| l.contains("Successfully installed")));
    assert_eq!(env.current_path(), r"C:\MachineBin;C:\UserBin");

    let recorded_args: Vec<String> =
        serde_json::from_str(&fs::read_to_string(&args_file).unwrap()).unwrap();
    assert_eq!(
        recorded_args,
        vec![
            "install",
            "--id",
            "GoLang.Go",
            "--exact",
            "--source",
            "winget",
            "--accept-package-agreements",
            "--accept-source-agreements",
            "--disable-interactivity",
        ]
    );

    // 2. 終了コード -1978335189（0x8A15002B、導入済みで更新なし）も成功として扱う
    let service_already = SetupService::with_deps(
        Arc::clone(&env) as Arc<dyn SetupEnv>,
        Arc::clone(&reg) as Arc<dyn PathRegistry>,
        Arc::new(FakeHttpClient::default()),
        Arc::new(OsSetupCommandRunner),
    )
    .with_extra_env(vec![
        ("FAKE_WINGET_SCENARIO".into(), "already_installed".into()),
        (
            "FAKE_WINGET_CREATE_FILE".into(),
            go_dest.to_string_lossy().into_owned(),
        ),
    ]);
    let outcome_already = service_already
        .install_item(SetupItemId::Go, &config, &mut |_| {})
        .unwrap();
    assert_eq!(outcome_already.item.status, SetupItemStatus::Ok);

    // 3. 成功の終了コード 0 で終わってもコマンドが見つからなければ failed + サインイン案内
    fs::remove_file(&go_dest).unwrap();
    let service_no_file = SetupService::with_deps(
        Arc::clone(&env) as Arc<dyn SetupEnv>,
        Arc::clone(&reg) as Arc<dyn PathRegistry>,
        Arc::new(FakeHttpClient::default()),
        Arc::new(OsSetupCommandRunner),
    )
    .with_extra_env(vec![(
        "FAKE_WINGET_SCENARIO".into(),
        "success_no_file".into(),
    )]);
    let outcome_missing = service_no_file
        .install_item(SetupItemId::Go, &config, &mut |_| {})
        .unwrap();
    assert_eq!(outcome_missing.item.status, SetupItemStatus::Failed);
    assert_eq!(
        outcome_missing.item.reason.as_deref(),
        Some(POST_INSTALL_NOT_FOUND_REASON)
    );

    // 4. 非ゼロ終了コードは failed
    let service_fail = SetupService::with_deps(
        Arc::clone(&env) as Arc<dyn SetupEnv>,
        Arc::clone(&reg) as Arc<dyn PathRegistry>,
        Arc::new(FakeHttpClient::default()),
        Arc::new(OsSetupCommandRunner),
    )
    .with_extra_env(vec![("FAKE_WINGET_SCENARIO".into(), "fail".into())]);
    let mut err_logs = Vec::new();
    let outcome_fail = service_fail
        .install_item(SetupItemId::Go, &config, &mut |l| {
            err_logs.push(l.to_string())
        })
        .unwrap();
    assert_eq!(outcome_fail.item.status, SetupItemStatus::Failed);
    assert!(err_logs
        .iter()
        .any(|l| l.contains("Installer failed with exit code 1")));
}

#[test]
fn install_flow_enforces_single_install_at_a_time_and_supports_cancel() {
    let tmp = tempdir().unwrap();
    let env = Arc::new(IsolatedEnv::from_root(tmp.path()));
    let local = PathBuf::from(env.get_var("LOCALAPPDATA").unwrap());

    let winget_dest = local.join(r"Microsoft\WindowsApps\winget.exe");
    fs::create_dir_all(winget_dest.parent().unwrap()).unwrap();
    fs::copy(fake_winget_exe(), &winget_dest).unwrap();

    let ready_file = tmp.path().join("ready.txt");
    let service = Arc::new(
        SetupService::with_deps(
            env,
            Arc::new(FakeRegistry::default()),
            Arc::new(FakeHttpClient::default()),
            Arc::new(OsSetupCommandRunner),
        )
        .with_extra_env(vec![
            ("FAKE_WINGET_SCENARIO".into(), "hang".into()),
            ("FAKE_WINGET_SLEEP_MS".into(), "30000".into()),
            (
                "FAKE_WINGET_READY_FILE".into(),
                ready_file.to_string_lossy().into_owned(),
            ),
        ]),
    );

    let config = Config::default();
    let svc_bg = Arc::clone(&service);
    let cfg_bg = config.clone();
    let handle = thread::spawn(move || svc_bg.install_item(SetupItemId::Go, &cfg_bg, &mut |_| {}));

    // fake-winget が起動するまで待つ
    let wait_deadline = Instant::now() + Duration::from_secs(10);
    while !ready_file.exists() {
        assert!(
            Instant::now() < wait_deadline,
            "fake-winget did not become ready in time"
        );
        thread::sleep(Duration::from_millis(20));
    }

    // 実行中に別の項目を入れようとすると Busy で拒否される（一度に 1 つだけ）
    assert_eq!(service.active_install(), Some(SetupItemId::Go));
    let busy_err = service
        .install_item(SetupItemId::NodeJs, &config, &mut |_| {})
        .unwrap_err();
    assert_eq!(busy_err.code, ErrorCode::Busy);

    // 中止を呼ぶと即座に子プロセスを終わらせて戻ってくる
    let cancel_started = Instant::now();
    assert!(service.cancel_install());
    let outcome = handle.join().unwrap().unwrap();
    assert!(outcome.cancelled);
    assert!(
        cancel_started.elapsed() < Duration::from_secs(5),
        "cancel took too long: {:?}",
        cancel_started.elapsed()
    );
    assert_eq!(service.active_install(), None);
}

#[test]
fn rust_install_runs_rustup_winget_toolchain_and_build_tools_override_in_order() {
    let tmp = tempdir().unwrap();
    let env = Arc::new(IsolatedEnv::from_root(tmp.path()));
    let local = PathBuf::from(env.get_var("LOCALAPPDATA").unwrap());
    let profile = PathBuf::from(env.get_var("USERPROFILE").unwrap());
    let pf86 = PathBuf::from(env.get_var("ProgramFiles(x86)").unwrap());

    create_file(&local, "Microsoft/WindowsApps/winget.exe", b"");
    create_file(&pf86, "Microsoft Visual Studio/Installer/vswhere.exe", b"");

    let msvc_installed = Arc::new(AtomicBool::new(false));
    let msvc_capture = Arc::clone(&msvc_installed);
    let msvc_stream = Arc::clone(&msvc_installed);
    let profile_stream = profile.clone();

    let runner = Arc::new(FakeCommandRunner::new(
        move |req| {
            if req.program.to_ascii_lowercase().ends_with("vswhere.exe") {
                let stdout = if msvc_capture.load(Ordering::SeqCst) {
                    r"C:\VS\BuildTools".to_string()
                } else {
                    String::new()
                };
                return Ok(ExecOutput {
                    exit_code: Some(0),
                    stdout,
                    stderr: String::new(),
                });
            }
            Ok(ExecOutput {
                exit_code: Some(1),
                stdout: String::new(),
                stderr: String::new(),
            })
        },
        move |req, _cancel, on_line| {
            on_line(&format!("running {}", req.program));
            if req.args.iter().any(|a| a == "Rustlang.Rustup") {
                create_file(&profile_stream, ".cargo/bin/rustup.exe", b"");
            } else if req.program.to_ascii_lowercase().ends_with("rustup.exe") {
                create_file(&profile_stream, ".cargo/bin/cargo.exe", b"");
            } else if req
                .args
                .iter()
                .any(|a| a == "Microsoft.VisualStudio.2022.BuildTools")
            {
                msvc_stream.store(true, Ordering::SeqCst);
            }
            Ok(StreamingOutcome::Exited(Some(0)))
        },
    ));

    let service = SetupService::with_deps(
        env,
        Arc::new(FakeRegistry::default()),
        Arc::new(FakeHttpClient::default()),
        Arc::clone(&runner) as Arc<dyn SetupCommandRunner>,
    );

    let outcome = service
        .install_item(SetupItemId::Rust, &Config::default(), &mut |_| {})
        .unwrap();
    assert!(!outcome.cancelled);
    assert_eq!(outcome.item.status, SetupItemStatus::Ok);

    let calls = runner.streaming_calls.lock().unwrap();
    assert_eq!(calls.len(), 3);
    assert!(calls[0].1.contains(&"Rustlang.Rustup".to_string()));
    assert_eq!(
        calls[1].1,
        vec![
            "toolchain",
            "install",
            "stable",
            "--profile",
            "minimal",
            "-c",
            "rustfmt",
            "-c",
            "clippy",
        ]
    );
    assert!(calls[2]
        .1
        .contains(&"Microsoft.VisualStudio.2022.BuildTools".to_string()));
    assert!(calls[2].1.contains(&"--override".to_string()));
    assert!(calls[2].1.contains(&VS_BUILD_TOOLS_OVERRIDE.to_string()));
}

/// ユーザー PATH 書き込みだけ失敗する偽レジストリ。
struct FailingWriteRegistry;

impl PathRegistry for FailingWriteRegistry {
    fn read_machine_path(&self) -> Result<Option<RegPathValue>, UiError> {
        Ok(None)
    }

    fn read_user_path(&self) -> Result<Option<RegPathValue>, UiError> {
        Ok(None)
    }

    fn write_user_path(&self, _value: &RegPathValue) -> Result<(), UiError> {
        Err(UiError::new(
            ErrorCode::SetupFailed,
            "simulated registry write failure",
        ))
    }

    fn broadcast_environment_change(&self) -> Result<(), UiError> {
        Ok(())
    }
}

#[test]
fn reifu_install_reports_failure_when_user_path_registry_write_fails() {
    let tmp = tempdir().unwrap();
    let env = Arc::new(IsolatedEnv::from_root(tmp.path()));
    let http = Arc::new(FakeHttpClient::default());

    let zip_bytes = make_zip(&[("reifu.exe", b"MZ-fake-reifu")]);
    let sha = sha256_hex(&zip_bytes);
    let zip_url =
        "https://github.com/withnic/reifu/releases/download/v1.0.0/reifu_1.0.0_windows_amd64.zip";
    let checksums_url = "https://github.com/withnic/reifu/releases/download/v1.0.0/checksums.txt";
    http.add_route(
        REIFU_LATEST_RELEASE_URL,
        HttpResponse {
            status: 200,
            location: None,
            body: json!({
                "tag_name": "v1.0.0",
                "assets": [
                    { "name": "reifu_1.0.0_windows_amd64.zip", "browser_download_url": zip_url },
                    { "name": "checksums.txt", "browser_download_url": checksums_url }
                ]
            })
            .to_string()
            .into_bytes(),
        },
    );
    http.add_route(
        checksums_url,
        HttpResponse {
            status: 200,
            location: None,
            body: format!("{sha}  reifu_1.0.0_windows_amd64.zip\n").into_bytes(),
        },
    );
    http.add_route(
        zip_url,
        HttpResponse {
            status: 200,
            location: None,
            body: zip_bytes,
        },
    );

    let service = SetupService::with_deps(
        env,
        Arc::new(FailingWriteRegistry),
        http,
        Arc::new(OsSetupCommandRunner),
    )
    .with_arch(ReifuArch::Amd64);

    let outcome = service
        .install_item(SetupItemId::Reifu, &Config::default(), &mut |_| {})
        .unwrap();
    // reifu.exe がディスクに書かれていても、PATH 書き込みエラーは握りつぶされず Failed になる
    assert_eq!(outcome.item.status, SetupItemStatus::Failed);
    assert!(
        outcome
            .item
            .reason
            .as_deref()
            .is_some_and(|msg| msg.contains("simulated registry write failure")),
        "unexpected reason: {:?}",
        outcome.item.reason
    );
    assert!(outcome.report.has_missing_required);
}

#[test]
fn streaming_runner_handles_timeout_pre_cancel_and_batch_npm_install() {
    let tmp = tempdir().unwrap();
    let env = Arc::new(IsolatedEnv::from_root(tmp.path()));
    let local = PathBuf::from(env.get_var("LOCALAPPDATA").unwrap());
    let pf = PathBuf::from(env.get_var("ProgramFiles").unwrap());
    let appdata = PathBuf::from(env.get_var("APPDATA").unwrap());

    // 1. タイムアウト: hang する fake-winget が期限で打ち切られる
    let winget_dest = local.join(r"Microsoft\WindowsApps\winget.exe");
    fs::create_dir_all(winget_dest.parent().unwrap()).unwrap();
    fs::copy(fake_winget_exe(), &winget_dest).unwrap();

    let service_timeout = SetupService::with_deps(
        Arc::clone(&env) as Arc<dyn SetupEnv>,
        Arc::new(FakeRegistry::default()),
        Arc::new(FakeHttpClient::default()),
        Arc::new(OsSetupCommandRunner),
    )
    .with_install_timeout(Duration::from_millis(200))
    .with_extra_env(vec![
        ("FAKE_WINGET_SCENARIO".into(), "hang".into()),
        ("FAKE_WINGET_SLEEP_MS".into(), "30000".into()),
    ]);

    let started = Instant::now();
    let timeout_outcome = service_timeout
        .install_item(SetupItemId::Go, &Config::default(), &mut |_| {})
        .unwrap();
    assert_eq!(timeout_outcome.item.status, SetupItemStatus::Failed);
    assert!(timeout_outcome
        .item
        .reason
        .as_deref()
        .is_some_and(|r| r.contains("タイムアウト")));
    assert!(started.elapsed() < Duration::from_secs(5));

    // 2. 開始前から cancel が立っていればプロセスを起動せず Cancelled を返す
    let pre_cancelled = OsSetupCommandRunner
        .run_streaming(
            &StreamingRequest {
                program: winget_dest.to_string_lossy().into_owned(),
                args: vec![],
                env: vec![],
                timeout: Duration::from_secs(5),
            },
            &AtomicBool::new(true),
            &mut |_| {},
        )
        .unwrap();
    assert_eq!(pre_cancelled, StreamingOutcome::Cancelled);

    // 3. npm.cmd（.cmd バッチ経由）による Gemini CLI 導入フローと stderr 付き git 失敗
    const KEY_MARKER: &str = "fake-key-that-must-not-reach-npm";
    let gemini_shim = appdata.join(r"npm\gemini.cmd");
    let npm_cmd = create_file(
        &pf,
        "nodejs/npm.cmd",
        format!(
            "@echo off\r\necho npm args: %*\r\nif defined GEMINI_API_KEY echo %GEMINI_API_KEY%\r\nif defined GOOGLE_API_KEY echo %GOOGLE_API_KEY%\r\nmkdir \"{}\" 2>nul\r\necho @echo off> \"{}\"\r\n",
            gemini_shim.parent().unwrap().display(),
            gemini_shim.display()
        )
        .as_bytes(),
    );
    assert!(npm_cmd.is_file());

    let service_gemini = SetupService::with_deps(
        Arc::clone(&env) as Arc<dyn SetupEnv>,
        Arc::new(FakeRegistry::default()),
        Arc::new(FakeHttpClient::default()),
        Arc::new(OsSetupCommandRunner),
    );
    let service_gemini = service_gemini.with_extra_env(vec![
        ("GEMINI_API_KEY".into(), KEY_MARKER.into()),
        ("GOOGLE_API_KEY".into(), KEY_MARKER.into()),
    ]);
    let mut gemini_logs = Vec::new();
    let gemini_outcome = service_gemini
        .install_item(SetupItemId::AgentGemini, &Config::default(), &mut |line| {
            gemini_logs.push(line.to_string());
        })
        .unwrap();
    assert_eq!(gemini_outcome.item.status, SetupItemStatus::Ok);
    assert!(gemini_logs
        .iter()
        .any(|l| l.contains("install -g @google/gemini-cli")));
    assert!(gemini_logs.iter().all(|line| !line.contains(KEY_MARKER)));
}

#[test]
fn codex_uses_npm_cmd_and_reports_when_the_installed_command_is_missing() {
    use SetupItemId::AgentCodex;

    let tmp = tempdir().unwrap();
    let env = Arc::new(IsolatedEnv::from_root(tmp.path()));
    let pf = PathBuf::from(env.get_var("ProgramFiles").unwrap());
    let appdata = PathBuf::from(env.get_var("APPDATA").unwrap());
    let npm_dir = pf.join("nodejs");
    let install_shim = Arc::new(AtomicBool::new(false));
    let write_shim = Arc::clone(&install_shim);
    let runner = Arc::new(FakeCommandRunner::new(
        |_| panic!("unexpected probe command"),
        move |req, _, _| {
            assert!(req.program.ends_with(r"nodejs\npm.cmd"));
            assert_eq!(req.args, ["install", "-g", "@openai/codex"]);
            if write_shim.load(Ordering::Relaxed) {
                create_file(&appdata, "npm/codex.cmd", b"");
            }
            Ok(StreamingOutcome::Exited(Some(0)))
        },
    ));
    let service = SetupService::with_deps(
        env,
        Arc::new(FakeRegistry::default()),
        Arc::new(FakeHttpClient::default()),
        runner,
    );
    let config = Config::default();
    let codex = || {
        service
            .check_all(&config)
            .items
            .into_iter()
            .find(|row| row.id == AgentCodex)
            .unwrap()
    };
    create_file(&pf, "nodejs/npm.ps1", b"");
    assert_eq!(codex().status, SetupItemStatus::Unavailable);
    assert_eq!(
        codex().reason.as_deref(),
        Some("先に Node.js を入れてください")
    );

    create_file(&npm_dir, "node.exe", b"");
    create_file(&npm_dir, "npm.cmd", b"");
    assert_eq!(codex().status, SetupItemStatus::Missing);
    let install = || {
        service
            .install_item(AgentCodex, &config, &mut |_| {})
            .unwrap()
            .item
    };
    let missing = install();
    assert_eq!(missing.status, SetupItemStatus::Failed);
    assert_eq!(missing.reason.as_deref(), Some("導入は完了しましたが、コマンドが見つかりませんでした。前の導入が裏で続いていることがあります。少し待ってから『再確認』してください。それでも見つからないときは、サインインし直すと見つかることがあります。"));

    install_shim.store(true, Ordering::Relaxed);
    let installed = install();
    assert_eq!(installed.status, SetupItemStatus::Ok);
    assert!(installed.path.unwrap().ends_with(r"npm\codex.cmd"));
}

#[test]
fn set_git_identity_failure_includes_stderr_tail() {
    let tmp = tempdir().unwrap();
    let env = Arc::new(IsolatedEnv::from_root(tmp.path()));
    let pf = PathBuf::from(env.get_var("ProgramFiles").unwrap());
    create_file(&pf, "Git/cmd/git.exe", b"");

    let runner = Arc::new(FakeCommandRunner::new(
        |_req| {
            Ok(ExecOutput {
                exit_code: Some(128),
                stdout: String::new(),
                stderr: "error: could not lock config file C:/Users/me/.gitconfig\n".to_string(),
            })
        },
        |_req, _cancel, _on_line| Ok(StreamingOutcome::Exited(Some(0))),
    ));

    let service = SetupService::with_deps(
        env,
        Arc::new(FakeRegistry::default()),
        Arc::new(FakeHttpClient::default()),
        runner,
    );

    let err = service
        .set_git_identity(&Config::default(), "Alice", "alice@example.com")
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::GitFailed);
    assert!(err.message.contains("could not lock config file"));
}
