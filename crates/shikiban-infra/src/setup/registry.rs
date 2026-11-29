use std::env;
use std::path::Path;

use shikiban_core::error::{ErrorCode, UiError};
use shikiban_core::setup::{append_to_user_path, compose_process_path};

use crate::exec::{canonical_local_file, read_directory_names};

/// Windows レジストリの `Path` 値の種類（005 §3.6）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegPathKind {
    RegSz,
    RegExpandSz,
}

/// Windows レジストリの `Path` 値とその種類。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegPathValue {
    pub value: String,
    pub kind: RegPathKind,
}

/// レジストリの `Path` 読み書きと `WM_SETTINGCHANGE` 送信を抽象化する trait。
pub trait PathRegistry: Send + Sync {
    /// ユーザー、マシンの順で、登録値が空でないかを調べる。
    fn nonempty_environment_value(&self, _name: &str) -> Option<bool> {
        None
    }

    fn read_machine_path(&self) -> Result<Option<RegPathValue>, UiError>;
    fn read_user_path(&self) -> Result<Option<RegPathValue>, UiError>;
    fn write_user_path(&self, value: &RegPathValue) -> Result<(), UiError>;
    fn broadcast_environment_change(&self) -> Result<(), UiError>;
}

/// 環境変数・プロセス `PATH`・ファイルシステム参照を抽象化する trait。
/// テストで実 OS の環境変数・`PATH`・Program Files に触れないために使う。
pub trait SetupEnv: Send + Sync {
    fn get_var(&self, key: &str) -> Option<String>;
    fn has_nonempty_var(&self, name: &str) -> bool {
        self.get_var(name).is_some_and(|value| !value.is_empty())
    }
    fn set_path(&self, new_path: &str);
    fn dir_exists(&self, path: &str) -> bool;
    fn canonical_file(&self, path: &Path) -> Option<String>;
    fn directory_names(&self, path: &Path) -> Vec<String>;

    /// 子プロセスに渡す追加の環境変数（実 OS 実装は空で親プロセス環境を継承する）。
    fn child_env_overrides(&self) -> Vec<(String, String)> {
        Vec::new()
    }
}

/// 実 OS の環境変数とファイルシステムを使う `SetupEnv` 実装。
#[derive(Debug, Default, Clone, Copy)]
pub struct OsSetupEnv;

impl SetupEnv for OsSetupEnv {
    fn get_var(&self, key: &str) -> Option<String> {
        env::var(key).ok()
    }

    fn has_nonempty_var(&self, name: &str) -> bool {
        #[cfg(windows)]
        {
            use windows_sys::Win32::System::Environment::GetEnvironmentVariableW;

            let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
            // SAFETY: 名前は NUL 終端。長さだけを問い合わせ、値のバッファは渡さない。
            unsafe { GetEnvironmentVariableW(name.as_ptr(), std::ptr::null_mut(), 0) > 1 }
        }
        #[cfg(not(windows))]
        {
            env::var_os(name).is_some_and(|value| !value.is_empty())
        }
    }

    fn set_path(&self, new_path: &str) {
        env::set_var("PATH", new_path);
    }

    fn dir_exists(&self, path: &str) -> bool {
        Path::new(path).is_dir()
    }

    fn canonical_file(&self, path: &Path) -> Option<String> {
        canonical_local_file(path)
    }

    fn directory_names(&self, path: &Path) -> Vec<String> {
        read_directory_names(path)
    }
}

/// ユーザーの `PATH`（`HKCU\Environment\Path`）の末尾に `dir` を追加し、`WM_SETTINGCHANGE` を送る（005 §3.6）。
/// すでにあればレジストリを書き換えず `Ok(false)` を返す。値の種類（`REG_EXPAND_SZ` / `REG_SZ`）は保つ。
pub fn append_dir_to_user_path(
    registry: &dyn PathRegistry,
    env: &dyn SetupEnv,
    dir: &str,
) -> Result<bool, UiError> {
    let existing = registry.read_user_path()?;
    let current = existing.as_ref().map(|v| v.value.as_str());
    let Some(updated) = append_to_user_path(current, dir, |k| env.get_var(k)) else {
        return Ok(false);
    };
    let kind = existing.map(|v| v.kind).unwrap_or(RegPathKind::RegExpandSz);
    registry.write_user_path(&RegPathValue {
        value: updated,
        kind,
    })?;
    registry.broadcast_environment_change()?;
    Ok(true)
}

/// マシンとユーザーのレジストリから `PATH` を取り直し、プロセスの `PATH` を置き換える（005 §3.7）。
pub fn refresh_process_path(
    registry: &dyn PathRegistry,
    env: &dyn SetupEnv,
) -> Result<String, UiError> {
    refresh_process_path_with_agents(registry, env, std::iter::empty())
}

pub(super) fn refresh_process_path_with_agents<'a>(
    registry: &dyn PathRegistry,
    env: &dyn SetupEnv,
    agents: impl Iterator<Item = &'a str>,
) -> Result<String, UiError> {
    let machine = registry.read_machine_path()?;
    let user = registry.read_user_path()?;
    let mut new_path = compose_process_path(
        machine.as_ref().map(|v| v.value.as_str()),
        user.as_ref().map(|v| v.value.as_str()),
        |k| env.get_var(k),
        |p| env.dir_exists(p),
    );
    for program in agents {
        use crate::exec::{resolve_executable_with, ExecutableSource};
        let Ok(found) = resolve_executable_with(
            program,
            |key| {
                if key == "PATH" {
                    Some(new_path.clone())
                } else {
                    env.get_var(key)
                }
            },
            |path| env.canonical_file(path),
            |path| env.directory_names(path),
        ) else {
            continue;
        };
        if found.source == ExecutableSource::Known {
            if let Some((dir, _)) = found.path.rsplit_once(['\\', '/']) {
                if let Some(path) =
                    append_to_user_path(Some(&new_path), dir, |key| env.get_var(key))
                {
                    new_path = path;
                }
            }
        }
    }
    env.set_path(&new_path);
    Ok(new_path)
}

/// Windows の実レジストリを使う `PathRegistry` 実装。
#[derive(Debug, Default, Clone, Copy)]
pub struct WinPathRegistry;

#[cfg(windows)]
mod win_impl {
    use std::io::ErrorKind;

    use windows_sys::Win32::Foundation::{LPARAM, WPARAM};
    use windows_sys::Win32::System::Registry::{
        RegGetValueW, RRF_NOEXPAND, RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SendMessageTimeoutW, HWND_BROADCAST, SMTO_ABORTIFHUNG, WM_SETTINGCHANGE,
    };
    use winreg::enums::{RegType, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WRITE};
    use winreg::types::FromRegValue;
    use winreg::{RegKey, RegValue};

    use super::*;

    const MACHINE_ENV_SUBKEY: &str =
        r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment";
    const USER_ENV_SUBKEY: &str = "Environment";
    const PATH_VALUE_NAME: &str = "Path";

    impl PathRegistry for WinPathRegistry {
        fn nonempty_environment_value(&self, name: &str) -> Option<bool> {
            let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
            [
                (HKEY_CURRENT_USER, USER_ENV_SUBKEY),
                (HKEY_LOCAL_MACHINE, MACHINE_ENV_SUBKEY),
            ]
            .into_iter()
            .find_map(|(root, subkey)| {
                let key = RegKey::predef(root)
                    .open_subkey_with_flags(subkey, KEY_READ)
                    .ok()?;
                let mut bytes = 0;
                // SAFETY: キーは呼び出し中有効。名前は NUL 終端で、サイズだけを取得する。
                let status = unsafe {
                    RegGetValueW(
                        key.raw_handle() as _,
                        std::ptr::null(),
                        name.as_ptr(),
                        RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ | RRF_NOEXPAND,
                        std::ptr::null_mut(),
                        std::ptr::null_mut(),
                        &mut bytes,
                    )
                };
                (status == 0).then_some(bytes > 2)
            })
        }

        fn read_machine_path(&self) -> Result<Option<RegPathValue>, UiError> {
            let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
            read_path_value(&hklm, MACHINE_ENV_SUBKEY, "マシンの PATH")
        }

        fn read_user_path(&self) -> Result<Option<RegPathValue>, UiError> {
            let hkcu = RegKey::predef(HKEY_CURRENT_USER);
            read_path_value(&hkcu, USER_ENV_SUBKEY, "ユーザーの PATH")
        }

        fn write_user_path(&self, value: &RegPathValue) -> Result<(), UiError> {
            if value.value.contains('\0') {
                return Err(UiError::new(
                    ErrorCode::UnsafeArgument,
                    "ユーザーの PATH に NUL 文字を含めることはできません",
                ));
            }
            let hkcu = RegKey::predef(HKEY_CURRENT_USER);
            let (key, _) = hkcu
                .create_subkey_with_flags(USER_ENV_SUBKEY, KEY_READ | KEY_WRITE)
                .map_err(|err| {
                    UiError::new(
                        ErrorCode::SetupFailed,
                        format!("ユーザーの環境変数キーを開けませんでした: {err}"),
                    )
                })?;

            let vtype = match value.kind {
                RegPathKind::RegSz => RegType::REG_SZ,
                RegPathKind::RegExpandSz => RegType::REG_EXPAND_SZ,
            };
            let wide: Vec<u16> = value.value.encode_utf16().chain([0]).collect();
            let mut bytes = Vec::with_capacity(wide.len() * 2);
            for unit in wide {
                bytes.extend_from_slice(&unit.to_le_bytes());
            }
            let raw = RegValue {
                bytes: bytes.into(),
                vtype,
            };
            key.set_raw_value(PATH_VALUE_NAME, &raw).map_err(|err| {
                UiError::new(
                    ErrorCode::SetupFailed,
                    format!("ユーザーの PATH の書き込みに失敗しました: {err}"),
                )
            })
        }

        fn broadcast_environment_change(&self) -> Result<(), UiError> {
            let wide: Vec<u16> = "Environment".encode_utf16().chain([0]).collect();
            let mut result: usize = 0;
            // ハングしている他ウィンドウでブロックされないよう SMTO_ABORTIFHUNG + 5 秒上限で通知する。
            unsafe {
                SendMessageTimeoutW(
                    HWND_BROADCAST,
                    WM_SETTINGCHANGE,
                    0 as WPARAM,
                    wide.as_ptr() as LPARAM,
                    SMTO_ABORTIFHUNG,
                    5_000,
                    &mut result,
                );
            }
            Ok(())
        }
    }

    fn read_path_value(
        root: &RegKey,
        subkey: &str,
        label: &str,
    ) -> Result<Option<RegPathValue>, UiError> {
        let key = match root.open_subkey_with_flags(subkey, KEY_READ) {
            Ok(key) => key,
            Err(err) if err.kind() == ErrorKind::NotFound => return Ok(None),
            Err(err) => {
                return Err(UiError::new(
                    ErrorCode::SetupFailed,
                    format!("{label} のレジストリキーを開けませんでした: {err}"),
                ));
            }
        };

        let raw = match key.get_raw_value(PATH_VALUE_NAME) {
            Ok(raw) => raw,
            Err(err) if err.kind() == ErrorKind::NotFound => return Ok(None),
            Err(err) => {
                return Err(UiError::new(
                    ErrorCode::SetupFailed,
                    format!("{label} の読み取りに失敗しました: {err}"),
                ));
            }
        };

        let kind = match raw.vtype {
            RegType::REG_SZ => RegPathKind::RegSz,
            RegType::REG_EXPAND_SZ => RegPathKind::RegExpandSz,
            other => {
                return Err(UiError::new(
                    ErrorCode::SetupFailed,
                    format!("{label} のレジストリ値の種類が想定外です: {other:?}"),
                ));
            }
        };

        let value = String::from_reg_value(&raw).map_err(|err| {
            UiError::new(
                ErrorCode::SetupFailed,
                format!("{label} のデコードに失敗しました: {err}"),
            )
        })?;

        Ok(Some(RegPathValue { value, kind }))
    }
}

#[cfg(not(windows))]
impl PathRegistry for WinPathRegistry {
    fn read_machine_path(&self) -> Result<Option<RegPathValue>, UiError> {
        Err(UiError::new(
            ErrorCode::SetupFailed,
            "レジストリ操作は Windows のみ対応しています",
        ))
    }

    fn read_user_path(&self) -> Result<Option<RegPathValue>, UiError> {
        Err(UiError::new(
            ErrorCode::SetupFailed,
            "レジストリ操作は Windows のみ対応しています",
        ))
    }

    fn write_user_path(&self, _value: &RegPathValue) -> Result<(), UiError> {
        Err(UiError::new(
            ErrorCode::SetupFailed,
            "レジストリ操作は Windows のみ対応しています",
        ))
    }

    fn broadcast_environment_change(&self) -> Result<(), UiError> {
        Ok(())
    }
}
