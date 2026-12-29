use std::path::Path;

use serde::{Deserialize, Serialize};
use shikiban_core::error::{ErrorCode, UiError};
use shikiban_core::reifu::{
    contains_network_failure, AgentTrust, CodexTrust, PhaseStatus, RunOptions, ScanReport,
    SecretScanFailure,
};
use shikiban_infra::reifu_client::{ReifuClient, RunningReifu};
use tauri::{AppHandle, Manager};

use crate::app::ManagedRuntime;
use crate::commands::{run_blocking, selected_project_target};
use crate::error::{lock_error, CommandResult};

pub(crate) fn project_preset(root: &str) -> Option<String> {
    preset_of(&read_project_config(root)?)
}

#[cfg(test)]
fn parse_preset(input: &str) -> Option<String> {
    preset_of(&parse_jsonc(input)?)
}

fn preset_of(value: &serde_json::Value) -> Option<String> {
    let preset = value.get("project")?.get("preset")?.as_str()?;
    (!preset.is_empty()).then(|| preset.chars().take(64).collect())
}

/// プロジェクトの `.reifu.jsonc` を読む。ない・読めない・プロジェクトの外を指すときは `None`。
pub(crate) fn read_project_config(root: &str) -> Option<serde_json::Value> {
    let path = Path::new(root).join(".reifu.jsonc");
    let target = path.canonicalize().ok()?;
    if !target.starts_with(Path::new(root).canonicalize().ok()?) || !target.is_file() {
        return None;
    }
    let input = std::fs::read_to_string(target).ok()?;
    parse_jsonc(&input)
}

fn parse_jsonc(input: &str) -> Option<serde_json::Value> {
    // Keep string literals intact while removing JSONC comments and trailing commas.
    let mut bytes = input
        .trim_start_matches('\u{feff}')
        .as_bytes()
        .iter()
        .copied()
        .peekable();
    let mut output = Vec::new();
    let mut comma = None;
    while let Some(byte) = bytes.next() {
        match (byte, bytes.peek()) {
            (b'"', _) => {
                comma = None;
                output.push(byte);
                while let Some(byte) = bytes.next() {
                    output.push(byte);
                    if byte == b'"' {
                        break;
                    }
                    if byte == b'\\' {
                        output.push(bytes.next()?);
                    }
                }
            }
            (b'/', Some(b'/')) => {
                for byte in bytes.by_ref() {
                    if byte == b'\n' {
                        output.push(byte);
                        break;
                    }
                }
            }
            (b'/', Some(b'*')) => {
                bytes.next();
                loop {
                    if bytes.next()? == b'*' && bytes.peek() == Some(&b'/') {
                        bytes.next();
                        output.push(b' ');
                        break;
                    }
                }
            }
            (b',', _) => {
                comma = Some(output.len());
                output.push(byte);
            }
            (b'}' | b']', _) => {
                if let Some(index) = comma.take() {
                    output[index] = b' ';
                }
                output.push(byte);
            }
            _ => {
                if !matches!(byte, b' ' | b'\t' | b'\r' | b'\n') {
                    comma = None;
                }
                output.push(byte);
            }
        }
    }
    serde_json::from_slice(&output).ok()
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub(crate) struct RunRecovery {
    run_id: String,
    phase: String,
    report: Option<String>,
    #[serde(default)]
    trust_codex: bool,
    /// 時間切れから再開するときの制限時間（分）。UI が選んで付ける（reifu 017）。
    #[serde(default)]
    timeout_minutes: Option<u32>,
    /// 再開の前に信頼を登録するエージェント（reifu 018）。
    #[serde(default)]
    trust_agents: Vec<String>,
}

#[derive(Serialize)]
#[serde(tag = "cause", rename_all = "snake_case")]
pub(crate) enum Investigation {
    Network {
        recovery: RunRecovery,
    },
    CodexTrust {
        recovery: RunRecovery,
    },
    /// エージェントがプロジェクトを信頼していないので止まった（reifu 018）。
    AgentTrust {
        recovery: RunRecovery,
        agents: Vec<String>,
    },
    /// エージェントの利用の上限で止まった（reifu 016）。`until` がなければ復帰する時刻は不明。
    UsageLimit {
        phase: String,
        agent: String,
        until: Option<String>,
    },
    /// 1 回の制限時間を超えて止まった（reifu 017）。`timeout` は `30m0s` の形。
    Timeout {
        recovery: RunRecovery,
        timeout: Option<String>,
    },
    /// コミット前の検査（ゲート）が直しきれなかった（reifu 017）。
    GateFailed {
        phase: String,
        command: Option<String>,
        attempts: u32,
    },
    Secrets {
        phase: String,
        scan: ScanReport,
    },
    /// レビュー担当が完了にしないと報告した（`review_failed`）か、実装担当が
    /// 終わらなかったと報告した（`implement_incomplete`）（reifu 022）。
    AgentReport {
        phase: String,
        kind: String,
        error: Option<String>,
    },
    Unknown {
        phase: Option<String>,
        report: Option<String>,
    },
}

fn blocked_report(root: &str) -> CommandResult<Option<String>> {
    let path = Path::new(root).join("BLOCKED_REPORT.md");
    match std::fs::symlink_metadata(&path) {
        Ok(meta) if meta.is_file() => std::fs::read_to_string(path)
            .map(Some)
            .map_err(report_error),
        Ok(_) => Err(report_error("通常のファイルを指定してください")),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(report_error(err)),
    }
}

fn report_error(err: impl std::fmt::Display) -> UiError {
    UiError::new(ErrorCode::ReifuFailed, format!("BLOCKED_REPORT.md: {err}"))
}

fn clear_blocked_report(root: &str, recovery: &RunRecovery) -> CommandResult<()> {
    if blocked_report(root)? != recovery.report {
        return Err(report_error(
            "内容が変わりました。もう一度「原因を調べる」を押してください",
        ));
    }
    if recovery.report.is_some() {
        std::fs::remove_file(Path::new(root).join("BLOCKED_REPORT.md")).map_err(report_error)?;
    }
    Ok(())
}

pub(crate) fn restore_blocked_report(root: &str, recovery: &RunRecovery) -> CommandResult<()> {
    if let Some(report) = &recovery.report {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(Path::new(root).join("BLOCKED_REPORT.md"))
            .map_err(report_error)?;
        std::io::Write::write_all(&mut file, report.as_bytes()).map_err(report_error)?;
    }
    Ok(())
}

pub(crate) fn recovery_options(
    client: &ReifuClient,
    executable: &str,
    root: &str,
    recovery: &RunRecovery,
) -> CommandResult<RunOptions> {
    let run = client.latest_run(executable, root)?;
    if run.run_id != recovery.run_id
        || run
            .phases
            .iter()
            .find(|phase| phase.status != PhaseStatus::Completed)
            .is_none_or(|phase| phase.name != recovery.phase)
        || blocked_report(root)? != recovery.report
    {
        return Err(report_error(
            "ランの状態が変わりました。もう一度「原因を調べる」を押してください",
        ));
    }
    Ok(RunOptions {
        implementer: run.agent,
        reviewer: (!run.reviewer.is_empty()).then_some(run.reviewer),
        no_review: false,
        resume: true,
        allow_dirty: true,
        notify: false, // reifu restores the checkpoint notification mode
        timeout_minutes: recovery.timeout_minutes,
        phase: None,
    })
}

/// Refuses a run whose gate the user has not approved yet (reifu 017). Approving
/// stays in the terminal because the gate runs outside the agent sandboxes.
pub(crate) fn check_gate_approved(
    client: &ReifuClient,
    executable: &str,
    root: &str,
) -> CommandResult<()> {
    match client.status(executable, root)?.gate {
        Some(gate) if !gate.is_approved => Err(gate_unapproved_error(&gate.gate.commands())),
        _ => Ok(()),
    }
}

pub(crate) fn gate_unapproved_error(commands: &str) -> UiError {
    UiError::new(
        ErrorCode::ReifuFailed,
        format!(
            "コミット前の検査（ゲート）のコマンドが承認されていません（{commands}）。ターミナルで reifu gate を実行して中身を確かめ、reifu gate approve を実行してください"
        ),
    )
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum NetworkChoice {
    Enable,
    KeepDisabled,
}

#[cfg(test)]
pub(crate) fn start_checked_run(
    client: &ReifuClient,
    executable: &str,
    root: &str,
    options: &RunOptions,
    network: Option<NetworkChoice>,
    dismissed: bool,
    recovery: Option<&RunRecovery>,
) -> CommandResult<Option<RunningReifu>> {
    let Some(options) = check_run_network(
        client, executable, root, options, network, dismissed, recovery,
    )?
    else {
        return Ok(None);
    };
    let options = prepare_checked_run(client, executable, root, options, network, recovery)?;
    start_prepared_run(client, executable, root, &options, recovery).map(Some)
}

/// Checks whether the user must confirm the network before the run.
/// Returns `None` when the user must confirm the network first.
/// This calls reifu, so callers must not hold the runtime or run registry locks.
pub(crate) fn check_run_network(
    client: &ReifuClient,
    executable: &str,
    root: &str,
    options: &RunOptions,
    network: Option<NetworkChoice>,
    dismissed: bool,
    recovery: Option<&RunRecovery>,
) -> CommandResult<Option<RunOptions>> {
    use shikiban_core::reifu::{args_run, network_prompt_needed};

    let mut options = options.clone();
    if options.resume {
        // reifu restores the previous review mode when resuming.
        options.no_review = false;
    }
    if !options.no_review && options.reviewer.is_none() {
        options.reviewer = Some(options.implementer.clone());
    }
    args_run(root, &options)?;

    if recovery.is_none() && network.is_none() {
        let status = client.status(executable, root)?;
        if !dismissed && network_prompt_needed(project_preset(root).as_deref(), &status) {
            return Ok(None);
        }
    }
    Ok(Some(options))
}

pub(crate) fn prepare_checked_run(
    client: &ReifuClient,
    executable: &str,
    root: &str,
    mut options: RunOptions,
    network: Option<NetworkChoice>,
    recovery: Option<&RunRecovery>,
) -> CommandResult<RunOptions> {
    if let Some(minutes) = recovery.and_then(|recovery| recovery.timeout_minutes) {
        // Only the timeout changes; args_run checks the value.
        options.timeout_minutes = Some(minutes);
        options.allow_dirty = true;
    } else if let Some(agents) = recovery
        .map(|recovery| &recovery.trust_agents)
        .filter(|agents| !agents.is_empty())
    {
        trust_agents_or_fail(client, executable, root, agents)?;
        // Resuming the blocked phase keeps the changes its agent left behind.
        options.allow_dirty = true;
    } else if recovery.is_some_and(|recovery| recovery.trust_codex) {
        client.trust_codex(executable, root)?;
        // Resuming the blocked phase keeps the changes its agent left behind.
        options.allow_dirty = true;
    } else if recovery.is_some() || matches!(network, Some(NetworkChoice::Enable)) {
        client.enable_network(executable, root)?;
        // The explicit enable confirmation includes running with the resulting worktree changes.
        options.allow_dirty = true;
    }
    if let Some(recovery) = recovery {
        clear_blocked_report(root, recovery)?;
    }
    Ok(options)
}

/// Starts a run prepared by [`prepare_checked_run`] and restores the cleared report on failure.
pub(crate) fn start_prepared_run(
    client: &ReifuClient,
    executable: &str,
    root: &str,
    options: &RunOptions,
    recovery: Option<&RunRecovery>,
) -> CommandResult<RunningReifu> {
    match client.start_run(executable, root, options) {
        Ok(run) => Ok(run),
        Err(err) => {
            if let Some(recovery) = recovery {
                restore_blocked_report(root, recovery)?;
            }
            Err(err)
        }
    }
}

fn inspect(
    client: &ReifuClient,
    executable: &str,
    root: &str,
    secret_scan: Option<&SecretScanFailure>,
) -> CommandResult<Investigation> {
    let status = client.status(executable, root)?;
    let report = blocked_report(root)?;
    let run = match client.latest_run(executable, root) {
        Ok(run) => run,
        Err(_) => {
            return Ok(Investigation::Unknown {
                phase: None,
                report,
            });
        }
    };
    let Some(phase) = run
        .phases
        .iter()
        .find(|phase| phase.status != PhaseStatus::Completed)
    else {
        return Ok(Investigation::Unknown {
            phase: None,
            report,
        });
    };
    if phase.failure_kind.as_deref() == Some("usage_limit") {
        if let Some(agent) = phase.limit_agent.clone() {
            return Ok(Investigation::UsageLimit {
                phase: phase.name.clone(),
                agent,
                until: phase.limit_until.clone(),
            });
        }
    }
    match phase.failure_kind.as_deref() {
        Some("timeout") => {
            return Ok(Investigation::Timeout {
                recovery: RunRecovery {
                    run_id: run.run_id.clone(),
                    phase: phase.name.clone(),
                    report,
                    trust_codex: false,
                    timeout_minutes: None,
                    trust_agents: Vec::new(),
                },
                timeout: phase.timeout.clone(),
            });
        }
        Some("gate_failed") => {
            return Ok(Investigation::GateFailed {
                phase: phase.name.clone(),
                command: phase.gate_command.clone(),
                attempts: phase.gate_attempts,
            });
        }
        Some(kind @ ("review_failed" | "implement_incomplete")) => {
            return Ok(Investigation::AgentReport {
                phase: phase.name.clone(),
                kind: kind.to_owned(),
                error: phase.error.clone(),
            });
        }
        _ => {}
    }
    if phase.status == PhaseStatus::Failed
        && (secret_scan
            .is_some_and(|reason| reason.run_id == run.run_id && reason.phase == phase.name)
            || phase.error.as_deref().is_some_and(|error| {
                error.starts_with("秘密情報か個人情報が見つかったので、コミットしていません（")
            }))
    {
        return Ok(Investigation::Secrets {
            phase: phase.name.clone(),
            scan: client.scan(executable, root, false)?,
        });
    }

    let stopped =
        report.is_some() || matches!(phase.status, PhaseStatus::Failed | PhaseStatus::Blocked);
    let claude_untrusted = status.trust.as_ref().is_some_and(|trust| {
        trust
            .get("claude")
            .is_some_and(|trust| *trust != AgentTrust::Trusted)
    });
    if stopped
        && claude_untrusted
        && (run.agent == "claude" || run.reviewer == "claude")
        && (report.as_deref().is_some_and(contains_claude_untrusted)
            || [false, true].into_iter().any(|review| {
                client
                    .phase_log(executable, root, &run.run_id, &phase.name, review)
                    .is_ok_and(|log| contains_claude_untrusted(&log))
            }))
    {
        let agents = vec!["claude".to_owned()];
        return Ok(Investigation::AgentTrust {
            recovery: RunRecovery {
                run_id: run.run_id,
                phase: phase.name.clone(),
                report,
                trust_codex: false,
                timeout_minutes: None,
                trust_agents: agents.clone(),
            },
            agents,
        });
    }

    if stopped {
        if let Some(sandbox) = status.sandbox.as_ref() {
            let trust_codex = sandbox.network_access
                && (run.agent == "codex" || run.reviewer == "codex")
                && status
                    .codex
                    .is_some_and(|codex| codex.trust != CodexTrust::Trusted);
            if (!sandbox.network_access || trust_codex)
                && (report.as_deref().is_some_and(contains_network_failure)
                    || [false, true].into_iter().any(|review| {
                        client
                            .phase_log(executable, root, &run.run_id, &phase.name, review)
                            .is_ok_and(|log| contains_network_failure(&log))
                    }))
            {
                let recovery = RunRecovery {
                    run_id: run.run_id,
                    phase: phase.name.clone(),
                    report,
                    trust_codex,
                    timeout_minutes: None,
                    trust_agents: Vec::new(),
                };
                return Ok(if trust_codex {
                    Investigation::CodexTrust { recovery }
                } else {
                    Investigation::Network { recovery }
                });
            }
        }
    }
    Ok(Investigation::Unknown {
        phase: Some(phase.name.clone()),
        report,
    })
}

fn contains_claude_untrusted(text: &str) -> bool {
    text.to_lowercase()
        .contains(shikiban_core::reifu::CLAUDE_UNTRUSTED_TEXT)
}

/// `reifu trust` を呼び、失敗したエージェントがあれば、その理由をまとめてエラーにする。
pub(crate) fn trust_agents_or_fail(
    client: &ReifuClient,
    executable: &str,
    root: &str,
    agents: &[String],
) -> CommandResult<shikiban_core::reifu::TrustReport> {
    let report = client.trust_agents(executable, root, agents)?;
    let failures: Vec<String> = report
        .agents
        .iter()
        .filter_map(|result| {
            result
                .error
                .as_ref()
                .map(|error| format!("{}: {error}", result.agent))
        })
        .collect();
    if !failures.is_empty() {
        return Err(UiError::new(
            ErrorCode::ReifuFailed,
            format!("信頼を登録できませんでした\n{}", failures.join("\n")),
        ));
    }
    Ok(report)
}

fn target(app: &AppHandle, project: &str) -> CommandResult<(ReifuClient, String, String)> {
    let state = app.state::<ManagedRuntime>();
    let runtime = state.0.lock().map_err(|_| lock_error())?;
    let root = selected_project_target(&runtime, project)?;
    Ok((
        runtime.reifu_client.clone(),
        runtime.config.general.reifu_path.clone(),
        root,
    ))
}

#[tauri::command]
pub(crate) async fn reifu_codex_trust_status(
    project: String,
    app: AppHandle,
) -> CommandResult<Option<CodexTrust>> {
    run_blocking(move || {
        let (client, path, root) = target(&app, &project)?;
        Ok(client.status(&path, &root)?.codex.map(|codex| codex.trust))
    })
    .await
}

#[tauri::command]
pub(crate) async fn reifu_trust_codex(project: String, app: AppHandle) -> CommandResult<()> {
    run_blocking(move || {
        let (client, path, root) = target(&app, &project)?;
        crate::setup::require_current_reifu(&app)?;
        client.trust_codex(&path, &root)
    })
    .await
}

/// プロジェクトで使うエージェントの信頼（reifu 018）。古い reifu では `None`。
#[tauri::command]
pub(crate) async fn reifu_agent_trust_status(
    project: String,
    app: AppHandle,
) -> CommandResult<Option<std::collections::BTreeMap<String, AgentTrust>>> {
    run_blocking(move || {
        let (client, path, root) = target(&app, &project)?;
        Ok(client.status(&path, &root)?.trust)
    })
    .await
}

/// エージェントの信頼を登録する。失敗したものがあれば、成功したものは登録したまま理由をエラーで返す。
#[tauri::command]
pub(crate) async fn reifu_trust_agents(
    project: String,
    agents: Vec<String>,
    app: AppHandle,
) -> CommandResult<shikiban_core::reifu::TrustReport> {
    run_blocking(move || {
        let (client, path, root) = target(&app, &project)?;
        crate::setup::require_current_reifu(&app)?;
        trust_agents_or_fail(&client, &path, &root, &agents)
    })
    .await
}

/// 利用の上限を解除する（課金でリセットしたとき・復帰する時刻を読み違えたとき）。
#[tauri::command]
pub(crate) async fn reifu_clear_limit(agent: String, app: AppHandle) -> CommandResult<()> {
    run_blocking(move || {
        let (client, path) = {
            let state = app.state::<ManagedRuntime>();
            let runtime = state.0.lock().map_err(|_| lock_error())?;
            (
                runtime.reifu_client.clone(),
                runtime.config.general.reifu_path.clone(),
            )
        };
        crate::setup::require_current_reifu(&app)?;
        client.clear_limit(&path, &agent)
    })
    .await
}

#[tauri::command]
pub(crate) async fn reifu_investigate(
    project: String,
    secret_scan: Option<SecretScanFailure>,
    app: AppHandle,
) -> CommandResult<Investigation> {
    run_blocking(move || {
        let (client, path, root) = target(&app, &project)?;
        inspect(&client, &path, &root, secret_scan.as_ref())
    })
    .await
}

#[tauri::command]
pub(crate) async fn reifu_scan_unpushed(
    project: String,
    app: AppHandle,
) -> CommandResult<ScanReport> {
    run_blocking(move || {
        let (client, path, root) = target(&app, &project)?;
        crate::setup::require_current_reifu(&app)?;
        client.scan(&path, &root, true)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::tests::fake_reifu_executable;
    use shikiban_infra::reifu_client::RUN_CANCEL_GRACE;

    fn client(scenario: &str, vars: &[(&str, &str)]) -> ReifuClient {
        let mut env = vec![("FAKE_REIFU_SCENARIO".into(), scenario.into())];
        env.extend(
            vars.iter()
                .map(|(name, value)| (name.to_string(), value.to_string())),
        );
        ReifuClient::new().with_extra_env(env)
    }

    fn options() -> RunOptions {
        RunOptions {
            implementer: "codex".into(),
            reviewer: None,
            no_review: false,
            resume: false,
            allow_dirty: false,
            notify: false,
            timeout_minutes: None,
            phase: None,
        }
    }

    #[test]
    fn project_kind_parses_jsonc_and_limits_unknown_names() {
        for preset in [
            "minimal",
            "go-cli",
            "rust-cli",
            "ts-web",
            "ts-electron",
            "custom//example",
        ] {
            let jsonc = format!(
                r#"{{"project": /* preset */ {{"preset":"{preset}",}}, // rest
            }}"#
            );
            assert_eq!(parse_preset(&jsonc).as_deref(), Some(preset));
        }
        assert_eq!(
            parse_preset(&format!(
                r#"{{"project":{{"preset":"{}"}}}}"#,
                "種".repeat(65)
            )),
            Some("種".repeat(64))
        );
        for unreadable in [
            "{",
            "{}",
            r#"{"project":{"preset":4}}"#,
            r#"{"project":{"preset":""}}"#,
        ] {
            assert_eq!(parse_preset(unreadable), None);
        }
    }

    #[test]
    fn start_checks_network_and_respects_all_three_choices() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_str().unwrap();
        let args = dir.path().join("args.json");
        let config = dir.path().join(".reifu.jsonc");
        let bin = fake_reifu_executable();
        let opts = options();
        let off = client(
            "network_off",
            &[("FAKE_REIFU_ARGS_FILE", args.to_str().unwrap())],
        );

        for preset in [
            "go-cli",
            "go-library",
            "go-wails",
            "kotlin-android",
            "python-uv",
            "rust-cli",
            "rust-rune",
            "rust-tauri",
            "ts-web",
            "ts-electron",
        ] {
            std::fs::write(&config, format!(r#"{{"project":{{"preset":"{preset}"}}}}"#)).unwrap();
            assert!(start_checked_run(&off, bin, root, &opts, None, false, None)
                .unwrap()
                .is_none());
            // Cancel leaves the status query as the only command.
            let recorded = std::fs::read_to_string(&args).unwrap();
            let recorded: Vec<String> = serde_json::from_str(&recorded).unwrap();
            assert_eq!(recorded, ["status", root, "--json"]);
        }

        let kept = start_checked_run(
            &off,
            bin,
            root,
            &opts,
            Some(NetworkChoice::KeepDisabled),
            false,
            None,
        )
        .unwrap()
        .unwrap();
        kept.wait(RUN_CANCEL_GRACE, |_| {}).unwrap();
        assert!(!dir.path().join(".fake-network-on").exists());
        start_checked_run(&off, bin, root, &opts, None, true, None)
            .unwrap()
            .unwrap()
            .wait(RUN_CANCEL_GRACE, |_| {})
            .unwrap();

        for (preset, scenario) in [
            ("minimal", "network_off"),
            ("custom", "network_off"),
            ("rust-cli", "network_on"),
            ("rust-cli", "ok"),
        ] {
            std::fs::write(&config, format!(r#"{{"project":{{"preset":"{preset}"}}}}"#)).unwrap();
            start_checked_run(&client(scenario, &[]), bin, root, &opts, None, false, None)
                .unwrap()
                .unwrap()
                .wait(RUN_CANCEL_GRACE, |_| {})
                .unwrap();
        }

        let drift = client(
            "network_drift",
            &[("FAKE_REIFU_ARGS_FILE", args.to_str().unwrap())],
        );
        let err = start_checked_run(
            &drift,
            bin,
            root,
            &opts,
            Some(NetworkChoice::Enable),
            false,
            None,
        )
        .err()
        .expect("sync failure");
        assert!(err.message.contains("sync conflict"));
        let recorded: Vec<String> =
            serde_json::from_str(&std::fs::read_to_string(&args).unwrap()).unwrap();
        assert_eq!(recorded, ["sandbox", "network", "on", root, "--json"]);

        let enable = client("network_off", &[("FAKE_REIFU_REQUIRE_NETWORK", "1")]);
        start_checked_run(
            &enable,
            bin,
            root,
            &opts,
            Some(NetworkChoice::Enable),
            false,
            None,
        )
        .unwrap()
        .unwrap()
        .wait(RUN_CANCEL_GRACE, |_| {})
        .unwrap();
        assert!(dir.path().join(".fake-network-on").exists());
    }

    #[test]
    fn detects_each_network_log_pattern_only_when_disabled() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_str().unwrap();
        let bin = fake_reifu_executable();
        for pattern in [
            "EACCES",
            "ENOTFOUND",
            "ECONNREFUSED",
            "ETIMEDOUT",
            "EAI_AGAIN",
            "GETADDRINFO",
            "NETWORK IS UNREACHABLE",
            "FAILED TO FETCH",
            "Could not resolve HOST",
            "DIAL TCP",
        ] {
            let vars = [("FAKE_REIFU_PHASE_LOG", pattern)];
            assert!(
                matches!(inspect(&client("network_off", &vars), bin, root, None).unwrap(),
                Investigation::Network { recovery } if recovery.phase == "02_launch" && recovery.report.is_none()),
                "{pattern}"
            );
            assert!(
                matches!(
                    inspect(&client("network_on", &vars), bin, root, None).unwrap(),
                    Investigation::Unknown { .. }
                ),
                "{pattern}"
            );
        }
    }

    #[test]
    fn network_failure_without_codex_trust_offers_trust_then_resumes_with_changes() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_str().unwrap();
        let bin = fake_reifu_executable();
        let log = ("FAKE_REIFU_PHASE_LOG", "npm ERR! code EACCES");

        let trusted = client("network_on", &[log, ("FAKE_REIFU_CODEX_TRUST", "trusted")]);
        assert!(matches!(
            inspect(&trusted, bin, root, None).unwrap(),
            Investigation::Unknown { .. }
        ));

        let args = dir.path().join("args.json");
        let args_file = args.to_str().unwrap();
        let unknown = client(
            "network_on",
            &[
                log,
                ("FAKE_REIFU_CODEX_TRUST", "unknown"),
                ("FAKE_REIFU_ARGS_FILE", args_file),
            ],
        );
        let Investigation::CodexTrust { recovery } = inspect(&unknown, bin, root, None).unwrap()
        else {
            panic!("expected Codex trust investigation");
        };
        assert!(recovery.trust_codex);
        assert_eq!(recovery.phase, "02_launch");

        let options = recovery_options(&unknown, bin, root, &recovery).unwrap();
        let prepared =
            prepare_checked_run(&unknown, bin, root, options, None, Some(&recovery)).unwrap();
        assert!(
            prepared.allow_dirty,
            "resuming keeps the blocked phase's changes"
        );
        assert!(dir.path().join(".fake-codex-trusted").is_file());
        let recorded: Vec<String> =
            serde_json::from_str(&std::fs::read_to_string(&args).unwrap()).unwrap();
        assert_eq!(recorded, ["codex", "trust", root, "--json"]);
        assert!(
            !dir.path().join(".fake-network-on").exists(),
            "trust must not change the network"
        );
    }

    #[test]
    fn claude_untrusted_failure_offers_trust_then_resumes_with_changes() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_str().unwrap();
        let bin = fake_reifu_executable();
        let log = (
            "FAKE_REIFU_PHASE_LOG",
            "Bash(npm test) requires approval: This workspace has not been trusted",
        );

        let trusted = client(
            "network_on",
            &[
                log,
                (
                    "FAKE_REIFU_AGENT_TRUST",
                    r#"{"claude":"trusted","codex":"trusted"}"#,
                ),
            ],
        );
        assert!(matches!(
            inspect(&trusted, bin, root, None).unwrap(),
            Investigation::Unknown { .. }
        ));

        let args = dir.path().join("args.json");
        let args_file = args.to_str().unwrap();
        let unknown = client(
            "network_on",
            &[
                log,
                (
                    "FAKE_REIFU_AGENT_TRUST",
                    r#"{"claude":"unknown","codex":"trusted"}"#,
                ),
                ("FAKE_REIFU_ARGS_FILE", args_file),
            ],
        );
        let Investigation::AgentTrust { recovery, agents } =
            inspect(&unknown, bin, root, None).unwrap()
        else {
            panic!("expected agent trust investigation");
        };
        assert_eq!(agents, ["claude"]);
        assert_eq!(recovery.trust_agents, ["claude"]);
        assert_eq!(recovery.phase, "02_launch");

        let options = recovery_options(&unknown, bin, root, &recovery).unwrap();
        let prepared =
            prepare_checked_run(&unknown, bin, root, options, None, Some(&recovery)).unwrap();
        assert!(
            prepared.allow_dirty,
            "resuming keeps the blocked phase's changes"
        );
        assert!(dir.path().join(".fake-trusted-claude").is_file());
        let recorded: Vec<String> =
            serde_json::from_str(&std::fs::read_to_string(&args).unwrap()).unwrap();
        assert_eq!(recorded, ["trust", root, "--agent", "claude", "--json"]);
        assert!(
            !dir.path().join(".fake-network-on").exists(),
            "trust must not change the network"
        );
    }

    #[test]
    fn trust_agents_keeps_the_successes_and_reports_each_failure() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_str().unwrap();
        let partial = client(
            "ok",
            &[
                (
                    "FAKE_REIFU_AGENT_TRUST",
                    r#"{"claude":"unknown","codex":"unknown"}"#,
                ),
                ("FAKE_REIFU_TRUST_FAIL", "claude"),
            ],
        );
        let agents = ["claude".to_owned(), "codex".to_owned()];
        let err = trust_agents_or_fail(&partial, fake_reifu_executable(), root, &agents)
            .expect_err("claude fails");
        assert!(err.message.contains("claude: "), "{}", err.message);
        assert!(err
            .message
            .contains("Claude Code を閉じてからやり直してください"));
        assert!(!err.message.contains("codex: "), "{}", err.message);
        assert!(dir.path().join(".fake-trusted-codex").is_file());
        assert!(!dir.path().join(".fake-trusted-claude").exists());

        let ok = client(
            "ok",
            &[(
                "FAKE_REIFU_AGENT_TRUST",
                r#"{"claude":"unknown","codex":"trusted"}"#,
            )],
        );
        let report = trust_agents_or_fail(&ok, fake_reifu_executable(), root, &agents).unwrap();
        assert_eq!(report.agents.len(), 2);
        assert!(report
            .agents
            .iter()
            .all(|result| result.trust == AgentTrust::Trusted));

        let unsafe_name =
            trust_agents_or_fail(&ok, fake_reifu_executable(), root, &["custom".to_owned()])
                .expect_err("only built-in agents");
        assert_eq!(unsafe_name.code, ErrorCode::UnsafeArgument);
    }

    #[test]
    fn run_trust_check_asks_only_the_run_agents_that_are_unknown() {
        use crate::runs::{run_trust_check, TrustCheck};
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_str().unwrap();
        let bin = fake_reifu_executable();
        let mut run = options();
        run.implementer = "claude".into();
        run.reviewer = Some("codex".into());
        let both = client(
            "ok",
            &[(
                "FAKE_REIFU_AGENT_TRUST",
                r#"{"claude":"unknown","codex":"unknown","gemini":"unknown"}"#,
            )],
        );
        assert_eq!(
            run_trust_check(&both, bin, root, &run).unwrap().ask,
            Some(vec!["claude".to_owned(), "codex".to_owned()])
        );

        let mut no_review = run.clone();
        no_review.no_review = true;
        assert_eq!(
            run_trust_check(&both, bin, root, &no_review).unwrap().ask,
            Some(vec!["claude".to_owned()])
        );

        let trusted = client(
            "ok",
            &[(
                "FAKE_REIFU_AGENT_TRUST",
                r#"{"claude":"trusted","codex":"not_required","gemini":"unknown"}"#,
            )],
        );
        assert_eq!(
            run_trust_check(&trusted, bin, root, &run).unwrap(),
            TrustCheck::default()
        );

        let refused = client(
            "ok",
            &[(
                "FAKE_REIFU_AGENT_TRUST",
                r#"{"claude":"untrusted","codex":"trusted"}"#,
            )],
        );
        let check = run_trust_check(&refused, bin, root, &run).unwrap();
        assert_eq!(check.ask, None);
        assert_eq!(check.warnings.len(), 1);
        assert!(check.warnings[0].starts_with("claude "));

        // Older reifu without `trust`: only Codex is asked, as in 010.
        let old = client("ok", &[("FAKE_REIFU_CODEX_TRUST", "unknown")]);
        assert_eq!(
            run_trust_check(&old, bin, root, &run).unwrap().ask,
            Some(Vec::new())
        );
        let mut claude_only = run.clone();
        claude_only.reviewer = Some("claude".into());
        assert_eq!(
            run_trust_check(&old, bin, root, &claude_only).unwrap(),
            TrustCheck::default()
        );
    }

    #[test]
    fn trust_codex_fails_when_codex_refuses_the_project() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_str().unwrap();
        let refused = client("ok", &[("FAKE_REIFU_CODEX_TRUST", "untrusted")]);
        assert!(refused.trust_codex(fake_reifu_executable(), root).is_err());
        assert!(!dir.path().join(".fake-codex-trusted").exists());
        let unknown = client("ok", &[("FAKE_REIFU_CODEX_TRUST", "unknown")]);
        unknown.trust_codex(fake_reifu_executable(), root).unwrap();
        assert!(dir.path().join(".fake-codex-trusted").is_file());
    }

    #[test]
    fn usage_limit_is_reported_before_network_and_status_carries_limits() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_str().unwrap();
        let bin = fake_reifu_executable();
        // 上限の前にネットワークの失敗のログがあっても、上限として出す。
        let limited = client(
            "usage_limit",
            &[("FAKE_REIFU_PHASE_LOG", "npm ERR! code EACCES")],
        );
        let Investigation::UsageLimit {
            phase,
            agent,
            until,
        } = inspect(&limited, bin, root, None).unwrap()
        else {
            panic!("expected usage limit investigation");
        };
        assert_eq!(
            (phase.as_str(), agent.as_str(), until.as_deref()),
            ("02_launch", "codex", Some("2026-11-29T14:30:00Z"))
        );

        let limits = dir.path().join("limits.json");
        std::fs::write(
            &limits,
            r#"{"codex":{"detected_at":"2026-11-29T13:11:25Z","until":"2026-11-29T14:30:00Z","message":"m"},"claude":{"detected_at":"2026-11-29T13:00:00Z","message":"m"}}"#,
        )
        .unwrap();
        let args = dir.path().join("args.json");
        let with_limits = client(
            "ok",
            &[
                ("FAKE_REIFU_AGENT_LIMITS", limits.to_str().unwrap()),
                ("FAKE_REIFU_ARGS_FILE", args.to_str().unwrap()),
            ],
        );
        let status = with_limits.status(bin, root).unwrap();
        assert_eq!(
            status.agent_limits["codex"].until.as_deref(),
            Some("2026-11-29T14:30:00Z")
        );
        assert_eq!(status.agent_limits["claude"].until, None);

        with_limits.clear_limit(bin, "codex").unwrap();
        let recorded: Vec<String> =
            serde_json::from_str(&std::fs::read_to_string(&args).unwrap()).unwrap();
        assert_eq!(recorded, ["limits", "clear", "codex", "--json"]);
        let status = with_limits.status(bin, root).unwrap();
        assert!(!status.agent_limits.contains_key("codex"));
        assert!(with_limits.clear_limit(bin, "cursor").is_err());

        let none = client("ok", &[]).status(bin, root).unwrap();
        assert!(none.agent_limits.is_empty());
    }

    #[test]
    fn timeout_is_reported_and_resumes_with_a_longer_timeout_only() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_str().unwrap();
        let bin = fake_reifu_executable();
        let args = dir.path().join("args.json");
        // 時間切れの前にネットワークの失敗のログがあっても、時間切れとして出す。
        let client = client(
            "timeout",
            &[
                ("FAKE_REIFU_PHASE_LOG", "npm ERR! code EACCES"),
                ("FAKE_REIFU_ARGS_FILE", args.to_str().unwrap()),
            ],
        );
        let Investigation::Timeout {
            mut recovery,
            timeout,
        } = inspect(&client, bin, root, None).unwrap()
        else {
            panic!("expected timeout investigation");
        };
        assert_eq!(
            (recovery.phase.as_str(), timeout.as_deref()),
            ("02_launch", Some("30m0s"))
        );

        recovery.timeout_minutes = Some(45);
        let options = recovery_options(&client, bin, root, &recovery).unwrap();
        assert!(
            start_checked_run(&client, bin, root, &options, None, false, Some(&recovery)).is_err()
        );

        recovery.timeout_minutes = Some(90);
        let options = recovery_options(&client, bin, root, &recovery).unwrap();
        let run = start_checked_run(&client, bin, root, &options, None, false, Some(&recovery))
            .unwrap()
            .unwrap();
        run.wait(RUN_CANCEL_GRACE, |_| {}).unwrap();
        let recorded: Vec<String> =
            serde_json::from_str(&std::fs::read_to_string(&args).unwrap()).unwrap();
        let joined = recorded.join(" ");
        assert!(
            joined.contains("--resume")
                && joined.contains("--allow-dirty")
                && joined.contains("--timeout 90m"),
            "{joined}"
        );
        // ネットワークの設定も Codex の信頼も変えない。
        assert!(!dir.path().join(".fake-network-on").exists());
        assert!(!dir.path().join(".fake-codex-trusted").exists());
    }

    #[test]
    fn gate_failure_and_unapproved_gate_are_explained() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_str().unwrap();
        let bin = fake_reifu_executable();
        let Investigation::GateFailed {
            phase,
            command,
            attempts,
        } = inspect(&client("gate_failed", &[]), bin, root, None).unwrap()
        else {
            panic!("expected gate investigation");
        };
        assert_eq!(
            (phase.as_str(), command.as_deref(), attempts),
            ("02_launch", Some("npm run test:e2e"), 9)
        );

        let Investigation::AgentReport { phase, kind, error } =
            inspect(&client("review_failed", &[]), bin, root, None).unwrap()
        else {
            panic!("expected the review report");
        };
        assert_eq!(
            (phase.as_str(), kind.as_str()),
            ("02_launch", "review_failed")
        );
        assert!(error.is_some_and(|e| e.contains("Phase 2 は未完了です")));

        let err = check_gate_approved(
            &client("ok", &[("FAKE_REIFU_GATE", "unapproved")]),
            bin,
            root,
        )
        .unwrap_err();
        assert!(
            err.message.contains("npm run test:e2e") && err.message.contains("reifu gate approve"),
            "{}",
            err.message
        );
        check_gate_approved(&client("ok", &[("FAKE_REIFU_GATE", "approved")]), bin, root).unwrap();
        check_gate_approved(&client("ok", &[]), bin, root).unwrap();
    }

    #[test]
    fn network_recovery_changes_setting_then_clears_confirmed_report_and_resumes() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_str().unwrap();
        let path = dir.path().join("BLOCKED_REPORT.md");
        let report = "npm failed with eAcCeS";
        std::fs::write(&path, report).unwrap();
        let bin = fake_reifu_executable();
        let client = client("recovery", &[]);
        let Investigation::Network { recovery } = inspect(&client, bin, root, None).unwrap() else {
            panic!("expected network investigation");
        };
        assert_eq!(recovery.report.as_deref(), Some(report));
        assert_eq!(recovery.phase, "02_launch");

        std::fs::write(&path, "new report").unwrap();
        assert!(recovery_options(&client, bin, root, &recovery).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "new report");
        std::fs::write(&path, report).unwrap();

        let options = recovery_options(&client, bin, root, &recovery).unwrap();
        let run = start_checked_run(&client, bin, root, &options, None, false, Some(&recovery))
            .unwrap()
            .unwrap();
        let mut phases = Vec::new();
        run.wait(RUN_CANCEL_GRACE, |event| {
            if event.event_type == shikiban_core::reifu::RunEventType::PhaseStarted {
                phases.extend(event.phase);
            }
        })
        .unwrap();
        assert_eq!(phases, ["02_launch"]);
        assert!(dir.path().join(".fake-network-on").exists());
        assert!(!path.exists());
    }

    #[test]
    fn stream_secret_scan_failure_is_correlated_to_the_stopped_phase() {
        use shikiban_core::reifu::{RunProgress, RunResult};
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_str().unwrap();
        let bin = fake_reifu_executable();
        let client = client("run_secret_scan", &[]);
        let mut progress = RunProgress::default();
        client
            .start_run(bin, root, &options())
            .unwrap()
            .wait(RUN_CANCEL_GRACE, |event| progress.apply(&event))
            .unwrap();
        assert_eq!(progress.result, Some(RunResult::Failed));
        let reason = progress.secret_scan.as_ref().unwrap();
        assert_eq!(reason.run_id, "demo-run");
        assert_eq!(reason.phase, "02_launch");
        assert!(matches!(inspect(&client, bin, root, Some(reason)).unwrap(),
            Investigation::Secrets { phase, scan } if phase == "02_launch" && scan.findings.len() == 1));
        let stale = SecretScanFailure {
            run_id: "another-run".into(),
            phase: reason.phase.clone(),
        };
        assert!(matches!(
            inspect(&client, bin, root, Some(&stale)).unwrap(),
            Investigation::Unknown { .. }
        ));
    }

    #[test]
    fn secret_failure_scans_worktree_and_publication_scan_exposes_only_masked_fields() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_str().unwrap();
        let bin = fake_reifu_executable();
        let Investigation::Secrets { phase, scan } =
            inspect(&client("secret_failure", &[]), bin, root, None).unwrap()
        else {
            panic!("expected secret investigation");
        };
        assert_eq!(phase, "02_launch");
        assert_eq!(scan.range, None);
        assert_eq!(scan.findings[0].commit, None);
        assert_eq!(scan.findings[0].masked, "<email>");

        let args = dir.path().join("args.json");
        let scan = client(
            "scan_found",
            &[("FAKE_REIFU_ARGS_FILE", args.to_str().unwrap())],
        )
        .scan(bin, root, true)
        .unwrap();
        let recorded: Vec<String> =
            serde_json::from_str(&std::fs::read_to_string(args).unwrap()).unwrap();
        assert_eq!(recorded, ["scan", root, "--json", "--unpushed"]);
        assert_eq!(scan.range.as_deref(), Some("origin/main..HEAD"));
        assert_eq!(scan.findings[0].commit.as_deref(), Some("b1108f0"));
        assert_eq!(scan.findings[0].masked, "<email>");
        assert!(!serde_json::to_string(&scan)
            .unwrap()
            .contains("synthetic-unmasked-value"));
        assert!(client("ok", &[])
            .scan(bin, root, true)
            .unwrap()
            .findings
            .is_empty());
        let err = client("scan_error", &[]).scan(bin, root, true).unwrap_err();
        assert!(err
            .message
            .contains("cannot find an upstream or default branch"));
    }
}
