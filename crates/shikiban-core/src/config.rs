use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::error::{ErrorCode, UiError};
use crate::path_policy::{
    has_control_chars, is_local_absolute_path, is_unc_path, validate_local_absolute_path, FsProbe,
};

pub const CONFIG_VERSION: u32 = 1;
pub const MAX_WORKSPACE_DIRS: usize = 20;
pub const MAX_NAME_LEN: usize = 40;
pub const MAX_ARG_LEN: usize = 512;
pub const MAX_PROMPT_LEN: usize = 1000;

/// エージェントの起動先（02 §2.1）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LauncherKind {
    #[default]
    WindowsTerminal,
    Console,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct General {
    pub reifu_path: String,
    pub git_path: String,
    pub launcher: LauncherKind,
    pub workspace_dirs: Vec<String>,
    /// 詳細を表示する（プロモード、仕様 019）。オフのときはファイルツリーを出さない。
    #[serde(default)]
    pub show_details: bool,
}

impl Default for General {
    fn default() -> Self {
        Self {
            reifu_path: String::new(),
            git_path: String::new(),
            launcher: LauncherKind::WindowsTerminal,
            workspace_dirs: Vec::new(),
            show_details: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tree {
    pub hidden: Vec<String>,
}

impl Default for Tree {
    fn default() -> Self {
        Self {
            hidden: vec![
                ".git".to_string(),
                "node_modules".to_string(),
                "target".to_string(),
                ".reifu".to_string(),
            ],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Prompts {
    pub phase0: String,
    pub add_feature: String,
    pub investigate: String,
}

impl Default for Prompts {
    fn default() -> Self {
        Self {
            phase0: "Read prompts/phase0.md and follow the instructions in it.".to_string(),
            add_feature: "Read prompts/add_feature.md and follow the instructions in it."
                .to_string(),
            investigate: "BLOCKED_REPORT.md（あれば）、reifu logs で見られる最新のランのそのフェーズのログとレビュー、.reifu.jsonc、そのフェーズのプロンプト（prompts/phases/）を読み、止まった原因と直し方を日本語で報告してください。ファイルは変更しないでください。".to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentDef {
    pub id: String,
    pub name: String,
    pub command: Vec<String>,
    pub prompt_args: Vec<String>,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditorDef {
    pub id: String,
    pub name: String,
    pub command: Vec<String>,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Config {
    pub version: u32,
    pub general: General,
    pub tree: Tree,
    pub prompts: Prompts,
    pub agents: Vec<AgentDef>,
    pub editors: Vec<EditorDef>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            version: CONFIG_VERSION,
            general: General::default(),
            tree: Tree::default(),
            prompts: Prompts::default(),
            agents: builtin_agents(),
            editors: builtin_editors(),
        }
    }
}

/// 内蔵エージェント定義 4 つ（02 §2.1）。
pub fn builtin_agents() -> Vec<AgentDef> {
    vec![
        AgentDef {
            id: "claude".to_string(),
            name: "Claude".to_string(),
            command: vec!["claude".to_string()],
            prompt_args: vec!["{prompt}".to_string()],
            enabled: true,
        },
        AgentDef {
            id: "codex".to_string(),
            name: "Codex".to_string(),
            command: vec!["codex".to_string()],
            prompt_args: vec!["{prompt}".to_string()],
            enabled: true,
        },
        AgentDef {
            id: "antigravity".to_string(),
            name: "Antigravity".to_string(),
            command: vec!["agy".to_string()],
            prompt_args: vec!["-i".to_string(), "{prompt}".to_string()],
            enabled: true,
        },
        AgentDef {
            id: "gemini".to_string(),
            name: "Gemini".to_string(),
            command: vec!["gemini".to_string()],
            prompt_args: vec!["-i".to_string(), "{prompt}".to_string()],
            enabled: false,
        },
    ]
}

/// 内蔵エディター定義 3 つ（02 §2.1）。
pub fn builtin_editors() -> Vec<EditorDef> {
    vec![
        EditorDef {
            id: "zed".to_string(),
            name: "Zed".to_string(),
            command: vec!["zed".to_string()],
            enabled: true,
        },
        EditorDef {
            id: "vscode".to_string(),
            name: "VS Code".to_string(),
            command: vec!["code".to_string()],
            enabled: true,
        },
        EditorDef {
            id: "goland".to_string(),
            name: "GoLand".to_string(),
            command: vec!["goland".to_string()],
            enabled: true,
        },
    ]
}

/// 設定ファイルの構文エラーまたはバリデーションエラー。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ConfigError {
    #[error("設定ファイルの構文エラー（{line} 行 {col} 列）: {message}")]
    Parse {
        line: usize,
        col: usize,
        message: String,
    },
    #[error("設定の値が不正です（{key}）: {message}")]
    Validation { key: String, message: String },
}

impl From<ConfigError> for UiError {
    fn from(err: ConfigError) -> Self {
        UiError::new(ErrorCode::ConfigInvalid, err.to_string())
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawConfig {
    version: Option<u32>,
    #[serde(default)]
    general: RawGeneral,
    #[serde(default)]
    tree: RawTree,
    #[serde(default)]
    prompts: RawPrompts,
    #[serde(default)]
    agents: Vec<RawAgentDef>,
    #[serde(default)]
    editors: Vec<RawEditorDef>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawGeneral {
    reifu_path: Option<String>,
    git_path: Option<String>,
    launcher: Option<LauncherKind>,
    workspace_dirs: Option<Vec<String>>,
    show_details: Option<bool>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawTree {
    hidden: Option<Vec<String>>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPrompts {
    phase0: Option<String>,
    add_feature: Option<String>,
    investigate: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawAgentDef {
    id: String,
    name: String,
    command: Vec<String>,
    #[serde(default)]
    prompt_args: Vec<String>,
    #[serde(default = "default_true")]
    enabled: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawEditorDef {
    id: String,
    name: String,
    command: Vec<String>,
    #[serde(default = "default_true")]
    enabled: bool,
}

fn default_true() -> bool {
    true
}

/// TOML テキストを解析し、内蔵定義とマージしてバリデーションする。
pub fn parse_config(text: &str, probe: &dyn FsProbe) -> Result<Config, ConfigError> {
    let raw: RawConfig = toml::from_str(text).map_err(|err| {
        let (line, col) = err
            .span()
            .map(|span| byte_offset_to_line_col(text, span.start))
            .unwrap_or((1, 1));
        ConfigError::Parse {
            line,
            col,
            message: err.message().to_string(),
        }
    })?;

    let defaults = Config::default();

    let version = raw.version.unwrap_or(CONFIG_VERSION);
    let general = General {
        reifu_path: raw
            .general
            .reifu_path
            .unwrap_or(defaults.general.reifu_path),
        git_path: raw.general.git_path.unwrap_or(defaults.general.git_path),
        launcher: raw.general.launcher.unwrap_or(defaults.general.launcher),
        workspace_dirs: raw
            .general
            .workspace_dirs
            .unwrap_or(defaults.general.workspace_dirs),
        show_details: raw
            .general
            .show_details
            .unwrap_or(defaults.general.show_details),
    };
    let tree = Tree {
        hidden: raw.tree.hidden.unwrap_or(defaults.tree.hidden),
    };
    let prompts = Prompts {
        phase0: raw.prompts.phase0.unwrap_or(defaults.prompts.phase0),
        add_feature: raw
            .prompts
            .add_feature
            .unwrap_or(defaults.prompts.add_feature),
        investigate: raw
            .prompts
            .investigate
            .unwrap_or(defaults.prompts.investigate),
    };

    let user_agents: Vec<AgentDef> = raw
        .agents
        .into_iter()
        .map(|a| AgentDef {
            id: a.id,
            name: a.name,
            command: a.command,
            prompt_args: a.prompt_args,
            enabled: a.enabled,
        })
        .collect();
    let user_editors: Vec<EditorDef> = raw
        .editors
        .into_iter()
        .map(|e| EditorDef {
            id: e.id,
            name: e.name,
            command: e.command,
            enabled: e.enabled,
        })
        .collect();

    // ユーザー定義の配列インデックスを保ったまま先に検証する。
    validate_version(version)?;
    validate_general(&general, probe)?;
    validate_tree(&tree)?;
    validate_prompts(&prompts)?;
    validate_agents(&user_agents)?;
    validate_editors(&user_editors)?;

    let merged_agents = merge_agents(builtin_agents(), user_agents);
    let merged_editors = merge_editors(builtin_editors(), user_editors);

    Ok(Config {
        version,
        general,
        tree,
        prompts,
        agents: merged_agents,
        editors: merged_editors,
    })
}

/// 構築済みの `Config` 全体を検証する（設定保存前などに使用）。
pub fn validate_config(config: &Config, probe: &dyn FsProbe) -> Result<(), ConfigError> {
    validate_version(config.version)?;
    validate_general(&config.general, probe)?;
    validate_tree(&config.tree)?;
    validate_prompts(&config.prompts)?;
    validate_agents(&config.agents)?;
    validate_editors(&config.editors)?;
    Ok(())
}

/// 設定を TOML 文字列（UTF-8・LF）にシリアライズする。
/// 内蔵定義と完全に一致するエージェント・エディターは省略する。
pub fn serialize_config(config: &Config) -> String {
    let builtins_agents = builtin_agents();
    let builtins_editors = builtin_editors();

    let agents_to_write: Vec<AgentDef> = config
        .agents
        .iter()
        .filter(|a| !builtins_agents.iter().any(|b| b.id == a.id && b == *a))
        .cloned()
        .collect();

    let editors_to_write: Vec<EditorDef> = config
        .editors
        .iter()
        .filter(|e| !builtins_editors.iter().any(|b| b.id == e.id && b == *e))
        .cloned()
        .collect();

    #[derive(Serialize)]
    struct SerializableConfig<'a> {
        version: u32,
        general: &'a General,
        tree: &'a Tree,
        prompts: &'a Prompts,
        #[serde(skip_serializing_if = "Vec::is_empty")]
        agents: Vec<AgentDef>,
        #[serde(skip_serializing_if = "Vec::is_empty")]
        editors: Vec<EditorDef>,
    }

    let doc = SerializableConfig {
        version: config.version,
        general: &config.general,
        tree: &config.tree,
        prompts: &config.prompts,
        agents: agents_to_write,
        editors: editors_to_write,
    };

    let mut out = toml::to_string_pretty(&doc).expect("Config serialization should not fail");
    out = out.replace("\r\n", "\n");
    if !out.ends_with('\n') {
        out.push('\n');
    }
    out
}

fn merge_agents(mut base: Vec<AgentDef>, user: Vec<AgentDef>) -> Vec<AgentDef> {
    for def in user {
        if let Some(existing) = base.iter_mut().find(|a| a.id == def.id) {
            *existing = def;
        } else {
            base.push(def);
        }
    }
    base
}

fn merge_editors(mut base: Vec<EditorDef>, user: Vec<EditorDef>) -> Vec<EditorDef> {
    for def in user {
        if let Some(existing) = base.iter_mut().find(|e| e.id == def.id) {
            *existing = def;
        } else {
            base.push(def);
        }
    }
    base
}

fn validate_version(version: u32) -> Result<(), ConfigError> {
    if version != CONFIG_VERSION {
        return Err(ConfigError::Validation {
            key: "version".to_string(),
            message: format!("対応していないバージョンです（期待値: {CONFIG_VERSION}）"),
        });
    }
    Ok(())
}

fn validate_general(general: &General, probe: &dyn FsProbe) -> Result<(), ConfigError> {
    validate_exe_path(&general.reifu_path, "general.reifu_path", probe)?;
    validate_exe_path(&general.git_path, "general.git_path", probe)?;

    if general.workspace_dirs.len() > MAX_WORKSPACE_DIRS {
        return Err(ConfigError::Validation {
            key: "general.workspace_dirs".to_string(),
            message: format!("最大 {MAX_WORKSPACE_DIRS} 件までしか指定できません"),
        });
    }
    for (i, dir) in general.workspace_dirs.iter().enumerate() {
        let key = format!("general.workspace_dirs[{i}]");
        validate_local_absolute_path(dir).map_err(|e| ConfigError::Validation {
            key: key.clone(),
            message: e.message,
        })?;
        let canonical = probe
            .canonicalize(dir)
            .map_err(|_| ConfigError::Validation {
                key: key.clone(),
                message: format!("フォルダーが見つかりません: {dir}"),
            })?;
        validate_local_absolute_path(&canonical).map_err(|e| ConfigError::Validation {
            key: key.clone(),
            message: e.message,
        })?;
        if !probe.is_dir(&canonical) {
            return Err(ConfigError::Validation {
                key,
                message: format!("ディレクトリではありません: {dir}"),
            });
        }
    }
    Ok(())
}

fn validate_exe_path(path: &str, key: &str, probe: &dyn FsProbe) -> Result<(), ConfigError> {
    if path.is_empty() {
        return Ok(());
    }
    validate_local_absolute_path(path).map_err(|e| ConfigError::Validation {
        key: key.to_string(),
        message: e.message,
    })?;
    if !path.to_ascii_lowercase().ends_with(".exe") {
        return Err(ConfigError::Validation {
            key: key.to_string(),
            message: ".exe の絶対パスを指定してください".to_string(),
        });
    }
    let canonical = probe
        .canonicalize(path)
        .map_err(|_| ConfigError::Validation {
            key: key.to_string(),
            message: format!("実行ファイルが見つかりません: {path}"),
        })?;
    validate_local_absolute_path(&canonical).map_err(|e| ConfigError::Validation {
        key: key.to_string(),
        message: e.message,
    })?;
    if !canonical.to_ascii_lowercase().ends_with(".exe") {
        return Err(ConfigError::Validation {
            key: key.to_string(),
            message: ".exe の絶対パスを指定してください".to_string(),
        });
    }
    if !probe.is_file(&canonical) {
        return Err(ConfigError::Validation {
            key: key.to_string(),
            message: format!("ファイルではありません: {path}"),
        });
    }
    Ok(())
}

fn validate_tree(tree: &Tree) -> Result<(), ConfigError> {
    for (i, entry) in tree.hidden.iter().enumerate() {
        let key = format!("tree.hidden[{i}]");
        if entry.is_empty() {
            return Err(ConfigError::Validation {
                key,
                message: "空の項目は指定できません".to_string(),
            });
        }
        if has_control_chars(entry) {
            return Err(ConfigError::Validation {
                key,
                message: "制御文字は使用できません".to_string(),
            });
        }
    }
    Ok(())
}

fn validate_prompts(prompts: &Prompts) -> Result<(), ConfigError> {
    validate_prompt_text(&prompts.phase0, "prompts.phase0")?;
    validate_prompt_text(&prompts.add_feature, "prompts.add_feature")?;
    validate_prompt_text(&prompts.investigate, "prompts.investigate")?;
    Ok(())
}

fn validate_prompt_text(text: &str, key: &str) -> Result<(), ConfigError> {
    let len = text.chars().count();
    if len == 0 || len > MAX_PROMPT_LEN {
        return Err(ConfigError::Validation {
            key: key.to_string(),
            message: format!("1〜{MAX_PROMPT_LEN} 文字で指定してください"),
        });
    }
    if has_control_chars(text) {
        return Err(ConfigError::Validation {
            key: key.to_string(),
            message: "制御文字は使用できません".to_string(),
        });
    }
    Ok(())
}

fn validate_agents(agents: &[AgentDef]) -> Result<(), ConfigError> {
    let mut seen_ids = HashSet::new();
    for (i, agent) in agents.iter().enumerate() {
        let prefix = format!("agents[{i}]");
        validate_id(&agent.id, &format!("{prefix}.id"), &mut seen_ids)?;
        validate_name(&agent.name, &format!("{prefix}.name"))?;
        validate_command(&agent.command, &format!("{prefix}.command"))?;
        validate_prompt_args(&agent.prompt_args, &format!("{prefix}.prompt_args"))?;
    }
    Ok(())
}

fn validate_editors(editors: &[EditorDef]) -> Result<(), ConfigError> {
    let mut seen_ids = HashSet::new();
    for (i, editor) in editors.iter().enumerate() {
        let prefix = format!("editors[{i}]");
        validate_id(&editor.id, &format!("{prefix}.id"), &mut seen_ids)?;
        validate_name(&editor.name, &format!("{prefix}.name"))?;
        validate_command(&editor.command, &format!("{prefix}.command"))?;
    }
    Ok(())
}

fn validate_id(id: &str, key: &str, seen: &mut HashSet<String>) -> Result<(), ConfigError> {
    let bytes = id.as_bytes();
    let valid_len = !bytes.is_empty() && bytes.len() <= 32;
    let valid_first = bytes
        .first()
        .is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
    let valid_rest = bytes
        .iter()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-'));
    if !(valid_len && valid_first && valid_rest) {
        return Err(ConfigError::Validation {
            key: key.to_string(),
            message: "id は ^[a-z0-9][a-z0-9_-]{0,31}$ の形式で指定してください".to_string(),
        });
    }
    if !seen.insert(id.to_string()) {
        return Err(ConfigError::Validation {
            key: key.to_string(),
            message: format!("id '{id}' が重複しています"),
        });
    }
    Ok(())
}

fn validate_name(name: &str, key: &str) -> Result<(), ConfigError> {
    let len = name.chars().count();
    if len == 0 || len > MAX_NAME_LEN {
        return Err(ConfigError::Validation {
            key: key.to_string(),
            message: format!("表示名は 1〜{MAX_NAME_LEN} 文字で指定してください"),
        });
    }
    if has_control_chars(name) {
        return Err(ConfigError::Validation {
            key: key.to_string(),
            message: "表示名に制御文字は使用できません".to_string(),
        });
    }
    Ok(())
}

fn validate_command(command: &[String], key: &str) -> Result<(), ConfigError> {
    if command.is_empty() {
        return Err(ConfigError::Validation {
            key: key.to_string(),
            message: "コマンド配列は 1 個以上の要素が必要です".to_string(),
        });
    }
    for (j, arg) in command.iter().enumerate() {
        let elem_key = format!("{key}[{j}]");
        validate_arg_element(arg, &elem_key)?;
    }
    validate_command_head(&command[0], &format!("{key}[0]"))?;
    Ok(())
}

fn validate_command_head(head: &str, key: &str) -> Result<(), ConfigError> {
    if is_unc_path(head) {
        return Err(ConfigError::Validation {
            key: key.to_string(),
            message: "コマンド先頭に UNC パスは指定できません".to_string(),
        });
    }
    if head.contains('\\') || head.contains('/') {
        if !is_local_absolute_path(head) {
            return Err(ConfigError::Validation {
                key: key.to_string(),
                message: "コマンド先頭は実行ファイル名かローカル絶対パスにしてください".to_string(),
            });
        }
    } else if head == "." || head == ".." || head.contains(':') {
        return Err(ConfigError::Validation {
            key: key.to_string(),
            message: "コマンド先頭は実行ファイル名かローカル絶対パスにしてください".to_string(),
        });
    }
    Ok(())
}

fn validate_prompt_args(args: &[String], key: &str) -> Result<(), ConfigError> {
    let mut prompt_count = 0usize;
    for (j, arg) in args.iter().enumerate() {
        let elem_key = format!("{key}[{j}]");
        validate_arg_element(arg, &elem_key)?;

        let mut rest = arg.as_str();
        while let Some(open) = rest.find('{') {
            let after_open = &rest[open..];
            if let Some(close) = after_open.find('}') {
                let token = &after_open[..=close];
                if token == "{prompt}" {
                    prompt_count += 1;
                    if prompt_count > 1 {
                        return Err(ConfigError::Validation {
                            key: elem_key,
                            message: "{prompt} は 1 回までしか含められません".to_string(),
                        });
                    }
                } else {
                    return Err(ConfigError::Validation {
                        key: elem_key,
                        message: format!("未知のプレースホルダー {token} は使用できません"),
                    });
                }
                rest = &after_open[close + 1..];
            } else {
                break;
            }
        }
    }
    Ok(())
}

fn validate_arg_element(arg: &str, key: &str) -> Result<(), ConfigError> {
    let len = arg.chars().count();
    if len == 0 || len > MAX_ARG_LEN {
        return Err(ConfigError::Validation {
            key: key.to_string(),
            message: format!("各要素は 1〜{MAX_ARG_LEN} 文字で指定してください"),
        });
    }
    if has_control_chars(arg) {
        return Err(ConfigError::Validation {
            key: key.to_string(),
            message: "制御文字は使用できません".to_string(),
        });
    }
    Ok(())
}

fn byte_offset_to_line_col(text: &str, offset: usize) -> (usize, usize) {
    let mut clamped = offset.min(text.len());
    while clamped > 0 && !text.is_char_boundary(clamped) {
        clamped -= 1;
    }
    let prefix = &text[..clamped];
    let line = prefix.bytes().filter(|&b| b == b'\n').count() + 1;
    let line_start = prefix.rfind('\n').map(|i| i + 1).unwrap_or(0);
    let col = text[line_start..clamped].chars().count() + 1;
    (line, col)
}
