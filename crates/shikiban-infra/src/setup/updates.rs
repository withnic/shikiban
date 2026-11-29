use std::cmp::Ordering;
use std::path::Path;
use std::time::Duration;

use serde::{de::DeserializeOwned, Deserialize, Serialize};
use shikiban_core::config::Config;
use shikiban_core::error::{ErrorCode, UiError};
use shikiban_core::setup::{compare_reifu_to_minimum, MIN_REIFU_VERSION};

use super::SetupService;
use crate::exec::{ExecOutput, ExecRequest};

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ReifuUpdateNotice {
    pub current: String,
    pub version: String,
    pub required: bool,
}

#[derive(Deserialize)]
struct LocalVersion {
    version: String,
}

#[derive(Deserialize)]
struct VersionCheck {
    latest: String,
    update_available: bool,
}

#[derive(Deserialize)]
struct UpdateResult {
    to: String,
    updated: bool,
}

fn update_error(message: impl Into<String>) -> UiError {
    UiError::new(ErrorCode::ReifuFailed, message)
}

fn minimum_version_error() -> UiError {
    update_error(format!(
        "reifu を更新してください（v{MIN_REIFU_VERSION} 以上が必要）"
    ))
}

fn parse<T: DeserializeOwned>(output: ExecOutput) -> Result<T, UiError> {
    if output.exit_code != Some(0) {
        let message = output.stderr.trim();
        return Err(update_error(if message.is_empty() {
            "reifu のバージョン確認または更新に失敗しました"
        } else {
            message
        }));
    }
    serde_json::from_str(&output.stdout).map_err(|err| update_error(err.to_string()))
}

impl SetupService {
    fn update_program(&self, config: &Config) -> Option<String> {
        self.resolve_required(&config.general.reifu_path, "reifu.exe")
    }

    fn version_command(
        &self,
        program: &str,
        args: &[&str],
        seconds: u64,
    ) -> Result<ExecOutput, UiError> {
        Ok(self.runner.run_capture(&ExecRequest {
            program: program.to_owned(),
            args: args.iter().map(|arg| (*arg).to_owned()).collect(),
            cwd: None,
            env: self.child_env(),
            timeout: Duration::from_secs(seconds),
        })?)
    }

    pub(super) fn local_version(&self, program: &str) -> Result<String, UiError> {
        let result: LocalVersion =
            parse(self.version_command(program, &["version", "--json"], 5)?)?;
        Ok(result.version.trim_start_matches('v').to_owned())
    }

    pub fn require_current_reifu(&self, config: &Config) -> Result<(), UiError> {
        if self
            .update_program(config)
            .and_then(|program| self.local_version(&program).ok())
            .and_then(|version| compare_reifu_to_minimum(&version))
            == Some(Ordering::Less)
        {
            return Err(minimum_version_error());
        }
        Ok(())
    }

    pub fn check_reifu_update(&self, config: &Config) -> Option<ReifuUpdateNotice> {
        let program = self.update_program(config)?;
        let current = self.local_version(&program).ok()?;
        if compare_reifu_to_minimum(&current)? == Ordering::Less {
            return Some(ReifuUpdateNotice {
                current,
                version: MIN_REIFU_VERSION.into(),
                required: true,
            });
        }
        let result: VersionCheck = parse(
            self.version_command(&program, &["version", "--check", "--json"], 12)
                .ok()?,
        )
        .ok()?;
        result.update_available.then(|| ReifuUpdateNotice {
            current,
            version: result.latest.trim_start_matches('v').to_owned(),
            required: false,
        })
    }

    pub fn update_reifu(&self, config: &Config) -> Result<String, UiError> {
        let program = self
            .update_program(config)
            .ok_or_else(|| update_error("reifu.exe が見つかりません"))?;
        let current = self.local_version(&program)?;
        if compare_reifu_to_minimum(&current) == Some(Ordering::Less) {
            let help = self.version_command(&program, &["help", "version"], 5)?;
            if help.exit_code != Some(0) {
                return Err(update_error(help.stderr.trim()));
            }
            if !help.stdout.contains("-check") && !help.stderr.contains("-check") {
                let target = Path::new(&program)
                    .canonicalize()
                    .map_err(|err| update_error(err.to_string()))?;
                let arch = self.arch.ok_or_else(|| {
                    update_error("この CPU アーキテクチャは reifu の自動取得に対応していません")
                })?;
                super::reifu_download::replace_reifu_from_release(
                    self.http.as_ref(),
                    arch,
                    self.reifu_timeout,
                    &target,
                )?;
                let version = self.local_version(&program)?;
                if !matches!(
                    compare_reifu_to_minimum(&version),
                    Some(Ordering::Equal | Ordering::Greater)
                ) {
                    return Err(minimum_version_error());
                }
                return Ok(format!("reifu を v{version} に更新しました"));
            }
        }
        let result: UpdateResult = parse(self.version_command(
            &program,
            &["update", "--json"],
            self.reifu_timeout.as_secs(),
        )?)?;
        Ok(if result.updated {
            format!(
                "reifu を v{} に更新しました",
                result.to.trim_start_matches('v')
            )
        } else {
            "reifu は最新です".into()
        })
    }
}
