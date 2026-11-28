use std::fs;

use shikiban_core::error::ErrorCode;
use shikiban_core::path_policy::{resolve_project_dir, resolve_within_root, FsProbe};
use shikiban_infra::fs::{discover_workspace_projects, is_symlink_or_junction, OsFsProbe};
use tempfile::tempdir;

#[test]
fn os_fs_probe_canonicalizes_without_verbatim_prefix_and_rejects_unc() {
    let dir = tempdir().expect("tempdir");
    let path_str = dir.path().to_str().expect("utf-8 temp path");

    let canon = OsFsProbe.canonicalize(path_str).expect("canonicalize temp");
    assert!(!canon.starts_with(r"\\?\"), "must strip verbatim prefix");
    assert!(OsFsProbe.exists(&canon));
    assert!(OsFsProbe.is_dir(&canon));
    assert!(!OsFsProbe.is_file(&canon));

    // Security test: UNC paths cannot be registered
    for unc in [r"\\server\share\proj", r"\\?\UNC\server\share\proj"] {
        let err = resolve_project_dir(unc, &OsFsProbe).expect_err("UNC must be rejected");
        assert_eq!(err.code, ErrorCode::PathInvalid);
    }
}

#[test]
fn discover_workspace_projects_direct_children_only_and_skips_junctions() {
    let ws = tempdir().expect("workspace");
    let outside = tempdir().expect("outside target");

    // 1. Direct child WITH .reifu.jsonc -> included
    let valid_proj = ws.path().join("alpha");
    fs::create_dir(&valid_proj).unwrap();
    fs::write(valid_proj.join(".reifu.jsonc"), "{}\n").unwrap();

    // 2. Direct child WITHOUT .reifu.jsonc -> excluded
    let plain_dir = ws.path().join("plain");
    fs::create_dir(&plain_dir).unwrap();

    // 3. Grandchild WITH .reifu.jsonc -> excluded
    let grandchild = plain_dir.join("nested");
    fs::create_dir(&grandchild).unwrap();
    fs::write(grandchild.join(".reifu.jsonc"), "{}\n").unwrap();

    // 4. Direct child where .reifu.jsonc is a directory, not a file -> excluded
    let fake_marker_dir = ws.path().join("fake_marker");
    fs::create_dir_all(fake_marker_dir.join(".reifu.jsonc")).unwrap();

    // 5. External valid project linked via NTFS junction inside workspace -> MUST be skipped
    let external_proj = outside.path().join("escaped");
    fs::create_dir(&external_proj).unwrap();
    fs::write(external_proj.join(".reifu.jsonc"), "{}\n").unwrap();

    let junction_path = ws.path().join("linked_proj");
    junction::create(&external_proj, &junction_path).expect("create junction");

    let ws_canon = dunce::canonicalize(ws.path())
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let expected_alpha = dunce::canonicalize(&valid_proj)
        .unwrap()
        .to_string_lossy()
        .into_owned();

    let found = discover_workspace_projects(&[ws_canon]);
    assert_eq!(found, vec![expected_alpha]);
    assert!(is_symlink_or_junction(&junction_path));
    assert!(!is_symlink_or_junction(&valid_proj));
}

#[test]
fn resolve_within_root_rejects_real_ntfs_junction_escape() {
    let project = tempdir().expect("project");
    let outside = tempdir().expect("outside");

    let inside_dir = project.path().join("src");
    fs::create_dir(&inside_dir).unwrap();

    let escape_junction = project.path().join("escape_link");
    junction::create(outside.path(), &escape_junction).expect("create escape junction");

    let proj_str = project.path().to_str().unwrap();
    let inside_str = inside_dir.to_str().unwrap();
    let escape_str = escape_junction.to_str().unwrap();

    assert!(resolve_within_root(proj_str, inside_str, &OsFsProbe).is_ok());

    let err = resolve_within_root(proj_str, escape_str, &OsFsProbe)
        .expect_err("junction escaping project must be rejected");
    assert_eq!(err.code, ErrorCode::PathOutsideRoot);
}
