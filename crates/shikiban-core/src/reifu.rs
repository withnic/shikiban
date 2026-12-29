use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer, Serialize};

use crate::error::{ErrorCode, UiError};
use crate::path_policy::{
    has_control_chars, join_child_path, resolve_project_dir, validate_local_absolute_path,
    validate_project_name, FsProbe,
};

/// 対応する `RunEvent` の `schema_version`（02 §2.3）。
pub const RUN_EVENT_SCHEMA_VERSION: u32 = 1;

/// エージェント名の最大長（`^[a-zA-Z0-9][a-zA-Z0-9_-]{0,63}$`）。
pub const MAX_AGENT_NAME_LEN: usize = 64;

/// `reifu new` / `reifu init` の操作種別。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SetupKind {
    New,
    Init,
}

/// `preview_setup` / `apply_setup` の入力パラメータ（02 §4.1）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetupRequest {
    pub kind: SetupKind,
    #[serde(default)]
    pub parent: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub dir: Option<String>,
    pub preset: String,
    #[serde(default)]
    pub allow_nested_repo: bool,
}

/// 02 §3 の検査を通過した新規作成・導入の実行対象。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidatedSetup {
    pub kind: SetupKind,
    pub target_dir: String,
    pub parent: Option<String>,
    pub preset: String,
}

/// `reifu link` の操作種別。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LinkAction {
    Check,
    Repair,
    Force,
}

/// `reifu run` のオプション。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunOptions {
    pub implementer: String,
    #[serde(default)]
    pub reviewer: Option<String>,
    #[serde(default)]
    pub no_review: bool,
    #[serde(default)]
    pub resume: bool,
    #[serde(default)]
    pub allow_dirty: bool,
    #[serde(default)]
    pub notify: bool,
    /// 1 回の制限時間（分）。`None` は `.reifu.jsonc` の `workflow.step_timeout`（reifu 017）。
    #[serde(default)]
    pub timeout_minutes: Option<u32>,
    /// 指定したフェーズから始める（`--from`）か、そのフェーズだけを動かす（`--phase`）（仕様 020）。
    #[serde(default)]
    pub phase: Option<PhaseTarget>,
}

/// `reifu run` で始めるフェーズ（仕様 020）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhaseTarget {
    pub name: String,
    /// true ならそのフェーズだけ（`--phase`）、false ならそのフェーズ以降（`--from`）。
    #[serde(default)]
    pub only: bool,
}

/// フェーズ名は `prompts/phases/<name>.md` の名前。引数として渡すので、
/// 先頭を英数字にし、英数字と `_` `-` `.` だけを許す。
pub fn validate_phase_name(name: &str) -> Result<(), UiError> {
    let bytes = name.as_bytes();
    let ok = !name.is_empty()
        && name.len() <= 200
        && bytes[0].is_ascii_alphanumeric()
        && bytes
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'));
    if ok {
        Ok(())
    } else {
        Err(UiError::new(
            ErrorCode::UnsafeArgument,
            format!("フェーズ名 '{name}' は使えません"),
        ))
    }
}

/// GUI から選べる 1 回の制限時間（分）。無制限は CLI だけで使う。
pub const TIMEOUT_CHOICES: [u32; 3] = [60, 90, 120];

/// 終了コード判定用のサブコマンド種別。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReifuCommandKind {
    PresetList,
    New,
    Init,
    Status,
    Sync,
    LinkCheck,
    LinkApply,
    Scan,
    Network,
    CodexTrust,
    /// `reifu preset apply --json`。Exit 2 は書き換えのあとの sync が止まったとき（`synced: false`）。
    PresetApply,
    /// `reifu trust --json`。Exit 1 でも結果の JSON を返す（失敗したエージェントがあるとき）。
    Trust,
    LimitsClear,
    Logs,
    Ps,
    PhaseList,
    Run,
    WorktreeAdd,
    WorktreeRemove,
}

/// reifu の終了コードの正常系の分類（エラー以外の結果）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReifuExitOutcome {
    /// Exit 0: 正常終了。
    Success,
    /// Exit 2: 結果としてのドリフト・衝突・安全停止（`sync` / `run`）。
    ResultNotice,
    /// Exit 3: `link --check` でのリンク整合性エラー（問題あり）。
    LinkIssues,
}

/// エージェント名を reifu の規則（`^[a-zA-Z0-9][a-zA-Z0-9_-]{0,63}$`）で検証する。
pub fn validate_agent_name(name: &str) -> Result<(), UiError> {
    if name.is_empty() || name.len() > MAX_AGENT_NAME_LEN {
        return Err(UiError::new(
            ErrorCode::NameInvalid,
            format!("エージェント名 '{name}' は 1〜{MAX_AGENT_NAME_LEN} 文字で指定してください"),
        ));
    }
    let bytes = name.as_bytes();
    if !bytes[0].is_ascii_alphanumeric() {
        return Err(UiError::new(
            ErrorCode::NameInvalid,
            format!("エージェント名 '{name}' の先頭は英数字にしてください"),
        ));
    }
    if !bytes
        .iter()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    {
        return Err(UiError::new(
            ErrorCode::NameInvalid,
            format!("エージェント名 '{name}' に使用できる文字は英数字と _ - のみです"),
        ));
    }
    Ok(())
}

fn validate_preset_name(preset: &str) -> Result<(), UiError> {
    if preset.is_empty()
        || preset.len() > 64
        || preset.starts_with('-')
        || has_control_chars(preset)
        || preset.chars().any(char::is_whitespace)
        || preset.contains(['/', '\\'])
    {
        return Err(UiError::new(
            ErrorCode::NameInvalid,
            format!("プリセット名 '{preset}' が不正です"),
        ));
    }
    Ok(())
}

/// `reifu preset list --json` の引数を組み立てる。
pub fn args_preset_list() -> Vec<String> {
    vec![
        "preset".to_string(),
        "list".to_string(),
        "--json".to_string(),
    ]
}

/// `reifu new` / `reifu init` のパス・名前・プリセット形式を 02 §3 に従って検証する。
///
/// reifu 実行前に呼び出すことで、既存フォルダー・UNC・予約名などの不正入力では
/// 子プロセスを起動せずに拒否する。
pub fn validate_setup_target(
    req: &SetupRequest,
    probe: &dyn FsProbe,
) -> Result<ValidatedSetup, UiError> {
    match req.kind {
        SetupKind::New => {
            let parent_raw = req.parent.as_deref().unwrap_or("");
            if parent_raw.is_empty() {
                return Err(UiError::new(
                    ErrorCode::PathInvalid,
                    "親フォルダーを指定してください",
                ));
            }
            let canon_parent = resolve_project_dir(parent_raw, probe)?;
            let name = req.name.as_deref().unwrap_or("");
            validate_project_name(name)?;
            let target_dir = join_child_path(&canon_parent, name);
            if probe.exists(&target_dir) {
                return Err(UiError::new(
                    ErrorCode::ProjectExists,
                    format!("作成先がすでに存在します: {target_dir}"),
                ));
            }
            validate_preset_name(&req.preset)?;
            Ok(ValidatedSetup {
                kind: SetupKind::New,
                target_dir,
                parent: Some(canon_parent),
                preset: req.preset.clone(),
            })
        }
        SetupKind::Init => {
            let dir_raw = req.dir.as_deref().unwrap_or("");
            if dir_raw.is_empty() {
                return Err(UiError::new(
                    ErrorCode::PathInvalid,
                    "導入先のフォルダーを指定してください",
                ));
            }
            let canon_dir = resolve_project_dir(dir_raw, probe)?;
            validate_preset_name(&req.preset)?;
            Ok(ValidatedSetup {
                kind: SetupKind::Init,
                target_dir: canon_dir,
                parent: None,
                preset: req.preset.clone(),
            })
        }
    }
}

/// プリセット名が `preset list` の返却一覧に含まれていることを検証する（02 §3）。
pub fn validate_preset_in_list(preset: &str, available_presets: &[Preset]) -> Result<(), UiError> {
    validate_preset_name(preset)?;
    if !available_presets.iter().any(|p| p.name == preset) {
        return Err(UiError::new(
            ErrorCode::NameInvalid,
            format!("プリセット '{preset}' は利用可能な一覧にありません"),
        ));
    }
    Ok(())
}

/// パス・名前・作成先・プリセット一覧をまとめて検証する。
pub fn validate_setup_request(
    req: &SetupRequest,
    available_presets: &[Preset],
    probe: &dyn FsProbe,
) -> Result<ValidatedSetup, UiError> {
    let validated = validate_setup_target(req, probe)?;
    validate_preset_in_list(&validated.preset, available_presets)?;
    Ok(validated)
}

/// 検査済み `ValidatedSetup` から `preview` (`dry_run = true`) または `apply` (`dry_run = false`) 用の
/// reifu 引数配列を組み立てる。
pub fn args_for_setup(setup: &ValidatedSetup, dry_run: bool) -> Result<Vec<String>, UiError> {
    match setup.kind {
        SetupKind::New => args_new(&setup.target_dir, &setup.preset, dry_run),
        SetupKind::Init => args_init(&setup.target_dir, &setup.preset, dry_run),
    }
}

/// `reifu new <dir> --preset <p> [--dry-run] --json` の引数を組み立てる。
pub fn args_new(dir: &str, preset: &str, dry_run: bool) -> Result<Vec<String>, UiError> {
    args_setup("new", dir, preset, dry_run)
}

/// `reifu init <dir> --preset <p> [--dry-run] --json` の引数を組み立てる。
pub fn args_init(dir: &str, preset: &str, dry_run: bool) -> Result<Vec<String>, UiError> {
    args_setup("init", dir, preset, dry_run)
}

fn args_setup(
    subcmd: &str,
    dir: &str,
    preset: &str,
    dry_run: bool,
) -> Result<Vec<String>, UiError> {
    validate_local_absolute_path(dir)?;
    validate_preset_name(preset)?;
    let mut args = vec![
        subcmd.to_string(),
        dir.to_string(),
        "--preset".to_string(),
        preset.to_string(),
    ];
    if dry_run {
        args.push("--dry-run".to_string());
    }
    args.push("--json".to_string());
    Ok(args)
}

/// `reifu status <dir> --json` の引数を組み立てる。
pub fn args_status(dir: &str) -> Result<Vec<String>, UiError> {
    validate_local_absolute_path(dir)?;
    Ok(vec![
        "status".to_string(),
        dir.to_string(),
        "--json".to_string(),
    ])
}

/// `reifu ps --json` の引数を組み立てる。
pub fn args_ps() -> Vec<String> {
    vec!["ps".to_string(), "--json".to_string()]
}

/// `reifu phase list <dir> --json` の引数を組み立てる。
pub fn args_phase_list(dir: &str) -> Result<Vec<String>, UiError> {
    validate_local_absolute_path(dir)?;
    Ok(vec![
        "phase".to_string(),
        "list".to_string(),
        dir.to_string(),
        "--json".to_string(),
    ])
}

/// `reifu worktree add --json --from <from_branch> <name>` の引数を組み立てる（仕様 023 §3.6）。
pub fn args_worktree_add(from_branch: &str, name: &str) -> Result<Vec<String>, UiError> {
    crate::git::validate_branch_ref_name(from_branch)?;
    crate::path_policy::validate_worktree_name(name)?;
    Ok(vec![
        "worktree".to_string(),
        "add".to_string(),
        "--json".to_string(),
        "--from".to_string(),
        from_branch.to_string(),
        name.to_string(),
    ])
}

/// `reifu worktree remove --json --delete-branch [--dry-run] <folder_name>` の引数を組み立てる（仕様 023 §3.8）。
/// `--force` は絶対に付けない。
pub fn args_worktree_remove(folder_name: &str, dry_run: bool) -> Result<Vec<String>, UiError> {
    if folder_name.is_empty()
        || folder_name.len() > 200
        || folder_name.starts_with('-')
        || folder_name == "."
        || folder_name == ".."
        || has_control_chars(folder_name)
        || folder_name.contains(['/', '\\'])
    {
        return Err(UiError::new(
            ErrorCode::UnsafeArgument,
            format!("削除対象のフォルダー名 '{folder_name}' が不正です"),
        ));
    }
    let mut args = vec![
        "worktree".to_string(),
        "remove".to_string(),
        "--json".to_string(),
        "--delete-branch".to_string(),
    ];
    if dry_run {
        args.push("--dry-run".to_string());
    }
    args.push(folder_name.to_string());
    Ok(args)
}

/// `reifu sync <dir> [--dry-run] --json` の引数を組み立てる。
pub fn args_sync(dir: &str, dry_run: bool) -> Result<Vec<String>, UiError> {
    validate_local_absolute_path(dir)?;
    let mut args = vec!["sync".to_string(), dir.to_string()];
    if dry_run {
        args.push("--dry-run".to_string());
    }
    args.push("--json".to_string());
    Ok(args)
}

/// `reifu link <dir> [--check | --force] --json` の引数を組み立てる。
pub fn args_link(dir: &str, action: LinkAction) -> Result<Vec<String>, UiError> {
    validate_local_absolute_path(dir)?;
    let mut args = vec!["link".to_string(), dir.to_string()];
    match action {
        LinkAction::Check => args.push("--check".to_string()),
        LinkAction::Repair => {}
        LinkAction::Force => args.push("--force".to_string()),
    }
    args.push("--json".to_string());
    Ok(args)
}

/// `reifu run <dir> --agent <a> [--review [--reviewer <b>] | --no-review] [--resume | (--from <p> | --phase <p>) --force] [--allow-dirty] [--notify] [--timeout <N>m] --stream-json --cancel-on-stdin-eof` の引数を組み立てる。
///
/// reifu 0.21 はレビューなしが既定で、`--reviewer` だけではレビューしない。
/// `--resume` は前回のレビューの有無を引き継ぎ、`--review` / `--no-review` との同時指定を拒否する。
pub fn args_run(dir: &str, options: &RunOptions) -> Result<Vec<String>, UiError> {
    validate_local_absolute_path(dir)?;
    validate_agent_name(&options.implementer)?;

    if let Some(target) = &options.phase {
        validate_phase_name(&target.name)?;
        if options.resume {
            return Err(UiError::new(
                ErrorCode::UnsafeArgument,
                "フェーズの指定は --resume と同時に使えません",
            ));
        }
    }

    let reviewer = options.reviewer.as_deref();

    if options.no_review && reviewer.is_some() {
        return Err(UiError::new(
            ErrorCode::UnsafeArgument,
            "--reviewer と --no-review は同時に指定できません",
        ));
    }

    let mut args = vec![
        "run".to_string(),
        dir.to_string(),
        "--agent".to_string(),
        options.implementer.clone(),
    ];

    if !options.resume {
        args.push(
            if options.no_review {
                "--no-review"
            } else {
                "--review"
            }
            .to_string(),
        );
    }
    if let Some(rev) = reviewer {
        validate_agent_name(rev)?;
        args.push("--reviewer".to_string());
        args.push(rev.to_string());
    }

    if options.resume {
        args.push("--resume".to_string());
    }
    if let Some(target) = &options.phase {
        args.push(if target.only { "--phase" } else { "--from" }.to_string());
        args.push(target.name.clone());
        args.push("--force".to_string());
    }
    if options.allow_dirty {
        args.push("--allow-dirty".to_string());
    }
    if options.notify {
        args.push("--notify".to_string());
    }
    if let Some(minutes) = options.timeout_minutes {
        if !TIMEOUT_CHOICES.contains(&minutes) {
            return Err(UiError::new(
                ErrorCode::UnsafeArgument,
                format!("制限時間は 60・90・120 分から選んでください（{minutes} 分）"),
            ));
        }
        args.push("--timeout".to_string());
        args.push(format!("{minutes}m"));
    }

    args.push("--stream-json".to_string());
    args.push("--cancel-on-stdin-eof".to_string());
    Ok(args)
}

/// reifu の終了コードを意味づける（`reifu_cli.md` §1、02 §5.2）。
pub fn classify_exit_code(
    kind: ReifuCommandKind,
    exit_code: Option<i32>,
    stderr_tail: &str,
) -> Result<ReifuExitOutcome, UiError> {
    match exit_code {
        Some(0) => Ok(ReifuExitOutcome::Success),
        Some(2)
            if matches!(
                kind,
                ReifuCommandKind::Sync | ReifuCommandKind::Run | ReifuCommandKind::Scan
            ) =>
        {
            Ok(ReifuExitOutcome::ResultNotice)
        }
        Some(3) if kind == ReifuCommandKind::LinkCheck => Ok(ReifuExitOutcome::LinkIssues),
        Some(1) if kind == ReifuCommandKind::Trust => Ok(ReifuExitOutcome::ResultNotice),
        Some(2) if kind == ReifuCommandKind::PresetApply => Ok(ReifuExitOutcome::ResultNotice),
        code => {
            let code_label = code
                .map(|c| c.to_string())
                .unwrap_or_else(|| "不明".to_string());
            let tail = stderr_tail.trim();
            let message = if tail.is_empty() {
                format!("reifu が終了コード {code_label} で失敗しました")
            } else {
                format!("reifu が終了コード {code_label} で失敗しました:\n{tail}")
            };
            Err(UiError::new(ErrorCode::ReifuFailed, message))
        }
    }
}

fn deserialize_null_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    T: Default + Deserialize<'de>,
    D: Deserializer<'de>,
{
    Ok(Option::deserialize(deserializer)?.unwrap_or_default())
}

/// `reifu preset list --json` の要素。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Preset {
    pub name: String,
    pub source: String,
}

/// リンク 1 件のレポート。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkReport {
    pub target: String,
    pub status: String,
    #[serde(default)]
    pub mode: Option<String>,
}

/// 各エージェント設定の同期状態レポート。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TargetReport {
    pub path: String,
    pub status: String,
}

/// `reifu new` / `reifu init` のレスポンス。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetupReport {
    pub command: String,
    pub root: String,
    pub preset: String,
    pub dry_run: bool,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub files: Vec<String>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub links: Vec<LinkReport>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub changed_paths: Vec<String>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub warnings: Vec<String>,
}

/// `RunSummary.status` および `RunEvent.status` のフェーズ状態（`reifu_cli.md` §4）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PhaseStatus {
    Pending,
    Implementing,
    Implemented,
    Reviewing,
    Completed,
    Failed,
    Blocked,
    #[serde(other)]
    Other,
}

/// `RunnerStatus.agents` の要素。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentStatus {
    pub name: String,
    pub available: bool,
    #[serde(default)]
    pub is_custom: bool,
    #[serde(default)]
    pub executable: Option<String>,
}

/// 最新ランのサマリ。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunSummary {
    pub run_id: String,
    pub started_at: String,
    pub updated_at: String,
    pub status: PhaseStatus,
    pub completed: u32,
    pub total: u32,
}

/// `StatusReport.runner`。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunnerStatus {
    #[serde(default)]
    pub blocked: bool,
    #[serde(default)]
    pub git_repo: bool,
    #[serde(default)]
    pub git_dirty: bool,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub phases: Vec<String>,
    #[serde(default)]
    pub pending_phases: Option<Vec<String>>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub agents: Vec<AgentStatus>,
    #[serde(default)]
    pub latest_run: Option<RunSummary>,
}

/// `reifu status <dir> --json` のレスポンス。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatusReport {
    pub root: String,
    #[serde(default)]
    pub env: Option<String>,
    #[serde(default)]
    pub state_missing: bool,
    #[serde(default)]
    pub has_issues: bool,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub links: Vec<LinkReport>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub skills: Vec<LinkReport>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub targets: BTreeMap<String, TargetReport>,
    pub runner: RunnerStatus,
    pub sandbox: Option<SandboxStatus>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub codex: Option<CodexStatus>,
    /// 利用の上限中のエージェント（reifu 016。アカウントごとなので全プロジェクトで同じ）。
    #[serde(
        default,
        deserialize_with = "deserialize_null_default",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    pub agent_limits: BTreeMap<String, AgentLimit>,
    /// コミット前の検査（ゲート）と承認の状態（reifu 017）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gate: Option<GateStatus>,
    /// プロジェクトで使うエージェントの信頼（reifu 018）。古い reifu では `None`。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trust: Option<BTreeMap<String, AgentTrust>>,
    /// Phase 0 で決めたプリセット（`01_project_overview.md` の `<!-- reifu:preset=… -->`、reifu 014）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recommended_preset: Option<String>,
}

/// `reifu preset apply <name> <dir> --json` のレスポンス。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PresetApplyReport {
    pub preset: String,
    #[serde(default)]
    pub previous: Option<String>,
    #[serde(default)]
    pub changed: bool,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub files: Vec<String>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub skipped: Vec<String>,
    #[serde(default)]
    pub synced: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backup_path: Option<String>,
}

/// `reifu preset apply <name> <dir> --json` の引数を組み立てる。
pub fn args_preset_apply(dir: &str, preset: &str) -> Result<Vec<String>, UiError> {
    validate_preset_name(preset)?;
    Ok(["preset", "apply", preset, dir, "--json"]
        .map(str::to_owned)
        .into())
}

/// エージェントのプロジェクトの信頼（reifu 018）。知らない値は `Unknown`。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentTrust {
    Trusted,
    Untrusted,
    NotRequired,
    #[serde(other)]
    Unknown,
}

/// `reifu trust --json` の 1 エージェント分。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrustResult {
    pub agent: String,
    pub trust: AgentTrust,
    #[serde(default)]
    pub changed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backup_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// `reifu trust <dir> --agent … --json` のレスポンス。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrustReport {
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub agents: Vec<TrustResult>,
}

/// Claude Code が信頼していないフォルダーで `permissions.allow` を無視したときの文（2.1.332）。
pub const CLAUDE_UNTRUSTED_TEXT: &str = "this workspace has not been trusted";

/// reifu のゲートの設定（`workflow.gate_steps` など、既定を当てた値）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Gate {
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub gate_steps: Vec<Vec<String>>,
    #[serde(default)]
    pub gate_retries: u32,
    #[serde(default)]
    pub gate_timeout: String,
}

impl Gate {
    /// 表示用のコマンド（`npm run test:e2e`）。複数なら「、」でつなぐ。
    pub fn commands(&self) -> String {
        self.gate_steps
            .iter()
            .map(|step| step.join(" "))
            .collect::<Vec<_>>()
            .join("、")
    }
}

/// `status --json` の `gate`。ゲートが空なら `is_approved` は真。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GateStatus {
    #[serde(default)]
    pub gate: Gate,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approved: Option<Gate>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approved_at: Option<String>,
    #[serde(default = "default_true")]
    pub is_approved: bool,
}

fn default_true() -> bool {
    true
}

/// reifu が残した利用の上限。`until` がないときは復帰する時刻が分からない。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentLimit {
    #[serde(default)]
    pub detected_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<String>,
    #[serde(default)]
    pub message: String,
}

/// 上限を解除できるエージェント（reifu の組み込みの名前）。
pub const LIMIT_AGENTS: [&str; 4] = ["claude", "codex", "gemini", "agy"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodexStatus {
    pub trust: CodexTrust,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CodexTrust {
    Trusted,
    Untrusted,
    Unknown,
}

/// `reifu sync <dir> [--dry-run] --json` のレスポンス。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncReport {
    #[serde(default)]
    pub root: String,
    pub dry_run: bool,
    #[serde(default)]
    pub state_missing: bool,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub changed_paths: Vec<String>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub warnings: Vec<String>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub targets: BTreeMap<String, TargetReport>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub skills: Vec<LinkReport>,
}

/// `reifu worktree add --json` のレスポンス（仕様 023 §3.6）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorktreeAddReport {
    pub path: String,
    #[serde(default)]
    pub branch: Option<String>,
    #[serde(default)]
    pub linked: bool,
    #[serde(default)]
    pub synced: bool,
}

/// `reifu worktree remove --json` のレスポンス（仕様 023 §3.8）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorktreeRemoveReport {
    pub path: String,
    #[serde(default)]
    pub branch: Option<String>,
    #[serde(default)]
    pub dry_run: bool,
    #[serde(default)]
    pub branch_deleted: bool,
}

/// `reifu link <dir> [--check | --force] --json` のレスポンス。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkCommandReport {
    #[serde(default)]
    pub root: String,
    #[serde(default)]
    pub mode: String,
    #[serde(default)]
    pub check: bool,
    pub has_issues: bool,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub links: Vec<LinkReport>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub skills: Vec<LinkReport>,
}

/// `RunEvent.type`（未知の種別は `Other`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunEventType {
    RunPlan,
    RunStarted,
    PhaseStarted,
    StepStarted,
    Log,
    Heartbeat,
    Commit,
    StepCompleted,
    PhaseCompleted,
    PhaseFailed,
    SecretScanFailed,
    RunCompleted,
    RunFailed,
    #[serde(other)]
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentCommand {
    pub name: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub argv: Vec<String>,
    #[serde(default)]
    pub is_custom: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhaseRunRecord {
    pub file: String,
    pub name: String,
    pub status: PhaseStatus,
    #[serde(default, alias = "implement_agent")]
    pub agent: Option<String>,
    #[serde(default)]
    pub base_commit: Option<String>,
    #[serde(default)]
    pub review_base: Option<String>,
    #[serde(default)]
    pub commit_base: Option<String>,
    #[serde(default)]
    pub implement_commit: Option<String>,
    #[serde(default)]
    pub review_commit: Option<String>,
    #[serde(default)]
    pub implement_log: String,
    #[serde(default)]
    pub review_report: String,
    #[serde(default)]
    pub commands_log: Option<String>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub denied_commands: Vec<String>,
    #[serde(default)]
    pub duration_ms: i64,
    #[serde(default)]
    pub implement_diff: Option<String>,
    #[serde(default)]
    pub resume_step: Option<String>,
    #[serde(default)]
    pub error: Option<String>,
    /// `usage_limit` のとき、エージェントの利用の上限で止まった（reifu 016）。
    #[serde(default)]
    pub failure_kind: Option<String>,
    #[serde(default)]
    pub limit_agent: Option<String>,
    #[serde(default)]
    pub limit_until: Option<String>,
    /// ゲートを直させた回数（reifu 017）。
    #[serde(default)]
    pub gate_attempts: u32,
    /// `gate_failed` のとき、通らなかったゲートのコマンド。
    #[serde(default)]
    pub gate_command: Option<String>,
    /// `timeout` のとき、止めた制限時間（`30m0s`）。
    #[serde(default)]
    pub timeout: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunState {
    pub version: u32,
    pub run_id: String,
    pub started_at: String,
    pub updated_at: String,
    #[serde(alias = "implementer")]
    pub agent: String,
    #[serde(default)]
    pub reviewer: String,
    #[serde(default)]
    pub no_review: bool,
    #[serde(default)]
    pub no_commit: bool,
    #[serde(default)]
    pub notify: Option<String>,
    #[serde(default)]
    pub run_dir: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub phases: Vec<PhaseRunRecord>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunPlan {
    #[serde(alias = "implementer")]
    pub agent: AgentCommand,
    #[serde(default)]
    pub reviewer: Option<AgentCommand>,
    pub state: RunState,
}

/// `reifu run --stream-json` の 1 行（NDJSON）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunEvent {
    pub schema_version: u32,
    #[serde(rename = "type")]
    pub event_type: RunEventType,
    pub timestamp: String,
    #[serde(default)]
    pub run_id: Option<String>,
    #[serde(default)]
    pub phase: Option<String>,
    #[serde(default)]
    pub phase_index: Option<u32>,
    #[serde(default)]
    pub phase_total: Option<u32>,
    #[serde(default)]
    pub step: Option<String>,
    #[serde(default)]
    pub agent: Option<String>,
    #[serde(default)]
    pub commit: Option<String>,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub elapsed_ms: i64,
    #[serde(default)]
    pub status: Option<PhaseStatus>,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub warning: Option<String>,
    /// ゲートの手順のコマンドと何回目か（reifu 017）。
    #[serde(default)]
    pub gate_command: Option<String>,
    #[serde(default)]
    pub attempt: Option<u32>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub denied_commands: Vec<String>,
    #[serde(default)]
    pub plan: Option<RunPlan>,
    #[serde(default)]
    pub state: Option<RunState>,
}

fn bad_output(context: &str, err: impl std::fmt::Display) -> UiError {
    UiError::new(
        ErrorCode::ReifuBadOutput,
        format!("reifu の出力（{context}）を解析できませんでした: {err}"),
    )
}

pub fn parse_presets(json: &str) -> Result<Vec<Preset>, UiError> {
    serde_json::from_str(json).map_err(|err| bad_output("preset list", err))
}

pub fn parse_setup_report(json: &str) -> Result<SetupReport, UiError> {
    serde_json::from_str(json).map_err(|err| bad_output("setup", err))
}

pub fn parse_status_report(json: &str) -> Result<StatusReport, UiError> {
    serde_json::from_str(json).map_err(|err| bad_output("status", err))
}

pub fn parse_sync_report(json: &str) -> Result<SyncReport, UiError> {
    serde_json::from_str(json).map_err(|err| bad_output("sync", err))
}

pub fn parse_link_report(json: &str) -> Result<LinkCommandReport, UiError> {
    serde_json::from_str(json).map_err(|err| bad_output("link", err))
}

pub fn parse_worktree_add_report(json: &str) -> Result<WorktreeAddReport, UiError> {
    serde_json::from_str(json).map_err(|err| bad_output("worktree add", err))
}

pub fn parse_worktree_remove_report(json: &str) -> Result<WorktreeRemoveReport, UiError> {
    serde_json::from_str(json).map_err(|err| bad_output("worktree remove", err))
}

/// `reifu run --stream-json` の 1 行を解析し、`schema_version == 1` を検証する。
pub fn parse_run_event_line(line: &str) -> Result<RunEvent, UiError> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return Err(bad_output("run event", "空行です"));
    }
    let event: RunEvent =
        serde_json::from_str(trimmed).map_err(|err| bad_output("run event", err))?;
    if event.schema_version != RUN_EVENT_SCHEMA_VERSION {
        return Err(UiError::new(
            ErrorCode::ReifuBadOutput,
            format!(
                "非対応の schema_version です（期待: {RUN_EVENT_SCHEMA_VERSION}、実際: {}）",
                event.schema_version
            ),
        ));
    }
    Ok(event)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RunResult {
    Planned,
    Completed,
    Failed,
    Blocked,
    Canceled,
    TimedOut,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct RunProgress {
    pub phases: Vec<(String, PhaseStatus)>,
    pub secret_scan: Option<SecretScanFailure>,
    pub phase: Option<String>,
    pub phase_index: u32,
    pub phase_total: u32,
    pub step: Option<String>,
    pub agent: Option<String>,
    /// ゲートの手順（`implement_gate` など）のコマンドと何回目か。
    pub gate_command: Option<String>,
    pub gate_attempt: Option<u32>,
    pub elapsed_ms: i64,
    pub last_heartbeat: Option<String>,
    pub logs: std::collections::VecDeque<String>,
    pub result: Option<RunResult>,
    pub error: Option<String>,
    implementer: String,
    reviewer: String,
    /// レビューなしのラン（`--no-review`）。進み具合の図からレビューを外す（仕様 019）。
    pub no_review: bool,
    /// 最後に挟んだログの見出し（`── phase / step / agent ──`）。
    #[serde(skip)]
    log_heading: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecretScanFailure {
    pub run_id: String,
    pub phase: String,
}

impl RunProgress {
    /// ログを最後の 500 行だけ残して足す。
    fn push_log(&mut self, line: String) {
        if self.logs.len() == 500 {
            self.logs.pop_front();
        }
        self.logs.push_back(line);
    }

    pub fn apply(&mut self, event: &RunEvent) {
        use RunEventType::*;
        if event.event_type == Other || self.result.is_some() {
            return;
        }
        if event.event_type == SecretScanFailed {
            self.secret_scan =
                event
                    .run_id
                    .as_ref()
                    .zip(event.phase.as_ref())
                    .map(|(run_id, phase)| SecretScanFailure {
                        run_id: run_id.clone(),
                        phase: phase.clone(),
                    });
            return;
        }
        if let Some(state) = event
            .state
            .as_ref()
            .or(event.plan.as_ref().map(|p| &p.state))
        {
            self.phases = state
                .phases
                .iter()
                .map(|p| (p.name.clone(), p.status))
                .collect();
            self.phase_total = self.phases.len() as u32;
            self.implementer.clone_from(&state.agent);
            self.reviewer.clone_from(&state.reviewer);
            self.no_review = state.no_review;
            if matches!(event.event_type, RunStarted | RunPlan) {
                self.phase_index = self
                    .phases
                    .iter()
                    .take_while(|(_, status)| *status == PhaseStatus::Completed)
                    .count() as u32;
            } else if event.event_type == RunCompleted {
                self.phase_index = self.phase_total;
            }
        }
        if let Some(phase) = &event.phase {
            if self.phase.as_ref() != Some(phase) {
                self.phase = Some(phase.clone());
                self.step = None;
                self.agent = None;
                self.gate_command = None;
                self.gate_attempt = None;
                self.elapsed_ms = 0;
            }
            let status = match event.event_type {
                PhaseCompleted => Some(PhaseStatus::Completed),
                PhaseFailed => Some(event.status.unwrap_or(PhaseStatus::Failed)),
                StepStarted => match event.step.as_deref() {
                    Some("implement") => Some(PhaseStatus::Implementing),
                    Some("review") => Some(PhaseStatus::Reviewing),
                    _ => None,
                },
                _ => None,
            };
            match self.phases.iter_mut().find(|(name, _)| name == phase) {
                Some((_, current)) => {
                    if let Some(status) = status {
                        *current = status;
                    }
                }
                None => self
                    .phases
                    .push((phase.clone(), status.unwrap_or(PhaseStatus::Pending))),
            }
        }
        if let Some(index) = event.phase_index {
            self.phase_index = index;
        } else if let Some(phase) = &event.phase {
            if let Some(index) = self.phases.iter().position(|(name, _)| name == phase) {
                self.phase_index = index as u32 + 1;
            }
        }
        if let Some(total) = event.phase_total {
            self.phase_total = total;
        }
        if let Some(step) = &event.step {
            if self.step.as_ref() != Some(step) {
                self.step = Some(step.clone());
                self.elapsed_ms = 0;
                self.gate_command = None;
                self.gate_attempt = None;
                // The gate is run by reifu itself, not by an agent.
                self.agent = if step.ends_with("_gate") {
                    None
                } else if step.starts_with("review") {
                    Some(self.reviewer.clone())
                } else if step.starts_with("implement") {
                    Some(self.implementer.clone())
                } else {
                    None
                }
                .filter(|name| !name.is_empty());
            }
        }
        if let Some(agent) = &event.agent {
            self.agent = Some(agent.clone());
        }
        if event.gate_command.is_some() {
            self.gate_command.clone_from(&event.gate_command);
            self.gate_attempt = event.attempt;
        }
        if matches!(
            event.event_type,
            Heartbeat | StepCompleted | PhaseCompleted | PhaseFailed
        ) {
            self.elapsed_ms = event.elapsed_ms;
        }
        if event.event_type == Heartbeat {
            self.last_heartbeat = Some(event.timestamp.clone());
        }
        // ステップが始まったとき（出力がまだなくても）と、出力の出どころが
        // 変わったときに、どのフェーズ・ステップ・担当の出力かの見出しを挟む。
        if matches!(event.event_type, StepStarted | Log) {
            if let (Some(phase), Some(step)) = (&event.phase, &event.step) {
                let heading = match event.agent.as_deref().filter(|a| !a.is_empty()) {
                    Some(agent) => format!("── {phase} / {step} / {agent} ──"),
                    None => format!("── {phase} / {step} ──"),
                };
                if self.log_heading.as_deref() != Some(heading.as_str()) {
                    self.push_log(heading.clone());
                    self.log_heading = Some(heading);
                }
            }
        }
        if let Some(text) = event.text.as_ref().filter(|_| event.event_type == Log) {
            let text = text.strip_suffix('\n').unwrap_or(text);
            for line in text.split('\n') {
                self.push_log(line.trim_end_matches('\r').to_owned());
            }
        }
        self.result = match event.event_type {
            RunPlan => Some(RunResult::Planned),
            RunCompleted => Some(RunResult::Completed),
            RunFailed => {
                self.error.clone_from(&event.error);
                let message = event.error.as_deref().unwrap_or_default();
                Some(if message.contains("context canceled") {
                    RunResult::Canceled
                } else if message.contains("context deadline exceeded") {
                    RunResult::TimedOut
                } else if event.status == Some(PhaseStatus::Blocked) {
                    RunResult::Blocked
                } else {
                    RunResult::Failed
                })
            }
            _ => None,
        };
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SandboxStatus {
    #[serde(default)]
    pub network_access: bool,
}

#[derive(Debug, Deserialize)]
pub struct NetworkChange {
    pub network_access: bool,
    pub changed: bool,
    pub synced: bool,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct ScanReport {
    pub range: Option<String>,
    pub commits: u32,
    pub findings: Vec<ScanFinding>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct ScanFinding {
    pub path: Option<String>,
    pub line: Option<u32>,
    pub commit: Option<String>,
    pub rule: String,
    pub masked: String,
    pub severity: String,
}

/// `reifu phase list --json` のフェーズ状態。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PhaseLedgerStatus {
    Completed,
    Pending,
    #[serde(other)]
    Other,
}

/// `reifu phase list --json` の 1 件。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhaseListEntry {
    pub name: String,
    pub status: PhaseLedgerStatus,
    /// 完了した日時（RFC 3339）。台帳に記録がなければ `None`。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
}

/// `reifu phase list <dir> --json` のレスポンス。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhaseListReport {
    #[serde(default)]
    pub root: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub phases: Vec<PhaseListEntry>,
}

/// `reifu ps --json` の 1 件。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PsProcess {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub pid: u32,
    pub command: String,
    pub dir: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub options: Vec<String>,
    #[serde(default)]
    pub progress: String,
    #[serde(default)]
    pub started_at: String,
    #[serde(default)]
    pub elapsed_ms: i64,
    #[serde(default)]
    pub canceling: bool,
}

/// `reifu ps --json` のレスポンス。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PsReport {
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub processes: Vec<PsProcess>,
}

/// `ps` の `progress` 文字列を分解した結果。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ParsedPsProgress {
    pub phase: Option<String>,
    pub phase_index: Option<u32>,
    pub phase_total: Option<u32>,
    pub step: Option<String>,
}

/// `reifu ps` の `progress`（例: `2/5 02_cache (implement)`、`waiting_input`）を分解する。
/// 知らない形なら全項目を `None` にして返す（元の文字列は呼び出し側でそのまま見せる）。
pub fn parse_ps_progress(progress: &str) -> ParsedPsProgress {
    let trimmed = progress.trim();
    if trimmed.is_empty() {
        return ParsedPsProgress::default();
    }
    if trimmed == "waiting_input" {
        return ParsedPsProgress {
            step: Some("waiting_input".to_string()),
            ..ParsedPsProgress::default()
        };
    }
    let Some((counts, rest)) = trimmed.split_once(' ') else {
        return ParsedPsProgress::default();
    };
    let Some((idx_str, total_str)) = counts.split_once('/') else {
        return ParsedPsProgress::default();
    };
    let (Ok(phase_index), Ok(phase_total)) = (idx_str.parse::<u32>(), total_str.parse::<u32>())
    else {
        return ParsedPsProgress::default();
    };
    if phase_index == 0 || phase_total == 0 {
        return ParsedPsProgress::default();
    }
    let rest = rest.trim();
    let Some(without_paren) = rest.strip_suffix(')') else {
        return ParsedPsProgress::default();
    };
    let Some((phase, step)) = without_paren.rsplit_once(" (") else {
        return ParsedPsProgress::default();
    };
    let phase = phase.trim();
    let step = step.trim();
    if phase.is_empty() || step.is_empty() {
        return ParsedPsProgress::default();
    }
    ParsedPsProgress {
        phase: Some(phase.to_string()),
        phase_index: Some(phase_index),
        phase_total: Some(phase_total),
        step: Some(step.to_string()),
    }
}

fn option_flag_value(options: &[String], flag: &str) -> Option<String> {
    let prefix = format!("--{flag}=");
    if let Some(val) = options
        .iter()
        .find_map(|opt| opt.strip_prefix(&prefix))
        .filter(|v| !v.is_empty())
    {
        return Some(val.to_string());
    }
    let exact = format!("--{flag}");
    options
        .windows(2)
        .find_map(|w| (w[0] == exact && !w[1].is_empty()).then(|| w[1].clone()))
}

/// `reifu ps` の 1 件から担当 AI を決める（仕様 022 §3.3）。
/// `_gate` で終わるステップは reifu 自身の検査なので常に `None`。
pub fn resolve_ps_agent(
    proc: &PsProcess,
    parsed: &ParsedPsProgress,
    run_state: Option<&RunState>,
) -> Option<String> {
    if parsed.step.as_deref().is_some_and(|s| s.ends_with("_gate")) {
        return None;
    }
    if proc.command == "run" {
        if let Some(state) = run_state {
            let phase_record = if let Some(phase_name) = parsed.phase.as_deref() {
                state.phases.iter().find(|p| p.name == phase_name)
            } else {
                state.phases.iter().find(|p| {
                    matches!(p.status, PhaseStatus::Implementing | PhaseStatus::Reviewing)
                })
            };
            let phase_agent = phase_record
                .and_then(|p| p.agent.as_deref())
                .filter(|a| !a.is_empty());
            let run_agent = (!state.agent.is_empty()).then_some(state.agent.as_str());
            let reviewer = (!state.reviewer.is_empty()).then_some(state.reviewer.as_str());

            match phase_record.map(|p| p.status) {
                Some(PhaseStatus::Implementing) => phase_agent.or(run_agent).map(str::to_owned),
                Some(PhaseStatus::Reviewing) => reviewer.map(str::to_owned),
                _ => match parsed.step.as_deref() {
                    Some(step) if step.starts_with("review") => reviewer.map(str::to_owned),
                    Some(step) if step.starts_with("implement") => {
                        phase_agent.or(run_agent).map(str::to_owned)
                    }
                    _ => None,
                },
            }
        } else if parsed
            .step
            .as_deref()
            .is_some_and(|s| s.starts_with("review"))
        {
            option_flag_value(&proc.options, "reviewer")
        } else {
            option_flag_value(&proc.options, "agent")
        }
    } else {
        option_flag_value(&proc.options, "agent")
    }
}

pub fn parse_phase_list(json: &str) -> Result<PhaseListReport, UiError> {
    serde_json::from_str(json).map_err(|err| bad_output("phase list", err))
}

pub fn parse_ps_report(json: &str) -> Result<PsReport, UiError> {
    serde_json::from_str(json).map_err(|err| bad_output("ps", err))
}

pub fn parse_scan_report(json: &str) -> Result<ScanReport, UiError> {
    serde_json::from_str(json).map_err(|_| bad_output("scan", "invalid JSON report"))
}

pub fn parse_network_change(json: &str) -> Result<NetworkChange, UiError> {
    serde_json::from_str(json).map_err(|err| bad_output("sandbox network", err))
}

pub fn parse_run_state(json: &str) -> Result<RunState, UiError> {
    serde_json::from_str(json).map_err(|err| bad_output("logs", err))
}

pub fn network_prompt_needed(preset: Option<&str>, status: &StatusReport) -> bool {
    matches!(
        preset,
        Some(
            "go-cli"
                | "go-library"
                | "go-wails"
                | "kotlin-android"
                | "python-uv"
                | "rust-cli"
                | "rust-rune"
                | "rust-tauri"
                | "ts-web"
                | "ts-electron"
        )
    ) && status
        .sandbox
        .as_ref()
        .is_some_and(|sandbox| !sandbox.network_access)
}

pub fn has_network_failure(sandbox: Option<&SandboxStatus>, text: &str) -> bool {
    if !sandbox.is_some_and(|sandbox| !sandbox.network_access) {
        return false;
    }
    contains_network_failure(text)
}

pub fn contains_network_failure(text: &str) -> bool {
    let text = text.to_ascii_lowercase();
    [
        "eacces",
        "enotfound",
        "econnrefused",
        "etimedout",
        "eai_again",
        "getaddrinfo",
        "network is unreachable",
        "failed to fetch",
        "could not resolve host",
        "dial tcp",
    ]
    .iter()
    .any(|pattern| text.contains(pattern))
}
