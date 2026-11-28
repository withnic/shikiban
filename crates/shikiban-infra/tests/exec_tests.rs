use std::fs;

use shikiban_core::error::ErrorCode;
use shikiban_infra::exec::{resolve_executable_with_env, stderr_tail, STDERR_TAIL_LINES};
use shikiban_infra::launch::OsLauncher;
use tempfile::tempdir;

#[test]
fn resolve_executable_finds_exe_and_cmd_in_custom_path_without_mutating_env() {
    let dir1 = tempdir().expect("dir1");
    let dir2 = tempdir().expect("dir2");

    let fake_exe = dir1.path().join("mytool.exe");
    fs::write(&fake_exe, b"MZ").unwrap();

    let fake_cmd = dir2.path().join("myscript.cmd");
    fs::write(&fake_cmd, "@echo off\r\n").unwrap();
    // npm / VS Code のように拡張子なしの同名シェルスクリプトが同居しても PATHEXT で .cmd を優先する
    fs::write(dir2.path().join("myscript"), "#!/bin/sh\n").unwrap();

    let fake_wt = dir2.path().join("wt.exe");
    fs::write(&fake_wt, b"MZ").unwrap();

    let path_env = format!("{};{}", dir1.path().display(), dir2.path().display());
    let pathext = ".EXE;.CMD;.BAT";

    let resolved_exe = resolve_executable_with_env("mytool", Some(&path_env), Some(pathext))
        .expect("resolve .exe from PATH");
    assert_eq!(
        resolved_exe.to_lowercase(),
        dunce::canonicalize(&fake_exe)
            .unwrap()
            .to_string_lossy()
            .to_lowercase()
    );

    let resolved_cmd = resolve_executable_with_env("myscript", Some(&path_env), Some(pathext))
        .expect("resolve .cmd from PATH");
    assert_eq!(
        resolved_cmd.to_lowercase(),
        dunce::canonicalize(&fake_cmd)
            .unwrap()
            .to_string_lossy()
            .to_lowercase()
    );

    // 絶対パス指定（拡張子あり / なし）
    let abs_exe = resolve_executable_with_env(fake_exe.to_str().unwrap(), None, Some(pathext))
        .expect("resolve absolute .exe");
    assert_eq!(abs_exe, resolved_exe);

    let without_ext = dir2.path().join("myscript");
    let abs_no_ext =
        resolve_executable_with_env(without_ext.to_str().unwrap(), None, Some(pathext))
            .expect("resolve absolute path via PATHEXT");
    assert_eq!(abs_no_ext, resolved_cmd);

    // wt.exe の有無判定
    assert!(OsLauncher::is_wt_available_with_env(
        Some(&path_env),
        Some(pathext)
    ));
    assert!(!OsLauncher::is_wt_available_with_env(
        Some(dir1.path().to_str().unwrap()),
        Some(pathext)
    ));
}

#[test]
fn resolve_executable_returns_command_not_found_with_program_name() {
    let empty_dir = tempdir().expect("empty dir");
    let err = resolve_executable_with_env(
        "nonexistent_agent_xyz",
        Some(empty_dir.path().to_str().unwrap()),
        Some(".EXE;.CMD"),
    )
    .expect_err("missing command must fail");
    assert_eq!(err.code, ErrorCode::CommandNotFound);
    assert!(
        err.message.contains("nonexistent_agent_xyz"),
        "error message should contain command name: {}",
        err.message
    );

    // 相対パスや UNC も拒否される
    for bad in [
        r".\tool.exe",
        r"..\tool.exe",
        r"\\server\share\tool.exe",
        "",
    ] {
        let err = resolve_executable_with_env(bad, Some(empty_dir.path().to_str().unwrap()), None)
            .expect_err("invalid command path must fail");
        assert_eq!(err.code, ErrorCode::CommandNotFound);
    }
}

#[test]
fn stderr_tail_returns_last_20_lines_with_lf() {
    assert_eq!(STDERR_TAIL_LINES, 20);
    assert_eq!(stderr_tail("", 20), "");

    let lines: Vec<String> = (1..=35).map(|i| format!("line-{i:02}")).collect();
    let crlf_text = format!("{}\r\n", lines.join("\r\n"));
    let tail = stderr_tail(&crlf_text, STDERR_TAIL_LINES);
    let tail_lines: Vec<&str> = tail.lines().collect();

    assert_eq!(tail_lines.len(), 20);
    assert_eq!(tail_lines.first().copied(), Some("line-16"));
    assert_eq!(tail_lines.last().copied(), Some("line-35"));
    assert!(!tail.contains('\r'));

    // 20 行未満なら全行をそのまま返す
    assert_eq!(stderr_tail("a\nb\nc\n", 20), "a\nb\nc");
}

#[test]
fn resolve_executable_skips_unc_and_relative_path_entries_and_handles_dotted_names() {
    let dir = tempdir().expect("dir");
    // ドット入りコマンド名の bash シムと .cmd が同居している場合、.cmd を選択する
    fs::write(dir.path().join("my.tool"), "#!/bin/sh\n").unwrap();
    let dotted_cmd = dir.path().join("my.tool.cmd");
    fs::write(&dotted_cmd, "@echo off\r\n").unwrap();

    // PATH に UNC や相対 `.` が混ざっていても無視し、後続のローカル絶対パスから解決する
    let path_env = format!(r"\\nonexistent.invalid\share;.;{}", dir.path().display());
    let resolved = resolve_executable_with_env("my.tool", Some(&path_env), Some(".EXE;.CMD"))
        .expect("should skip UNC/relative PATH entries and resolve .cmd");
    assert_eq!(
        resolved.to_lowercase(),
        dunce::canonicalize(&dotted_cmd)
            .unwrap()
            .to_string_lossy()
            .to_lowercase()
    );

    // UNC と相対パスだけの PATH では必ず CommandNotFound
    let err = resolve_executable_with_env("my.tool", Some(r"\\nonexistent.invalid\share;."), None)
        .expect_err("UNC and relative PATH only must fail");
    assert_eq!(err.code, ErrorCode::CommandNotFound);
}

#[test]
fn resolve_executable_rejects_wildcards_and_directory_junctions() {
    let dir = tempdir().expect("dir");
    let target_dir = dir.path().join("target_dir");
    fs::create_dir(&target_dir).unwrap();
    fs::write(dir.path().join("tool.exe"), b"MZ").unwrap();

    // ワイルドカード文字を含む名前・絶対パスは App Execution Alias フォールバックでも拒否される
    let wildcard_abs = dir.path().join("tool*.exe");
    let err = resolve_executable_with_env(
        wildcard_abs.to_str().unwrap(),
        Some(dir.path().to_str().unwrap()),
        Some(".EXE"),
    )
    .expect_err("wildcard path must be rejected");
    assert_eq!(err.code, ErrorCode::CommandNotFound);

    // .exe 名のディレクトリジャンクションは実行ファイルとして解決しない
    let junction_path = dir.path().join("fake.exe");
    junction::create(&target_dir, &junction_path).expect("create junction");
    let err =
        resolve_executable_with_env("fake.exe", Some(dir.path().to_str().unwrap()), Some(".EXE"))
            .expect_err("directory junction named .exe must be rejected");
    assert_eq!(err.code, ErrorCode::CommandNotFound);
}
