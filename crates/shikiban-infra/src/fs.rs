use std::collections::HashSet;
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};
use shikiban_core::error::{ErrorCode, UiError};
use shikiban_core::path_policy::{
    is_within_root, resolve_project_dir, resolve_within_root, validate_local_absolute_path, FsProbe,
};

#[cfg(windows)]
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0000_0400;

/// 1 階層のツリー列挙で返す最大件数（01 §4・02 §2.1）。
pub const MAX_TREE_ENTRIES: usize = 2_000;

/// ツリーの 1 項目。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DirEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub is_link: bool,
    pub outside_root: bool,
}

/// ツリーの 1 階層分の列挙結果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DirListing {
    pub dir: String,
    pub entries: Vec<DirEntry>,
    pub truncated: usize,
}

/// 実ファイルシステムに対する `FsProbe` 実装（`dunce::canonicalize` を使用）。
#[derive(Debug, Default, Clone, Copy)]
pub struct OsFsProbe;

impl FsProbe for OsFsProbe {
    fn canonicalize(&self, path: &str) -> Result<String, String> {
        let canonical = dunce::canonicalize(path).map_err(|err| err.to_string())?;
        canonical
            .to_str()
            .map(ToString::to_string)
            .ok_or_else(|| "パスを UTF-8 に変換できません".to_string())
    }

    fn exists(&self, path: &str) -> bool {
        match fs::symlink_metadata(path) {
            Ok(_) => true,
            Err(err) => err.kind() != std::io::ErrorKind::NotFound,
        }
    }

    fn is_file(&self, path: &str) -> bool {
        Path::new(path).is_file()
    }

    fn is_dir(&self, path: &str) -> bool {
        Path::new(path).is_dir()
    }
}

/// シンボリックリンクまたは Windows リパースポイント（ジャンクション等）か判定する。
pub fn is_symlink_or_junction(path: &Path) -> bool {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return false;
    };
    if meta.file_type().is_symlink() {
        return true;
    }
    is_reparse_point(&meta)
}

/// プロジェクト配下の指定ディレクトリ `dir` を 1 階層分だけ列挙する。
///
/// - `project` と `dir` の両方を正規化し、`dir` が `project` の内側にあるディレクトリであることを検証する。
/// - `hidden` に完全一致する名前は除外する。
/// - フォルダーが先、次に名前の昇順（大文字小文字を区別しない）で並べる。
/// - `MAX_TREE_ENTRIES`（2,000 件）を超えた分は切り詰め、`truncated` に超過件数を返す。
/// - 各項目にリンク判定（`is_link`）とリンク先がプロジェクト外か（`outside_root`）を付与する。
pub fn list_dir(project: &str, dir: &str, hidden: &[String]) -> Result<DirListing, UiError> {
    let canon_project = resolve_project_dir(project, &OsFsProbe)?;
    let canon_dir = resolve_within_root(&canon_project, dir, &OsFsProbe)?;
    if !OsFsProbe.is_dir(&canon_dir) {
        return Err(UiError::new(
            ErrorCode::PathInvalid,
            format!("ディレクトリではありません: {canon_dir}"),
        ));
    }

    let hidden_set: HashSet<&str> = hidden.iter().map(String::as_str).collect();
    let read_dir = fs::read_dir(&canon_dir).map_err(|err| {
        UiError::new(
            ErrorCode::PathInvalid,
            format!("フォルダーを読み取れませんでした: {err}"),
        )
    })?;

    let mut entries = Vec::new();
    for item in read_dir.flatten() {
        let name = item.file_name().to_string_lossy().into_owned();
        if hidden_set.contains(name.as_str()) {
            continue;
        }
        let entry_path = item.path();
        let Ok(sym_meta) = fs::symlink_metadata(&entry_path) else {
            continue;
        };

        let is_link = sym_meta.file_type().is_symlink() || is_reparse_point(&sym_meta);
        let (is_dir, outside_root) = if is_link {
            match dunce::canonicalize(&entry_path) {
                Ok(target) => {
                    let target_inside = target.to_str().is_some_and(|s| {
                        validate_local_absolute_path(s).is_ok() && is_within_root(&canon_project, s)
                    });
                    let target_is_dir = fs::metadata(&target)
                        .map(|m| m.is_dir())
                        .unwrap_or_else(|_| sym_meta.is_dir());
                    (target_is_dir, !target_inside)
                }
                Err(_) => {
                    // 壊れたリンクやアクセスできないリンク先は安全のため開けない扱いとする。
                    (sym_meta.is_dir(), true)
                }
            }
        } else {
            (sym_meta.is_dir(), false)
        };

        let path_str = entry_path.to_string_lossy().into_owned();
        entries.push(DirEntry {
            name,
            path: path_str,
            is_dir,
            is_link,
            outside_root,
        });
    }

    entries.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then_with(|| a.name.cmp(&b.name))
    });

    let truncated = entries.len().saturating_sub(MAX_TREE_ENTRIES);
    if truncated > 0 {
        entries.truncate(MAX_TREE_ENTRIES);
    }

    Ok(DirListing {
        dir: canon_dir,
        entries,
        truncated,
    })
}

pub(crate) fn is_regular_non_link_file(path: &Path) -> bool {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return false;
    };
    !meta.file_type().is_symlink() && !is_reparse_point(&meta) && meta.is_file()
}

pub(crate) fn is_regular_non_link_dir(path: &Path) -> bool {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return false;
    };
    !meta.file_type().is_symlink() && !is_reparse_point(&meta) && meta.is_dir()
}

fn collect_bare_worktree(wt: &Path, root_bound: &str, found: &mut Vec<String>) {
    if !is_regular_non_link_dir(wt) {
        return;
    }
    if !is_regular_non_link_file(&wt.join(".git"))
        || !is_regular_non_link_file(&wt.join(".reifu.jsonc"))
    {
        return;
    }
    let Ok(canon) = dunce::canonicalize(wt) else {
        return;
    };
    let Some(canon_str) = canon.to_str() else {
        return;
    };
    if validate_local_absolute_path(canon_str).is_ok() && is_within_root(root_bound, canon_str) {
        found.push(canon_str.to_string());
    }
}

/// bare 構成の `<hub>` から `<hub>/*` と `<hub>/worktrees/*` のワークツリーを列挙する。
/// リンク・ジャンクションは辿らず、これより深くは探さない。
fn discover_bare_worktrees(hub: &Path, root_bound: &str) -> Vec<String> {
    let mut found = Vec::new();
    let Ok(entries) = fs::read_dir(hub) else {
        return found;
    };
    for entry in entries.flatten() {
        let child = entry.path();
        let name = entry.file_name();
        if name.eq_ignore_ascii_case(".bare") || name.eq_ignore_ascii_case("worktrees") {
            continue;
        }
        collect_bare_worktree(&child, root_bound, &mut found);
    }
    let worktrees_dir = hub.join("worktrees");
    if is_regular_non_link_dir(&worktrees_dir) {
        if let Ok(entries) = fs::read_dir(&worktrees_dir) {
            for entry in entries.flatten() {
                collect_bare_worktree(&entry.path(), root_bound, &mut found);
            }
        }
    }
    found
}

/// `<hub>` が bare 構成（`.reifu.jsonc` がなく `.bare` フォルダーを持つ）のとき、
/// 登録すべき既定のワークツリー（`main` → `master` → 最初に見つかったもの）を返す。
pub fn resolve_bare_hub_default_worktree(dir: &str) -> Option<String> {
    if validate_local_absolute_path(dir).is_err() {
        return None;
    }
    let hub = dunce::canonicalize(dir).ok()?;
    let hub_str = hub.to_str()?;
    if validate_local_absolute_path(hub_str).is_err() {
        return None;
    }
    if is_regular_non_link_file(&hub.join(".reifu.jsonc"))
        || !is_regular_non_link_dir(&hub.join(".bare"))
    {
        return None;
    }
    let mut worktrees = discover_bare_worktrees(&hub, hub_str);
    if worktrees.is_empty() {
        return None;
    }
    worktrees.sort_by_key(|p| p.to_lowercase());
    let find_named = |target: &str| {
        worktrees
            .iter()
            .find(|p| {
                let path = Path::new(p);
                path.parent() == Some(hub.as_path())
                    && path
                        .file_name()
                        .is_some_and(|n| n.eq_ignore_ascii_case(target))
            })
            .or_else(|| {
                worktrees.iter().find(|p| {
                    Path::new(p)
                        .file_name()
                        .is_some_and(|n| n.eq_ignore_ascii_case(target))
                })
            })
            .cloned()
    };
    find_named("main")
        .or_else(|| find_named("master"))
        .or_else(|| worktrees.into_iter().next())
}

/// 登録済み（または選択中）のパスが bare 構成の `<hub>` 自身である場合、または
/// `<hub>/*`・`<hub>/worktrees/*` のフォルダーが消えていて `<hub>` が残っている場合に、
/// 付け替え先の既定ワークツリーを返す（仕様 023 §3.3）。
pub fn relocate_bare_project_path(path: &str) -> Option<String> {
    if let Some(default_wt) = resolve_bare_hub_default_worktree(path) {
        return Some(default_wt);
    }
    if validate_local_absolute_path(path).is_err() || OsFsProbe.exists(path) {
        return None;
    }
    let parent = Path::new(path).parent()?;
    if let Some(parent_str) = parent.to_str() {
        if let Some(default_wt) = resolve_bare_hub_default_worktree(parent_str) {
            return Some(default_wt);
        }
    }
    if parent
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("worktrees"))
    {
        let grandparent = parent.parent()?;
        if let Some(grandparent_str) = grandparent.to_str() {
            if let Some(default_wt) = resolve_bare_hub_default_worktree(grandparent_str) {
                return Some(default_wt);
            }
        }
    }
    None
}

/// `workspace_dirs` の直下（1 階層のみ）で `.reifu.jsonc` を持つフォルダーと、
/// bare 構成の `<hub>`（直下に `.reifu.jsonc` がなく `.bare` フォルダーがある）配下の
/// ワークツリー（`<hub>/*` と `<hub>/worktrees/*`）を列挙する。
/// シンボリックリンク・ジャンクションは辿らない。
pub fn discover_workspace_projects(workspace_dirs: &[String]) -> Vec<String> {
    let mut found = Vec::new();
    for ws in workspace_dirs {
        if validate_local_absolute_path(ws).is_err() {
            continue;
        }
        let Ok(ws_canon_path) = dunce::canonicalize(ws) else {
            continue;
        };
        let Some(ws_canon) = ws_canon_path.to_str() else {
            continue;
        };
        if validate_local_absolute_path(ws_canon).is_err() {
            continue;
        }
        let Ok(entries) = fs::read_dir(&ws_canon_path) else {
            continue;
        };
        for entry in entries.flatten() {
            let child = entry.path();
            if !is_regular_non_link_dir(&child) {
                continue;
            }
            if is_regular_non_link_file(&child.join(".reifu.jsonc")) {
                let Ok(canon) = dunce::canonicalize(&child) else {
                    continue;
                };
                let Some(canon_str) = canon.to_str() else {
                    continue;
                };
                if validate_local_absolute_path(canon_str).is_ok()
                    && is_within_root(ws_canon, canon_str)
                {
                    found.push(canon_str.to_string());
                }
            } else if is_regular_non_link_dir(&child.join(".bare")) {
                found.extend(discover_bare_worktrees(&child, ws_canon));
            }
        }
    }
    found
}

fn is_reparse_point(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0
    }
    #[cfg(not(windows))]
    {
        let _ = meta;
        false
    }
}
