//! Phase 0 に添える資料（仕様 015）。選んだファイルをプロジェクトの `docs/references/` にコピーする。

use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use shikiban_core::error::{ErrorCode, UiError};
use shikiban_core::path_policy::is_within_root;

use crate::fs::is_symlink_or_junction;

/// 資料を置くフォルダー（プロジェクトからの相対パス）。
pub const REFERENCES_DIR: &str = "docs/references";
/// 1 回に添えられる資料の数。
pub const MAX_REFERENCE_FILES: usize = 20;
/// 資料 1 つの大きさの上限（50 MB）。
pub const MAX_REFERENCE_BYTES: u64 = 50 * 1024 * 1024;
/// 資料があるとき Phase 0 の最初の指示の最後に足す文（015 §3.3）。ファイル名は入れない。
pub const PHASE0_REFERENCES_HINT: &str =
    " The user put reference files in docs/references/. Read them before asking questions.";

/// `paths` のファイルを `root/docs/references/` にコピーし、プロジェクトからの相対パスを返す。
///
/// どれか 1 つでも断るものがあれば何もコピーしない。同じ名前のファイルは上書きせず
/// `名前 (2).拡張子` にする。途中で失敗したら、この呼び出しでコピーしたファイルを消す。
pub fn add_references(root: &str, paths: &[String]) -> Result<Vec<String>, UiError> {
    if paths.is_empty() {
        return Ok(Vec::new());
    }
    if paths.len() > MAX_REFERENCE_FILES {
        return Err(UiError::new(
            ErrorCode::PathInvalid,
            format!(
                "資料は {MAX_REFERENCE_FILES} 個までです（{} 個選ばれています）",
                paths.len()
            ),
        ));
    }
    let mut sources = Vec::with_capacity(paths.len());
    for path in paths {
        let source = Path::new(path);
        let name = source
            .file_name()
            .and_then(|name| name.to_str())
            .filter(|_| source.is_absolute())
            .ok_or_else(|| {
                UiError::new(
                    ErrorCode::PathInvalid,
                    format!("ファイルではありません: {path}"),
                )
            })?;
        let meta = fs::metadata(source)
            .ok()
            .filter(fs::Metadata::is_file)
            .ok_or_else(|| {
                UiError::new(
                    ErrorCode::PathInvalid,
                    format!("ファイルではありません: {path}"),
                )
            })?;
        if meta.len() > MAX_REFERENCE_BYTES {
            return Err(UiError::new(
                ErrorCode::PathInvalid,
                format!("50 MB を超える資料は添えられません: {name}"),
            ));
        }
        sources.push((source.to_path_buf(), name.to_string()));
    }

    let dir = references_dir(root)?;
    let mut taken: HashSet<String> = HashSet::new();
    let mut created: Vec<PathBuf> = Vec::new();
    let mut relative = Vec::with_capacity(sources.len());
    for (source, name) in &sources {
        match copy_unique(source, &dir, name, &mut taken) {
            Ok((dest, file_name)) => {
                created.push(dest);
                relative.push(format!("{REFERENCES_DIR}/{file_name}"));
            }
            Err(err) => {
                for path in &created {
                    let _ = fs::remove_file(path);
                }
                return Err(UiError::new(
                    ErrorCode::StorageFailed,
                    format!("資料をコピーできませんでした（{name}）: {err}"),
                ));
            }
        }
    }
    Ok(relative)
}

/// `root/docs/references/` にファイルが 1 つ以上あるか。
pub fn has_references(root: &str) -> bool {
    let dir = Path::new(root).join("docs").join("references");
    if is_symlink_or_junction(&Path::new(root).join("docs")) || is_symlink_or_junction(&dir) {
        return false;
    }
    fs::read_dir(&dir).is_ok_and(|entries| {
        entries
            .flatten()
            .any(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
    })
}

/// `docs/references/` を作って返す。リンクやジャンクションでプロジェクトの外を指すものは断る。
fn references_dir(root: &str) -> Result<PathBuf, UiError> {
    let outside = || {
        UiError::new(
            ErrorCode::PathOutsideRoot,
            format!("{REFERENCES_DIR} がプロジェクトの外を指しています"),
        )
    };
    let docs = Path::new(root).join("docs");
    let dir = docs.join("references");
    if is_symlink_or_junction(&docs) || is_symlink_or_junction(&dir) {
        return Err(outside());
    }
    fs::create_dir_all(&dir).map_err(|err| {
        UiError::new(
            ErrorCode::StorageFailed,
            format!("{REFERENCES_DIR} を作れませんでした: {err}"),
        )
    })?;
    let canonical = dunce::canonicalize(&dir).map_err(|_| outside())?;
    match canonical.to_str() {
        Some(path) if is_within_root(root, path) => Ok(canonical),
        _ => Err(outside()),
    }
}

/// 使われていない名前でコピーする（上書きしない）。
fn copy_unique(
    source: &Path,
    dir: &Path,
    name: &str,
    taken: &mut HashSet<String>,
) -> io::Result<(PathBuf, String)> {
    let (stem, ext) = match name.rfind('.') {
        Some(index) if index > 0 => (&name[..index], &name[index..]),
        _ => (name, ""),
    };
    for number in 1..=1_000 {
        let candidate = if number == 1 {
            name.to_string()
        } else {
            format!("{stem} ({number}){ext}")
        };
        if !taken.insert(candidate.to_lowercase()) {
            continue;
        }
        let dest = dir.join(&candidate);
        let mut output = match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&dest)
        {
            Ok(file) => file,
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(err),
        };
        let copied = fs::File::open(source).and_then(|mut input| io::copy(&mut input, &mut output));
        drop(output);
        if let Err(err) = copied {
            let _ = fs::remove_file(&dest);
            return Err(err);
        }
        return Ok((dest, candidate));
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "同じ名前のファイルが多すぎます",
    ))
}
