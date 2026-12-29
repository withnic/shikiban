use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::error::{ErrorCode, UiError};
use crate::path_policy::{has_control_chars, is_local_absolute_path};

/// Git の名前・メールアドレスの最大文字数（005 §3.5）。
pub const MAX_GIT_IDENTITY_LEN: usize = 200;

/// `git config --global` で読み書きを許可するキー（005 §3.5）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GitConfigKey {
    UserName,
    UserEmail,
}

impl GitConfigKey {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::UserName => "user.name",
            Self::UserEmail => "user.email",
        }
    }
}

/// Git の `user.name` を 005 §3.5 の規則で検証し、前後の空白を除いた値を返す。
pub fn validate_git_user_name(raw: &str) -> Result<String, UiError> {
    validate_git_identity_common(raw, "Git の名前")
}

/// Git の `user.email` を 005 §3.5 の規則で検証し、前後の空白を除いた値を返す。
pub fn validate_git_user_email(raw: &str) -> Result<String, UiError> {
    let trimmed = validate_git_identity_common(raw, "Git のメールアドレス")?;
    let Some((local, domain)) = trimmed.split_once('@') else {
        return Err(UiError::new(
            ErrorCode::GitFailed,
            "メールアドレスには @ を 1 つ含めてください",
        ));
    };
    if domain.contains('@') || local.is_empty() || domain.is_empty() {
        return Err(UiError::new(
            ErrorCode::GitFailed,
            "メールアドレスは @ を 1 つだけ含み、その前後が空でない形式で入力してください",
        ));
    }
    Ok(trimmed)
}

fn validate_git_identity_common(raw: &str, label: &str) -> Result<String, UiError> {
    if raw.contains(['\0', '\r', '\n']) {
        return Err(UiError::new(
            ErrorCode::UnsafeArgument,
            format!("{label}に改行や NUL 文字を含めることはできません"),
        ));
    }
    let trimmed = raw.trim();
    let len = trimmed.chars().count();
    if len == 0 {
        return Err(UiError::new(
            ErrorCode::GitFailed,
            format!("{label}を入力してください"),
        ));
    }
    if len > MAX_GIT_IDENTITY_LEN {
        return Err(UiError::new(
            ErrorCode::GitFailed,
            format!("{label}は {MAX_GIT_IDENTITY_LEN} 文字以内で入力してください"),
        ));
    }
    Ok(trimmed.to_string())
}

/// `git config --global --get <key>` の引数配列を組み立てる（005 §3.2）。
pub fn build_git_config_get_args(key: GitConfigKey) -> Vec<String> {
    vec![
        "config".to_string(),
        "--global".to_string(),
        "--get".to_string(),
        key.as_str().to_string(),
    ]
}

/// `git config --global <key> <value>` の引数配列を検証付きで組み立てる（005 §3.5）。
pub fn build_git_config_set_args(key: GitConfigKey, value: &str) -> Result<Vec<String>, UiError> {
    let validated = match key {
        GitConfigKey::UserName => validate_git_user_name(value)?,
        GitConfigKey::UserEmail => validate_git_user_email(value)?,
    };
    Ok(vec![
        "config".to_string(),
        "--global".to_string(),
        key.as_str().to_string(),
        validated,
    ])
}

/// winget でパッケージが導入済みかつ更新もない場合に返る終了コード（0x8A15002B、005 §3.4）。
pub const WINGET_EXIT_ALREADY_INSTALLED: i32 = -1_978_335_189;

/// winget で Visual Studio 2022 Build Tools を入れるときの `--override` 値（005 §3.4）。
pub const VS_BUILD_TOOLS_OVERRIDE: &str =
    "--wait --passive --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended";

/// vswhere で MSVC の C++ ツールを確認するコンポーネント ID（005 §3.2）。
pub const VS_VC_TOOLS_COMPONENT: &str = "Microsoft.VisualStudio.Component.VC.Tools.x86.x64";

/// Codex と Gemini の npm パッケージ名。
pub const NPM_PACKAGE_CODEX: &str = "@openai/codex";

pub const NPM_PACKAGE_GEMINI: &str = "@google/gemini-cli";

/// shikiban が必要とする reifu の最低バージョン（仕様 022。reifu 0.20 の引数・JSON 形式に対応）。
pub const MIN_REIFU_VERSION: &str = "0.20.0";

/// `version`（`v` 付きも可）を [`MIN_REIFU_VERSION`] と比べる。
/// `MAJOR.MINOR.PATCH` の数字 3 つでない版（`dev`・プレリリースなど）は比べられないので `None`。
pub fn compare_reifu_to_minimum(version: &str) -> Option<std::cmp::Ordering> {
    fn numbers(version: &str) -> Option<[u64; 3]> {
        let mut parts = version.strip_prefix('v').unwrap_or(version).split('.');
        let result = [
            parts.next()?.parse().ok()?,
            parts.next()?.parse().ok()?,
            parts.next()?.parse().ok()?,
        ];
        parts.next().is_none().then_some(result)
    }
    numbers(version)
        .zip(numbers(MIN_REIFU_VERSION))
        .map(|(current, minimum)| current.cmp(&minimum))
}

/// reifu の最新リリース API URL（005 §3.6）。
pub const REIFU_LATEST_RELEASE_URL: &str =
    "https://api.github.com/repos/withnic/reifu/releases/latest";

/// reifu の取得・リダイレクトで接続を許可するホスト（005 §3.6）。
pub const REIFU_ALLOWED_HOSTS: &[&str] = &[
    "api.github.com",
    "github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
];

/// reifu の zip 展開サイズ上限（100 MB、005 §3.6）。
pub const REIFU_MAX_UNPACKED_BYTES: u64 = 100 * 1024 * 1024;

/// 導入コマンドの既定タイムアウト（60 分、005 §3.3）。
pub const DEFAULT_INSTALL_TIMEOUT_SECS: u64 = 60 * 60;

/// reifu ダウンロード全体の既定タイムアウト（5 分、005 §3.6）。
pub const REIFU_DOWNLOAD_TIMEOUT_SECS: u64 = 5 * 60;

/// winget が見つからないときの `unavailable` 理由（005 §3.4）。
pub const WINGET_UNAVAILABLE_REASON: &str =
    "Microsoft Store から『アプリ インストーラー』を入れてください";

/// npm が見つからないときの Codex・Gemini 行の理由（005 §3.2）。
pub const NPM_UNAVAILABLE_REASON: &str = "先に Node.js を入れてください";

/// Git が見つからないときの Git 名前・メールアドレス行の理由。
pub const GIT_UNAVAILABLE_REASON: &str = "先に Git を入れてください";

/// 導入が成功終了してもコマンドが見つからなかったときの理由（005 §3.3）。
pub const POST_INSTALL_NOT_FOUND_REASON: &str =
    "導入は完了しましたが、コマンドが見つかりませんでした。前の導入が裏で続いていることがあります。少し待ってから『再確認』してください。それでも見つからないときは、サインインし直すと見つかることがあります。";

/// 導入を中止したときの案内（005 §3.3）。
pub const INSTALL_CANCELLED_REASON: &str =
    "中止しました。winget が起動したインストーラーは裏で続いていることがあります。少し待ってから『再確認』してください";

/// セットアップ画面で扱う固定の項目種別（005 §3.2）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SetupItemId {
    Git,
    GitIdentity,
    Reifu,
    AgentClaude,
    AgentCodex,
    AgentAntigravity,
    AgentGemini,
    Rust,
    Go,
    NodeJs,
    WindowsTerminal,
}

/// 項目の必須区分（005 §3.2）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SetupRequirement {
    Required,
    /// 有効なエージェントのうち 1 つ以上が見つかれば足りる。
    RequiredAnyAgent,
    Optional,
}

/// winget で導入する固定パッケージ（005 §3.2・§3.4）。
/// UI から任意のパッケージ ID を渡させないため列挙型に閉じる。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WingetPackage {
    Git,
    ClaudeCode,
    Antigravity,
    Rustup,
    VsBuildTools,
    Go,
    NodeJsLts,
    WindowsTerminal,
}

impl WingetPackage {
    pub const fn package_id(self) -> &'static str {
        match self {
            Self::Git => "Git.Git",
            Self::ClaudeCode => "Anthropic.ClaudeCode",
            Self::Antigravity => "Google.AntigravityCLI",
            Self::Rustup => "Rustlang.Rustup",
            Self::VsBuildTools => "Microsoft.VisualStudio.2022.BuildTools",
            Self::Go => "GoLang.Go",
            Self::NodeJsLts => "OpenJS.NodeJS.LTS",
            Self::WindowsTerminal => "Microsoft.WindowsTerminal",
        }
    }

    pub const fn override_args(self) -> Option<&'static str> {
        match self {
            Self::VsBuildTools => Some(VS_BUILD_TOOLS_OVERRIDE),
            _ => None,
        }
    }
}

/// 項目の入れ方（005 §3.2）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallMethod {
    Winget(WingetPackage),
    GitIdentityForm,
    ReifuRelease,
    NpmGlobal { package: &'static str },
    RustToolchain,
}

/// セットアップ項目の固定仕様（005 §3.2）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SetupItemSpec {
    pub id: SetupItemId,
    pub label: &'static str,
    pub requirement: SetupRequirement,
    pub install: InstallMethod,
    pub agent_id: Option<&'static str>,
    pub presets: &'static [&'static str],
}

/// セットアップ項目の定数表（005 §3.2 の並び順）。
pub const SETUP_ITEMS: &[SetupItemSpec] = &[
    SetupItemSpec {
        id: SetupItemId::Git,
        label: "Git",
        requirement: SetupRequirement::Required,
        install: InstallMethod::Winget(WingetPackage::Git),
        agent_id: None,
        presets: &[],
    },
    SetupItemSpec {
        id: SetupItemId::GitIdentity,
        label: "Git の名前・メールアドレス",
        requirement: SetupRequirement::Required,
        install: InstallMethod::GitIdentityForm,
        agent_id: None,
        presets: &[],
    },
    SetupItemSpec {
        id: SetupItemId::Reifu,
        label: "reifu",
        requirement: SetupRequirement::Required,
        install: InstallMethod::ReifuRelease,
        agent_id: None,
        presets: &[],
    },
    SetupItemSpec {
        id: SetupItemId::AgentClaude,
        label: "Claude Code",
        requirement: SetupRequirement::RequiredAnyAgent,
        install: InstallMethod::Winget(WingetPackage::ClaudeCode),
        agent_id: Some("claude"),
        presets: &[],
    },
    SetupItemSpec {
        id: SetupItemId::AgentCodex,
        label: "Codex",
        requirement: SetupRequirement::RequiredAnyAgent,
        install: InstallMethod::NpmGlobal {
            package: NPM_PACKAGE_CODEX,
        },
        agent_id: Some("codex"),
        presets: &[],
    },
    SetupItemSpec {
        id: SetupItemId::AgentAntigravity,
        label: "Antigravity",
        requirement: SetupRequirement::RequiredAnyAgent,
        install: InstallMethod::Winget(WingetPackage::Antigravity),
        agent_id: Some("antigravity"),
        presets: &[],
    },
    SetupItemSpec {
        id: SetupItemId::AgentGemini,
        label: "Gemini",
        requirement: SetupRequirement::RequiredAnyAgent,
        install: InstallMethod::NpmGlobal {
            package: NPM_PACKAGE_GEMINI,
        },
        agent_id: Some("gemini"),
        presets: &[],
    },
    SetupItemSpec {
        id: SetupItemId::Rust,
        label: "Rust",
        requirement: SetupRequirement::Optional,
        install: InstallMethod::RustToolchain,
        agent_id: None,
        presets: &["rust-cli"],
    },
    SetupItemSpec {
        id: SetupItemId::Go,
        label: "Go",
        requirement: SetupRequirement::Optional,
        install: InstallMethod::Winget(WingetPackage::Go),
        agent_id: None,
        presets: &["go-cli"],
    },
    SetupItemSpec {
        id: SetupItemId::NodeJs,
        label: "Node.js",
        requirement: SetupRequirement::Optional,
        install: InstallMethod::Winget(WingetPackage::NodeJsLts),
        agent_id: None,
        presets: &["ts-web", "ts-electron"],
    },
    SetupItemSpec {
        id: SetupItemId::WindowsTerminal,
        label: "Windows Terminal",
        requirement: SetupRequirement::Optional,
        install: InstallMethod::Winget(WingetPackage::WindowsTerminal),
        agent_id: None,
        presets: &[],
    },
];

/// `SetupItemId` に対応する固定仕様を返す。
pub fn setup_item_spec(id: SetupItemId) -> &'static SetupItemSpec {
    SETUP_ITEMS
        .iter()
        .find(|spec| spec.id == id)
        .expect("SETUP_ITEMS covers every SetupItemId")
}

/// プリセット名に対して必要な任意ツール項目を返す（005 §3.2・§3.9）。
/// 表にないプリセット（`minimal` や独自プリセット）は空を返す。
pub fn required_items_for_preset(preset: &str) -> Vec<SetupItemId> {
    SETUP_ITEMS
        .iter()
        .filter(|spec| spec.presets.contains(&preset))
        .map(|spec| spec.id)
        .collect()
}

/// プリセットに必要なツールのうち不足している 1 項目（005 §3.9）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MissingPresetTool {
    pub id: SetupItemId,
    pub label: String,
}

/// セットアップ画面で扱う内蔵エージェント ID かどうかを返す（005 §3.2・§3.8）。
pub fn is_setup_agent_id(agent_id: &str) -> bool {
    SETUP_ITEMS
        .iter()
        .any(|spec| spec.agent_id == Some(agent_id))
}

/// 「足りない必須の項目をまとめて入れる」で自動導入する対象を表の上から順に返す（005 §3.3）。
/// フォーム入力の `GitIdentity` や利用者が選ぶ AI エージェント行は含めない。
pub fn installable_missing_required_items(report: &SetupCheckReport) -> Vec<SetupItemId> {
    report
        .items
        .iter()
        .filter(|item| {
            item.requirement == SetupRequirement::Required
                && setup_item_spec(item.id).install != InstallMethod::GitIdentityForm
                && matches!(
                    item.status,
                    SetupItemStatus::Missing | SetupItemStatus::Failed
                )
        })
        .map(|item| item.id)
        .collect()
}

/// 各行の状態（005 §3.2）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SetupItemStatus {
    Ok,
    Missing,
    Installing,
    Queued,
    Failed,
    Unavailable,
}

/// `git config --global --get user.name / user.email` の確認結果。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GitIdentityProbe {
    pub name: Option<String>,
    pub email: Option<String>,
}

/// Rust 環境の確認結果。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RustProbe {
    pub cargo_path: Option<String>,
    pub rustup_path: Option<String>,
    pub has_msvc_tools: bool,
}

/// Node.js 環境の確認結果。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NodeProbe {
    pub node_path: Option<String>,
    pub npm_path: Option<String>,
}

/// エージェント（内蔵および設定の独自定義）の確認結果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentProbe {
    pub id: String,
    pub enabled: bool,
    pub path: Option<String>,
}

/// 環境から収集した生データ。`evaluate_setup` で純粋に各行の状態へ変換する。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SetupProbeResult {
    pub winget_path: Option<String>,
    pub git_path: Option<String>,
    pub git_identity: GitIdentityProbe,
    pub reifu_path: Option<String>,
    pub agents: Vec<AgentProbe>,
    pub gemini_api_key_present: bool,
    pub rust: RustProbe,
    pub go_path: Option<String>,
    pub node: NodeProbe,
    pub wt_path: Option<String>,
}

/// 1 行分の表示・判定状態。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetupItemState {
    pub id: SetupItemId,
    pub label: String,
    pub requirement: SetupRequirement,
    pub status: SetupItemStatus,
    pub path: Option<String>,
    pub detail: Option<String>,
    pub reason: Option<String>,
    pub presets: Vec<String>,
    pub enabled: bool,
}

/// セットアップ全体の確認結果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetupCheckReport {
    #[serde(default)]
    pub reifu_version: Option<String>,
    #[serde(default)]
    pub reifu_update_required: bool,
    pub items: Vec<SetupItemState>,
    pub has_missing_required: bool,
    pub has_enabled_agent: bool,
    pub winget_available: bool,
    pub npm_available: bool,
    pub git_identity_name: Option<String>,
    pub git_identity_email: Option<String>,
    pub background_installer_notice: Option<String>,
}

/// Gemini の導入行を表示する条件（006 §3.2）。
pub fn show_gemini_in_setup(probe: &SetupProbeResult) -> bool {
    probe.gemini_api_key_present
        || probe
            .agents
            .iter()
            .any(|agent| agent.id == "gemini" && (agent.enabled || agent.path.is_some()))
}

/// 確認した生データから各行の状態と「必須が欠けているか」を純粋に判定する（005 §3.2・§3.4）。
pub fn evaluate_setup(probe: &SetupProbeResult) -> SetupCheckReport {
    let winget_available = probe.winget_path.is_some();
    let npm_available = probe.node.npm_path.is_some();
    let git_name = probe
        .git_identity
        .name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    let git_email = probe
        .git_identity
        .email
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);

    let show_gemini = show_gemini_in_setup(probe);
    let items: Vec<SetupItemState> = SETUP_ITEMS
        .iter()
        .filter(|spec| spec.id != SetupItemId::AgentGemini || show_gemini)
        .map(|spec| {
            evaluate_single_item(
                spec,
                probe,
                winget_available,
                npm_available,
                git_name.as_deref(),
                git_email.as_deref(),
            )
        })
        .collect();

    let missing_required = has_missing_required(&items, &probe.agents);

    SetupCheckReport {
        reifu_version: None,
        reifu_update_required: false,
        has_enabled_agent: has_enabled_agent(&items, &probe.agents),
        items,
        has_missing_required: missing_required,
        winget_available,
        npm_available,
        git_identity_name: git_name,
        git_identity_email: git_email,
        background_installer_notice: None,
    }
}

/// 必須の項目が 1 つでも欠けているか判定する。
/// エージェントは有効なもの（内蔵または設定で追加したもの）のうち 1 つ以上が見つかれば足りる。
pub fn has_missing_required(items: &[SetupItemState], agents: &[AgentProbe]) -> bool {
    let core_required_missing = items
        .iter()
        .filter(|item| item.requirement == SetupRequirement::Required)
        .any(|item| item.status != SetupItemStatus::Ok);

    core_required_missing || !has_enabled_agent(items, agents)
}

fn has_enabled_agent(items: &[SetupItemState], agents: &[AgentProbe]) -> bool {
    if agents.is_empty() {
        items
            .iter()
            .filter(|item| item.requirement == SetupRequirement::RequiredAnyAgent)
            .any(|item| item.enabled && item.status == SetupItemStatus::Ok)
    } else {
        agents
            .iter()
            .any(|agent| agent.enabled && agent.path.is_some())
    }
}

fn evaluate_single_item(
    spec: &SetupItemSpec,
    probe: &SetupProbeResult,
    winget_available: bool,
    npm_available: bool,
    git_name: Option<&str>,
    git_email: Option<&str>,
) -> SetupItemState {
    let mut enabled = true;
    let mut path = None;
    let mut detail = None;
    let mut reason = None;

    let status = match spec.id {
        SetupItemId::Git => {
            if let Some(found) = &probe.git_path {
                path = Some(found.clone());
                SetupItemStatus::Ok
            } else if !winget_available {
                reason = Some(WINGET_UNAVAILABLE_REASON.to_string());
                SetupItemStatus::Unavailable
            } else {
                SetupItemStatus::Missing
            }
        }
        SetupItemId::GitIdentity => match (git_name, git_email) {
            (Some(name), Some(email)) => {
                detail = Some(format!("{name} <{email}>"));
                SetupItemStatus::Ok
            }
            _ if probe.git_path.is_none() => {
                reason = Some(GIT_UNAVAILABLE_REASON.to_string());
                SetupItemStatus::Unavailable
            }
            _ => SetupItemStatus::Missing,
        },
        SetupItemId::Reifu => {
            if let Some(found) = &probe.reifu_path {
                path = Some(found.clone());
                SetupItemStatus::Ok
            } else {
                SetupItemStatus::Missing
            }
        }
        SetupItemId::AgentClaude | SetupItemId::AgentAntigravity => {
            let agent_id = spec.agent_id.expect("agent spec has agent_id");
            let found_agent = probe.agents.iter().find(|a| a.id == agent_id);
            if let Some(a) = found_agent {
                enabled = a.enabled;
                if let Some(found) = &a.path {
                    path = Some(found.clone());
                }
            }
            if path.is_some() {
                SetupItemStatus::Ok
            } else if !winget_available {
                reason = Some(WINGET_UNAVAILABLE_REASON.to_string());
                SetupItemStatus::Unavailable
            } else {
                SetupItemStatus::Missing
            }
        }
        SetupItemId::AgentCodex | SetupItemId::AgentGemini => {
            enabled = false;
            let agent_id = spec.agent_id.expect("agent spec has agent_id");
            let found_agent = probe.agents.iter().find(|a| a.id == agent_id);
            if let Some(a) = found_agent {
                enabled = a.enabled;
                if let Some(found) = &a.path {
                    path = Some(found.clone());
                }
            }
            if path.is_some() {
                SetupItemStatus::Ok
            } else if !npm_available {
                reason = Some(NPM_UNAVAILABLE_REASON.to_string());
                SetupItemStatus::Unavailable
            } else {
                SetupItemStatus::Missing
            }
        }
        SetupItemId::Rust => {
            let has_cargo = probe.rust.cargo_path.is_some();
            let has_rustup = probe.rust.rustup_path.is_some();
            let has_msvc = probe.rust.has_msvc_tools;
            if has_cargo && has_rustup && has_msvc {
                path = probe.rust.cargo_path.clone();
                SetupItemStatus::Ok
            } else {
                let mut missing_parts = Vec::new();
                if !has_rustup {
                    missing_parts.push("rustup");
                }
                if !has_cargo {
                    missing_parts.push("cargo");
                }
                if !has_msvc {
                    missing_parts.push("MSVC C++ ツール");
                }
                detail = Some(format!("不足: {}", missing_parts.join("・")));
                let needs_winget = !has_rustup || !has_msvc;
                if needs_winget && !winget_available {
                    reason = Some(WINGET_UNAVAILABLE_REASON.to_string());
                    SetupItemStatus::Unavailable
                } else {
                    SetupItemStatus::Missing
                }
            }
        }
        SetupItemId::Go => {
            if let Some(found) = &probe.go_path {
                path = Some(found.clone());
                SetupItemStatus::Ok
            } else if !winget_available {
                reason = Some(WINGET_UNAVAILABLE_REASON.to_string());
                SetupItemStatus::Unavailable
            } else {
                SetupItemStatus::Missing
            }
        }
        SetupItemId::NodeJs => {
            if let (Some(node_path), Some(_)) = (&probe.node.node_path, &probe.node.npm_path) {
                path = Some(node_path.clone());
                SetupItemStatus::Ok
            } else if !winget_available {
                reason = Some(WINGET_UNAVAILABLE_REASON.to_string());
                SetupItemStatus::Unavailable
            } else {
                SetupItemStatus::Missing
            }
        }
        SetupItemId::WindowsTerminal => {
            if let Some(found) = &probe.wt_path {
                path = Some(found.clone());
                SetupItemStatus::Ok
            } else if !winget_available {
                reason = Some(WINGET_UNAVAILABLE_REASON.to_string());
                SetupItemStatus::Unavailable
            } else {
                SetupItemStatus::Missing
            }
        }
    };

    SetupItemState {
        id: spec.id,
        label: spec.label.to_string(),
        requirement: spec.requirement,
        status,
        path,
        detail,
        reason,
        presets: spec.presets.iter().map(|s| (*s).to_string()).collect(),
        enabled,
    }
}

/// winget の固定引数を組み立てる（005 §3.4）。
/// Build Tools だけは `--override` を付与する。
pub fn build_winget_install_args(package: WingetPackage) -> Vec<String> {
    let mut args = vec![
        "install".to_string(),
        "--id".to_string(),
        package.package_id().to_string(),
        "--exact".to_string(),
        "--source".to_string(),
        "winget".to_string(),
        "--accept-package-agreements".to_string(),
        "--accept-source-agreements".to_string(),
        "--disable-interactivity".to_string(),
    ];
    if let Some(override_args) = package.override_args() {
        args.push("--override".to_string());
        args.push(override_args.to_string());
    }
    args
}

/// winget の終了コードを成功として扱えるか判定する（005 §3.4）。
/// `0` と `-1978335189`（`0x8A15002B`、導入済みで更新なし）を成功とする。
pub fn is_winget_success_exit_code(code: Option<i32>) -> bool {
    matches!(code, Some(0) | Some(WINGET_EXIT_ALREADY_INSTALLED))
}

/// セットアップ項目に定義した npm パッケージをグローバル導入する引数。
pub fn build_npm_install_args(package: &'static str) -> Vec<String> {
    vec!["install".to_string(), "-g".to_string(), package.to_string()]
}

/// Rust の stable ツールチェーンと rustfmt / clippy を入れる固定引数（005 §3.2）。
pub fn build_rustup_toolchain_args() -> Vec<String> {
    vec![
        "toolchain".to_string(),
        "install".to_string(),
        "stable".to_string(),
        "--profile".to_string(),
        "minimal".to_string(),
        "-c".to_string(),
        "rustfmt".to_string(),
        "-c".to_string(),
        "clippy".to_string(),
    ]
}

/// vswhere で MSVC の C++ ツールを確認する固定引数（005 §3.2）。
pub fn build_vswhere_args() -> Vec<String> {
    vec![
        "-latest".to_string(),
        "-products".to_string(),
        "*".to_string(),
        "-requires".to_string(),
        VS_VC_TOOLS_COMPONENT.to_string(),
        "-property".to_string(),
        "installationPath".to_string(),
    ]
}

/// reifu の配布対象アーキテクチャ（005 §3.6）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ReifuArch {
    Amd64,
    Arm64,
}

impl ReifuArch {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Amd64 => "amd64",
            Self::Arm64 => "arm64",
        }
    }

    pub fn current() -> Option<Self> {
        match std::env::consts::ARCH {
            "x86_64" => Some(Self::Amd64),
            "aarch64" => Some(Self::Arm64),
            _ => None,
        }
    }
}

/// GitHub Releases の JSON から選んだ reifu の配布物。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReifuReleaseAssets {
    pub tag_name: Option<String>,
    pub zip_name: String,
    pub zip_url: String,
    pub checksums_url: String,
}

#[derive(Debug, Deserialize)]
struct GitHubRelease {
    tag_name: Option<String>,
    #[serde(default)]
    assets: Vec<GitHubReleaseAsset>,
}

#[derive(Debug, Deserialize)]
struct GitHubReleaseAsset {
    name: String,
    browser_download_url: String,
}

/// ホスト名が reifu の取得先として許可されているか判定する（005 §3.6）。
pub fn is_allowed_reifu_host(host: &str) -> bool {
    let lower = host.to_ascii_lowercase();
    REIFU_ALLOWED_HOSTS.contains(&lower.as_str())
}

/// URL が HTTPS かつ許可ホストのみであることを検証する（005 §3.6）。
pub fn validate_reifu_download_url(url: &str) -> Result<(), UiError> {
    if has_control_chars(url) || url.chars().any(char::is_whitespace) {
        return Err(UiError::new(
            ErrorCode::SetupFailed,
            "ダウンロード先 URL に不正な文字が含まれています",
        ));
    }
    let Some(rest) = strip_https_scheme(url) else {
        return Err(UiError::new(
            ErrorCode::SetupFailed,
            format!("HTTPS 以外のダウンロード先は許可されていません: {url}"),
        ));
    };

    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    if authority.is_empty() || authority.contains('@') || authority.contains('\\') {
        return Err(UiError::new(
            ErrorCode::SetupFailed,
            format!("ダウンロード先 URL のホストが不正です: {url}"),
        ));
    }

    let host = match authority.split_once(':') {
        Some((h, port)) => {
            if port != "443" {
                return Err(UiError::new(
                    ErrorCode::SetupFailed,
                    format!("許可されていないポートへの接続です: {url}"),
                ));
            }
            h
        }
        None => authority,
    };

    if !is_allowed_reifu_host(host) {
        return Err(UiError::new(
            ErrorCode::SetupFailed,
            format!("許可されていないホストへの接続・リダイレクトです: {host}"),
        ));
    }

    Ok(())
}

/// リダイレクトの `Location` ヘッダーをベース URL に対して解決し、許可ホストを検証する。
pub fn resolve_redirect_url(base_url: &str, location: &str) -> Result<String, UiError> {
    let trimmed = location.trim();
    if trimmed.is_empty() || has_control_chars(trimmed) {
        return Err(UiError::new(
            ErrorCode::SetupFailed,
            "リダイレクト先 URL が不正です",
        ));
    }

    let resolved = if trimmed.starts_with("//") {
        format!("https:{trimmed}")
    } else if trimmed.contains("://") {
        trimmed.to_string()
    } else if trimmed.starts_with('/') {
        let origin = extract_https_origin(base_url)?;
        format!("{origin}{trimmed}")
    } else if trimmed.starts_with('?') {
        let origin = extract_https_origin(base_url)?;
        let path_part = &base_url[origin.len()..];
        let path_only = path_part.split(['?', '#']).next().unwrap_or("/");
        format!("{origin}{path_only}{trimmed}")
    } else if trimmed.starts_with('#') {
        let base_without_frag = base_url.split('#').next().unwrap_or(base_url);
        let _ = extract_https_origin(base_without_frag)?;
        format!("{base_without_frag}{trimmed}")
    } else {
        let origin = extract_https_origin(base_url)?;
        let path_part = &base_url[origin.len()..];
        let path_only = path_part.split(['?', '#']).next().unwrap_or("/");
        let dir = match path_only.rfind('/') {
            Some(idx) => &path_only[..=idx],
            None => "/",
        };
        format!("{origin}{dir}{trimmed}")
    };

    validate_reifu_download_url(&resolved)?;
    Ok(resolved)
}

fn strip_https_scheme(url: &str) -> Option<&str> {
    let prefix = url.get(..8)?;
    prefix.eq_ignore_ascii_case("https://").then(|| &url[8..])
}

fn extract_https_origin(url: &str) -> Result<String, UiError> {
    validate_reifu_download_url(url)?;
    let rest = strip_https_scheme(url).expect("validated https");
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    Ok(format!("https://{authority}"))
}

/// GitHub Releases の JSON から `reifu_<版>_windows_<arch>.zip` と `checksums.txt` を選ぶ（005 §3.6）。
pub fn select_reifu_release_assets(
    release_json: &str,
    arch: ReifuArch,
) -> Result<ReifuReleaseAssets, UiError> {
    let release: GitHubRelease = serde_json::from_str(release_json).map_err(|err| {
        UiError::new(
            ErrorCode::SetupFailed,
            format!("reifu のリリース情報の解析に失敗しました: {err}"),
        )
    })?;

    let suffix = format!("_windows_{}.zip", arch.as_str());
    let zip_asset = release
        .assets
        .iter()
        .find(|asset| {
            let Some(rest) = asset.name.strip_prefix("reifu_") else {
                return false;
            };
            let Some(version) = rest.strip_suffix(&suffix) else {
                return false;
            };
            !version.is_empty() && !version.contains(['/', '\\'])
        })
        .ok_or_else(|| {
            UiError::new(
                ErrorCode::SetupFailed,
                format!(
                    "reifu のリリースに Windows ({}) 向けの zip が見つかりませんでした",
                    arch.as_str()
                ),
            )
        })?;

    let checksums_asset = release
        .assets
        .iter()
        .find(|asset| asset.name == "checksums.txt")
        .ok_or_else(|| {
            UiError::new(
                ErrorCode::SetupFailed,
                "reifu のリリースに checksums.txt が見つかりませんでした",
            )
        })?;

    validate_reifu_download_url(&zip_asset.browser_download_url)?;
    validate_reifu_download_url(&checksums_asset.browser_download_url)?;

    Ok(ReifuReleaseAssets {
        tag_name: release.tag_name,
        zip_name: zip_asset.name.clone(),
        zip_url: zip_asset.browser_download_url.clone(),
        checksums_url: checksums_asset.browser_download_url.clone(),
    })
}

/// `checksums.txt` から指定ファイルに対応する SHA-256 ハッシュ（小文字 64 桁 hex）を抽出する（005 §3.6）。
pub fn find_checksum_for_asset(checksums_txt: &str, asset_name: &str) -> Result<String, UiError> {
    let checksums_txt = checksums_txt
        .strip_prefix('\u{FEFF}')
        .unwrap_or(checksums_txt);
    for raw_line in checksums_txt.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        let mut parts = line.splitn(2, |c: char| c.is_ascii_whitespace());
        let Some(hash) = parts.next() else {
            continue;
        };
        let Some(rest) = parts.next() else {
            continue;
        };
        let file_name = rest
            .trim_start()
            .strip_prefix('*')
            .unwrap_or(rest.trim_start());
        if file_name == asset_name {
            if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(UiError::new(
                    ErrorCode::SetupFailed,
                    format!("checksums.txt の {asset_name} の SHA-256 形式が不正です"),
                ));
            }
            return Ok(hash.to_ascii_lowercase());
        }
    }

    Err(UiError::new(
        ErrorCode::SetupFailed,
        format!("checksums.txt に {asset_name} の項目が見つかりませんでした"),
    ))
}

/// reifu の zip 内エントリの扱い（005 §3.6）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZipEntryAction {
    ExtractReifuExe,
    Ignore,
}

/// zip 内の項目パスを検査し、`reifu.exe` を取り出すか無視するかを返す（005 §3.6）。
/// `..`・絶対パス・ドライブ指定・NUL を含む項目は即座に失敗にする。
pub fn classify_reifu_zip_entry(entry_name: &str) -> Result<ZipEntryAction, UiError> {
    if entry_name.is_empty() || entry_name.contains('\0') {
        return Err(UiError::new(
            ErrorCode::SetupFailed,
            "zip に不正なパスが含まれています",
        ));
    }
    if entry_name.starts_with(['/', '\\']) {
        return Err(UiError::new(
            ErrorCode::SetupFailed,
            format!("zip に絶対パスの項目が含まれています: {entry_name}"),
        ));
    }
    let bytes = entry_name.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return Err(UiError::new(
            ErrorCode::SetupFailed,
            format!("zip にドライブ指定付きの項目が含まれています: {entry_name}"),
        ));
    }

    let is_dir = entry_name.ends_with(['/', '\\']);
    let mut last_component: Option<&str> = None;

    for component in entry_name.split(['/', '\\']) {
        if component == ".." {
            return Err(UiError::new(
                ErrorCode::SetupFailed,
                format!("zip に親ディレクトリ参照（..）を含む項目があります: {entry_name}"),
            ));
        }
        if !component.is_empty() && component != "." {
            last_component = Some(component);
        }
    }

    if !is_dir && last_component.is_some_and(|name| name.eq_ignore_ascii_case("reifu.exe")) {
        Ok(ZipEntryAction::ExtractReifuExe)
    } else {
        Ok(ZipEntryAction::Ignore)
    }
}

/// `%VAR%` 形式の Windows 環境変数を 1 パス展開する（005 §3.7）。
/// 未設定の変数は元の `%VAR%` のまま残す。
pub fn expand_windows_env_vars(input: &str, get_env: impl Fn(&str) -> Option<String>) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;

    while let Some(open) = rest.find('%') {
        out.push_str(&rest[..open]);
        let after_open = &rest[open + 1..];
        let Some(close) = after_open.find('%') else {
            out.push('%');
            out.push_str(after_open);
            return out;
        };
        let var_name = &after_open[..close];
        if var_name.is_empty() {
            out.push_str("%%");
        } else if let Some(val) = get_env(var_name) {
            out.push_str(&val);
        } else {
            out.push('%');
            out.push_str(var_name);
            out.push('%');
        }
        rest = &after_open[close + 1..];
    }

    out.push_str(rest);
    out
}

/// ユーザーの `PATH`（`HKCU\Environment` の `Path`）の末尾に `entry` を足す（005 §3.6）。
///
/// - すでに含まれていれば `None` を返す（書き換え不要）。
/// - 既存要素の `%VAR%` 表記は維持する（重複判定の比較時のみ展開する）。
/// - 末尾の `;` があっても `;;` にならないように結合する。
pub fn append_to_user_path(
    current: Option<&str>,
    entry: &str,
    get_env: impl Fn(&str) -> Option<String>,
) -> Option<String> {
    let mut clean_entry = entry.trim();
    while clean_entry.len() > 3 && clean_entry.ends_with(['\\', '/']) {
        clean_entry = &clean_entry[..clean_entry.len() - 1];
    }
    let target_key = normalize_path_entry_key(clean_entry, &get_env);
    if target_key.is_empty() {
        return None;
    }

    let current = current.unwrap_or("");
    for segment in current.split(';') {
        let trimmed = segment.trim();
        if trimmed.is_empty() {
            continue;
        }
        if normalize_path_entry_key(trimmed, &get_env) == target_key {
            return None;
        }
    }

    let prefix = current.trim_end_matches(|c: char| c == ';' || c.is_whitespace());
    if prefix.is_empty() {
        Some(clean_entry.to_string())
    } else {
        Some(format!("{prefix};{clean_entry}"))
    }
}

/// マシン `PATH` → ユーザー `PATH` の順でつなぎ、`%VAR%` を展開したプロセス用 `PATH` を組み立てる（005 §3.7）。
/// `%USERPROFILE%\.cargo\bin` と `%APPDATA%\npm` は存在すれば未登録でも末尾に足す。
pub fn compose_process_path(
    machine_path: Option<&str>,
    user_path: Option<&str>,
    get_env: impl Fn(&str) -> Option<String>,
    dir_exists: impl Fn(&str) -> bool,
) -> String {
    let mut entries = Vec::new();
    let mut seen = HashSet::new();

    let mut push_expanded = |raw_path: Option<&str>| {
        let Some(raw) = raw_path else {
            return;
        };
        let expanded = expand_windows_env_vars(raw, &get_env);
        for segment in expanded.split(';') {
            let trimmed = segment.trim();
            if trimmed.is_empty() {
                continue;
            }
            let key = normalize_path_entry_key(trimmed, &get_env);
            if !key.is_empty() && seen.insert(key) {
                entries.push(trimmed.to_string());
            }
        }
    };

    push_expanded(machine_path);
    push_expanded(user_path);

    let extra_candidates = [("USERPROFILE", r".cargo\bin"), ("APPDATA", "npm")];
    for (var, rel) in extra_candidates {
        let Some(base) = get_env(var).filter(|v| is_local_absolute_path(v)) else {
            continue;
        };
        let candidate = join_windows_path(&base, rel);
        if !dir_exists(&candidate) {
            continue;
        }
        let key = normalize_path_entry_key(&candidate, &get_env);
        if !key.is_empty() && seen.insert(key) {
            entries.push(candidate);
        }
    }

    entries.join(";")
}

fn join_windows_path(base: &str, rel: &str) -> String {
    let trimmed = base.trim_end_matches(['\\', '/']);
    format!("{trimmed}\\{rel}")
}

fn normalize_path_entry_key(entry: &str, get_env: impl Fn(&str) -> Option<String>) -> String {
    let unquoted = entry.trim().trim_matches('"').trim();
    if unquoted.is_empty() {
        return String::new();
    }
    let expanded = expand_windows_env_vars(unquoted, get_env);
    let mut normalized = expanded.replace('/', "\\");
    while normalized.len() > 3 && normalized.ends_with('\\') {
        normalized.pop();
    }
    normalized.to_ascii_lowercase()
}
