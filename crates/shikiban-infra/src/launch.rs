use std::process::{Command, Stdio};

use shikiban_core::error::{ErrorCode, UiError};
use shikiban_core::launch::{LaunchMode, LaunchPlan, Launcher};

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
            let mut cmd = Command::new(wt_path);
            cmd.args(&plan.args)
                .current_dir(&plan.cwd)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            Ok(cmd)
        }
        LaunchMode::Console => {
            let mut cmd = build_direct_or_cmd_command(&plan.program, &plan.args);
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
            let mut cmd = build_direct_or_cmd_command(&plan.program, &plan.args);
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

/// `cmd.exe /d /c <program> <args...>` 形式の場合、空白を含むパスと引数の組み合わせで
/// `cmd.exe /c` が両端の `"` を剥がして壊れる Windows 固有の仕様を回避する。
fn build_direct_or_cmd_command(program: &str, args: &[String]) -> Command {
    #[cfg(windows)]
    {
        if program.eq_ignore_ascii_case("cmd.exe")
            && args.len() >= 3
            && args[0].eq_ignore_ascii_case("/d")
            && args[1].eq_ignore_ascii_case("/c")
        {
            use std::os::windows::process::CommandExt;
            let mut cmd = Command::new(program);
            cmd.arg("/d").arg("/c");
            let inner = args[2..]
                .iter()
                .map(|a| quote_cmd_token(a))
                .collect::<Vec<_>>()
                .join(" ");
            // cmd.exe /c は先頭と末尾が `"` かつクォートが 2 つ以上のとき外側の 1 組を外す。
            // 要素側は事前に危険文字（`"` を含む）を拒否済みのため安全に二重引用できる。
            cmd.raw_arg(format!("\"{inner}\""));
            return cmd;
        }
    }

    let mut cmd = Command::new(program);
    cmd.args(args);
    cmd
}

#[cfg(windows)]
fn quote_cmd_token(token: &str) -> String {
    if token.is_empty() || token.chars().any(|c| c.is_whitespace() || c == ';') {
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
