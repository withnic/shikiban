use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::error::{ErrorCode, UiError};

/// チャットの本文の最大文字数（仕様 022 §3.6）。
pub const MAX_CHAT_MESSAGE_CHARS: usize = 20_000;

/// 会話 ID の最大長（仕様 022 §3.6: `^[0-9A-Za-z-]{1,64}$`）。
pub const MAX_CONVERSATION_ID_LEN: usize = 64;

/// 1 回の応答のタイムアウト（仕様 022 §3.6: 30 分）。
pub const CHAT_TIMEOUT_SECS: u64 = 30 * 60;

/// チャットで指定できる AI（仕様 022 §3.6）。Codex はダミー。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChatAgent {
    Codex,
    Claude,
    Antigravity,
}

impl ChatAgent {
    /// 設定 `AgentDef.id` と照合する ID。
    pub fn id(self) -> &'static str {
        match self {
            Self::Codex => "codex",
            Self::Claude => "claude",
            Self::Antigravity => "antigravity",
        }
    }

    /// 画面・エラー向けの表示名。
    pub fn display_name(self) -> &'static str {
        match self {
            Self::Codex => "Codex",
            Self::Claude => "Claude",
            Self::Antigravity => "Antigravity",
        }
    }

    /// チャット実行に対応しているか（Codex はダミーで不可）。
    pub fn is_available(self) -> bool {
        !matches!(self, Self::Codex)
    }
}

/// `chat-event` の種別（仕様 022 §3.6）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChatEventKind {
    Delta,
    Tool,
    Notice,
    Done,
    Error,
    Canceled,
}

/// AI の 1 行出力から取り出したイベント。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatParsedEvent {
    pub kind: ChatEventKind,
    pub text: String,
}

/// 子プロセスに渡す引数と標準入力の組。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatInvocation {
    pub args: Vec<String>,
    pub stdin: String,
}

/// 本文を検査する（空白だけ・20,000 文字超を拒否）。
pub fn validate_chat_message(message: &str) -> Result<(), UiError> {
    if message.trim().is_empty() {
        return Err(UiError::new(
            ErrorCode::UnsafeArgument,
            "メッセージが空です",
        ));
    }
    if message.chars().count() > MAX_CHAT_MESSAGE_CHARS {
        return Err(UiError::new(
            ErrorCode::UnsafeArgument,
            format!("メッセージが上限（{MAX_CHAT_MESSAGE_CHARS} 文字）を超えています"),
        ));
    }
    Ok(())
}

/// 会話 ID が `^[0-9A-Za-z-]{1,64}$` に合うか判定する。
pub fn is_valid_conversation_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_CONVERSATION_ID_LEN
        && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// 会話 ID を検査する。
pub fn validate_conversation_id(id: &str) -> Result<(), UiError> {
    if is_valid_conversation_id(id) {
        Ok(())
    } else {
        Err(UiError::new(
            ErrorCode::UnsafeArgument,
            "会話 ID の形式が不正です",
        ))
    }
}

/// 仕様 022 §3.6 の表に従ってチャット実行の引数と標準入力を組み立てる。
///
/// 自由な本文は必ず `stdin` にだけ入れ、`args` には一切含めない。
pub fn build_chat_invocation(
    agent: ChatAgent,
    extra_args: &[String],
    allow_edit: bool,
    conversation_id: Option<&str>,
    message: &str,
) -> Result<ChatInvocation, UiError> {
    if !agent.is_available() {
        return Err(UiError::new(
            ErrorCode::ChatUnavailable,
            "Codex のチャットは準備中です",
        ));
    }

    validate_chat_message(message)?;
    if let Some(id) = conversation_id {
        validate_conversation_id(id)?;
    }

    let mut args = extra_args.to_vec();
    match agent {
        ChatAgent::Codex => unreachable!("checked is_available above"),
        ChatAgent::Claude => {
            args.extend(
                [
                    "-p",
                    "--output-format",
                    "stream-json",
                    "--verbose",
                    "--include-partial-messages",
                ]
                .into_iter()
                .map(str::to_owned),
            );
            if allow_edit {
                args.push("--permission-mode".to_owned());
                args.push("acceptEdits".to_owned());
            } else {
                args.push("--tools".to_owned());
                args.push("Read,Glob,Grep".to_owned());
                // `--tools` は内蔵ツールだけに効くので、MCP のツールもなくす。
                args.push("--strict-mcp-config".to_owned());
            }
            if let Some(id) = conversation_id {
                args.push("--resume".to_owned());
                args.push(id.to_owned());
            }
            Ok(ChatInvocation {
                args,
                stdin: message.to_owned(),
            })
        }
        ChatAgent::Antigravity => {
            args.push("--mode".to_owned());
            args.push(if allow_edit { "accept-edits" } else { "plan" }.to_owned());
            args.extend(
                [
                    "--input-format",
                    "stream-json",
                    "--output-format",
                    "stream-json",
                ]
                .into_iter()
                .map(str::to_owned),
            );
            if let Some(id) = conversation_id {
                args.push("--conversation".to_owned());
                args.push(id.to_owned());
            }
            args.push("-p=".to_owned());
            let payload = json!({
                "event": "user",
                "message": {
                    "role": "user",
                    "content": message,
                }
            });
            let line = serde_json::to_string(&payload).map_err(|err| {
                UiError::new(
                    ErrorCode::UnsafeArgument,
                    format!("送信データの組み立てに失敗しました: {err}"),
                )
            })?;
            Ok(ChatInvocation {
                args,
                stdin: format!("{line}\n"),
            })
        }
    }
}

/// 1 行 1 JSON の AI 出力を状態つきで解析する。
#[derive(Debug, Clone)]
pub struct ChatStreamParser {
    agent: ChatAgent,
    conversation_id: Option<String>,
    received_delta: bool,
    finished: bool,
    /// 最後にツールとして知らせた Antigravity の `step_index`。
    last_tool_step: Option<u64>,
}

impl ChatStreamParser {
    pub fn new(agent: ChatAgent) -> Self {
        Self {
            agent,
            conversation_id: None,
            received_delta: false,
            finished: false,
            last_tool_step: None,
        }
    }

    pub fn conversation_id(&self) -> Option<&str> {
        self.conversation_id.as_deref()
    }

    pub fn is_finished(&self) -> bool {
        self.finished
    }

    pub fn parse_line(&mut self, line: &str) -> Vec<ChatParsedEvent> {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            return Vec::new();
        }
        let Ok(Value::Object(map)) = serde_json::from_str::<Value>(trimmed) else {
            return Vec::new();
        };

        match self.agent {
            ChatAgent::Codex => Vec::new(),
            ChatAgent::Claude => self.parse_claude_object(&map),
            ChatAgent::Antigravity => self.parse_antigravity_object(&map),
        }
    }

    fn record_conversation_id(&mut self, candidate: Option<&str>) {
        if let Some(id) = candidate {
            if is_valid_conversation_id(id) {
                self.conversation_id = Some(id.to_owned());
            }
        }
    }

    fn parse_claude_object(
        &mut self,
        map: &serde_json::Map<String, Value>,
    ) -> Vec<ChatParsedEvent> {
        let mut events = Vec::new();
        let kind = map.get("type").and_then(Value::as_str).unwrap_or("");
        match kind {
            "system" => {
                let subtype = map.get("subtype").and_then(Value::as_str);
                if subtype == Some("init") {
                    self.record_conversation_id(map.get("session_id").and_then(Value::as_str));
                } else if let Some(text) = non_empty_str(map.get("message")) {
                    events.push(ChatParsedEvent {
                        kind: ChatEventKind::Notice,
                        text: text.to_owned(),
                    });
                }
            }
            "stream_event" => {
                let delta = map.get("event").and_then(|e| e.get("delta"));
                let is_text_delta =
                    delta.and_then(|d| d.get("type")).and_then(Value::as_str) == Some("text_delta");
                if is_text_delta {
                    if let Some(text) = delta.and_then(|d| non_empty_str(d.get("text"))) {
                        self.received_delta = true;
                        events.push(ChatParsedEvent {
                            kind: ChatEventKind::Delta,
                            text: text.to_owned(),
                        });
                    }
                }
            }
            "assistant" => {
                let content = map
                    .get("message")
                    .and_then(|m| m.get("content"))
                    .and_then(Value::as_array)
                    .or_else(|| map.get("content").and_then(Value::as_array));
                if let Some(items) = content {
                    for item in items {
                        match item.get("type").and_then(Value::as_str) {
                            Some("text") if !self.received_delta => {
                                if let Some(text) = non_empty_str(item.get("text")) {
                                    events.push(ChatParsedEvent {
                                        kind: ChatEventKind::Delta,
                                        text: text.to_owned(),
                                    });
                                }
                            }
                            Some("tool_use") => {
                                if let Some(name) = non_empty_str(item.get("name")) {
                                    events.push(ChatParsedEvent {
                                        kind: ChatEventKind::Tool,
                                        text: name.to_owned(),
                                    });
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
            "result" => {
                self.finished = true;
                if self.conversation_id.is_none() {
                    self.record_conversation_id(map.get("session_id").and_then(Value::as_str));
                }
                if map.get("is_error").and_then(Value::as_bool) == Some(true) {
                    let text = extract_claude_error(map);
                    events.push(ChatParsedEvent {
                        kind: ChatEventKind::Error,
                        text,
                    });
                } else {
                    events.push(ChatParsedEvent {
                        kind: ChatEventKind::Done,
                        text: String::new(),
                    });
                }
            }
            _ => {}
        }
        events
    }

    fn parse_antigravity_object(
        &mut self,
        map: &serde_json::Map<String, Value>,
    ) -> Vec<ChatParsedEvent> {
        let mut events = Vec::new();
        let event = map
            .get("event")
            .and_then(Value::as_str)
            .or_else(|| map.get("type").and_then(Value::as_str))
            .unwrap_or("");
        match event {
            "init" => {
                self.record_conversation_id(map.get("conversation_id").and_then(Value::as_str));
            }
            // 中身は `event` と同じ名前のキーの下に入る（agy 1.6.4 の実物）。
            "step_update" => {
                let Some(map) = map.get("step_update").and_then(Value::as_object) else {
                    return events;
                };
                let step_type = map.get("step_type").and_then(Value::as_str).unwrap_or("");
                match step_type {
                    "agent_response" => {
                        if let Some(text) = non_empty_str(map.get("text_delta")) {
                            events.push(ChatParsedEvent {
                                kind: ChatEventKind::Delta,
                                text: text.to_owned(),
                            });
                        }
                    }
                    "user_input" | "system_message" | "" => {}
                    other => {
                        // 同じステップは ACTIVE と DONE の 2 回届くので、1 回だけ知らせる。
                        let index = map.get("step_index").and_then(Value::as_u64);
                        if index.is_some() && index == self.last_tool_step {
                            return events;
                        }
                        self.last_tool_step = index;
                        events.push(ChatParsedEvent {
                            kind: ChatEventKind::Tool,
                            text: non_empty_str(map.get("tool_name"))
                                .unwrap_or(other)
                                .to_owned(),
                        });
                    }
                }
            }
            "notice" => {
                if let Some(text) =
                    non_empty_str(map.get("message")).or_else(|| non_empty_str(map.get("text")))
                {
                    events.push(ChatParsedEvent {
                        kind: ChatEventKind::Notice,
                        text: text.to_owned(),
                    });
                }
            }
            "result" => {
                self.finished = true;
                let empty = serde_json::Map::new();
                let map = map
                    .get("result")
                    .and_then(Value::as_object)
                    .unwrap_or(&empty);
                let status = map.get("status").and_then(Value::as_str);
                if status == Some("SUCCESS") {
                    events.push(ChatParsedEvent {
                        kind: ChatEventKind::Done,
                        text: String::new(),
                    });
                } else {
                    let text = extract_antigravity_error(map, status);
                    events.push(ChatParsedEvent {
                        kind: ChatEventKind::Error,
                        text,
                    });
                }
            }
            _ => {}
        }
        events
    }
}

fn non_empty_str(value: Option<&Value>) -> Option<&str> {
    value.and_then(Value::as_str).filter(|s| !s.is_empty())
}

fn extract_claude_error(map: &serde_json::Map<String, Value>) -> String {
    if let Some(text) = non_empty_str(map.get("result")) {
        return text.to_owned();
    }
    if let Some(text) = non_empty_str(map.get("error")) {
        return text.to_owned();
    }
    if let Some(errors) = map.get("errors").and_then(Value::as_array) {
        let joined: Vec<&str> = errors
            .iter()
            .filter_map(|v| v.as_str().filter(|s| !s.is_empty()))
            .collect();
        if !joined.is_empty() {
            return joined.join("\n");
        }
    }
    "Claude がエラーで終了しました".to_owned()
}

fn extract_antigravity_error(map: &serde_json::Map<String, Value>, status: Option<&str>) -> String {
    if let Some(err) = map.get("error") {
        if let Some(text) = err.as_str().filter(|s| !s.is_empty()) {
            return text.to_owned();
        }
        if let Some(text) = non_empty_str(err.get("message")) {
            return text.to_owned();
        }
    }
    if let Some(text) =
        non_empty_str(map.get("message")).or_else(|| non_empty_str(map.get("result")))
    {
        return text.to_owned();
    }
    match status {
        Some(s) if !s.is_empty() => format!("Antigravity がエラーで終了しました（status: {s}）"),
        _ => "Antigravity がエラーで終了しました".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invocation_matrix_for_claude_and_antigravity() {
        let msg = "秘密の質問 --dangerously-skip-permissions \"quoted\" & | \n2行目";
        let extra = vec!["--extra".to_owned()];

        // Claude × read-only × new
        let inv = build_chat_invocation(ChatAgent::Claude, &extra, false, None, msg).unwrap();
        assert_eq!(
            inv.args,
            vec![
                "--extra",
                "-p",
                "--output-format",
                "stream-json",
                "--verbose",
                "--include-partial-messages",
                "--tools",
                "Read,Glob,Grep",
                "--strict-mcp-config",
            ]
        );
        assert_eq!(inv.stdin, msg);
        assert!(inv.args.iter().all(|a| !a.contains("秘密の質問")));

        // Claude × read-only × resume
        let inv =
            build_chat_invocation(ChatAgent::Claude, &[], false, Some("abc-123-XYZ"), msg).unwrap();
        assert_eq!(
            inv.args,
            vec![
                "-p",
                "--output-format",
                "stream-json",
                "--verbose",
                "--include-partial-messages",
                "--tools",
                "Read,Glob,Grep",
                "--strict-mcp-config",
                "--resume",
                "abc-123-XYZ",
            ]
        );
        assert_eq!(inv.stdin, msg);

        // Claude × edit × new
        let inv = build_chat_invocation(ChatAgent::Claude, &[], true, None, msg).unwrap();
        assert_eq!(
            inv.args,
            vec![
                "-p",
                "--output-format",
                "stream-json",
                "--verbose",
                "--include-partial-messages",
                "--permission-mode",
                "acceptEdits",
            ]
        );
        assert_eq!(inv.stdin, msg);

        // Claude × edit × resume
        let inv =
            build_chat_invocation(ChatAgent::Claude, &[], true, Some("sess-01"), msg).unwrap();
        assert_eq!(
            inv.args,
            vec![
                "-p",
                "--output-format",
                "stream-json",
                "--verbose",
                "--include-partial-messages",
                "--permission-mode",
                "acceptEdits",
                "--resume",
                "sess-01",
            ]
        );
        assert_eq!(inv.stdin, msg);

        // Antigravity × read-only × new
        let inv = build_chat_invocation(ChatAgent::Antigravity, &extra, false, None, msg).unwrap();
        assert_eq!(
            inv.args,
            vec![
                "--extra",
                "--mode",
                "plan",
                "--input-format",
                "stream-json",
                "--output-format",
                "stream-json",
                "-p=",
            ]
        );
        assert!(inv.stdin.ends_with('\n'));
        let parsed: Value = serde_json::from_str(inv.stdin.trim_end()).unwrap();
        assert_eq!(
            parsed,
            json!({
                "event": "user",
                "message": { "role": "user", "content": msg }
            })
        );
        assert!(inv.args.iter().all(|a| !a.contains("秘密の質問")));

        // Antigravity × read-only × resume (`--conversation` before `-p=`)
        let inv = build_chat_invocation(ChatAgent::Antigravity, &[], false, Some("conv-42"), msg)
            .unwrap();
        assert_eq!(
            inv.args,
            vec![
                "--mode",
                "plan",
                "--input-format",
                "stream-json",
                "--output-format",
                "stream-json",
                "--conversation",
                "conv-42",
                "-p=",
            ]
        );

        // Antigravity × edit × new
        let inv = build_chat_invocation(ChatAgent::Antigravity, &[], true, None, msg).unwrap();
        assert_eq!(
            inv.args,
            vec![
                "--mode",
                "accept-edits",
                "--input-format",
                "stream-json",
                "--output-format",
                "stream-json",
                "-p=",
            ]
        );

        // Antigravity × edit × resume
        let inv =
            build_chat_invocation(ChatAgent::Antigravity, &[], true, Some("conv-99"), msg).unwrap();
        assert_eq!(
            inv.args,
            vec![
                "--mode",
                "accept-edits",
                "--input-format",
                "stream-json",
                "--output-format",
                "stream-json",
                "--conversation",
                "conv-99",
                "-p=",
            ]
        );
    }

    #[test]
    fn codex_is_rejected_with_chat_unavailable() {
        let err = build_chat_invocation(ChatAgent::Codex, &[], false, None, "hello")
            .expect_err("codex must be rejected");
        assert_eq!(err.code, ErrorCode::ChatUnavailable);
        assert!(err.message.contains("準備中"));
    }

    #[test]
    fn message_and_conversation_id_validation() {
        assert_eq!(
            validate_chat_message("").unwrap_err().code,
            ErrorCode::UnsafeArgument
        );
        assert_eq!(
            validate_chat_message("  \n\t  ").unwrap_err().code,
            ErrorCode::UnsafeArgument
        );
        let at_limit = "あ".repeat(MAX_CHAT_MESSAGE_CHARS);
        assert!(validate_chat_message(&at_limit).is_ok());
        let over_limit = "あ".repeat(MAX_CHAT_MESSAGE_CHARS + 1);
        assert_eq!(
            validate_chat_message(&over_limit).unwrap_err().code,
            ErrorCode::UnsafeArgument
        );

        assert!(is_valid_conversation_id("a"));
        assert!(is_valid_conversation_id(
            "550e8400-e29b-41d4-a716-446655440000"
        ));
        assert!(is_valid_conversation_id(&"Z".repeat(64)));

        for bad in [
            "",
            &"a".repeat(65),
            "abc_def",
            "abc def",
            "../etc",
            "id;rm",
            "日本語",
        ] {
            assert!(!is_valid_conversation_id(bad), "should reject {bad:?}");
            assert_eq!(
                build_chat_invocation(ChatAgent::Claude, &[], false, Some(bad), "hi")
                    .unwrap_err()
                    .code,
                ErrorCode::UnsafeArgument
            );
        }
    }

    #[test]
    fn claude_stream_parser_avoids_duplicate_text_and_handles_events() {
        let mut parser = ChatStreamParser::new(ChatAgent::Claude);
        assert!(parser.parse_line("not json at all").is_empty());
        assert!(parser.parse_line(r#"{"type":"unknown","x":1}"#).is_empty());

        // system/init stores session_id
        assert!(parser
            .parse_line(
                r#"{"type":"system","subtype":"init","session_id":"11111111-2222-3333-4444-555555555555"}"#
            )
            .is_empty());
        assert_eq!(
            parser.conversation_id(),
            Some("11111111-2222-3333-4444-555555555555")
        );

        // non-init system event produces notice
        assert_eq!(
            parser.parse_line(r#"{"type":"system","subtype":"status","message":"compacting"}"#),
            vec![ChatParsedEvent {
                kind: ChatEventKind::Notice,
                text: "compacting".to_owned()
            }]
        );

        // 内部状態（Claude Code 2.1.358 の実物）は会話に出さない
        assert!(parser
            .parse_line(r#"{"type":"system","subtype":"status","status":"requesting"}"#)
            .is_empty());

        // stream_event delta
        assert_eq!(
            parser.parse_line(
                r#"{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"こん"}}}"#
            ),
            vec![ChatParsedEvent {
                kind: ChatEventKind::Delta,
                text: "こん".to_owned()
            }]
        );
        assert_eq!(
            parser.parse_line(
                r#"{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"にちは"}}}"#
            ),
            vec![ChatParsedEvent {
                kind: ChatEventKind::Delta,
                text: "にちは".to_owned()
            }]
        );

        // assistant full text MUST be ignored because deltas were received, but tool_use is emitted
        assert_eq!(
            parser.parse_line(
                r#"{"type":"assistant","message":{"content":[{"type":"text","text":"こんにちは"},{"type":"tool_use","name":"Read"}]}}"#
            ),
            vec![ChatParsedEvent {
                kind: ChatEventKind::Tool,
                text: "Read".to_owned()
            }]
        );

        // result success
        assert_eq!(
            parser.parse_line(r#"{"type":"result","subtype":"success","is_error":false}"#),
            vec![ChatParsedEvent {
                kind: ChatEventKind::Done,
                text: String::new()
            }]
        );
        assert!(parser.is_finished());

        // Assistant full text fallback when no delta arrived, and result is_error: true
        let mut fallback = ChatStreamParser::new(ChatAgent::Claude);
        assert!(fallback
            .parse_line(r#"{"type":"system","subtype":"init","session_id":"bad id!"}"#)
            .is_empty());
        assert_eq!(fallback.conversation_id(), None);
        assert_eq!(
            fallback.parse_line(
                r#"{"type":"assistant","message":{"content":[{"type":"text","text":"全文のみ"}]}}"#
            ),
            vec![ChatParsedEvent {
                kind: ChatEventKind::Delta,
                text: "全文のみ".to_owned()
            }]
        );
        assert_eq!(
            fallback.parse_line(
                r#"{"type":"result","is_error":true,"result":"API error: not logged in"}"#
            ),
            vec![ChatParsedEvent {
                kind: ChatEventKind::Error,
                text: "API error: not logged in".to_owned()
            }]
        );
        assert!(fallback.is_finished());
    }

    #[test]
    fn antigravity_stream_parser_handles_init_steps_and_error_status() {
        let mut parser = ChatStreamParser::new(ChatAgent::Antigravity);
        assert!(parser.parse_line("noise line").is_empty());
        assert!(parser
            .parse_line(r#"{"event":"init","conversation_id":"agy-conv-123"}"#)
            .is_empty());
        assert_eq!(parser.conversation_id(), Some("agy-conv-123"));

        // user_input & system_message ignored（以下は agy 1.6.4 の実物の形）
        assert!(parser
            .parse_line(r#"{"event":"step_update","step_update":{"conversation_id":"agy-conv-123","step_index":0,"state":"DONE","step_type":"user_input"}}"#)
            .is_empty());
        assert!(parser
            .parse_line(
                r#"{"event":"step_update","step_update":{"step_index":3,"state":"DONE","step_type":"system_message","duration_seconds":0.0005159}}"#
            )
            .is_empty());

        // agent_response produces delta
        assert_eq!(
            parser.parse_line(
                r#"{"event":"step_update","step_update":{"step_index":4,"state":"ACTIVE","step_type":"agent_response","text_delta":"回答"}}"#
            ),
            vec![ChatParsedEvent {
                kind: ChatEventKind::Delta,
                text: "回答".to_owned()
            }]
        );

        // other step_type produces tool
        assert_eq!(
            parser.parse_line(
                r#"{"event":"step_update","step_update":{"step_index":5,"state":"ACTIVE","step_type":"tool","tool_name":"read_file"}}"#
            ),
            vec![ChatParsedEvent {
                kind: ChatEventKind::Tool,
                text: "read_file".to_owned()
            }]
        );
        // 同じステップの DONE では繰り返さない
        assert!(parser
            .parse_line(
                r#"{"event":"step_update","step_update":{"step_index":5,"state":"DONE","step_type":"tool","tool_name":"read_file"}}"#
            )
            .is_empty());

        // notice
        assert_eq!(
            parser.parse_line(r#"{"event":"notice","message":"お知らせ"}"#),
            vec![ChatParsedEvent {
                kind: ChatEventKind::Notice,
                text: "お知らせ".to_owned()
            }]
        );

        // result ERROR
        assert_eq!(
            parser.parse_line(r#"{"event":"result","result":{"status":"ERROR","response":"","error":"network failure"}}"#),
            vec![ChatParsedEvent {
                kind: ChatEventKind::Error,
                text: "network failure".to_owned()
            }]
        );
        assert!(parser.is_finished());

        // result SUCCESS
        let mut ok_parser = ChatStreamParser::new(ChatAgent::Antigravity);
        assert_eq!(
            ok_parser.parse_line(r#"{"event":"result","result":{"status":"SUCCESS","response":"回答\n","num_turns":1}}"#),
            vec![ChatParsedEvent {
                kind: ChatEventKind::Done,
                text: String::new()
            }]
        );
        assert!(ok_parser.is_finished());

        // invalid conversation_id ignored
        let mut bad_id = ChatStreamParser::new(ChatAgent::Antigravity);
        assert!(bad_id
            .parse_line(r#"{"event":"init","conversation_id":"bad_id"}"#)
            .is_empty());
        assert_eq!(bad_id.conversation_id(), None);
    }
}
