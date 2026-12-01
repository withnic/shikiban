//! 作ったインストーラーの検出（仕様 021）。
//!
//! 出力先フォルダー直下の通常ファイルから最新の `.exe` / `.msi` を探す。
//! 絶対パス・`..`・リンクやジャンクションでのプロジェクト外脱出・サブディレクトリは除外する。

use std::fs;
use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;
use shikiban_core::path_policy::is_within_root;

use crate::fs::is_symlink_or_junction;

const DEFAULT_OUTPUT_DIRS: [&str; 2] = ["release", "dist"];
const MAX_PACKAGE_JSON_BYTES: u64 = 1024 * 1024;

/// UI に返すインストーラーの情報（絶対パスは含めない）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProjectInstaller {
    pub name: String,
    pub modified_ms: Option<u64>,
}

/// Rust 側で開くために使う検出結果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetectedInstaller {
    pub path: PathBuf,
    pub info: ProjectInstaller,
}

/// 出力先フォルダー直下から最新のインストーラー（`.exe` / `.msi`）を探す。
///
/// 出力先の優先順:
/// 1. `configured_output`（`.reifu.jsonc` の `workflow.package_output`）
/// 2. `package.json` の `build.directories.output`
/// 3. 既定の候補（`release`・`dist`）
pub fn find_latest_installer(
    root: &str,
    configured_output: Option<&str>,
) -> Option<DetectedInstaller> {
    let output_dirs = resolve_output_dirs(root, configured_output)?;
    let mut best: Option<(Option<SystemTime>, String, PathBuf)> = None;

    for rel in output_dirs {
        let Some(dir) = resolve_safe_subdir(root, &rel) else {
            continue;
        };
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if is_symlink_or_junction(&path) {
                continue;
            }
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if !meta.is_file() || !is_installer_extension(&path) {
                continue;
            }
            let Ok(canonical) = dunce::canonicalize(&path) else {
                continue;
            };
            if !canonical.to_str().is_some_and(|p| is_within_root(root, p)) {
                continue;
            }
            let Some(name) = entry.file_name().to_str().map(ToOwned::to_owned) else {
                continue;
            };
            let modified = meta.modified().ok();
            let replace = match &best {
                None => true,
                Some((best_mod, best_name, _)) => {
                    (modified, name.as_str()) > (*best_mod, best_name.as_str())
                }
            };
            if replace {
                best = Some((modified, name, canonical));
            }
        }
    }

    best.map(|(modified, name, path)| DetectedInstaller {
        path,
        info: ProjectInstaller {
            name,
            modified_ms: modified.and_then(system_time_to_millis),
        },
    })
}

fn resolve_output_dirs(root: &str, configured_output: Option<&str>) -> Option<Vec<PathBuf>> {
    if let Some(raw) = configured_output.map(str::trim).filter(|s| !s.is_empty()) {
        return safe_relative_subpath(raw).map(|dir| vec![dir]);
    }
    if let Some(raw) = read_package_json_output(root) {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            return safe_relative_subpath(trimmed).map(|dir| vec![dir]);
        }
    }
    Some(DEFAULT_OUTPUT_DIRS.iter().map(PathBuf::from).collect())
}

fn read_package_json_output(root: &str) -> Option<String> {
    let path = Path::new(root).join("package.json");
    if is_symlink_or_junction(&path) {
        return None;
    }
    let meta = fs::symlink_metadata(&path).ok()?;
    if !meta.is_file() || meta.len() > MAX_PACKAGE_JSON_BYTES {
        return None;
    }
    let canonical = dunce::canonicalize(&path).ok()?;
    if !canonical.to_str().is_some_and(|p| is_within_root(root, p)) {
        return None;
    }
    let content = fs::read_to_string(canonical).ok()?;
    let json: serde_json::Value =
        serde_json::from_str(content.trim_start_matches('\u{feff}')).ok()?;
    json.get("build")?
        .get("directories")?
        .get("output")?
        .as_str()
        .map(ToOwned::to_owned)
}

/// プロジェクト配下の安全な相対サブパスだけを返す（絶対パス・`..`・`.` 単体は拒否）。
fn safe_relative_subpath(raw: &str) -> Option<PathBuf> {
    if raw.chars().any(char::is_control) {
        return None;
    }
    let mut normalized = PathBuf::new();
    for component in Path::new(raw).components() {
        match component {
            Component::Normal(part) => normalized.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    (!normalized.as_os_str().is_empty()).then_some(normalized)
}

/// 各階層がシンボリックリンク・ジャンクションでない実在ディレクトリを正規化して返す。
fn resolve_safe_subdir(root: &str, rel: &Path) -> Option<PathBuf> {
    let mut current = PathBuf::from(root);
    for component in rel.components() {
        let Component::Normal(part) = component else {
            return None;
        };
        current.push(part);
        if is_symlink_or_junction(&current) {
            return None;
        }
    }
    let meta = fs::symlink_metadata(&current).ok()?;
    if !meta.is_dir() {
        return None;
    }
    let canonical = dunce::canonicalize(&current).ok()?;
    canonical
        .to_str()
        .is_some_and(|p| is_within_root(root, p))
        .then_some(canonical)
}

fn is_installer_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("exe") || ext.eq_ignore_ascii_case("msi"))
}

fn system_time_to_millis(time: SystemTime) -> Option<u64> {
    let duration = time.duration_since(UNIX_EPOCH).ok()?;
    u64::try_from(duration.as_millis()).ok()
}
