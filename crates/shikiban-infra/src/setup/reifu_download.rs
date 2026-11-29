use std::fs::{self, OpenOptions};
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};
use shikiban_core::error::{ErrorCode, UiError};
use shikiban_core::path_policy::is_local_absolute_path;
use shikiban_core::setup::{
    classify_reifu_zip_entry, find_checksum_for_asset, resolve_redirect_url,
    select_reifu_release_assets, validate_reifu_download_url, ReifuArch, ZipEntryAction,
    REIFU_LATEST_RELEASE_URL, REIFU_MAX_UNPACKED_BYTES,
};
use zip::ZipArchive;

use crate::setup::registry::{append_dir_to_user_path, PathRegistry, SetupEnv};

const MAX_REDIRECTS: usize = 10;
const MAX_METADATA_BYTES: usize = 2 * 1024 * 1024;
const USER_AGENT: &str = concat!("shikiban/", env!("CARGO_PKG_VERSION"));

static TEMP_FILE_SEQ: AtomicU64 = AtomicU64::new(0);

/// 単一 HTTP リクエストのレスポンス（リダイレクトは自動追従しない）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    pub status: u16,
    pub location: Option<String>,
    pub body: Vec<u8>,
}

/// HTTPS 取得を抽象化する trait（テストで差し替え、本物の GitHub には繋がない）。
pub trait HttpClient: Send + Sync {
    /// 単一の GET リクエストを実行する。リダイレクトは自動追従せず、3xx と `Location` をそのまま返す。
    fn get(&self, url: &str, timeout: Duration, max_bytes: usize) -> Result<HttpResponse, UiError>;
}

/// `ureq`（rustls 使用・OpenSSL 非依存）による実 HTTPS クライアント。
#[derive(Debug, Default, Clone, Copy)]
pub struct UreqHttpClient;

impl HttpClient for UreqHttpClient {
    fn get(&self, url: &str, timeout: Duration, max_bytes: usize) -> Result<HttpResponse, UiError> {
        let config = ureq::Agent::config_builder()
            .max_redirects(0)
            .http_status_as_error(false)
            .timeout_global(Some(timeout))
            .build();
        let agent = ureq::Agent::new_with_config(config);

        let response = agent
            .get(url)
            .header("User-Agent", USER_AGENT)
            .call()
            .map_err(|err| match err {
                ureq::Error::Timeout(_) => UiError::new(
                    ErrorCode::Timeout,
                    format!("ダウンロードがタイムアウトしました: {url}"),
                ),
                other => UiError::new(
                    ErrorCode::SetupFailed,
                    format!("通信に失敗しました（{url}）: {other}"),
                ),
            })?;

        let status = response.status().as_u16();
        let location = response
            .headers()
            .get("location")
            .and_then(|v| v.to_str().ok())
            .map(ToOwned::to_owned);

        let mut reader = response
            .into_body()
            .into_reader()
            .take((max_bytes as u64).saturating_add(1));
        let mut body = Vec::new();
        reader.read_to_end(&mut body).map_err(|err| {
            if err.kind() == std::io::ErrorKind::TimedOut {
                UiError::new(
                    ErrorCode::Timeout,
                    format!("ダウンロードがタイムアウトしました: {url}"),
                )
            } else {
                UiError::new(
                    ErrorCode::SetupFailed,
                    format!("レスポンスの読み取りに失敗しました（{url}）: {err}"),
                )
            }
        })?;

        if body.len() > max_bytes {
            return Err(UiError::new(
                ErrorCode::SetupFailed,
                format!("ダウンロードサイズが上限（{max_bytes} バイト）を超えました"),
            ));
        }

        Ok(HttpResponse {
            status,
            location,
            body,
        })
    }
}

/// 許可ホストのみを辿りながら HTTPS GET を実行する（全体の上限時間と中止を検査）。
pub fn download_bytes_with_redirects(
    client: &dyn HttpClient,
    initial_url: &str,
    deadline: Instant,
    max_bytes: usize,
    cancel: &AtomicBool,
) -> Result<Vec<u8>, UiError> {
    validate_reifu_download_url(initial_url)?;
    let mut current_url = initial_url.to_string();

    for _ in 0..=MAX_REDIRECTS {
        check_cancelled(cancel)?;
        let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
            return Err(UiError::new(
                ErrorCode::Timeout,
                "reifu のダウンロードが上限時間を超えました",
            ));
        };
        if remaining.is_zero() {
            return Err(UiError::new(
                ErrorCode::Timeout,
                "reifu のダウンロードが上限時間を超えました",
            ));
        }

        let response = client.get(&current_url, remaining, max_bytes)?;
        check_cancelled(cancel)?;

        if matches!(response.status, 301 | 302 | 303 | 307 | 308) {
            let location = response.location.as_deref().ok_or_else(|| {
                UiError::new(
                    ErrorCode::SetupFailed,
                    format!("リダイレクト先に Location ヘッダーがありません: {current_url}"),
                )
            })?;
            current_url = resolve_redirect_url(&current_url, location)?;
            continue;
        }

        if response.status == 200 {
            return Ok(response.body);
        }

        return Err(UiError::new(
            ErrorCode::SetupFailed,
            format!(
                "ダウンロードに失敗しました（HTTP {}）: {current_url}",
                response.status
            ),
        ));
    }

    Err(UiError::new(
        ErrorCode::SetupFailed,
        "リダイレクト回数が上限を超えました",
    ))
}

/// バイト列の SHA-256 ハッシュを小文字 64 桁の 16 進文字列で返す。
pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(digest.len() * 2);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{b:02x}");
    }
    hex
}

/// zip バイト列を全項目検査し、`reifu.exe` のバイト列だけを取り出す（005 §3.6）。
/// `..`・絶対パス・ドライブ指定を含む項目があれば即座に失敗し、上限サイズ超えも拒否する。
pub fn extract_reifu_exe_from_zip(zip_bytes: &[u8], max_bytes: u64) -> Result<Vec<u8>, UiError> {
    let cursor = Cursor::new(zip_bytes);
    let mut archive = ZipArchive::new(cursor).map_err(|err| {
        UiError::new(
            ErrorCode::SetupFailed,
            format!("reifu の zip アーカイブを開けませんでした: {err}"),
        )
    })?;

    let mut extracted: Option<Vec<u8>> = None;

    for index in 0..archive.len() {
        let entry = archive.by_index(index).map_err(|err| {
            UiError::new(
                ErrorCode::SetupFailed,
                format!("zip の項目を読み取れませんでした: {err}"),
            )
        })?;

        let entry_name = entry.name().map_err(|err| {
            UiError::new(
                ErrorCode::SetupFailed,
                format!("zip の項目名を読み取れませんでした: {err}"),
            )
        })?;
        let action = classify_reifu_zip_entry(&entry_name)?;
        if entry.is_symlink() {
            return Err(UiError::new(
                ErrorCode::SetupFailed,
                format!("zip にシンボリックリンクが含まれています: {entry_name}"),
            ));
        }
        if entry.is_dir() || action != ZipEntryAction::ExtractReifuExe {
            continue;
        }

        if extracted.is_some() {
            return Err(UiError::new(
                ErrorCode::SetupFailed,
                "zip の中に複数の reifu.exe が含まれています",
            ));
        }

        if entry.size() > max_bytes {
            return Err(UiError::new(
                ErrorCode::SetupFailed,
                format!("reifu.exe の展開サイズが上限（{max_bytes} バイト）を超えています"),
            ));
        }

        let mut buf = Vec::new();
        entry
            .take(max_bytes.saturating_add(1))
            .read_to_end(&mut buf)
            .map_err(|err| {
                UiError::new(
                    ErrorCode::SetupFailed,
                    format!("reifu.exe の展開に失敗しました: {err}"),
                )
            })?;

        if (buf.len() as u64) > max_bytes {
            return Err(UiError::new(
                ErrorCode::SetupFailed,
                format!("reifu.exe の展開サイズが上限（{max_bytes} バイト）を超えています"),
            ));
        }

        extracted = Some(buf);
    }

    extracted.ok_or_else(|| {
        UiError::new(
            ErrorCode::SetupFailed,
            "zip の中に reifu.exe が見つかりませんでした",
        )
    })
}

/// GitHub Releases から reifu を取得・検証・展開し、`%LOCALAPPDATA%\Programs\reifu\reifu.exe` に配置して
/// ユーザーの `PATH` へ追加する（005 §3.6）。
pub fn install_reifu_from_release(
    client: &dyn HttpClient,
    registry: &dyn PathRegistry,
    env: &dyn SetupEnv,
    arch: ReifuArch,
    timeout: Duration,
    cancel: &AtomicBool,
    on_log: &mut dyn FnMut(&str),
) -> Result<String, UiError> {
    let local_app_data = env
        .get_var("LOCALAPPDATA")
        .filter(|v| is_local_absolute_path(v))
        .ok_or_else(|| {
            UiError::new(
                ErrorCode::SetupFailed,
                "環境変数 LOCALAPPDATA が取得できませんでした",
            )
        })?;

    let (exe_bytes, _) = download_verified_reifu(client, arch, timeout, cancel, on_log)?;
    let install_dir = PathBuf::from(&local_app_data)
        .join("Programs")
        .join("reifu");
    let dest_exe = install_dir.join("reifu.exe");
    atomic_write_bytes(&dest_exe, &exe_bytes)?;
    let install_dir_str = install_dir.to_string_lossy().into_owned();
    if append_dir_to_user_path(registry, env, &install_dir_str)? {
        on_log(&format!(
            "ユーザーの PATH に {install_dir_str} を追加しました"
        ));
    }
    on_log(&format!(
        "reifu.exe を {} に配置しました",
        dest_exe.display()
    ));
    Ok(dest_exe.to_string_lossy().into_owned())
}

pub(super) fn replace_reifu_from_release(
    client: &dyn HttpClient,
    arch: ReifuArch,
    timeout: Duration,
    dest: &Path,
) -> Result<(), UiError> {
    let cancel = AtomicBool::new(false);
    let (exe_bytes, tag) = download_verified_reifu(client, arch, timeout, &cancel, &mut |_| {})?;
    let comparison = tag
        .as_deref()
        .and_then(shikiban_core::setup::compare_reifu_to_minimum);
    if !matches!(
        comparison,
        Some(std::cmp::Ordering::Equal | std::cmp::Ordering::Greater)
    ) {
        return Err(UiError::new(
            ErrorCode::SetupFailed,
            format!(
                "reifu v{} 以上の配布物を確認できませんでした",
                shikiban_core::setup::MIN_REIFU_VERSION
            ),
        ));
    }
    atomic_write_bytes(dest, &exe_bytes)
}

fn download_verified_reifu(
    client: &dyn HttpClient,
    arch: ReifuArch,
    timeout: Duration,
    cancel: &AtomicBool,
    on_log: &mut dyn FnMut(&str),
) -> Result<(Vec<u8>, Option<String>), UiError> {
    let deadline = Instant::now() + timeout;

    on_log("reifu の最新リリース情報を取得しています...");
    let release_bytes = download_bytes_with_redirects(
        client,
        REIFU_LATEST_RELEASE_URL,
        deadline,
        MAX_METADATA_BYTES,
        cancel,
    )?;
    let release_json = String::from_utf8(release_bytes).map_err(|_| {
        UiError::new(
            ErrorCode::SetupFailed,
            "reifu のリリース情報が UTF-8 ではありませんでした",
        )
    })?;

    let assets = select_reifu_release_assets(&release_json, arch)?;

    on_log("checksums.txt を取得しています...");
    let checksums_bytes = download_bytes_with_redirects(
        client,
        &assets.checksums_url,
        deadline,
        MAX_METADATA_BYTES,
        cancel,
    )?;
    let checksums_txt = String::from_utf8(checksums_bytes).map_err(|_| {
        UiError::new(
            ErrorCode::SetupFailed,
            "checksums.txt が UTF-8 ではありませんでした",
        )
    })?;

    let expected_sha256 = find_checksum_for_asset(&checksums_txt, &assets.zip_name)?;

    on_log(&format!("{} をダウンロードしています...", assets.zip_name));
    let zip_bytes = download_bytes_with_redirects(
        client,
        &assets.zip_url,
        deadline,
        REIFU_MAX_UNPACKED_BYTES as usize,
        cancel,
    )?;

    on_log("SHA-256 チェックサムを検証しています...");
    let actual_sha256 = sha256_hex(&zip_bytes);
    if actual_sha256 != expected_sha256 {
        return Err(UiError::new(
            ErrorCode::SetupFailed,
            format!(
                "SHA-256 チェックサムが一致しません（期待: {expected_sha256}、実際: {actual_sha256}）"
            ),
        ));
    }

    on_log("zip から reifu.exe を展開しています...");
    let exe_bytes = extract_reifu_exe_from_zip(&zip_bytes, REIFU_MAX_UNPACKED_BYTES)?;
    check_cancelled(cancel)?;

    Ok((exe_bytes, assets.tag_name))
}

fn check_cancelled(cancel: &AtomicBool) -> Result<(), UiError> {
    if cancel.load(Ordering::Acquire) {
        return Err(UiError::new(
            ErrorCode::Cancelled,
            "reifu の取得を中止しました",
        ));
    }
    Ok(())
}

fn atomic_write_bytes(dest: &Path, data: &[u8]) -> Result<(), UiError> {
    let parent = dest.parent().ok_or_else(|| {
        UiError::new(
            ErrorCode::SetupFailed,
            "配置先ディレクトリを特定できませんでした",
        )
    })?;
    fs::create_dir_all(parent).map_err(|err| {
        UiError::new(
            ErrorCode::SetupFailed,
            format!("配置先ディレクトリの作成に失敗しました: {err}"),
        )
    })?;

    let file_name = dest.file_name().and_then(|s| s.to_str()).unwrap_or("file");
    let pid = std::process::id();

    let mut attempt = 0u32;
    let (tmp_path, mut file) = loop {
        let seq = TEMP_FILE_SEQ.fetch_add(1, Ordering::Relaxed);
        let candidate = parent.join(format!(".{file_name}.{pid}.{seq}.tmp"));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(file) => break (candidate, file),
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists && attempt < 16 => {
                attempt += 1;
            }
            Err(err) => {
                return Err(UiError::new(
                    ErrorCode::SetupFailed,
                    format!("一時ファイルの作成に失敗しました: {err}"),
                ));
            }
        }
    };

    let write_res = (|| -> std::io::Result<()> {
        file.write_all(data)?;
        file.sync_all()?;
        Ok(())
    })();
    drop(file);

    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(UiError::new(
            ErrorCode::SetupFailed,
            format!("一時ファイルへの書き込みに失敗しました: {err}"),
        ));
    }

    if let Err(err) = fs::rename(&tmp_path, dest) {
        let _ = fs::remove_file(&tmp_path);
        return Err(UiError::new(
            ErrorCode::SetupFailed,
            format!("reifu.exe の置き換えに失敗しました: {err}"),
        ));
    }

    Ok(())
}
