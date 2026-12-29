use std::cmp::Ordering;
use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::error::{ErrorCode, UiError};
use crate::path_policy::{
    normalize_path_key, project_display_name, validate_local_absolute_path, FsProbe,
};

pub const STATE_VERSION: u32 = 1;
pub const MAX_PROJECTS: usize = 500;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectEntry {
    pub path: String,
    pub added_at: String,
    pub last_opened_at: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewDefaults {
    #[serde(default)]
    pub parent: String,
    #[serde(default)]
    pub preset: String,
    /// `preset` を 011 から保存した（利用者が選んだ）か。ない古い値は既定のまま保存されたものとして使わない。
    #[serde(default)]
    pub preset_chosen: bool,
    #[serde(default)]
    pub agent: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunDefaults {
    #[serde(default = "default_implementer")]
    pub implementer: String,
    #[serde(default = "default_reviewer")]
    pub reviewer: String,
    #[serde(default = "default_true")]
    pub no_review: bool,
    #[serde(default = "default_true")]
    pub notify: bool,
}

impl Default for RunDefaults {
    fn default() -> Self {
        Self {
            implementer: default_implementer(),
            reviewer: default_reviewer(),
            no_review: true,
            notify: true,
        }
    }
}

fn default_implementer() -> String {
    "claude".to_string()
}

fn default_reviewer() -> String {
    "codex".to_string()
}

fn default_true() -> bool {
    true
}

fn default_state_version() -> u32 {
    STATE_VERSION
}

/// `%APPDATA%\shikiban\state.json` のデータモデル（02 §2.2）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppState {
    #[serde(default = "default_state_version")]
    pub version: u32,
    #[serde(default)]
    pub projects: Vec<ProjectEntry>,
    #[serde(default)]
    pub selected: Option<String>,
    #[serde(default)]
    pub new_defaults: NewDefaults,
    #[serde(default)]
    pub run_defaults: RunDefaults,
    #[serde(default)]
    pub skipped_reifu_update: Option<String>,
    #[serde(default)]
    pub skipped_shikiban_update: Option<String>,
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            version: STATE_VERSION,
            projects: Vec::new(),
            selected: None,
            new_defaults: NewDefaults::default(),
            run_defaults: RunDefaults::default(),
            skipped_reifu_update: None,
            skipped_shikiban_update: None,
        }
    }
}

impl AppState {
    /// 登録済みプロジェクトを正規化キーで検索する。
    pub fn find_project(&self, path: &str) -> Option<&ProjectEntry> {
        let key = normalize_path_key(path);
        self.projects
            .iter()
            .find(|p| normalize_path_key(&p.path) == key)
    }

    /// プロジェクトを追加または更新する（キーは正規化済み `path`、上限 500 件）。
    /// 時刻 `now` は RFC 3339 UTC 文字列として引数で受け取る。
    pub fn upsert_project(&mut self, canonical_path: &str, now: &str) -> Result<(), UiError> {
        let key = normalize_path_key(canonical_path);
        if let Some(existing) = self
            .projects
            .iter_mut()
            .find(|p| normalize_path_key(&p.path) == key)
        {
            existing.path = canonical_path.to_string();
            existing.last_opened_at = now.to_string();
            return Ok(());
        }
        if self.projects.len() >= MAX_PROJECTS {
            return Err(UiError::new(
                ErrorCode::ProjectLimitReached,
                format!("登録できるプロジェクトは最大 {MAX_PROJECTS} 件までです"),
            ));
        }
        self.projects.push(ProjectEntry {
            path: canonical_path.to_string(),
            added_at: now.to_string(),
            last_opened_at: now.to_string(),
        });
        Ok(())
    }

    /// プロジェクトを選択し、`last_opened_at` と `selected` を更新する。
    /// 未登録のプロジェクト（ワークスペースで見つけたものなど）を選んだ場合は登録する。
    pub fn select_project(&mut self, canonical_path: &str, now: &str) -> Result<(), UiError> {
        self.upsert_project(canonical_path, now)?;
        self.selected = Some(canonical_path.to_string());
        Ok(())
    }

    /// 登録済みのパスを `resolve` の返すパスに付け替える（`None` はそのまま）。
    /// 付け替え先がすでに登録済みなら 1 件にまとめる。
    /// `selected` が未登録の仲間ワークツリーのまま消えた場合も付け替える。変わったら `true`。
    pub fn relocate_projects(&mut self, resolve: impl Fn(&str) -> Option<String>) -> bool {
        let mut changed = false;
        let mut selected_relocated = false;
        let mut kept: Vec<ProjectEntry> = Vec::with_capacity(self.projects.len());
        for mut entry in std::mem::take(&mut self.projects) {
            if let Some(next) = resolve(&entry.path) {
                changed = true;
                if self.selected.as_deref().map(normalize_path_key)
                    == Some(normalize_path_key(&entry.path))
                {
                    self.selected = Some(next.clone());
                    selected_relocated = true;
                }
                entry.path = next;
            }
            let key = normalize_path_key(&entry.path);
            match kept.iter_mut().find(|p| normalize_path_key(&p.path) == key) {
                Some(same) => {
                    if entry.last_opened_at > same.last_opened_at {
                        same.last_opened_at = entry.last_opened_at;
                    }
                }
                None => kept.push(entry),
            }
        }
        self.projects = kept;
        if !selected_relocated {
            if let Some(sel) = self.selected.as_deref() {
                if let Some(next) = resolve(sel) {
                    if normalize_path_key(&next) != normalize_path_key(sel) {
                        self.selected = Some(next);
                        changed = true;
                    }
                }
            }
        }
        changed
    }

    /// プロジェクトを一覧から外す（ファイルは消さない）。
    pub fn remove_project(&mut self, path: &str) -> bool {
        let key = normalize_path_key(path);
        let before = self.projects.len();
        self.projects.retain(|p| normalize_path_key(&p.path) != key);
        if self
            .selected
            .as_deref()
            .is_some_and(|s| normalize_path_key(s) == key)
        {
            self.selected = None;
        }
        self.projects.len() != before
    }

    /// 新規作成・導入の完了時に `new_defaults`（親フォルダー・プリセット）を更新する。
    /// `parent` が `None`（`reifu init`）の場合は既存の `new_defaults.parent` を保持する。
    /// `new_defaults.agent` は常に保持する。
    pub fn update_new_defaults_for_setup(&mut self, parent: Option<&str>, preset: &str) {
        if let Some(p) = parent {
            if !p.is_empty() && validate_local_absolute_path(p).is_ok() {
                self.new_defaults.parent = p.to_string();
            }
        }
        if !preset.is_empty() {
            self.new_defaults.preset = preset.to_string();
            self.new_defaults.preset_chosen = true;
        }
    }

    /// 既定エージェントを更新する。値が変化したときのみ `true` を返す。
    pub fn set_default_agent(&mut self, agent_id: &str) -> bool {
        if agent_id.is_empty() || self.new_defaults.agent == agent_id {
            return false;
        }
        self.new_defaults.agent = agent_id.to_string();
        true
    }
}

/// UI のプロジェクト一覧に表示する 1 行分のデータ。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectListItem {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset: Option<String>,
    pub path: String,
    pub name: String,
    pub registered: bool,
    pub missing: bool,
    pub last_opened_at: Option<String>,
    #[serde(default)]
    pub group_key: Option<String>,
    #[serde(default)]
    pub group_name: Option<String>,
    #[serde(default)]
    pub branch: Option<String>,
    #[serde(default)]
    pub is_base: bool,
}

/// 読み込んだ `AppState` の整合性とセキュリティ制約（02 §2.2・§3）を検証する。
pub fn validate_state(state: &AppState) -> Result<(), String> {
    if state.version != STATE_VERSION {
        return Err(format!(
            "状態ファイルのバージョン（{}）に対応していません",
            state.version
        ));
    }
    if state.projects.len() > MAX_PROJECTS {
        return Err(format!(
            "登録済みプロジェクト数が上限（{MAX_PROJECTS} 件）を超えています"
        ));
    }
    let mut seen = HashSet::with_capacity(state.projects.len());
    for (i, entry) in state.projects.iter().enumerate() {
        validate_local_absolute_path(&entry.path)
            .map_err(|e| format!("projects[{i}].path が不正です: {}", e.message))?;
        let key = normalize_path_key(&entry.path);
        if !seen.insert(key) {
            return Err(format!("projects[{i}].path が重複しています"));
        }
    }
    if let Some(selected) = state.selected.as_deref() {
        validate_local_absolute_path(selected)
            .map_err(|e| format!("selected が不正です: {}", e.message))?;
    }
    if !state.new_defaults.parent.is_empty() {
        validate_local_absolute_path(&state.new_defaults.parent)
            .map_err(|e| format!("new_defaults.parent が不正です: {}", e.message))?;
    }
    Ok(())
}

/// 登録済みプロジェクト（`last_opened_at` 降順）→ ワークスペースで見つけた未登録のもの（名前昇順）に並べる。
pub fn build_project_list(
    state: &AppState,
    workspace_paths: &[String],
    probe: &dyn FsProbe,
) -> Vec<ProjectListItem> {
    let mut registered_keys = HashSet::new();
    let mut registered_items: Vec<ProjectListItem> = state
        .projects
        .iter()
        .map(|entry| {
            registered_keys.insert(normalize_path_key(&entry.path));
            let missing =
                validate_local_absolute_path(&entry.path).is_err() || !probe.is_dir(&entry.path);
            ProjectListItem {
                preset: None,
                path: entry.path.clone(),
                name: project_display_name(&entry.path, probe),
                registered: true,
                missing,
                last_opened_at: Some(entry.last_opened_at.clone()),
                group_key: None,
                group_name: None,
                branch: None,
                is_base: false,
            }
        })
        .collect();

    registered_items.sort_by(|a, b| {
        b.last_opened_at
            .cmp(&a.last_opened_at)
            .then_with(|| cmp_name_then_path(a, b))
    });

    let mut seen_workspace = registered_keys;
    let mut workspace_items: Vec<ProjectListItem> = Vec::new();
    for path in workspace_paths {
        let key = normalize_path_key(path);
        if seen_workspace.insert(key) {
            workspace_items.push(ProjectListItem {
                preset: None,
                path: path.clone(),
                name: project_display_name(path, probe),
                registered: false,
                missing: false,
                last_opened_at: None,
                group_key: None,
                group_name: None,
                branch: None,
                is_base: false,
            });
        }
    }

    workspace_items.sort_by(cmp_name_then_path);

    registered_items.extend(workspace_items);
    registered_items
}

fn cmp_name_then_path(a: &ProjectListItem, b: &ProjectListItem) -> Ordering {
    a.name
        .to_lowercase()
        .cmp(&b.name.to_lowercase())
        .then_with(|| a.path.to_lowercase().cmp(&b.path.to_lowercase()))
}

impl RunDefaults {
    pub fn remember(&mut self, options: &crate::reifu::RunOptions) {
        self.implementer.clone_from(&options.implementer);
        self.reviewer = if options.no_review {
            String::new()
        } else {
            options
                .reviewer
                .clone()
                .unwrap_or_else(|| options.implementer.clone())
        };
        self.no_review = options.no_review;
        self.notify = options.notify;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relocate_projects_moves_selection_and_merges_duplicates() {
        let mut state = AppState::default();
        state
            .upsert_project(r"C:\p\hub", "2026-01-01T00:00:00Z")
            .unwrap();
        state
            .upsert_project(r"C:\p\other", "2026-01-02T00:00:00Z")
            .unwrap();
        state.selected = Some(r"C:\p\hub".to_string());
        let resolve = |p: &str| (p == r"C:\p\hub").then(|| r"C:\p\hub\main".to_string());

        assert!(state.relocate_projects(resolve));
        assert_eq!(state.selected.as_deref(), Some(r"C:\p\hub\main"));
        let paths: Vec<_> = state.projects.iter().map(|p| p.path.as_str()).collect();
        assert_eq!(paths, [r"C:\p\hub\main", r"C:\p\other"]);
        assert!(!state.relocate_projects(resolve));

        // main も登録済みなら 1 件にまとめ、新しいほうの日時を残す
        state
            .upsert_project(r"C:\p\hub", "2026-01-03T00:00:00Z")
            .unwrap();
        assert!(state.relocate_projects(resolve));
        assert_eq!(state.projects.len(), 2);
        assert_eq!(state.projects[0].last_opened_at, "2026-01-03T00:00:00Z");
    }

    #[test]
    fn relocate_projects_moves_unregistered_selected_worktree() {
        let mut state = AppState::default();
        state
            .upsert_project(r"C:\p\hub\main", "2026-01-01T00:00:00Z")
            .unwrap();
        state.selected = Some(r"C:\p\hub\worktrees\feat".to_string());
        let resolve =
            |p: &str| (p == r"C:\p\hub\worktrees\feat").then(|| r"C:\p\hub\main".to_string());

        assert!(state.relocate_projects(resolve));
        assert_eq!(state.selected.as_deref(), Some(r"C:\p\hub\main"));
        assert_eq!(state.projects.len(), 1);
        assert_eq!(state.projects[0].path, r"C:\p\hub\main");
    }
}
