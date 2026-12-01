use std::env;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use shikiban_core::error::{ErrorCode, UiError};
use shikiban_core::launch::{contains_cmd_unsafe_chars, LaunchMode, LaunchPlan, Launcher};

use crate::exec::{resolve_executable, resolve_executable_with_env};

#[cfg(windows)]
const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// 実 OS 上で `LaunchPlan` を起動する `Launcher` 実装。
#[derive(Debug, Default, Clone, Copy)]
pub struct OsLauncher;

impl OsLauncher {
    /// 指定された `PATH` / `PATHEXT` で `wt.exe` が見つかるか判定する（テスト用）。
    pub fn is_wt_available_with_env(path_env: Option<&str>, pathext_env: Option<&str>) -> bool {
        resolve_executable_with_env("wt.exe", path_env, pathext_env).is_ok()
    }
}

impl Launcher for OsLauncher {
    fn is_wt_available(&self) -> bool {
        resolve_executable("wt.exe").is_ok()
    }

    fn launch(&self, plan: &LaunchPlan) -> Result<(), UiError> {
        let mut cmd = build_os_command(plan)?;
        cmd.spawn().map_err(|err| {
            UiError::new(
                ErrorCode::LaunchFailed,
                format!("プロセスの起動に失敗しました（{}）: {err}", plan.program),
            )
        })?;
        // 待たずに切り離す（Child を drop しても子プロセスは継続する）。
        Ok(())
    }
}

fn build_os_command(plan: &LaunchPlan) -> Result<Command, UiError> {
    match plan.mode {
        LaunchMode::WindowsTerminal => {
            let wt_path = resolve_executable(&plan.program)?;
            let wt_args = prepare_wt_args(&plan.args)?;
            let mut cmd = Command::new(wt_path);
            cmd.args(&wt_args)
                .current_dir(&plan.cwd)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            Ok(cmd)
        }
        LaunchMode::Console => {
            let mut cmd = build_direct_or_cmd_command(&plan.program, &plan.args)?;
            cmd.current_dir(&plan.cwd);
            // CREATE_NEW_CONSOLE では標準ハンドルを Stdio::null() にしないことで
            // 新規コンソールウィンドウに標準入出力が割り当てられる。
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                cmd.creation_flags(CREATE_NEW_CONSOLE);
            }
            Ok(cmd)
        }
        LaunchMode::DetachedGui => {
            let mut cmd = build_direct_or_cmd_command(&plan.program, &plan.args)?;
            cmd.current_dir(&plan.cwd)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                cmd.creation_flags(CREATE_NO_WINDOW);
            }
            Ok(cmd)
        }
    }
}

/// `wt.exe` 経由で `cmd.exe /d /c <batch> <args...>` を起動する際、
/// パスと引数の両方に空白があると `cmd.exe /c` が両端の `"` を剥がして壊れる問題を
/// `call` の挿入で回避する。多層防御として危険文字の再検証も行う。
fn prepare_wt_args(args: &[String]) -> Result<Vec<String>, UiError> {
    // `plan_agent` の形式: ["-w", "0", "new-tab", "--title", <title>, "-d", <cwd>, <prog>, ...]
    if args.len() >= 11
        && args[7].eq_ignore_ascii_case("cmd.exe")
        && args[8].eq_ignore_ascii_case("/d")
        && args[9].eq_ignore_ascii_case("/c")
    {
        verify_cmd_tokens_safe(&args[10..])?;
        let mut out = Vec::with_capacity(args.len() + 1);
        out.extend_from_slice(&args[..10]);
        out.push("call".to_string());
        out.extend_from_slice(&args[10..]);
        return Ok(out);
    }
    Ok(args.to_vec())
}

/// `cmd.exe /d /c <program> <args...>` 形式の場合、空白を含むパスと引数の組み合わせで
/// `cmd.exe /c` が両端の `"` を剥がして壊れる Windows 固有の仕様を回避する。
pub(crate) fn build_direct_or_cmd_command(
    program: &str,
    args: &[String],
) -> Result<Command, UiError> {
    #[cfg(windows)]
    {
        if program.eq_ignore_ascii_case("cmd.exe")
            && args.len() >= 3
            && args[0].eq_ignore_ascii_case("/d")
            && args[1].eq_ignore_ascii_case("/c")
        {
            use std::os::windows::process::CommandExt;
            let inner = build_cmd_inner_command_line(&args[2..])?;
            let mut cmd = Command::new(resolve_cmd_exe());
            cmd.arg("/d").arg("/c");
            // cmd.exe /c は先頭と末尾が `"` かつクォートが 2 つ以上のとき外側の 1 組を外す。
            // 要素側は危険文字（`"` を含む）を拒否済みのため安全に二重引用できる。
            cmd.raw_arg(format!("\"{inner}\""));
            return Ok(cmd);
        }
    }

    let mut cmd = Command::new(program);
    cmd.args(args);
    Ok(cmd)
}

fn verify_cmd_tokens_safe(tokens: &[String]) -> Result<(), UiError> {
    for token in tokens {
        if contains_cmd_unsafe_chars(token) {
            return Err(UiError::new(
                ErrorCode::UnsafeArgument,
                format!("安全でない文字を含む引数は .cmd / .bat 経由で実行できません: {token}"),
            ));
        }
    }
    Ok(())
}

#[cfg(windows)]
fn resolve_cmd_exe() -> PathBuf {
    if let Ok(system_root) = env::var("SystemRoot") {
        let candidate = PathBuf::from(system_root).join("System32").join("cmd.exe");
        if candidate.is_file() {
            return candidate;
        }
    }
    PathBuf::from("cmd.exe")
}

#[cfg(windows)]
fn build_cmd_inner_command_line(tokens: &[String]) -> Result<String, UiError> {
    verify_cmd_tokens_safe(tokens)?;
    Ok(tokens
        .iter()
        .map(|a| quote_cmd_token(a))
        .collect::<Vec<_>>()
        .join(" "))
}

#[cfg(windows)]
fn quote_cmd_token(token: &str) -> String {
    if token.is_empty()
        || token
            .chars()
            .any(|c| c.is_whitespace() || matches!(c, ';' | ',' | '='))
    {
        // 末尾が `\` の場合、閉じ `"` の直前でエスケープされないように `\` を二重化する。
        let trailing_bs = token.chars().rev().take_while(|&c| c == '\\').count();
        let mut out = String::with_capacity(token.len() + trailing_bs + 2);
        out.push('"');
        out.push_str(token);
        for _ in 0..trailing_bs {
            out.push('\\');
        }
        out.push('"');
        out
    } else {
        token.to_string()
    }
}

#[cfg(windows)]
pub fn open_with_default_app(path: &std::path::Path) -> Result<(), UiError> {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use std::ptr::null;

    #[link(name = "shell32")]
    extern "system" {
        fn ShellExecuteW(
            hwnd: *const c_void,
            operation: *const u16,
            file: *const u16,
            parameters: *const u16,
            directory: *const u16,
            show: i32,
        ) -> isize;
    }
    let path: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    // Use the registered default verb for this file, without a command line.
    let mut result = unsafe { ShellExecuteW(null(), null(), path.as_ptr(), null(), null(), 1) };
    if result == 31 {
        let open_as: Vec<u16> = "openas".encode_utf16().chain([0]).collect();
        result =
            unsafe { ShellExecuteW(null(), open_as.as_ptr(), path.as_ptr(), null(), null(), 1) };
    }
    if result <= 32 {
        return Err(UiError::new(
            ErrorCode::LaunchFailed,
            format!("設定ファイルを開けませんでした（Windows エラー {result}）"),
        ));
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn open_with_default_app(_: &std::path::Path) -> Result<(), UiError> {
    Err(UiError::new(
        ErrorCode::LaunchFailed,
        "設定ファイルを開く操作は Windows に対応しています",
    ))
}

/// エクスプローラーで指定したファイルを選択した状態で開く（仕様 021）。
#[cfg(windows)]
pub fn reveal_in_explorer(path: &std::path::Path) -> Result<(), UiError> {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use std::ptr::{null, null_mut};

    const COINIT_APARTMENTTHREADED: u32 = 0x2;
    const S_OK: i32 = 0;
    const S_FALSE: i32 = 1;
    const RPC_E_CHANGED_MODE: i32 = 0x8001_0106u32 as i32;

    #[link(name = "ole32")]
    extern "system" {
        fn CoInitializeEx(reserved: *mut c_void, coinit: u32) -> i32;
        fn CoUninitialize();
    }

    #[link(name = "shell32")]
    extern "system" {
        fn ILCreateFromPathW(path: *const u16) -> *mut c_void;
        fn ILFree(pidl: *mut c_void);
        fn SHOpenFolderAndSelectItems(
            pidl_folder: *const c_void,
            cidl: u32,
            apidl: *const *const c_void,
            flags: u32,
        ) -> i32;
    }

    struct ComGuard(bool);
    impl Drop for ComGuard {
        fn drop(&mut self) {
            if self.0 {
                unsafe { CoUninitialize() };
            }
        }
    }

    struct PidlGuard(*mut c_void);
    impl Drop for PidlGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { ILFree(self.0) };
            }
        }
    }

    let hr = unsafe { CoInitializeEx(null_mut(), COINIT_APARTMENTTHREADED) };
    let should_uninit = match hr {
        S_OK | S_FALSE => true,
        RPC_E_CHANGED_MODE => false,
        _ => {
            return Err(UiError::new(
                ErrorCode::LaunchFailed,
                format!(
                    "エクスプローラーを開けませんでした（COM 初期化エラー 0x{:08x}）",
                    hr as u32
                ),
            ));
        }
    };
    let _com = ComGuard(should_uninit);

    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let pidl = unsafe { ILCreateFromPathW(wide.as_ptr()) };
    if pidl.is_null() {
        return Err(UiError::new(
            ErrorCode::LaunchFailed,
            "エクスプローラーで開くパスを解決できませんでした",
        ));
    }
    let _pidl = PidlGuard(pidl);

    let open_hr = unsafe { SHOpenFolderAndSelectItems(pidl, 0, null(), 0) };
    if open_hr < 0 {
        return Err(UiError::new(
            ErrorCode::LaunchFailed,
            format!(
                "エクスプローラーを開けませんでした（Windows エラー 0x{:08x}）",
                open_hr as u32
            ),
        ));
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn reveal_in_explorer(_: &std::path::Path) -> Result<(), UiError> {
    Err(UiError::new(
        ErrorCode::LaunchFailed,
        "フォルダーで開く操作は Windows に対応しています",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prepare_wt_args_inserts_call_for_cmd_wrapper_and_rejects_unsafe_tokens() {
        let args: Vec<String> = vec![
            "-w",
            "0",
            "new-tab",
            "--title",
            "Gemini",
            "-d",
            r"C:\My Projects\app",
            "cmd.exe",
            "/d",
            "/c",
            r"C:\Users\My Name\AppData\Roaming\npm\gemini.cmd",
            "-i",
            "Read prompts/phase0.md and follow the instructions in it.",
        ]
        .into_iter()
        .map(String::from)
        .collect();

        let prepared = prepare_wt_args(&args).expect("safe wt cmd args");
        assert_eq!(prepared[9], "/c");
        assert_eq!(prepared[10], "call");
        assert_eq!(
            prepared[11],
            r"C:\Users\My Name\AppData\Roaming\npm\gemini.cmd"
        );
        assert_eq!(prepared[12], "-i");

        // .exe 直接起動時は変更しない
        let exe_args: Vec<String> = vec![
            "-w",
            "0",
            "new-tab",
            "--title",
            "Claude",
            "-d",
            r"C:\Projects\app",
            r"C:\Tools\claude.exe",
            "--model",
            "sonnet",
        ]
        .into_iter()
        .map(String::from)
        .collect();
        assert_eq!(prepare_wt_args(&exe_args).unwrap(), exe_args);

        // 多層防御: LaunchPlan を直接構築して危険文字を渡しても拒否する
        let mut unsafe_args = args;
        unsafe_args[12] = "hello & calc.exe".to_string();
        let err = prepare_wt_args(&unsafe_args).expect_err("unsafe cmd token in wt must fail");
        assert_eq!(err.code, ErrorCode::UnsafeArgument);
    }

    #[cfg(windows)]
    #[test]
    fn build_cmd_inner_quotes_delimiters_and_rejects_unsafe_chars() {
        let tokens = vec![
            r"C:\Program Files\VS Code\bin\code.cmd".to_string(),
            "--model=sonnet".to_string(),
            "a,b".to_string(),
            "x;y".to_string(),
            r"C:\My Dir\".to_string(),
            r"C:\".to_string(),
        ];
        let inner = build_cmd_inner_command_line(&tokens).expect("safe tokens");
        assert_eq!(
            inner,
            r#""C:\Program Files\VS Code\bin\code.cmd" "--model=sonnet" "a,b" "x;y" "C:\My Dir\\" C:\"#
        );

        let unsafe_tokens = vec![r"C:\npm\a.cmd".to_string(), "bad\"quote".to_string()];
        let err = build_cmd_inner_command_line(&unsafe_tokens)
            .expect_err("unsafe token must be rejected");
        assert_eq!(err.code, ErrorCode::UnsafeArgument);
    }
}
