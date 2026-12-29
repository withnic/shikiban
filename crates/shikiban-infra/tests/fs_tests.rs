use std::fs;

use shikiban_core::error::ErrorCode;
use shikiban_core::path_policy::{resolve_project_dir, resolve_within_root, FsProbe};
use shikiban_infra::fs::{
    discover_workspace_projects, is_symlink_or_junction, list_dir,
    resolve_bare_hub_default_worktree, OsFsProbe, MAX_TREE_ENTRIES,
};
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

#[test]
fn list_dir_sorts_folders_first_filters_hidden_and_marks_junctions() {
    let project = tempdir().expect("project");
    let outside = tempdir().expect("outside");

    fs::create_dir(project.path().join(".git")).unwrap();
    fs::create_dir(project.path().join("node_modules")).unwrap();
    fs::create_dir(project.path().join("Zeta")).unwrap();
    fs::create_dir(project.path().join("alpha")).unwrap();
    fs::write(project.path().join("README.md"), "hi").unwrap();
    fs::write(project.path().join("a.txt"), "a").unwrap();
    fs::write(project.path().join(".hidden_file"), "h").unwrap();

    // プロジェクト内を指すジャンクション -> is_link = true, outside_root = false
    let inside_link = project.path().join("link_inside");
    junction::create(project.path().join("alpha"), &inside_link).expect("inside junction");

    // プロジェクト外を指すジャンクション -> is_link = true, outside_root = true
    let outside_link = project.path().join("link_outside");
    junction::create(outside.path(), &outside_link).expect("outside junction");

    let proj_str = project.path().to_str().unwrap();
    let hidden = vec![
        ".git".to_string(),
        "node_modules".to_string(),
        ".hidden_file".to_string(),
    ];

    let listing = list_dir(proj_str, proj_str, &hidden).expect("list_dir");
    assert_eq!(listing.truncated, 0);

    let names: Vec<&str> = listing.entries.iter().map(|e| e.name.as_str()).collect();
    // フォルダーが先（alpha, link_inside, link_outside, Zeta）、次にファイル（a.txt, README.md）
    assert_eq!(
        names,
        vec![
            "alpha",
            "link_inside",
            "link_outside",
            "Zeta",
            "a.txt",
            "README.md"
        ]
    );

    let inside_entry = listing
        .entries
        .iter()
        .find(|e| e.name == "link_inside")
        .unwrap();
    assert!(inside_entry.is_dir);
    assert!(inside_entry.is_link);
    assert!(!inside_entry.outside_root);

    let outside_entry = listing
        .entries
        .iter()
        .find(|e| e.name == "link_outside")
        .unwrap();
    assert!(outside_entry.is_dir);
    assert!(outside_entry.is_link);
    assert!(outside_entry.outside_root);

    let normal_dir = listing.entries.iter().find(|e| e.name == "alpha").unwrap();
    assert!(normal_dir.is_dir);
    assert!(!normal_dir.is_link);
    assert!(!normal_dir.outside_root);

    // プロジェクト外の dir、およびプロジェクト外を指すジャンクションの展開は拒否される
    let outside_err = list_dir(proj_str, outside.path().to_str().unwrap(), &hidden)
        .expect_err("outside dir must be rejected");
    assert_eq!(outside_err.code, ErrorCode::PathOutsideRoot);

    let junction_err = list_dir(proj_str, outside_link.to_str().unwrap(), &hidden)
        .expect_err("outside junction dir must be rejected");
    assert_eq!(junction_err.code, ErrorCode::PathOutsideRoot);

    let traversal = format!(r"{}\..", proj_str);
    let traversal_err =
        list_dir(proj_str, &traversal, &hidden).expect_err(".. traversal must be rejected");
    assert_eq!(traversal_err.code, ErrorCode::PathOutsideRoot);
}

#[test]
fn list_dir_caps_at_2000_entries_and_reports_truncated_count() {
    let project = tempdir().expect("project");
    let many_dir = project.path().join("many");
    fs::create_dir(&many_dir).unwrap();

    // フォルダー 1 つ + ファイル 2,004 個 = 2,005 個
    fs::create_dir(many_dir.join("z_folder")).unwrap();
    for i in 0..2_004 {
        let file = many_dir.join(format!("file_{i:04}.txt"));
        fs::File::create(file).unwrap();
    }

    let proj_str = project.path().to_str().unwrap();
    let many_str = many_dir.to_str().unwrap();

    let listing = list_dir(proj_str, many_str, &[]).expect("list_dir many");
    assert_eq!(listing.entries.len(), MAX_TREE_ENTRIES);
    assert_eq!(listing.truncated, 5);
    // ソート後に上限を適用するため、先頭はフォルダーになる
    assert_eq!(listing.entries[0].name, "z_folder");
    assert!(listing.entries[0].is_dir);
    assert_eq!(listing.entries[1].name, "file_0000.txt");
    assert_eq!(listing.entries[1_999].name, "file_1998.txt");
}

#[test]
fn list_dir_rejects_file_path_and_marks_broken_junction_outside_root() {
    let project = tempdir().expect("project");
    let target = tempdir().expect("target");
    let file_path = project.path().join("note.txt");
    fs::write(&file_path, "hello").unwrap();

    // 壊れたジャンクション（リンク先を削除）
    let broken_link = project.path().join("broken_link");
    junction::create(target.path(), &broken_link).expect("create junction");
    drop(target);

    let proj_str = project.path().to_str().unwrap();

    // ファイルに対する list_dir は PathInvalid で拒否される
    let file_err = list_dir(proj_str, file_path.to_str().unwrap(), &[])
        .expect_err("list_dir on file must fail");
    assert_eq!(file_err.code, ErrorCode::PathInvalid);

    // 壊れたジャンクションは is_link = true かつ outside_root = true（開けない扱い）
    let listing = list_dir(proj_str, proj_str, &[]).expect("list_dir with broken junction");
    let broken_entry = listing
        .entries
        .iter()
        .find(|e| e.name == "broken_link")
        .expect("broken_link entry present");
    assert!(broken_entry.is_link);
    assert!(broken_entry.outside_root);
}

#[test]
fn discovers_bare_hub_worktrees_and_skips_invalid_or_junctioned_entries() {
    let ws = tempdir().expect("workspace");
    let outside = tempdir().expect("outside");

    let hub = ws.path().join("myhub");
    fs::create_dir_all(hub.join(".bare")).unwrap();

    // 1. <hub>/main (.git file + .reifu.jsonc) -> included
    let main_wt = hub.join("main");
    fs::create_dir(&main_wt).unwrap();
    fs::write(main_wt.join(".git"), "gitdir: ../.bare/worktrees/main\n").unwrap();
    fs::write(main_wt.join(".reifu.jsonc"), "{}\n").unwrap();

    // 2. <hub>/worktrees/feat-x (.git file + .reifu.jsonc) -> included
    let feat_wt = hub.join("worktrees").join("feat-x");
    fs::create_dir_all(&feat_wt).unwrap();
    fs::write(
        feat_wt.join(".git"),
        "gitdir: ../../.bare/worktrees/feat-x\n",
    )
    .unwrap();
    fs::write(feat_wt.join(".reifu.jsonc"), "{}\n").unwrap();

    // 3. Deeper nesting <hub>/worktrees/a/b -> excluded
    let deep_wt = hub.join("worktrees").join("a").join("b");
    fs::create_dir_all(&deep_wt).unwrap();
    fs::write(deep_wt.join(".git"), "gitdir: ...\n").unwrap();
    fs::write(deep_wt.join(".reifu.jsonc"), "{}\n").unwrap();

    // 4. Missing .git -> excluded
    let no_git = hub.join("no-git");
    fs::create_dir(&no_git).unwrap();
    fs::write(no_git.join(".reifu.jsonc"), "{}\n").unwrap();

    // 5. .git is a directory instead of a file -> excluded
    let git_dir_wt = hub.join("git-is-dir");
    fs::create_dir_all(git_dir_wt.join(".git")).unwrap();
    fs::write(git_dir_wt.join(".reifu.jsonc"), "{}\n").unwrap();

    // 6. Missing .reifu.jsonc -> excluded
    let no_reifu = hub.join("no-reifu");
    fs::create_dir(&no_reifu).unwrap();
    fs::write(no_reifu.join(".git"), "gitdir: ...\n").unwrap();

    // 7. NTFS junction inside <hub> and <hub>/worktrees pointing to an external valid worktree -> excluded
    let ext_wt = outside.path().join("ext-wt");
    fs::create_dir(&ext_wt).unwrap();
    fs::write(ext_wt.join(".git"), "gitdir: ...\n").unwrap();
    fs::write(ext_wt.join(".reifu.jsonc"), "{}\n").unwrap();
    junction::create(&ext_wt, hub.join("linked-wt")).expect("create hub junction");
    junction::create(&ext_wt, hub.join("worktrees").join("linked-wt2"))
        .expect("create worktrees junction");

    let ws_canon = dunce::canonicalize(ws.path())
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let main_canon = dunce::canonicalize(&main_wt)
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let feat_canon = dunce::canonicalize(&feat_wt)
        .unwrap()
        .to_string_lossy()
        .into_owned();

    let mut found = discover_workspace_projects(&[ws_canon]);
    found.sort();
    let mut expected = vec![main_canon.clone(), feat_canon];
    expected.sort();
    assert_eq!(found, expected);

    // resolve_bare_hub_default_worktree prefers main
    let hub_canon = dunce::canonicalize(&hub)
        .unwrap()
        .to_string_lossy()
        .into_owned();
    assert_eq!(
        resolve_bare_hub_default_worktree(&hub_canon),
        Some(main_canon)
    );

    // Bare hub without any valid worktrees returns None
    let empty_hub = ws.path().join("emptyhub");
    fs::create_dir_all(empty_hub.join(".bare")).unwrap();
    let empty_hub_canon = dunce::canonicalize(&empty_hub)
        .unwrap()
        .to_string_lossy()
        .into_owned();
    assert_eq!(resolve_bare_hub_default_worktree(&empty_hub_canon), None);
}
