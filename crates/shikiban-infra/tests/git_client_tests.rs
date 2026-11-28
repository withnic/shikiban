use std::fs;
use std::process::Command;
use std::sync::Arc;

use shikiban_core::error::ErrorCode;
use shikiban_infra::exec::{ActiveOp, ProjectBusyTracker};
use shikiban_infra::git_client::{resolve_git, resolve_git_with_env, GitClient};
use tempfile::tempdir;

fn test_git_client() -> (String, GitClient) {
    let git_exe = resolve_git("").unwrap_or_else(|err| {
        panic!(
            "git_client 結合テストには本物の git.exe が必要ですが見つかりません: {}",
            err.message
        )
    });

    let client = GitClient::new().with_extra_env(vec![
        ("GIT_AUTHOR_NAME".to_string(), "Shikiban Test".to_string()),
        (
            "GIT_AUTHOR_EMAIL".to_string(),
            "shikiban-test@example.invalid".to_string(),
        ),
        (
            "GIT_COMMITTER_NAME".to_string(),
            "Shikiban Test".to_string(),
        ),
        (
            "GIT_COMMITTER_EMAIL".to_string(),
            "shikiban-test@example.invalid".to_string(),
        ),
        // グローバル・システム設定のフックや GPG 署名に影響されないように隔離する
        ("GIT_CONFIG_NOSYSTEM".to_string(), "1".to_string()),
        ("GIT_CONFIG_GLOBAL".to_string(), "NUL".to_string()),
    ]);
    (git_exe, client)
}

#[test]
fn git_init_status_add_commit_and_rev_parse_end_to_end() {
    let (git_exe, client) = test_git_client();
    let tmp = tempdir().expect("tempdir");
    let repo_dir = dunce::canonicalize(tmp.path())
        .expect("canonicalize tempdir")
        .to_string_lossy()
        .into_owned();

    // git init
    client.init(&git_exe, &repo_dir).expect("git init");
    assert!(
        !client
            .has_head_commit(&git_exe, &repo_dir)
            .expect("rev-parse before first commit"),
        "initial repo has no HEAD commit yet"
    );

    // スペース・日本語を含むファイルを作成
    let docs_dir = tmp.path().join("docs");
    fs::create_dir_all(&docs_dir).unwrap();
    fs::write(docs_dir.join("設計 メモ.md"), "# 設計\n").unwrap();
    fs::write(tmp.path().join("README.md"), "hello\n").unwrap();

    // git status --porcelain=v1 -z
    let entries = client
        .status_porcelain(&git_exe, &repo_dir)
        .expect("status porcelain");
    assert_eq!(entries.len(), 2);
    assert!(entries
        .iter()
        .any(|e| e.status == "??" && e.path == "README.md"));
    assert!(entries
        .iter()
        .any(|e| e.status == "??" && e.path == "docs/設計 メモ.md"));

    // git add -A -> git commit -> rev-parse --verify HEAD
    client.add_all(&git_exe, &repo_dir).expect("git add -A");
    client
        .commit(&git_exe, &repo_dir, "docs: add design and phases")
        .expect("git commit");

    assert!(client
        .has_head_commit(&git_exe, &repo_dir)
        .expect("rev-parse after first commit"));
    assert!(client
        .status_porcelain(&git_exe, &repo_dir)
        .expect("clean status")
        .is_empty());

    // 改名（rename）が porcelain -z で正しく path（新）と orig_path（旧）に解析されること
    fs::rename(docs_dir.join("設計 メモ.md"), docs_dir.join("新 設計書.md")).unwrap();
    client.add_all(&git_exe, &repo_dir).expect("stage rename");
    let renamed = client
        .status_porcelain(&git_exe, &repo_dir)
        .expect("status after rename");
    assert_eq!(renamed.len(), 1);
    assert_eq!(renamed[0].status, "R ");
    assert_eq!(renamed[0].path, "docs/新 設計書.md");
    assert_eq!(renamed[0].orig_path.as_deref(), Some("docs/設計 メモ.md"));
}

/// セキュリティテスト: コミットメッセージに `"`・`&`・`|`・改行を含めてもシェルを通らず
/// 1 つの引数として `git.exe` に渡されることを `git log` で確かめる。
#[test]
fn security_commit_message_with_quotes_ampersand_and_newlines_bypasses_shell() {
    let (git_exe, client) = test_git_client();
    let tmp = tempdir().expect("tempdir");
    let repo_dir = dunce::canonicalize(tmp.path())
        .expect("canonicalize tempdir")
        .to_string_lossy()
        .into_owned();

    client.init(&git_exe, &repo_dir).expect("git init");
    fs::write(tmp.path().join("file.txt"), "content\n").unwrap();
    client.add_all(&git_exe, &repo_dir).expect("git add -A");

    let pwned_marker = tmp.path().join("pwned.txt");
    let tricky_message = format!(
        "docs: \"quoted\" & echo pwned > {}\n\nline 2 | %PATH% ^ !var!",
        pwned_marker.display()
    );

    client
        .commit(&git_exe, &repo_dir, &tricky_message)
        .expect("commit with special chars");

    // シェル実行が起きていないこと
    assert!(
        !pwned_marker.exists(),
        "commit message must never be interpreted by a shell"
    );

    // git log で実際のコミットメッセージが完全一致することを検証
    let log_out = Command::new(&git_exe)
        .args(["log", "-1", "--format=%B"])
        .current_dir(&repo_dir)
        .output()
        .expect("run git log");
    assert!(log_out.status.success());
    let logged = String::from_utf8_lossy(&log_out.stdout);
    assert_eq!(logged.trim_end_matches(['\r', '\n']), tricky_message);
}

#[test]
fn reports_git_not_found_when_missing() {
    let err = resolve_git_with_env("", Some(""), Some(".EXE"))
        .expect_err("empty PATH must fail with git_not_found");
    assert_eq!(err.code, ErrorCode::GitNotFound);

    let err_missing = resolve_git_with_env(r"C:\definitely_missing_dir_xyz\git.exe", None, None)
        .expect_err("missing configured git_path must fail with git_not_found");
    assert_eq!(err_missing.code, ErrorCode::GitNotFound);

    let client = GitClient::new();
    let err_client = client
        .init(
            r"C:\definitely_missing_dir_xyz\git.exe",
            r"C:\Users\me\projects\demo",
        )
        .expect_err("client init with missing git must fail");
    assert_eq!(err_client.code, ErrorCode::GitNotFound);
}

#[test]
fn has_head_commit_distinguishes_unborn_repo_from_non_repo_under_non_english_locale() {
    let git_exe = resolve_git("").expect("git.exe required");
    let client = GitClient::new().with_extra_env(vec![
        ("LANG".to_string(), "ja_JP.UTF-8".to_string()),
        ("GIT_CONFIG_NOSYSTEM".to_string(), "1".to_string()),
        ("GIT_CONFIG_GLOBAL".to_string(), "NUL".to_string()),
    ]);

    let tmp = tempdir().expect("tempdir");
    let dir = dunce::canonicalize(tmp.path())
        .unwrap()
        .to_string_lossy()
        .into_owned();

    // Git リポジトリでないディレクトリでは Err(GitFailed)
    let err = client
        .has_head_commit(&git_exe, &dir)
        .expect_err("non-git directory must fail");
    assert_eq!(err.code, ErrorCode::GitFailed);

    // git init 直後の空リポジトリでは Ok(false)
    client.init(&git_exe, &dir).expect("git init");
    assert!(
        !client
            .has_head_commit(&git_exe, &dir)
            .expect("unborn repo should return false"),
        "freshly initialized repo must report false"
    );
}

#[test]
fn security_git_rejects_cmd_unc_and_flag_like_commit_message_stays_literal() {
    let tmp = tempdir().expect("tempdir");
    let fake_cmd = tmp.path().join("git.cmd");
    fs::write(&fake_cmd, "@echo off\r\n").unwrap();

    // .cmd や UNC パスは git_not_found として拒否される
    assert_eq!(
        resolve_git_with_env(fake_cmd.to_str().unwrap(), None, None)
            .unwrap_err()
            .code,
        ErrorCode::GitNotFound
    );
    assert_eq!(
        resolve_git_with_env(r"\\server\share\git.exe", None, None)
            .unwrap_err()
            .code,
        ErrorCode::GitNotFound
    );

    // ハイフン始まりのメッセージ（`--amend` 等）もオプション扱いされずコミットメッセージになる
    let (git_exe, client) = test_git_client();
    let repo_dir = dunce::canonicalize(tmp.path())
        .unwrap()
        .to_string_lossy()
        .into_owned();
    client.init(&git_exe, &repo_dir).expect("git init");
    fs::write(tmp.path().join("a.txt"), "1\n").unwrap();
    client.add_all(&git_exe, &repo_dir).expect("add 1");
    client
        .commit(&git_exe, &repo_dir, "first")
        .expect("commit 1");

    fs::write(tmp.path().join("b.txt"), "2\n").unwrap();
    client.add_all(&git_exe, &repo_dir).expect("add 2");
    client
        .commit(&git_exe, &repo_dir, "--amend")
        .expect("commit with flag-like message");

    let count_out = Command::new(&git_exe)
        .args(["rev-list", "--count", "HEAD"])
        .current_dir(&repo_dir)
        .output()
        .expect("rev-list");
    assert_eq!(String::from_utf8_lossy(&count_out.stdout).trim(), "2");

    let msg_out = Command::new(&git_exe)
        .args(["log", "-1", "--format=%s"])
        .current_dir(&repo_dir)
        .output()
        .expect("git log");
    assert_eq!(String::from_utf8_lossy(&msg_out.stdout).trim(), "--amend");
}

#[test]
fn git_write_respects_shared_project_busy_tracker() {
    let tracker = Arc::new(ProjectBusyTracker::new());
    let client = GitClient::with_busy_tracker(Arc::clone(&tracker));
    let project_dir = r"C:\Users\me\projects\busy_git";

    let _lease = tracker
        .try_acquire(project_dir, ActiveOp::Run)
        .expect("acquire run lease");

    let err = client
        .add_all(r"C:\Tools\git.exe", project_dir)
        .expect_err("git write while project busy must fail");
    assert_eq!(err.code, ErrorCode::Busy);
}
