use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Component, Path, PathBuf};

use shikiban_core::path_policy::{
    normalize_path_key, path_display_name, project_display_name, validate_local_absolute_path,
    FsProbe,
};
use shikiban_core::state::ProjectListItem;

use crate::fs::{is_regular_non_link_dir, is_regular_non_link_file};

/// 仕様 023 §3.2: 読み込む git メタファイル 1 つの上限（64 KiB）。
pub const MAX_GIT_META_FILE_BYTES: u64 = 64 * 1024;
/// 仕様 023 §3.2: 1 グループあたりの最大ワークツリー数。
pub const MAX_WORKTREES_PER_GROUP: usize = 100;

/// git を起動せずファイルだけから読み取ったワークツリー情報。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorktreeInfo {
    pub path: String,
    pub group_key: String,
    pub group_name: String,
    pub common_dir: PathBuf,
    pub git_dir: PathBuf,
    pub branch: Option<String>,
    pub is_main_worktree: bool,
}

fn read_limited_utf8(path: &Path) -> Option<String> {
    if !is_regular_non_link_file(path) {
        return None;
    }
    let meta = fs::symlink_metadata(path).ok()?;
    if meta.len() > MAX_GIT_META_FILE_BYTES {
        return None;
    }
    let file = File::open(path).ok()?;
    let mut buf = Vec::new();
    file.take(MAX_GIT_META_FILE_BYTES + 1)
        .read_to_end(&mut buf)
        .ok()?;
    if buf.len() as u64 > MAX_GIT_META_FILE_BYTES {
        return None;
    }
    String::from_utf8(buf).ok()
}

/// シンボリックリンクやジャンクションを辿らず、`.` と `..` だけを字句正規化する。
fn lexical_normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push(component);
                }
            }
            _ => out.push(component),
        }
    }
    out
}

fn resolve_meta_path_raw(base_dir: &Path, raw: &str) -> Option<PathBuf> {
    if raw.is_empty() || raw.chars().any(char::is_control) {
        return None;
    }
    let bytes = raw.as_bytes();
    let looks_absolute_or_rooted =
        raw.starts_with('/') || raw.starts_with('\\') || (bytes.len() >= 2 && bytes[1] == b':');
    if looks_absolute_or_rooted {
        validate_local_absolute_path(raw).ok()?;
        Some(PathBuf::from(raw))
    } else {
        let joined = lexical_normalize(&base_dir.join(raw));
        let joined_str = joined.to_str()?;
        validate_local_absolute_path(joined_str).ok()?;
        Some(joined)
    }
}

fn parse_gitdir_pointer(content: &str) -> Option<&str> {
    let first_line = content.lines().next()?;
    let value = first_line.strip_prefix("gitdir:")?.trim();
    if value.is_empty() || value.chars().any(char::is_control) {
        return None;
    }
    Some(value)
}

fn read_branch_from_git_dir(git_dir: &Path) -> Option<String> {
    let content = read_limited_utf8(&git_dir.join("HEAD"))?;
    let first_line = content.lines().next()?.trim_end();
    let rest = first_line.strip_prefix("ref:")?.trim_start();
    let branch = rest.strip_prefix("refs/heads/")?;
    if branch.is_empty() || branch.chars().any(char::is_control) {
        return None;
    }
    Some(branch.to_string())
}

fn compute_group_name(common_dir: &Path) -> String {
    let is_dot_bare_or_git = common_dir.file_name().is_some_and(|name| {
        name.eq_ignore_ascii_case(".bare") || name.eq_ignore_ascii_case(".git")
    });
    if is_dot_bare_or_git {
        if let Some(parent) = common_dir.parent().and_then(Path::to_str) {
            return path_display_name(parent);
        }
    }
    common_dir
        .to_str()
        .map(path_display_name)
        .unwrap_or_default()
}

fn canonical_local_dir(path: &Path) -> Option<(PathBuf, String)> {
    if !is_regular_non_link_dir(path) {
        return None;
    }
    let canon = dunce::canonicalize(path).ok()?;
    let canon_str = canon.to_str()?.to_string();
    validate_local_absolute_path(&canon_str).ok()?;
    Some((canon, canon_str))
}

fn is_dot_git_path(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case(".git"))
}

/// 指定したプロジェクトフォルダーのワークツリー情報を git を起動せず読む。
/// リンク・ジャンクション経由、壊れたメタファイル、非 git フォルダーは `None`。
pub fn inspect_worktree(project_path: &str) -> Option<WorktreeInfo> {
    validate_local_absolute_path(project_path).ok()?;
    let wt_path = Path::new(project_path);
    let (wt_canon, wt_canon_str) = canonical_local_dir(wt_path)?;
    let dot_git = wt_path.join(".git");

    let (common_dir, common_str, git_dir, is_main_worktree) = if is_regular_non_link_dir(&dot_git) {
        let (common_dir, common_str) = canonical_local_dir(&dot_git)?;
        (common_dir.clone(), common_str, common_dir, true)
    } else if is_regular_non_link_file(&dot_git) {
        let content = read_limited_utf8(&dot_git)?;
        let raw_gitdir = parse_gitdir_pointer(&content)?;
        let git_dir_raw = resolve_meta_path_raw(wt_path, raw_gitdir)?;
        let (git_dir, _) = canonical_local_dir(&git_dir_raw)?;

        let commondir_content = read_limited_utf8(&git_dir.join("commondir"))?;
        let first_line = commondir_content.lines().next()?.trim();
        let common_raw = resolve_meta_path_raw(&git_dir, first_line)?;
        let (common_dir, common_str) = canonical_local_dir(&common_raw)?;

        // 指し返し検証: `<gitdir>/gitdir` があれば、元の `<wt>/.git` と一致することを確かめる。
        let back_ref = git_dir.join("gitdir");
        if back_ref.exists() || fs::symlink_metadata(&back_ref).is_ok() {
            let back_content = read_limited_utf8(&back_ref)?;
            let back_raw = back_content.lines().next()?.trim();
            let back_path = resolve_meta_path_raw(&git_dir, back_raw)?;
            let back_str = back_path.to_str()?;
            let expected_dot_git = wt_canon.join(".git");
            let expected_str = expected_dot_git.to_str()?;
            if normalize_path_key(back_str) != normalize_path_key(expected_str) {
                return None;
            }
        }

        (common_dir, common_str, git_dir, false)
    } else {
        return None;
    };

    let branch = read_branch_from_git_dir(&git_dir);
    let group_key = normalize_path_key(&common_str);
    let group_name = compute_group_name(&common_dir);

    Some(WorktreeInfo {
        path: wt_canon_str,
        group_key,
        group_name,
        common_dir,
        git_dir,
        branch,
        is_main_worktree,
    })
}

/// 共通ディレクトリー（`<hub>/.bare` や `<repo>/.git`）から同じグループのワークツリーを列挙する。
/// 条件（ローカル絶対パス・リンク/ジャンクション不可・指し返し一致・`.reifu.jsonc` あり）を満たすものだけ返す。
pub fn discover_group_worktrees(common_dir: &Path) -> Vec<WorktreeInfo> {
    let Some((common_canon, common_str)) = canonical_local_dir(common_dir) else {
        return Vec::new();
    };
    let group_key = normalize_path_key(&common_str);
    let group_name = compute_group_name(&common_canon);

    let mut found = Vec::new();
    let mut seen_keys = HashSet::new();

    // (a) bare でないリポジトリの元のフォルダー
    if is_dot_git_path(&common_canon) {
        if let Some(parent) = common_canon.parent() {
            if is_regular_non_link_dir(parent)
                && is_regular_non_link_dir(&parent.join(".git"))
                && is_regular_non_link_file(&parent.join(".reifu.jsonc"))
            {
                if let Some((_, parent_str)) = canonical_local_dir(parent) {
                    let key = normalize_path_key(&parent_str);
                    if seen_keys.insert(key) {
                        found.push(WorktreeInfo {
                            path: parent_str,
                            group_key: group_key.clone(),
                            group_name: group_name.clone(),
                            common_dir: common_canon.clone(),
                            git_dir: common_canon.clone(),
                            branch: read_branch_from_git_dir(&common_canon),
                            is_main_worktree: true,
                        });
                    }
                }
            }
        }
    }

    // (b) `<common>/worktrees/*/gitdir`
    let worktrees_dir = common_canon.join("worktrees");
    if is_regular_non_link_dir(&worktrees_dir) {
        if let Ok(read_dir) = fs::read_dir(&worktrees_dir) {
            let mut entries: Vec<(String, PathBuf)> = read_dir
                .flatten()
                .map(|entry| {
                    (
                        entry.file_name().to_string_lossy().to_lowercase(),
                        entry.path(),
                    )
                })
                .collect();
            entries.sort_by(|a, b| a.0.cmp(&b.0));

            for (_, entry_path) in entries {
                if found.len() >= MAX_WORKTREES_PER_GROUP {
                    break;
                }
                if let Some(info) =
                    read_linked_worktree_entry(&entry_path, &common_canon, &group_key, &group_name)
                {
                    let key = normalize_path_key(&info.path);
                    if seen_keys.insert(key) {
                        found.push(info);
                    }
                }
            }
        }
    }

    found
}

fn read_linked_worktree_entry(
    entry_path: &Path,
    common_canon: &Path,
    group_key: &str,
    group_name: &str,
) -> Option<WorktreeInfo> {
    let (entry_canon, _) = canonical_local_dir(entry_path)?;
    let gitdir_content = read_limited_utf8(&entry_canon.join("gitdir"))?;
    let raw_target_dot_git = gitdir_content.lines().next()?.trim();
    let target_dot_git = resolve_meta_path_raw(&entry_canon, raw_target_dot_git)?;
    if !is_dot_git_path(&target_dot_git) {
        return None;
    }
    let target_wt = target_dot_git.parent()?;

    // canonicalize の前にリンク・ジャンクションと `.reifu.jsonc` の存在を検証する。
    if !is_regular_non_link_dir(target_wt)
        || !is_regular_non_link_file(&target_dot_git)
        || !is_regular_non_link_file(&target_wt.join(".reifu.jsonc"))
    {
        return None;
    }

    let (_, target_wt_str) = canonical_local_dir(target_wt)?;

    // 指し返し検証: `.git` ファイルが元の `<common>/worktrees/<id>` を指し返していること。
    let dot_git_content = read_limited_utf8(&target_dot_git)?;
    let ptr = parse_gitdir_pointer(&dot_git_content)?;
    let resolved_ptr_raw = resolve_meta_path_raw(target_wt, ptr)?;
    let (_, resolved_ptr_str) = canonical_local_dir(&resolved_ptr_raw)?;
    let entry_canon_str = entry_canon.to_str()?;
    if normalize_path_key(&resolved_ptr_str) != normalize_path_key(entry_canon_str) {
        return None;
    }

    let branch = read_branch_from_git_dir(&entry_canon);
    Some(WorktreeInfo {
        path: target_wt_str,
        group_key: group_key.to_string(),
        group_name: group_name.to_string(),
        common_dir: common_canon.to_path_buf(),
        git_dir: entry_canon,
        branch,
        is_main_worktree: false,
    })
}

/// 仕様 023 §3.1: 基準ワークツリーを選ぶ。
/// 優先順: ブランチ `main` → `master` → bare でないリポジトリの元のフォルダー → パス昇順。
pub fn select_base_worktree_key(members: &[&WorktreeInfo]) -> Option<String> {
    members
        .iter()
        .min_by_key(|m| {
            let rank = match m.branch.as_deref() {
                Some("main") => 0u8,
                Some("master") => 1u8,
                _ if m.is_main_worktree => 2u8,
                _ => 3u8,
            };
            (rank, normalize_path_key(&m.path))
        })
        .map(|m| normalize_path_key(&m.path))
}

/// 一覧の項目にグループ情報（`group_key` / `group_name` / `branch` / `is_base`）を付与し、
/// 同じグループの未掲載ワークツリーを末尾へ追加する（仕様 023 §3.2）。
pub fn enrich_project_list(
    mut items: Vec<ProjectListItem>,
    probe: &dyn FsProbe,
) -> Vec<ProjectListItem> {
    let mut existing_keys: HashSet<String> =
        items.iter().map(|i| normalize_path_key(&i.path)).collect();
    let mut item_meta: HashMap<String, WorktreeInfo> = HashMap::new();
    let mut discovered_groups: HashMap<String, Vec<WorktreeInfo>> = HashMap::new();

    for item in &items {
        if item.missing {
            continue;
        }
        let Some(info) = inspect_worktree(&item.path) else {
            continue;
        };
        let key = normalize_path_key(&item.path);
        let group_key = info.group_key.clone();
        if !discovered_groups.contains_key(&group_key) {
            let members = discover_group_worktrees(&info.common_dir);
            discovered_groups.insert(group_key.clone(), members);
        }
        item_meta.insert(key, info);
    }

    // 既存アイテムが所属するグループごとの現在件数を数え、1 グループ 100 件以内に抑える。
    let mut group_counts: HashMap<String, usize> = HashMap::new();
    for info in item_meta.values() {
        *group_counts.entry(info.group_key.clone()).or_insert(0) += 1;
    }

    let mut added_items: Vec<ProjectListItem> = Vec::new();
    let mut group_order: Vec<&String> = discovered_groups.keys().collect();
    group_order.sort();

    for group_key in group_order {
        let Some(members) = discovered_groups.get(group_key) else {
            continue;
        };
        let count = group_counts.entry(group_key.clone()).or_insert(0);
        for member in members {
            let mkey = normalize_path_key(&member.path);
            if existing_keys.contains(&mkey) {
                continue;
            }
            if *count >= MAX_WORKTREES_PER_GROUP {
                break;
            }
            existing_keys.insert(mkey.clone());
            *count += 1;
            added_items.push(ProjectListItem {
                preset: None,
                path: member.path.clone(),
                name: project_display_name(&member.path, probe),
                registered: false,
                missing: false,
                last_opened_at: None,
                group_key: None,
                group_name: None,
                branch: None,
                is_base: false,
            });
            item_meta.insert(mkey, member.clone());
        }
    }

    added_items.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.path.to_lowercase().cmp(&b.path.to_lowercase()))
    });
    items.extend(added_items);

    // グループごとに基準ワークツリーを 1 つ決める。
    let mut members_by_group: HashMap<&str, Vec<&WorktreeInfo>> = HashMap::new();
    for info in item_meta.values() {
        members_by_group
            .entry(info.group_key.as_str())
            .or_default()
            .push(info);
    }
    let base_by_group: HashMap<String, String> = members_by_group
        .into_iter()
        .filter_map(|(gk, members)| {
            select_base_worktree_key(&members).map(|base_key| (gk.to_string(), base_key))
        })
        .collect();

    for item in &mut items {
        let key = normalize_path_key(&item.path);
        if let Some(info) = item_meta.get(&key) {
            let is_base = base_by_group
                .get(&info.group_key)
                .is_some_and(|bk| bk == &key);
            item.group_key = Some(info.group_key.clone());
            item.group_name = Some(info.group_name.clone());
            item.branch = info.branch.clone();
            item.is_base = is_base;
        }
    }

    items
}

/// 基準でないワークツリーと、同じグループの基準ワークツリーの組。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NonBaseWorktreeContext {
    pub target: WorktreeInfo,
    pub base: WorktreeInfo,
}

/// 対象ワークツリーが「基準でないワークツリー」のときに、自身と基準ワークツリーの情報を返す。
pub fn resolve_non_base_worktree_context(project_path: &str) -> Option<NonBaseWorktreeContext> {
    let self_info = inspect_worktree(project_path)?;
    let self_key = normalize_path_key(&self_info.path);
    let mut members = discover_group_worktrees(&self_info.common_dir);
    if !members
        .iter()
        .any(|m| normalize_path_key(&m.path) == self_key)
    {
        members.push(self_info.clone());
    }
    let refs: Vec<&WorktreeInfo> = members.iter().collect();
    let base_key = select_base_worktree_key(&refs)?;
    if base_key == self_key {
        return None;
    }
    let base = members
        .into_iter()
        .find(|m| normalize_path_key(&m.path) == base_key)?;
    Some(NonBaseWorktreeContext {
        target: self_info,
        base,
    })
}

/// 対象ワークツリーが「基準でないワークツリー」であり、基準ブランチ名を読める場合にそのブランチ名を返す。
/// 基準ワークツリー自身・非 git・基準が切り離された HEAD の場合は `None`。
pub fn resolve_non_base_worktree_base_branch(project_path: &str) -> Option<String> {
    resolve_non_base_worktree_context(project_path).and_then(|ctx| ctx.base.branch)
}
