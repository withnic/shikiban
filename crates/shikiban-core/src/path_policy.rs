use crate::error::{ErrorCode, UiError};

/// ファイルシステムの実在確認・正規化を抽象化する trait（shikiban-core から IO を分離）。
pub trait FsProbe {
    /// パスを正規化し、`\\?\` の付かないローカル絶対パスを返す。
    fn canonicalize(&self, path: &str) -> Result<String, String>;
    /// パスが存在するか。
    fn exists(&self, path: &str) -> bool;
    /// 通常ファイルとして存在するか。
    fn is_file(&self, path: &str) -> bool;
    /// ディレクトリとして存在するか。
    fn is_dir(&self, path: &str) -> bool;
}

/// 機能追加ワークツリー名の最大長（仕様 023 §3.6）。
pub const MAX_WORKTREE_NAME_LEN: usize = 50;

const RESERVED_WORKTREE_NAMES: &[&str] = &["main", "master", "worktrees"];

const RESERVED_WINDOWS_NAMES: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// 文字列に制御文字が含まれるか。
pub fn has_control_chars(s: &str) -> bool {
    s.chars().any(char::is_control)
}

/// UNC パス（`\\server\share`、`\\wsl$\...`、`\\?\UNC\...`、`//server/share` など）か判定する。
pub fn is_unc_path(path: &str) -> bool {
    if path.starts_with("//") {
        return true;
    }
    if let Some(rest) = path.strip_prefix(r"\\?\") {
        // `\\?\UNC\...` は大文字小文字を問わず UNC とみなす。
        if rest.len() >= 4
            && rest[..3].eq_ignore_ascii_case("UNC")
            && matches!(rest.as_bytes()[3], b'\\' | b'/')
        {
            return true;
        }
        // `\\?\C:\...` はローカル verbatim パス（UNC ではない）。それ以外は UNC/デバイス扱い。
        return !is_local_absolute_path(rest);
    }
    path.starts_with(r"\\")
}

/// Windows のローカル絶対パス（`C:\...` または `C:/...`）か判定する。
/// UNC・`\\?\` プレフィックス・相対パス・ドライブ相対（`C:foo`）・ルート相対（`\foo`）は false。
pub fn is_local_absolute_path(path: &str) -> bool {
    if has_control_chars(path) {
        return false;
    }
    let bytes = path.as_bytes();
    bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'\\' | b'/')
}

/// ローカル絶対パスとして受け入れ可能か検証する（UNC・相対パス・制御文字を拒否）。
pub fn validate_local_absolute_path(path: &str) -> Result<(), UiError> {
    if path.is_empty() {
        return Err(UiError::new(ErrorCode::PathInvalid, "パスが空です"));
    }
    if has_control_chars(path) {
        return Err(UiError::new(
            ErrorCode::PathInvalid,
            "パスに制御文字を含めることはできません",
        ));
    }
    if is_unc_path(path) {
        return Err(UiError::new(
            ErrorCode::PathInvalid,
            "UNC パスは使用できません",
        ));
    }
    if !is_local_absolute_path(path) {
        return Err(UiError::new(
            ErrorCode::PathInvalid,
            "ローカルの絶対パスを指定してください",
        ));
    }
    Ok(())
}

/// 比較用の正規化キーを生成する（`/` → `\`、末尾 `\` 除去（ドライブ直下を除く）、小文字化）。
pub fn normalize_path_key(path: &str) -> String {
    let mut normalized = path.replace('/', r"\");
    while normalized.len() > 3 && normalized.ends_with('\\') {
        normalized.pop();
    }
    normalized.to_lowercase()
}

/// 正規化済みパスどうしで、`candidate` が `root` と同一またはその配下にあるか判定する。
/// 大文字小文字を区別せず、パス区切りの境界で比較する（`C:\foo` と `C:\foobar` を混同しない）。
/// `.` / `..` セグメントを含む未正規化パスは安全のため拒否する。
pub fn is_within_root(root: &str, candidate: &str) -> bool {
    if !is_local_absolute_path(root) || !is_local_absolute_path(candidate) {
        return false;
    }
    let root_norm = normalize_path_key(root);
    let cand_norm = normalize_path_key(candidate);

    if has_dot_segments(&root_norm) || has_dot_segments(&cand_norm) {
        return false;
    }

    if cand_norm == root_norm {
        return true;
    }
    if root_norm.ends_with('\\') {
        // ドライブ直下（例: `c:\`）
        return cand_norm.starts_with(&root_norm);
    }
    cand_norm.starts_with(&root_norm) && cand_norm.as_bytes().get(root_norm.len()) == Some(&b'\\')
}

fn has_dot_segments(normalized: &str) -> bool {
    let rest = normalized.get(3..).unwrap_or("");
    if rest.is_empty() {
        return false;
    }
    rest.split('\\').any(|seg| seg == "." || seg == "..")
}

/// プロジェクトのディレクトリパスを検査・正規化する。
pub fn resolve_project_dir(path: &str, probe: &dyn FsProbe) -> Result<String, UiError> {
    validate_local_absolute_path(path)?;
    let canonical = probe.canonicalize(path).map_err(|_| {
        UiError::new(
            ErrorCode::PathInvalid,
            format!("フォルダーが見つかりません: {path}"),
        )
    })?;
    validate_local_absolute_path(&canonical)?;
    if !probe.is_dir(&canonical) {
        return Err(UiError::new(
            ErrorCode::PathInvalid,
            format!("ディレクトリではありません: {canonical}"),
        ));
    }
    Ok(canonical)
}

/// `candidate` を正規化し、プロジェクト `root` の内側にあることを確かめる。
pub fn resolve_within_root(
    root: &str,
    candidate: &str,
    probe: &dyn FsProbe,
) -> Result<String, UiError> {
    let canon_root = resolve_project_dir(root, probe)?;
    validate_local_absolute_path(candidate)?;
    let canon_candidate = probe.canonicalize(candidate).map_err(|_| {
        UiError::new(
            ErrorCode::PathInvalid,
            format!("パスが見つかりません: {candidate}"),
        )
    })?;
    validate_local_absolute_path(&canon_candidate)?;
    if !is_within_root(&canon_root, &canon_candidate) {
        return Err(UiError::new(
            ErrorCode::PathOutsideRoot,
            "プロジェクトの外のパスは操作できません",
        ));
    }
    Ok(canon_candidate)
}

/// 新しいプロジェクト名が 02 §3 の規則を満たすか検証する。
pub fn validate_project_name(name: &str) -> Result<(), UiError> {
    if name.is_empty() || name.len() > 64 {
        return Err(UiError::new(
            ErrorCode::NameInvalid,
            "プロジェクト名は 1〜64 文字で指定してください",
        ));
    }
    let bytes = name.as_bytes();
    if !bytes[0].is_ascii_alphanumeric() {
        return Err(UiError::new(
            ErrorCode::NameInvalid,
            "プロジェクト名の先頭は英数字にしてください",
        ));
    }
    if !bytes
        .iter()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
    {
        return Err(UiError::new(
            ErrorCode::NameInvalid,
            "プロジェクト名に使用できる文字は英数字と . _ - のみです",
        ));
    }
    if name.ends_with('.') {
        return Err(UiError::new(
            ErrorCode::NameInvalid,
            "プロジェクト名の末尾に . は使用できません",
        ));
    }
    let stem = name.split('.').next().unwrap_or(name);
    let upper = stem.to_ascii_uppercase();
    if RESERVED_WINDOWS_NAMES.contains(&upper.as_str()) {
        return Err(UiError::new(
            ErrorCode::NameInvalid,
            format!("Windows の予約名（{name}）はプロジェクト名に使用できません"),
        ));
    }
    Ok(())
}

/// 機能追加ワークツリー名（フォルダー名とブランチ名）を仕様 023 §3.6 の規則で検証する。
/// 規則: `^[a-z0-9][a-z0-9_-]{0,49}$`、Windows の予約名、`main` / `master` / `worktrees` を拒否。
pub fn validate_worktree_name(name: &str) -> Result<(), UiError> {
    if name.is_empty() || name.len() > MAX_WORKTREE_NAME_LEN {
        return Err(UiError::new(
            ErrorCode::NameInvalid,
            format!("名前は 1〜{MAX_WORKTREE_NAME_LEN} 文字で指定してください"),
        ));
    }
    let bytes = name.as_bytes();
    if !(bytes[0].is_ascii_lowercase() || bytes[0].is_ascii_digit()) {
        return Err(UiError::new(
            ErrorCode::NameInvalid,
            "名前の先頭は英小文字または数字にしてください",
        ));
    }
    if !bytes
        .iter()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-'))
    {
        return Err(UiError::new(
            ErrorCode::NameInvalid,
            "名前に使用できる文字は英小文字・数字と _ - のみです",
        ));
    }
    if RESERVED_WORKTREE_NAMES.contains(&name) {
        return Err(UiError::new(
            ErrorCode::NameInvalid,
            format!("'{name}' は予約されているため使用できません"),
        ));
    }
    let upper = name.to_ascii_uppercase();
    if RESERVED_WINDOWS_NAMES.contains(&upper.as_str()) {
        return Err(UiError::new(
            ErrorCode::NameInvalid,
            format!("Windows の予約名（{name}）は使用できません"),
        ));
    }
    Ok(())
}

/// パスから表示用のフォルダー名を取り出す。
pub fn path_display_name(path: &str) -> String {
    let trimmed = path.trim_end_matches(['\\', '/']);
    if trimmed.len() == 2 && trimmed.as_bytes()[1] == b':' {
        return format!(r"{trimmed}\");
    }
    trimmed
        .rsplit(['\\', '/'])
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or(path)
        .to_string()
}

fn parent_dir(path: &str) -> Option<&str> {
    let trimmed = path.trim_end_matches(['\\', '/']);
    if trimmed.len() <= 2 {
        return None;
    }
    let sep = trimmed.rfind(['\\', '/'])?;
    Some(&trimmed[..if sep == 2 { 3 } else { sep }])
}

/// プロジェクトの表示名を返す。
/// 親、または親が `worktrees` で祖父に `.bare` フォルダーがある場合は `<hub 名> / <フォルダー名>` とする。
pub fn project_display_name(path: &str, probe: &dyn FsProbe) -> String {
    let name = path_display_name(path);
    if validate_local_absolute_path(path).is_err() {
        return name;
    }
    let Some(parent) = parent_dir(path) else {
        return name;
    };
    if probe.is_dir(&join_child_path(parent, ".bare")) {
        return format!("{} / {name}", path_display_name(parent));
    }
    if path_display_name(parent).eq_ignore_ascii_case("worktrees") {
        if let Some(grandparent) = parent_dir(parent) {
            if probe.is_dir(&join_child_path(grandparent, ".bare")) {
                return format!("{} / {name}", path_display_name(grandparent));
            }
        }
    }
    name
}

/// 正規化済みの親ディレクトリパスに子フォルダー名を結合する。
pub fn join_child_path(parent: &str, name: &str) -> String {
    let normalized = parent.replace('/', r"\");
    if normalized.ends_with('\\') {
        format!("{normalized}{name}")
    } else {
        format!(r"{normalized}\{name}")
    }
}

/// 正規化済みの作成・導入先が属する、最も近い親リポジトリを探す。
pub fn find_parent_repo(target: &str, probe: &dyn FsProbe) -> Option<String> {
    let target = target.trim_end_matches(['\\', '/']);
    if target.len() <= 2 || probe.exists(&join_child_path(target, ".git")) {
        return None;
    }
    let mut dir = target;
    while let Some(separator) = dir.rfind(['\\', '/']) {
        // ドライブのルートでは区切り文字を残す。
        let parent = &dir[..if separator == 2 { 3 } else { separator }];
        if probe.exists(&join_child_path(parent, ".git")) {
            return Some(parent.to_owned());
        }
        if separator == 2 {
            break;
        }
        dir = parent;
    }
    None
}
