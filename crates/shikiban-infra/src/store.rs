use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use shikiban_core::config::{parse_config, serialize_config, validate_config, Config};
use shikiban_core::error::{ErrorCode, UiError};
use shikiban_core::path_policy::FsProbe;
use shikiban_core::state::{validate_state, AppState};

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// `%APPDATA%\shikiban\config.toml` の読み書きを担うストア。
#[derive(Debug, Clone)]
pub struct ConfigStore {
    dir: PathBuf,
    broken: bool,
}

impl ConfigStore {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self {
            dir: dir.into(),
            broken: false,
        }
    }

    pub fn config_path(&self) -> PathBuf {
        self.dir.join("config.toml")
    }

    pub fn is_broken(&self) -> bool {
        self.broken
    }

    /// 設定ファイルを読み込む。
    /// ファイルがなければ既定値を返す。壊れていれば `Err` を返し、以降の保存を拒否する。
    pub fn load(&mut self, probe: &dyn FsProbe) -> Result<Config, UiError> {
        let path = self.config_path();
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                self.broken = false;
                return Ok(Config::default());
            }
            Err(err) => {
                self.broken = true;
                return Err(UiError::new(
                    ErrorCode::ConfigInvalid,
                    format!("設定ファイルを読み込めませんでした: {err}"),
                ));
            }
        };
        let normalized = text.strip_prefix('\u{FEFF}').unwrap_or(&text);
        match parse_config(normalized, probe) {
            Ok(cfg) => {
                self.broken = false;
                Ok(cfg)
            }
            Err(err) => {
                self.broken = true;
                Err(err.into())
            }
        }
    }

    /// 設定ファイルをアトミックに保存する（UTF-8・BOM なし・LF）。
    /// 壊れた設定の読み込み直後は上書きを防ぐため保存を拒否する。
    pub fn save(&self, config: &Config, probe: &dyn FsProbe) -> Result<(), UiError> {
        if self.broken {
            return Err(UiError::new(
                ErrorCode::ConfigInvalid,
                "設定ファイルにエラーがあるため保存できません。修正してから再読み込みしてください",
            ));
        }
        // The file may have been edited after the last reload.
        self.clone().load(probe)?;
        validate_config(config, probe)?;
        let content = serialize_config(config);
        atomic_write_utf8_lf(&self.config_path(), &content)
    }
}

/// 状態ファイルの読み込み結果。壊れていた場合は警告付きで空の状態を返す。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StateLoadResult {
    pub state: AppState,
    pub warning: Option<String>,
}

/// `%APPDATA%\shikiban\state.json` の読み書きを担うストア。
#[derive(Debug, Clone)]
pub struct StateStore {
    dir: PathBuf,
}

impl StateStore {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    pub fn state_path(&self) -> PathBuf {
        self.dir.join("state.json")
    }

    /// 状態ファイルを読み込む。なければ空の状態、壊れていれば警告付きで空の状態を返す。
    pub fn load(&self) -> StateLoadResult {
        let path = self.state_path();
        if !path.exists() {
            return StateLoadResult {
                state: AppState::default(),
                warning: None,
            };
        }
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(err) => {
                return StateLoadResult {
                    state: AppState::default(),
                    warning: Some(format!(
                        "状態ファイルを読み込めなかったため初期状態で起動しました: {err}"
                    )),
                };
            }
        };
        let normalized = text.strip_prefix('\u{FEFF}').unwrap_or(&text);
        match serde_json::from_str::<AppState>(normalized) {
            Ok(state) => match validate_state(&state) {
                Ok(()) => StateLoadResult {
                    state,
                    warning: None,
                },
                Err(reason) => StateLoadResult {
                    state: AppState::default(),
                    warning: Some(format!(
                        "状態ファイルの内容が不正だったため初期状態で起動しました: {reason}"
                    )),
                },
            },
            Err(err) => StateLoadResult {
                state: AppState::default(),
                warning: Some(format!(
                    "状態ファイルが壊れていたため初期状態で起動しました: {err}"
                )),
            },
        }
    }

    /// 状態ファイルをアトミックに保存する（UTF-8・BOM なし・LF）。
    pub fn save(&self, state: &AppState) -> Result<(), UiError> {
        let mut json = serde_json::to_string_pretty(state).map_err(|err| {
            UiError::new(
                ErrorCode::StorageFailed,
                format!("状態のシリアライズに失敗しました: {err}"),
            )
        })?;
        json.push('\n');
        atomic_write_utf8_lf(&self.state_path(), &json)
    }
}

/// 同一ディレクトリ内の一時ファイルに書いて `fsync` してから置き換える。
fn atomic_write_utf8_lf(dest: &Path, content: &str) -> Result<(), UiError> {
    let parent = dest.parent().ok_or_else(|| {
        UiError::new(
            ErrorCode::StorageFailed,
            "保存先ディレクトリを特定できませんでした",
        )
    })?;
    fs::create_dir_all(parent).map_err(|err| {
        UiError::new(
            ErrorCode::StorageFailed,
            format!("保存先ディレクトリの作成に失敗しました: {err}"),
        )
    })?;

    let clean = content
        .strip_prefix('\u{FEFF}')
        .unwrap_or(content)
        .replace("\r\n", "\n");

    let file_name = dest.file_name().and_then(|s| s.to_str()).unwrap_or("file");
    let pid = std::process::id();

    let mut attempt = 0u32;
    let (tmp_path, mut file) = loop {
        let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let candidate = parent.join(format!(".{file_name}.{pid}.{seq}.tmp"));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(file) => break (candidate, file),
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists && attempt < 16 => {
                attempt += 1;
            }
            Err(err) => {
                return Err(UiError::new(
                    ErrorCode::StorageFailed,
                    format!("一時ファイルの作成に失敗しました: {err}"),
                ));
            }
        }
    };

    let write_res = (|| -> std::io::Result<()> {
        file.write_all(clean.as_bytes())?;
        file.sync_all()?;
        Ok(())
    })();

    // Windows ではリネーム前にファイルハンドルを閉じる必要がある。
    drop(file);

    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(UiError::new(
            ErrorCode::StorageFailed,
            format!("ファイルの書き込みに失敗しました: {err}"),
        ));
    }

    if let Err(err) = fs::rename(&tmp_path, dest) {
        let _ = fs::remove_file(&tmp_path);
        return Err(UiError::new(
            ErrorCode::StorageFailed,
            format!("ファイルの置き換えに失敗しました: {err}"),
        ));
    }

    Ok(())
}
