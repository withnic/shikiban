use std::fs;
use std::path::Path;

use shikiban_core::path_policy::{is_within_root, validate_local_absolute_path, FsProbe};

#[cfg(windows)]
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0000_0400;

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
        Path::new(path).exists()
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
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
            return true;
        }
    }
    false
}

/// `workspace_dirs` の直下（1 階層のみ）で `.reifu.jsonc` を持つフォルダーを列挙する。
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
            let Ok(meta) = fs::symlink_metadata(&child) else {
                continue;
            };
            if meta.file_type().is_symlink() || is_reparse_point(&meta) || !meta.is_dir() {
                continue;
            }
            let marker = child.join(".reifu.jsonc");
            let Ok(marker_meta) = fs::symlink_metadata(&marker) else {
                continue;
            };
            if marker_meta.file_type().is_symlink()
                || is_reparse_point(&marker_meta)
                || !marker_meta.is_file()
            {
                continue;
            }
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
