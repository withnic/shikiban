//! 作ったアプリのアイコン（仕様 017）。`build/icon.png` を読み、確かめてから差し替える。

use std::fs;
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};

use serde::Serialize;
use shikiban_core::error::{ErrorCode, UiError};
use shikiban_core::path_policy::is_within_root;

use crate::fs::is_symlink_or_junction;

/// アイコンの置き場所（プロジェクトからの相対パス。reifu 020）。
pub const ICON_PATH: &str = "build/icon.png";
pub const MAX_ICON_BYTES: u64 = 10 * 1024 * 1024;
pub const MIN_ICON_SIDE: u32 = 256;
pub const MAX_ICON_SIDE: u32 = 4096;

const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n'];

/// 表示用のアイコン。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AppIcon {
    pub data_url: String,
    pub width: u32,
    pub height: u32,
}

/// `project_icon` の結果。`icon` がなく `problem` もなければ、まだアイコンがない。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProjectIcon {
    pub icon: Option<AppIcon>,
    pub problem: Option<String>,
}

/// `root/build/icon.png` を読む（017 §3.1）。
pub fn read_project_icon(root: &str) -> ProjectIcon {
    let path = Path::new(root).join("build").join("icon.png");
    if is_symlink_or_junction(&Path::new(root).join("build")) || is_symlink_or_junction(&path) {
        return ProjectIcon {
            icon: None,
            problem: Some(format!("{ICON_PATH} がプロジェクトの外を指しています")),
        };
    }
    if !path.exists() {
        return ProjectIcon {
            icon: None,
            problem: None,
        };
    }
    let result = fs::metadata(&path)
        .map_err(|err| err.to_string())
        .and_then(|meta| {
            if meta.len() > MAX_ICON_BYTES {
                Err("10 MB を超えています".to_string())
            } else {
                fs::read(&path).map_err(|err| err.to_string())
            }
        })
        .and_then(|bytes| check_icon(&bytes).map(|size| (bytes, size)));
    match result {
        Ok((bytes, (width, height))) => ProjectIcon {
            icon: Some(app_icon(&bytes, width, height)),
            problem: None,
        },
        Err(reason) => ProjectIcon {
            icon: None,
            problem: Some(format!("{ICON_PATH} を使えません: {reason}")),
        },
    }
}

/// `source` を確かめ、通れば `root/build/icon.png` に置き換える（017 §3.2）。
pub fn replace_project_icon(root: &str, source: &str) -> Result<AppIcon, UiError> {
    let invalid = |message: String| UiError::new(ErrorCode::PathInvalid, message);
    let meta = fs::metadata(source)
        .ok()
        .filter(fs::Metadata::is_file)
        .ok_or_else(|| invalid(format!("ファイルではありません: {source}")))?;
    if meta.len() > MAX_ICON_BYTES {
        return Err(invalid("10 MB 以下の画像を選んでください".to_string()));
    }
    let bytes = fs::read(source).map_err(|err| invalid(format!("画像を読めません: {err}")))?;
    let (width, height) = check_icon(&bytes).map_err(invalid)?;

    let dir = build_dir(root)?;
    let storage = |err: std::io::Error| {
        UiError::new(
            ErrorCode::StorageFailed,
            format!("アイコンを書けませんでした: {err}"),
        )
    };
    let temp = tempfile::Builder::new()
        .prefix(".icon.")
        .suffix(".png.tmp")
        .tempfile_in(&dir)
        .map_err(storage)?;
    temp.as_file().write_all(&bytes).map_err(storage)?;
    temp.as_file().sync_all().map_err(storage)?;
    temp.persist(dir.join("icon.png"))
        .map_err(|err| storage(err.error))?;
    Ok(app_icon(&bytes, width, height))
}

/// PNG で、最後まで読め、正方形で、256〜4096 の大きさかを確かめる。理由は利用者向けの文。
pub fn check_icon(bytes: &[u8]) -> Result<(u32, u32), String> {
    const NOT_PNG: &str = "PNG の画像を選んでください";
    if bytes.len() > MAX_ICON_BYTES as usize {
        return Err("10 MB 以下の画像を選んでください".to_string());
    }
    if bytes.len() < 24 || bytes[..8] != PNG_SIGNATURE || &bytes[12..16] != b"IHDR" {
        return Err(NOT_PNG.to_string());
    }
    // Check the size from IHDR before decoding, so a huge image is never decoded.
    let width = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let height = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    if width != height {
        return Err(format!(
            "正方形の画像を選んでください（今は {width}×{height}）"
        ));
    }
    if !(MIN_ICON_SIDE..=MAX_ICON_SIDE).contains(&width) {
        return Err(format!(
            "{MIN_ICON_SIDE}×{MIN_ICON_SIDE} から {MAX_ICON_SIDE}×{MAX_ICON_SIDE} の画像を選んでください（今は {width}×{height}）"
        ));
    }
    let mut reader = png::Decoder::new(Cursor::new(bytes))
        .read_info()
        .map_err(|_| NOT_PNG.to_string())?;
    loop {
        match reader.next_row() {
            Ok(Some(_)) => {}
            Ok(None) => break,
            Err(_) => return Err(NOT_PNG.to_string()),
        }
    }
    reader.finish().map_err(|_| NOT_PNG.to_string())?;
    Ok((width, height))
}

/// `build/` を作って返す。リンクやジャンクションでプロジェクトの外を指すものは断る。
fn build_dir(root: &str) -> Result<PathBuf, UiError> {
    let outside = || {
        UiError::new(
            ErrorCode::PathOutsideRoot,
            "build がプロジェクトの外を指しています",
        )
    };
    let dir = Path::new(root).join("build");
    if is_symlink_or_junction(&dir) || is_symlink_or_junction(&dir.join("icon.png")) {
        return Err(outside());
    }
    fs::create_dir_all(&dir).map_err(|err| {
        UiError::new(
            ErrorCode::StorageFailed,
            format!("build を作れませんでした: {err}"),
        )
    })?;
    let canonical = dunce::canonicalize(&dir).map_err(|_| outside())?;
    match canonical.to_str() {
        Some(path) if is_within_root(root, path) => Ok(canonical),
        _ => Err(outside()),
    }
}

fn app_icon(bytes: &[u8], width: u32, height: u32) -> AppIcon {
    AppIcon {
        data_url: format!("data:image/png;base64,{}", base64(bytes)),
        width,
        height,
    }
}

fn base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for (i, shift) in [18, 12, 6, 0].into_iter().enumerate() {
            if i <= chunk.len() {
                out.push(char::from(TABLE[((n >> shift) & 63) as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::base64;

    #[test]
    fn base64_matches_the_standard_alphabet_and_padding() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
        assert_eq!(base64(&[0xfb, 0xff]), "+/8=");
    }
}
