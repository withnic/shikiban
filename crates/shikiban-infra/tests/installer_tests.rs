use std::fs;
use std::path::Path;
use std::thread;
use std::time::Duration;

use shikiban_infra::installer::find_latest_installer;

fn dunce_root(path: &Path) -> String {
    dunce::canonicalize(path)
        .expect("canonicalize")
        .to_string_lossy()
        .into_owned()
}

#[test]
fn finds_latest_exe_or_msi_and_ignores_subdirectories_and_other_files() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dunce_root(dir.path());
    let release = dir.path().join("release");
    let unpacked = release.join("win-unpacked");
    fs::create_dir_all(&unpacked).expect("unpacked");

    // 展開済みアプリ本体や無関係ファイルは除外される
    fs::write(unpacked.join("MyApp.exe"), b"unpacked").expect("unpacked exe");
    fs::write(release.join("latest.yml"), b"version: 1.0.0").expect("yml");
    fs::write(release.join("my-app.exe.blockmap"), b"blockmap").expect("blockmap");
    assert!(find_latest_installer(&root, None).is_none());

    // 古い .exe を置いてから新しい .MSI を置くと最新が選ばれる
    fs::write(release.join("my-app Setup 1.0.0.exe"), b"old").expect("old exe");
    thread::sleep(Duration::from_millis(30));
    let newer = release.join("my-app Setup 1.1.0.MSI");
    fs::write(&newer, b"new").expect("new msi");

    let found = find_latest_installer(&root, None).expect("found");
    assert_eq!(found.info.name, "my-app Setup 1.1.0.MSI");
    assert_eq!(found.path, dunce::canonicalize(&newer).unwrap());
    assert!(found.info.modified_ms.is_some());
}

#[test]
fn reads_package_json_output_dir_and_falls_back_to_dist() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dunce_root(dir.path());
    let dist = dir.path().join("dist");
    fs::create_dir_all(&dist).expect("dist");
    fs::write(dist.join("fallback.exe"), b"exe").expect("exe");
    assert_eq!(
        find_latest_installer(&root, None).expect("dist").info.name,
        "fallback.exe"
    );

    // package.json の build.directories.output を指定するとそちらだけを見る
    let artifacts = dir.path().join("artifacts");
    fs::create_dir_all(&artifacts).expect("artifacts");
    fs::write(
        dir.path().join("package.json"),
        r#"{"build":{"directories":{"output":"./artifacts"}}}"#,
    )
    .expect("package.json");
    assert!(find_latest_installer(&root, None).is_none());

    fs::write(artifacts.join("pkg.exe"), b"exe").expect("pkg");
    assert_eq!(
        find_latest_installer(&root, None).expect("pkg").info.name,
        "pkg.exe"
    );

    // 不正な出力先（.. や絶対パス）は安全のため拒否し、フォールバックもしない
    fs::write(
        dir.path().join("package.json"),
        r#"{"build":{"directories":{"output":"../outside"}}}"#,
    )
    .expect("traversal package.json");
    assert!(find_latest_installer(&root, None).is_none());
    assert!(find_latest_installer(&root, Some(r"C:\Windows")).is_none());
    assert!(find_latest_installer(&root, Some("..")).is_none());
    assert!(find_latest_installer(&root, Some(".")).is_none());
}

#[cfg(windows)]
#[test]
fn rejects_output_dir_junction_escaping_project_root() {
    let dir = tempfile::tempdir().expect("project");
    let outside = tempfile::tempdir().expect("outside");
    fs::write(outside.path().join("escape.exe"), b"outside").expect("outside exe");

    let release_junction = dir.path().join("release");
    junction::create(outside.path(), &release_junction).expect("junction");

    let root = dunce_root(dir.path());
    assert!(find_latest_installer(&root, None).is_none());
}
