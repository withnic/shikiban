use serde::{Deserialize, Serialize};

use crate::config::{AgentDef, EditorDef, LauncherKind, Prompts};
use crate::error::{ErrorCode, UiError};
use crate::path_policy::{has_control_chars, is_within_root, validate_local_absolute_path};

/// 対話開始時にエージェントへ渡す最初の指示の種類（02 §2.1・03 §2.2）。
/// 任意の文字列を UI や外部から受け取らせないため、列挙型のみで受け付ける。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PromptKind {
    Phase0,
    AddFeature,
    Investigate,
    ResolveMerge,
}

const RESOLVE_MERGE_FALLBACK_PROMPT: &str = "Merge the base branch into this branch, resolve all merge conflicts while preserving the intent of both sides, run the tests until they pass, and commit the merge. Do not run git push or git reset --hard, and do not modify the base worktree.";

/// `resolve_merge` の指示に含めてよいブランチ名か検査する（仕様 023 §3.7）。
/// 英数字と `._/-` のみ、先頭は英数字、200 文字まで。
pub fn validate_prompt_branch_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    !name.is_empty()
        && name.len() <= 200
        && bytes[0].is_ascii_alphanumeric()
        && bytes
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'/' | b'-'))
}

/// マージ衝突解消（`resolve_merge`）用の固定指示を組み立てる（仕様 023 §3.7）。
/// `.cmd` / `.bat` 経由でも安全な ASCII 文字だけを使う。
pub fn build_resolve_merge_prompt(base_branch: Option<&str>) -> String {
    if let Some(branch) = base_branch.filter(|b| validate_prompt_branch_name(b)) {
        format!(
            "Merge branch {branch} into this branch, resolve all merge conflicts while preserving the intent of both sides, run the tests until they pass, and commit the merge. Do not run git push or git reset --hard, and do not modify the base worktree."
        )
    } else {
        RESOLVE_MERGE_FALLBACK_PROMPT.to_string()
    }
}

impl PromptKind {
    /// 設定の `[prompts]` から対応する固定の指示テキストを引く。
    pub fn resolve(self, prompts: &Prompts) -> &str {
        match self {
            Self::Phase0 => &prompts.phase0,
            Self::AddFeature => &prompts.add_feature,
            Self::Investigate => &prompts.investigate,
            Self::ResolveMerge => RESOLVE_MERGE_FALLBACK_PROMPT,
        }
    }
}

/// プロセスの起動方式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LaunchMode {
    /// Windows Terminal（`wt.exe`）の新規タブで起動する。
    WindowsTerminal,
    /// 新しいコンソールウィンドウ（`CREATE_NEW_CONSOLE`）で起動する。
    Console,
    /// コンソールを出さずに GUI アプリ（エディター等）を起動する。
    DetachedGui,
}

/// 起動に必要な実行ファイル・引数・作業ディレクトリ・方式をまとめた計画。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchPlan {
    pub program: String,
    pub args: Vec<String>,
    pub cwd: String,
    pub mode: LaunchMode,
}

/// 起動計画の生成エラー。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LaunchError {
    #[error("このエージェントは最初の指示に対応していません（prompt_args が未設定です）")]
    PromptUnsupported,
    #[error("プロジェクトの外のディレクトリでは起動できません: {0}")]
    PathOutsideRoot(String),
    #[error("安全でない文字を含む引数は .cmd / .bat 経由で実行できません: {0}")]
    UnsafeArgument(String),
    #[error("起動コマンドが不正です: {0}")]
    InvalidCommand(String),
}

impl From<LaunchError> for UiError {
    fn from(err: LaunchError) -> Self {
        let code = match &err {
            LaunchError::PromptUnsupported => ErrorCode::PromptUnsupported,
            LaunchError::PathOutsideRoot(_) => ErrorCode::PathOutsideRoot,
            LaunchError::UnsafeArgument(_) => ErrorCode::UnsafeArgument,
            LaunchError::InvalidCommand(_) => ErrorCode::LaunchFailed,
        };
        UiError::new(code, err.to_string())
    }
}

/// 起動計画の実行を抽象化する trait（03 §2）。
pub trait Launcher {
    fn is_wt_available(&self) -> bool;
    fn launch(&self, plan: &LaunchPlan) -> Result<(), UiError>;
}

/// `.cmd` / `.bat` 経由で危険な文字（02 §3: `& | < > ^ % ! " ( )` と改行・制御文字）。
pub fn contains_cmd_unsafe_chars(s: &str) -> bool {
    s.chars().any(|c| {
        c.is_control() || matches!(c, '&' | '|' | '<' | '>' | '^' | '%' | '!' | '"' | '(' | ')')
    })
}

/// `resolved_program` が `.cmd` または `.bat` か判定する（大文字小文字を区別しない）。
pub fn is_batch_script(program: &str) -> bool {
    let lower = program.to_ascii_lowercase();
    lower.ends_with(".cmd") || lower.ends_with(".bat")
}

/// Windows Terminal（`wt.exe`）に渡す引数要素の `;` を `\;` にエスケープする（02 §3）。
pub fn escape_wt_arg(s: &str) -> String {
    s.replace(';', r"\;")
}

/// エージェント起動用の `LaunchPlan` を組み立てる。
///
/// - `project_root` と `cwd` は正規化済みのローカル絶対パスを前提とし、`cwd` が `project_root` の内側でなければ `PathOutsideRoot` を返す。
/// - `prompt` は `PromptKind` のみを受け取り、文字列は `prompts`（`Config.prompts`）から引く。
/// - `resolved_program` は `PATH` / `PATHEXT` で解決済みの絶対パス。
#[allow(clippy::too_many_arguments)]
pub fn plan_agent(
    agent: &AgentDef,
    prompt: Option<PromptKind>,
    prompts: &Prompts,
    resolved_program: &str,
    project_root: &str,
    cwd: &str,
    launcher: LauncherKind,
    wt_available: bool,
) -> Result<LaunchPlan, LaunchError> {
    plan_agent_with_merge_branch(
        agent,
        prompt,
        prompts,
        None,
        resolved_program,
        project_root,
        cwd,
        launcher,
        wt_available,
    )
}

/// `PromptKind::ResolveMerge` で検査済みの基準ブランチ名を埋め込む起動計画を組み立てる。
#[allow(clippy::too_many_arguments)]
pub fn plan_agent_with_merge_branch(
    agent: &AgentDef,
    prompt: Option<PromptKind>,
    prompts: &Prompts,
    resolve_merge_base_branch: Option<&str>,
    resolved_program: &str,
    project_root: &str,
    cwd: &str,
    launcher: LauncherKind,
    wt_available: bool,
) -> Result<LaunchPlan, LaunchError> {
    if agent.command.is_empty() {
        return Err(LaunchError::InvalidCommand(
            "エージェントの command が空です".to_string(),
        ));
    }
    validate_resolved_program(resolved_program)?;

    if !is_within_root(project_root, cwd) {
        return Err(LaunchError::PathOutsideRoot(cwd.to_string()));
    }

    let mut raw_args: Vec<String> = agent.command[1..].to_vec();

    if let Some(kind) = prompt {
        if agent.prompt_args.is_empty() {
            return Err(LaunchError::PromptUnsupported);
        }
        let owned_prompt;
        let prompt_text = if kind == PromptKind::ResolveMerge {
            owned_prompt = build_resolve_merge_prompt(resolve_merge_base_branch);
            owned_prompt.as_str()
        } else {
            kind.resolve(prompts)
        };
        for arg in &agent.prompt_args {
            raw_args.push(arg.replace("{prompt}", prompt_text));
        }
    }

    let (inner_program, inner_args) = wrap_program_if_batch(resolved_program, raw_args, Some(cwd))?;
    Ok(terminal_plan(
        &agent.name,
        inner_program,
        inner_args,
        cwd,
        launcher,
        wt_available,
    ))
}

/// 作ったプログラムの起動・インストーラーの作成（016 §3.2）の `LaunchPlan` を組み立てる。
///
/// `cmd.exe /d /k <resolved_program> <args>` をプロジェクトで動かし、終わってもターミナルを残す。
/// `cmd.exe` を通すので、すべての要素に cmd の危険な文字がないことを確かめる。
pub fn plan_project_command(
    title: &str,
    resolved_program: &str,
    args: &[String],
    project_root: &str,
    launcher: LauncherKind,
    wt_available: bool,
) -> Result<LaunchPlan, LaunchError> {
    validate_resolved_program(resolved_program)?;
    if validate_local_absolute_path(project_root).is_err() {
        return Err(LaunchError::PathOutsideRoot(project_root.to_string()));
    }
    for value in [title, resolved_program, project_root]
        .into_iter()
        .chain(args.iter().map(String::as_str))
    {
        if contains_cmd_unsafe_chars(value) {
            return Err(LaunchError::UnsafeArgument(value.to_string()));
        }
    }
    let mut inner_args = Vec::with_capacity(3 + args.len());
    inner_args.push("/d".to_string());
    inner_args.push("/k".to_string());
    inner_args.push(resolved_program.to_string());
    inner_args.extend(args.iter().cloned());
    Ok(terminal_plan(
        title,
        "cmd.exe".to_string(),
        inner_args,
        project_root,
        launcher,
        wt_available,
    ))
}

/// Windows Terminal の新しいタブ、または新しいコンソールで動かす `LaunchPlan`。
fn terminal_plan(
    title: &str,
    inner_program: String,
    inner_args: Vec<String>,
    cwd: &str,
    launcher: LauncherKind,
    wt_available: bool,
) -> LaunchPlan {
    if launcher == LauncherKind::WindowsTerminal && wt_available {
        let mut wt_args = Vec::with_capacity(7 + inner_args.len());
        wt_args.push("-w".to_string());
        wt_args.push("0".to_string());
        wt_args.push("new-tab".to_string());
        wt_args.push("--title".to_string());
        wt_args.push(escape_wt_arg(title));
        wt_args.push("-d".to_string());
        wt_args.push(escape_wt_arg(cwd));
        wt_args.push(escape_wt_arg(&inner_program));
        for arg in &inner_args {
            wt_args.push(escape_wt_arg(arg));
        }
        LaunchPlan {
            program: "wt.exe".to_string(),
            args: wt_args,
            cwd: cwd.to_string(),
            mode: LaunchMode::WindowsTerminal,
        }
    } else {
        LaunchPlan {
            program: inner_program,
            args: inner_args,
            cwd: cwd.to_string(),
            mode: LaunchMode::Console,
        }
    }
}

/// セットアップ画面の「ターミナルで起動」用の `LaunchPlan` を組み立てる（005 §3.8）。
///
/// 作業ディレクトリは `%USERPROFILE%`（正規化済みのローカル絶対パス）に固定し、
/// 最初の指示（`prompt`）は渡さない。
pub fn plan_agent_for_login(
    agent: &AgentDef,
    resolved_program: &str,
    user_profile: &str,
    launcher: LauncherKind,
    wt_available: bool,
) -> Result<LaunchPlan, LaunchError> {
    if validate_local_absolute_path(user_profile).is_err() {
        return Err(LaunchError::PathOutsideRoot(user_profile.to_string()));
    }
    plan_agent(
        agent,
        None,
        &Prompts::default(),
        resolved_program,
        user_profile,
        user_profile,
        launcher,
        wt_available,
    )
}

/// エディター起動用の `LaunchPlan` を組み立てる。
///
/// 引数は `editor.command[1..]` の末尾に `project` を追加する。
/// コンソールウィンドウを出さずに起動する（`LaunchMode::DetachedGui`）。
pub fn plan_editor(
    editor: &EditorDef,
    resolved_program: &str,
    project: &str,
) -> Result<LaunchPlan, LaunchError> {
    if editor.command.is_empty() {
        return Err(LaunchError::InvalidCommand(
            "エディターの command が空です".to_string(),
        ));
    }
    validate_resolved_program(resolved_program)?;

    if validate_local_absolute_path(project).is_err() || !is_within_root(project, project) {
        return Err(LaunchError::PathOutsideRoot(project.to_string()));
    }

    let mut raw_args: Vec<String> = editor.command[1..].to_vec();
    raw_args.push(project.to_string());

    let (program, args) = wrap_program_if_batch(resolved_program, raw_args, Some(project))?;

    Ok(LaunchPlan {
        program,
        args,
        cwd: project.to_string(),
        mode: LaunchMode::DetachedGui,
    })
}

fn validate_resolved_program(resolved_program: &str) -> Result<(), LaunchError> {
    if resolved_program.is_empty() || has_control_chars(resolved_program) {
        return Err(LaunchError::InvalidCommand(
            "実行ファイルのパスが不正です".to_string(),
        ));
    }
    validate_local_absolute_path(resolved_program)
        .map_err(|e| LaunchError::InvalidCommand(e.message))
}

fn wrap_program_if_batch(
    resolved_program: &str,
    raw_args: Vec<String>,
    cwd: Option<&str>,
) -> Result<(String, Vec<String>), LaunchError> {
    if !is_batch_script(resolved_program) {
        return Ok((resolved_program.to_string(), raw_args));
    }

    if contains_cmd_unsafe_chars(resolved_program) {
        return Err(LaunchError::UnsafeArgument(resolved_program.to_string()));
    }
    if let Some(dir) = cwd {
        if contains_cmd_unsafe_chars(dir) {
            return Err(LaunchError::UnsafeArgument(dir.to_string()));
        }
    }
    for arg in &raw_args {
        if contains_cmd_unsafe_chars(arg) {
            return Err(LaunchError::UnsafeArgument(arg.clone()));
        }
    }

    let mut args = Vec::with_capacity(3 + raw_args.len());
    args.push("/d".to_string());
    args.push("/c".to_string());
    args.push(resolved_program.to_string());
    args.extend(raw_args);
    Ok(("cmd.exe".to_string(), args))
}
