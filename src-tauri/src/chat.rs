use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use serde::Serialize;
use shikiban_core::chat::{
    build_chat_invocation, is_valid_conversation_id, validate_chat_message, ChatAgent,
    ChatEventKind, ChatStreamParser,
};
use shikiban_core::config::AgentDef;
use shikiban_core::error::{ErrorCode, UiError};
use shikiban_core::path_policy::{normalize_path_key, resolve_project_dir, FsProbe};
use shikiban_infra::chat::{
    ChatCancel, ChatProcess, ChatProcessOutcome, ChatProcessRequest, CHAT_DEFAULT_TIMEOUT,
};
use shikiban_infra::exec::resolve_executable;
use shikiban_infra::fs::OsFsProbe;
use shikiban_infra::reifu_client::ReifuClient;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::app::ManagedRuntime;
use crate::commands::{known_project_paths, run_blocking};
use crate::error::{lock_error, CommandResult};
use crate::overview::resolve_listed_project;
use crate::runs::Runs;

const EXIT_WAIT_TIMEOUT: Duration = Duration::from_secs(2);

type ChatKey = (String, ChatAgent);

#[derive(Default)]
struct ChatRegistry {
    active: HashMap<ChatKey, ChatCancel>,
    starting: HashSet<ChatKey>,
    /// 起動の準備中に「停止」「新しい会話」が押されたもの。起動の直前に取りやめる。
    abort_starting: HashSet<ChatKey>,
    sessions: HashMap<ChatKey, String>,
    generations: HashMap<ChatKey, u64>,
    next_turn: u64,
    closing: bool,
}

impl ChatRegistry {
    fn abort(&mut self, key: &ChatKey) {
        if let Some(cancel) = self.active.get(key) {
            cancel.cancel();
        } else if self.starting.contains(key) {
            self.abort_starting.insert(key.clone());
        }
    }

    /// 起動の直前に呼ぶ。終了中か、準備中に取りやめていればエラー。
    fn check_can_spawn(&mut self, key: &ChatKey) -> CommandResult<()> {
        if self.closing {
            return Err(UiError::new(ErrorCode::Busy, "アプリを終了しています"));
        }
        if self.abort_starting.remove(key) {
            return Err(UiError::new(ErrorCode::Cancelled, "停止しました"));
        }
        Ok(())
    }
}

#[derive(Clone, Default)]
pub struct Chats(Arc<(Mutex<ChatRegistry>, Condvar)>);

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ChatSendResult {
    pub turn: u64,
}

#[derive(Debug, Clone, Serialize)]
struct ChatEventPayload<'a> {
    project: &'a str,
    agent: ChatAgent,
    turn: u64,
    kind: ChatEventKind,
    text: &'a str,
}

struct ChatStartReservation {
    chats: Chats,
    key: ChatKey,
    armed: bool,
}

struct ReservedTurn {
    reservation: ChatStartReservation,
    conversation_id: Option<String>,
    generation: u64,
    turn: u64,
}

impl ChatStartReservation {
    fn acquire(chats: &Chats, key: ChatKey) -> CommandResult<ReservedTurn> {
        let (lock, _) = &*chats.0;
        let mut registry = lock.lock().map_err(|_| lock_error())?;
        if registry.closing {
            return Err(UiError::new(ErrorCode::Busy, "アプリを終了しています"));
        }
        if registry.active.contains_key(&key) || registry.starting.contains(&key) {
            return Err(UiError::new(
                ErrorCode::Busy,
                "この AI とのチャットは応答待ちです",
            ));
        }
        registry.starting.insert(key.clone());
        registry.abort_starting.remove(&key);
        registry.next_turn = registry.next_turn.saturating_add(1);
        let turn = registry.next_turn;
        let conversation_id = registry.sessions.get(&key).cloned();
        let generation = registry.generations.get(&key).copied().unwrap_or(0);
        Ok(ReservedTurn {
            reservation: Self {
                chats: chats.clone(),
                key,
                armed: true,
            },
            conversation_id,
            generation,
            turn,
        })
    }

    fn release(mut self, registry: &mut ChatRegistry, chats: &Chats) {
        self.armed = false;
        registry.starting.remove(&self.key);
        chats.0 .1.notify_all();
    }
}

impl Drop for ChatStartReservation {
    fn drop(&mut self) {
        if self.armed {
            let (lock, changed) = &*self.chats.0;
            let mut registry = lock.lock().unwrap_or_else(|err| err.into_inner());
            registry.starting.remove(&self.key);
            changed.notify_all();
        }
    }
}

impl Chats {
    /// アプリ終了時に実行中のチャットプロセスツリーをすべて停止する。
    pub fn cancel_all_for_exit(&self) {
        let (lock, changed) = &*self.0;
        let mut registry = lock.lock().unwrap_or_else(|err| err.into_inner());
        registry.closing = true;
        let cancels: Vec<ChatCancel> = registry.active.values().cloned().collect();
        for cancel in &cancels {
            cancel.cancel();
        }
        let _ = changed.wait_timeout_while(registry, EXIT_WAIT_TIMEOUT, |r| !r.active.is_empty());
    }

    fn finish_turn(&self, key: &ChatKey, generation: u64, conversation_id: Option<&str>) {
        let (lock, changed) = &*self.0;
        let mut registry = lock.lock().unwrap_or_else(|err| err.into_inner());
        if registry.generations.get(key).copied().unwrap_or(0) == generation {
            if let Some(id) = conversation_id.filter(|id| is_valid_conversation_id(id)) {
                registry.sessions.insert(key.clone(), id.to_owned());
            }
        }
        registry.active.remove(key);
        changed.notify_all();
    }

    fn cancel_key(&self, key: &ChatKey) {
        let (lock, _) = &*self.0;
        let mut registry = lock.lock().unwrap_or_else(|err| err.into_inner());
        registry.abort(key);
    }

    fn reset_key(&self, key: &ChatKey) {
        let (lock, _) = &*self.0;
        let mut registry = lock.lock().unwrap_or_else(|err| err.into_inner());
        registry.sessions.remove(key);
        let gen = registry.generations.entry(key.clone()).or_insert(0);
        *gen = gen.saturating_add(1);
        registry.abort(key);
    }

    /// 指定したプロジェクトで実行中または起動準備中のチャットがあるか返す。
    pub fn is_project_active(&self, canonical_root: &str) -> bool {
        let target = normalize_path_key(canonical_root);
        let (lock, _) = &*self.0;
        let Ok(registry) = lock.lock() else {
            return true;
        };
        registry.active.keys().any(|(proj, _)| proj == &target)
            || registry.starting.iter().any(|(proj, _)| proj == &target)
    }

    /// 指定したプロジェクトの全チャット会話・セッションを消去し、実行中・準備中のものを止める。
    pub fn clear_project(&self, canonical_root: &str) {
        let target = normalize_path_key(canonical_root);
        let (lock, _) = &*self.0;
        let mut registry = lock.lock().unwrap_or_else(|err| err.into_inner());
        registry.sessions.retain(|(proj, _), _| proj != &target);
        let mut keys_to_abort = Vec::new();
        for key in registry
            .active
            .keys()
            .chain(registry.starting.iter())
            .filter(|(proj, _)| proj == &target)
        {
            keys_to_abort.push(key.clone());
        }
        for key in keys_to_abort {
            let gen = registry.generations.entry(key.clone()).or_insert(0);
            *gen = gen.saturating_add(1);
            registry.abort(&key);
        }
    }

    #[cfg(test)]
    fn record_session_for_test(&self, key: ChatKey, id: &str) {
        let (lock, _) = &*self.0;
        let mut registry = lock.lock().unwrap();
        registry.sessions.insert(key, id.to_owned());
    }

    #[cfg(test)]
    fn session_for_test(&self, key: &ChatKey) -> Option<String> {
        let (lock, _) = &*self.0;
        let registry = lock.lock().unwrap();
        registry.sessions.get(key).cloned()
    }
}

fn find_agent_def(agents: &[AgentDef], agent: ChatAgent) -> CommandResult<&AgentDef> {
    let target = agent.id();
    agents
        .iter()
        .find(|def| def.id == target)
        .filter(|def| !def.command.is_empty())
        .ok_or_else(|| {
            UiError::new(
                ErrorCode::CommandNotFound,
                format!("{} のコマンド設定が見つかりません", agent.display_name()),
            )
        })
}

fn check_edit_allowed(
    canonical_root: &str,
    runs_active: bool,
    busy_tracker_active: bool,
    reifu_path: &str,
    reifu_client: &ReifuClient,
    probe: &dyn FsProbe,
) -> CommandResult<()> {
    let busy_err = || {
        UiError::new(
            ErrorCode::Busy,
            "このプロジェクトではランを実行中のため、「編集も許可」では送信できません",
        )
    };
    if runs_active || busy_tracker_active {
        return Err(busy_err());
    }
    let root_key = normalize_path_key(canonical_root);
    match reifu_client.ps(reifu_path) {
        Ok(report) => {
            for proc in report.processes {
                let proc_key = resolve_project_dir(&proc.dir, probe)
                    .ok()
                    .map(|p| normalize_path_key(&p))
                    .unwrap_or_else(|| normalize_path_key(&proc.dir));
                if proc_key == root_key {
                    return Err(busy_err());
                }
            }
            Ok(())
        }
        Err(err) if err.code == ErrorCode::ReifuNotFound => Ok(()),
        Err(err) => Err(err),
    }
}

struct ChatRequestParams<'a> {
    agent: ChatAgent,
    message: &'a str,
    allow_edit: bool,
    conversation_id: Option<&'a str>,
    agents: &'a [AgentDef],
    canonical_root: &'a str,
    timeout: Duration,
}

fn prepare_chat_request(
    params: ChatRequestParams<'_>,
    resolve_cmd: impl FnOnce(&str) -> CommandResult<String>,
) -> CommandResult<ChatProcessRequest> {
    if !params.agent.is_available() {
        return Err(UiError::new(
            ErrorCode::ChatUnavailable,
            "Codex のチャットは準備中です",
        ));
    }
    validate_chat_message(params.message)?;
    let def = find_agent_def(params.agents, params.agent)?;
    let program = resolve_cmd(&def.command[0])?;
    let invocation = build_chat_invocation(
        params.agent,
        &def.command[1..],
        params.allow_edit,
        params.conversation_id,
        params.message,
    )?;
    Ok(ChatProcessRequest {
        program,
        args: invocation.args,
        cwd: params.canonical_root.to_owned(),
        stdin: invocation.stdin,
        env: Vec::new(),
        timeout: params.timeout,
    })
}

fn outcome_to_terminal_event(outcome: ChatProcessOutcome) -> (ChatEventKind, String) {
    match outcome {
        ChatProcessOutcome::Canceled => (ChatEventKind::Canceled, "停止しました".to_owned()),
        ChatProcessOutcome::TimedOut {
            timeout_secs,
            stderr_tail,
        } => {
            let minutes = (timeout_secs / 60).max(1);
            let msg = if stderr_tail.is_empty() {
                format!("応答がタイムアウトしました（{minutes} 分）")
            } else {
                format!("応答がタイムアウトしました（{minutes} 分）\n{stderr_tail}")
            };
            (ChatEventKind::Error, msg)
        }
        ChatProcessOutcome::Exited {
            exit_code,
            stderr_tail,
        } => {
            let code_label = exit_code
                .map(|c| c.to_string())
                .unwrap_or_else(|| "不明".to_owned());
            let msg = if stderr_tail.is_empty() {
                format!("終わりのイベントなしで終了しました（終了コード: {code_label}）")
            } else {
                format!(
                    "終わりのイベントなしで終了しました（終了コード: {code_label}）\n{stderr_tail}"
                )
            };
            (ChatEventKind::Error, msg)
        }
    }
}

fn emit_chat_event(
    app: &AppHandle,
    project: &str,
    agent: ChatAgent,
    turn: u64,
    kind: ChatEventKind,
    text: &str,
) {
    let _ = app.emit(
        "chat-event",
        ChatEventPayload {
            project,
            agent,
            turn,
            kind,
            text,
        },
    );
}

#[tauri::command]
pub async fn chat_send(
    project: String,
    agent: ChatAgent,
    message: String,
    allow_edit: bool,
    app: AppHandle,
) -> CommandResult<ChatSendResult> {
    if !agent.is_available() {
        return Err(UiError::new(
            ErrorCode::ChatUnavailable,
            "Codex のチャットは準備中です",
        ));
    }
    validate_chat_message(&message)?;

    run_blocking(move || {
        let managed = app.state::<ManagedRuntime>();
        let (known_projects, agents, reifu_path, reifu_client) = {
            let runtime = managed.0.lock().map_err(|_| lock_error())?;
            (
                known_project_paths(&runtime),
                runtime.config.agents.clone(),
                runtime.config.general.reifu_path.clone(),
                runtime.reifu_client.clone(),
            )
        };
        let (matched_project, canonical) =
            resolve_listed_project(&known_projects, &project, &OsFsProbe)?;

        let chats = app.state::<Chats>().inner().clone();
        let key: ChatKey = (normalize_path_key(&canonical), agent);
        let reserved = ChatStartReservation::acquire(&chats, key.clone())?;

        if allow_edit {
            let runs_active = app.state::<Runs>().is_project_active(&canonical);
            let busy_active = reifu_client.is_project_busy(&canonical);
            check_edit_allowed(
                &canonical,
                runs_active,
                busy_active,
                &reifu_path,
                &reifu_client,
                &OsFsProbe,
            )?;
        }

        let req = prepare_chat_request(
            ChatRequestParams {
                agent,
                message: &message,
                allow_edit,
                conversation_id: reserved.conversation_id.as_deref(),
                agents: &agents,
                canonical_root: &canonical,
                timeout: CHAT_DEFAULT_TIMEOUT,
            },
            resolve_executable,
        )?;

        let (lock, _) = &*chats.0;
        let mut registry = lock.lock().map_err(|_| lock_error())?;
        // 予約の Drop も registry のロックを取るので、エラーのときは先に解放する。
        let process = match registry
            .check_can_spawn(&key)
            .and_then(|()| ChatProcess::spawn(&req))
        {
            Ok(process) => process,
            Err(err) => {
                reserved.reservation.release(&mut registry, &chats);
                return Err(err);
            }
        };
        let cancel = process.cancel_handle();
        let turn = reserved.turn;
        let generation = reserved.generation;
        registry.active.insert(key.clone(), cancel);
        reserved.reservation.release(&mut registry, &chats);
        drop(registry);

        std::thread::spawn(move || {
            let mut parser = ChatStreamParser::new(agent);
            // 終わりを知らせた直後に次を送れるよう、終わりのイベントは枠を空けてから出す。
            let mut terminal = None;
            let outcome = process.wait(|line| {
                for event in parser.parse_line(line) {
                    if matches!(event.kind, ChatEventKind::Done | ChatEventKind::Error) {
                        terminal.get_or_insert(event);
                        continue;
                    }
                    emit_chat_event(&app, &matched_project, agent, turn, event.kind, &event.text);
                }
            });

            let conv_id = parser.conversation_id().map(str::to_owned);
            chats.finish_turn(&key, generation, conv_id.as_deref());

            if let Some(event) = terminal {
                emit_chat_event(&app, &matched_project, agent, turn, event.kind, &event.text);
            } else {
                match outcome {
                    Ok(exit_outcome) => {
                        let (kind, text) = outcome_to_terminal_event(exit_outcome);
                        emit_chat_event(&app, &matched_project, agent, turn, kind, &text);
                    }
                    Err(err) => {
                        emit_chat_event(
                            &app,
                            &matched_project,
                            agent,
                            turn,
                            ChatEventKind::Error,
                            &err.message,
                        );
                    }
                }
            }
        });

        Ok(ChatSendResult { turn })
    })
    .await
}

#[tauri::command]
pub fn chat_cancel(
    project: String,
    agent: ChatAgent,
    runtime: State<'_, ManagedRuntime>,
    chats: State<'_, Chats>,
) -> CommandResult<()> {
    let known_projects = {
        let guard = runtime.0.lock().map_err(|_| lock_error())?;
        known_project_paths(&guard)
    };
    let canonical = resolve_listed_project(&known_projects, &project, &OsFsProbe)
        .map(|(_, canon)| canon)
        .ok();
    let key = (
        normalize_path_key(canonical.as_deref().unwrap_or(&project)),
        agent,
    );
    chats.cancel_key(&key);
    Ok(())
}

#[tauri::command]
pub fn chat_reset(
    project: String,
    agent: ChatAgent,
    runtime: State<'_, ManagedRuntime>,
    chats: State<'_, Chats>,
) -> CommandResult<()> {
    let known_projects = {
        let guard = runtime.0.lock().map_err(|_| lock_error())?;
        known_project_paths(&guard)
    };
    let (_, canonical) = resolve_listed_project(&known_projects, &project, &OsFsProbe)?;
    let key = (normalize_path_key(&canonical), agent);
    chats.reset_key(&key);
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs;

    use serde_json::json;
    use tempfile::tempdir;

    use super::*;
    use crate::commands::tests::fake_reifu_executable;

    fn sample_agents() -> Vec<AgentDef> {
        vec![
            AgentDef {
                id: "claude".to_owned(),
                name: "Claude".to_owned(),
                command: vec!["claude".to_owned(), "--verbose-extra".to_owned()],
                prompt_args: vec!["{prompt}".to_owned()],
                enabled: true,
            },
            AgentDef {
                id: "codex".to_owned(),
                name: "Codex".to_owned(),
                command: vec!["codex".to_owned()],
                prompt_args: vec!["{prompt}".to_owned()],
                enabled: true,
            },
            AgentDef {
                id: "antigravity".to_owned(),
                name: "Antigravity".to_owned(),
                command: vec!["agy".to_owned()],
                prompt_args: vec!["-i".to_owned(), "{prompt}".to_owned()],
                enabled: true,
            },
        ]
    }

    #[test]
    fn codex_send_is_rejected_without_resolving_or_spawning() {
        let agents = sample_agents();
        let err = prepare_chat_request(
            ChatRequestParams {
                agent: ChatAgent::Codex,
                message: "hello",
                allow_edit: false,
                conversation_id: None,
                agents: &agents,
                canonical_root: r"C:\work\app",
                timeout: CHAT_DEFAULT_TIMEOUT,
            },
            |_| panic!("must not resolve codex executable"),
        )
        .expect_err("codex must fail");
        assert_eq!(err.code, ErrorCode::ChatUnavailable);
    }

    #[test]
    fn concurrent_send_same_project_agent_is_busy_but_other_agent_allowed() {
        let chats = Chats::default();
        let key_claude = (r"c:\work\app".to_owned(), ChatAgent::Claude);
        let key_agy = (r"c:\work\app".to_owned(), ChatAgent::Antigravity);

        let first = ChatStartReservation::acquire(&chats, key_claude.clone()).unwrap();
        assert_eq!(first.turn, 1);

        let err = ChatStartReservation::acquire(&chats, key_claude.clone())
            .err()
            .expect("second claude send must be busy");
        assert_eq!(err.code, ErrorCode::Busy);

        // Different agent on same project is allowed simultaneously.
        let other = ChatStartReservation::acquire(&chats, key_agy).unwrap();
        assert_eq!(other.turn, 2);
        drop(other);
        drop(first);

        // After releasing, another claude turn can start.
        let second = ChatStartReservation::acquire(&chats, key_claude).unwrap();
        assert_eq!(second.turn, 3);
    }

    #[test]
    fn edit_mode_is_rejected_when_in_app_or_external_run_is_active() {
        let tmp = tempdir().unwrap();
        let proj = tmp.path().join("proj");
        fs::create_dir(&proj).unwrap();
        let canon = resolve_project_dir(proj.to_str().unwrap(), &OsFsProbe).unwrap();

        let idle_ps = json!({ "processes": [] }).to_string();
        let idle_client =
            ReifuClient::new().with_extra_env(vec![("FAKE_REIFU_PS_JSON".into(), idle_ps)]);

        // In-app run active
        let err = check_edit_allowed(
            &canon,
            true,
            false,
            fake_reifu_executable(),
            &idle_client,
            &OsFsProbe,
        )
        .unwrap_err();
        assert_eq!(err.code, ErrorCode::Busy);

        // Busy tracker active
        let err = check_edit_allowed(
            &canon,
            false,
            true,
            fake_reifu_executable(),
            &idle_client,
            &OsFsProbe,
        )
        .unwrap_err();
        assert_eq!(err.code, ErrorCode::Busy);

        // Idle -> allowed
        assert!(check_edit_allowed(
            &canon,
            false,
            false,
            fake_reifu_executable(),
            &idle_client,
            &OsFsProbe
        )
        .is_ok());

        // External run reported by `reifu ps --json`
        let running_ps = json!({
            "processes": [
                {
                    "id": "1",
                    "pid": 42,
                    "command": "run",
                    "dir": canon,
                    "options": ["--agent=codex"],
                    "progress": "1/2 01_init (implement)",
                    "started_at": "2026-12-29T10:00:00Z",
                    "elapsed_ms": 1000,
                    "canceling": false
                }
            ]
        })
        .to_string();
        let running_client =
            ReifuClient::new().with_extra_env(vec![("FAKE_REIFU_PS_JSON".into(), running_ps)]);
        let err = check_edit_allowed(
            &canon,
            false,
            false,
            fake_reifu_executable(),
            &running_client,
            &OsFsProbe,
        )
        .unwrap_err();
        assert_eq!(err.code, ErrorCode::Busy);
    }

    #[test]
    fn conversation_id_continues_and_reset_clears_and_invalidates_stale_turn() {
        let chats = Chats::default();
        let key = (r"c:\work\app".to_owned(), ChatAgent::Claude);

        let turn1 = ChatStartReservation::acquire(&chats, key.clone()).unwrap();
        assert_eq!(turn1.conversation_id, None);
        let gen1 = turn1.generation;
        drop(turn1);

        // Completing turn 1 saves the conversation id.
        chats.finish_turn(&key, gen1, Some("session-abc-1"));
        assert_eq!(
            chats.session_for_test(&key).as_deref(),
            Some("session-abc-1")
        );

        let turn2 = ChatStartReservation::acquire(&chats, key.clone()).unwrap();
        assert_eq!(turn2.conversation_id.as_deref(), Some("session-abc-1"));
        let agents = sample_agents();
        let req = prepare_chat_request(
            ChatRequestParams {
                agent: ChatAgent::Claude,
                message: "continue",
                allow_edit: false,
                conversation_id: turn2.conversation_id.as_deref(),
                agents: &agents,
                canonical_root: r"C:\work\app",
                timeout: CHAT_DEFAULT_TIMEOUT,
            },
            |_| Ok(r"C:\tools\claude.exe".to_owned()),
        )
        .unwrap();
        assert!(req
            .args
            .windows(2)
            .any(|w| w == ["--resume", "session-abc-1"]));
        let gen2 = turn2.generation;
        drop(turn2);

        // Reset clears session and bumps generation; late completion from gen2 must NOT restore it.
        chats.reset_key(&key);
        assert_eq!(chats.session_for_test(&key), None);
        chats.finish_turn(&key, gen2, Some("session-abc-1"));
        assert_eq!(chats.session_for_test(&key), None);
        chats.record_session_for_test(key.clone(), "new-id");
        assert_eq!(chats.session_for_test(&key).as_deref(), Some("new-id"));
    }

    #[test]
    fn stop_or_reset_while_starting_prevents_the_spawn() {
        let chats = Chats::default();
        let key: ChatKey = ("c:\\p".to_owned(), ChatAgent::Claude);
        for reset in [false, true] {
            let reserved = ChatStartReservation::acquire(&chats, key.clone()).unwrap();
            if reset {
                chats.reset_key(&key);
            } else {
                chats.cancel_key(&key);
            }
            let mut registry = chats.0 .0.lock().unwrap();
            assert_eq!(
                registry.check_can_spawn(&key).unwrap_err().code,
                ErrorCode::Cancelled
            );
            reserved.reservation.release(&mut registry, &chats);
        }
        // 何も準備していないときの「停止」は、次の送信に影響しない
        chats.cancel_key(&key);
        let reserved = ChatStartReservation::acquire(&chats, key.clone()).unwrap();
        let mut registry = chats.0 .0.lock().unwrap();
        assert!(registry.check_can_spawn(&key).is_ok());
        reserved.reservation.release(&mut registry, &chats);
    }

    #[test]
    fn cancel_all_for_exit_marks_closing_and_rejects_new_sends() {
        let tmp = tempdir().unwrap();
        let script = tmp.path().join("exit_wait.cmd");
        fs::write(
            &script,
            "@echo off\r\necho READY\r\ncmd.exe /c \"ping -n 30 127.0.0.1 >nul\"\r\n",
        )
        .unwrap();

        let chats = Chats::default();
        let key = (r"c:\work\app".to_owned(), ChatAgent::Antigravity);
        let req = ChatProcessRequest {
            program: script.to_string_lossy().into_owned(),
            args: Vec::new(),
            cwd: tmp.path().to_string_lossy().into_owned(),
            stdin: String::new(),
            env: Vec::new(),
            timeout: Duration::from_secs(20),
        };
        let proc = ChatProcess::spawn(&req).expect("spawn exit test process");
        let cancel = proc.cancel_handle();
        {
            let (lock, _) = &*chats.0;
            lock.lock().unwrap().active.insert(key.clone(), cancel);
        }

        let (ready_tx, ready_rx) = std::sync::mpsc::channel();
        let chats_bg = chats.clone();
        let key_bg = key.clone();
        let worker = std::thread::spawn(move || {
            let outcome = proc
                .wait(|line| {
                    if line.trim() == "READY" {
                        let _ = ready_tx.send(());
                    }
                })
                .unwrap();
            chats_bg.finish_turn(&key_bg, 0, None);
            outcome
        });

        ready_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        chats.cancel_all_for_exit();
        assert_eq!(worker.join().unwrap(), ChatProcessOutcome::Canceled);
        assert!(chats.0 .0.lock().unwrap().active.is_empty());

        let err = ChatStartReservation::acquire(&chats, key)
            .err()
            .expect("closing must reject new sends");
        assert_eq!(err.code, ErrorCode::Busy);
    }

    #[test]
    fn clear_project_removes_sessions_and_is_project_active_detects_starting_or_active() {
        let chats = Chats::default();
        let target = r"C:\hub\feat-a";
        let other = r"C:\hub\main";
        let key_claude = (normalize_path_key(target), ChatAgent::Claude);
        let key_other = (normalize_path_key(other), ChatAgent::Claude);

        chats.record_session_for_test(key_claude.clone(), "sess-feat");
        chats.record_session_for_test(key_other.clone(), "sess-main");
        assert!(!chats.is_project_active(target));

        let reserved = ChatStartReservation::acquire(&chats, key_claude.clone()).unwrap();
        assert!(chats.is_project_active(target));
        assert!(!chats.is_project_active(other));

        chats.clear_project(target);
        assert_eq!(chats.session_for_test(&key_claude), None);
        assert_eq!(
            chats.session_for_test(&key_other).as_deref(),
            Some("sess-main")
        );
        {
            let mut registry = chats.0 .0.lock().unwrap();
            assert_eq!(
                registry.check_can_spawn(&key_claude).unwrap_err().code,
                ErrorCode::Cancelled
            );
            reserved.reservation.release(&mut registry, &chats);
        }
        assert!(!chats.is_project_active(target));
    }
}
