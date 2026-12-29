use std::collections::{HashMap, HashSet};

use shikiban_core::error::ErrorCode;
use shikiban_core::path_policy::{
    find_parent_repo, is_local_absolute_path, is_unc_path, is_within_root, resolve_project_dir,
    resolve_within_root, validate_local_absolute_path, validate_project_name,
    validate_worktree_name, FsProbe, MAX_WORKTREE_NAME_LEN,
};
use shikiban_core::reifu::{
    args_for_setup, validate_setup_request, validate_setup_target, Preset, SetupKind, SetupRequest,
};

#[derive(Default)]
struct MockProbe {
    dirs: HashSet<String>,
    files: HashSet<String>,
    canon: HashMap<String, String>,
}

impl FsProbe for MockProbe {
    fn canonicalize(&self, path: &str) -> Result<String, String> {
        let key = path.to_lowercase();
        if let Some(target) = self.canon.get(&key) {
            return Ok(target.clone());
        }
        if self.dirs.contains(&key) {
            Ok(path.to_string())
        } else {
            Err("not found".to_string())
        }
    }

    fn exists(&self, path: &str) -> bool {
        self.is_dir(path) || self.is_file(path)
    }

    fn is_file(&self, path: &str) -> bool {
        self.files.contains(&path.to_lowercase())
    }

    fn is_dir(&self, path: &str) -> bool {
        self.dirs.contains(&path.to_lowercase())
    }
}

#[test]
fn setup_validation_checks_targets_and_preset_before_building_args() {
    let parent = r"C:\work";
    let existing = r"C:\work\existing";
    let mut probe = MockProbe::default();
    probe
        .dirs
        .extend([parent.to_lowercase(), existing.to_lowercase()]);
    let presets = [Preset {
        name: "rust-cli".into(),
        source: "builtin".into(),
    }];
    let request = SetupRequest {
        kind: SetupKind::New,
        parent: Some(parent.into()),
        name: Some("Demo-1".into()),
        dir: None,
        preset: "rust-cli".into(),
        allow_nested_repo: false,
    };
    let validated = validate_setup_request(&request, &presets, &probe).unwrap();
    let target = r"C:\work\Demo-1";
    assert_eq!(validated.target_dir, target);
    assert_eq!(
        args_for_setup(&validated, true).unwrap(),
        ["new", target, "--preset", "rust-cli", "--dry-run", "--json"]
    );
    assert_eq!(
        args_for_setup(&validated, false).unwrap(),
        ["new", target, "--preset", "rust-cli", "--json"]
    );

    let error = |request| {
        validate_setup_request(&request, &presets, &probe)
            .unwrap_err()
            .code
    };
    for name in ["bad/name", "NUL.txt", "name.", ""] {
        assert_eq!(
            error(SetupRequest {
                name: Some(name.into()),
                ..request.clone()
            }),
            ErrorCode::NameInvalid
        );
    }
    assert_eq!(
        error(SetupRequest {
            name: Some("existing".into()),
            ..request.clone()
        }),
        ErrorCode::ProjectExists
    );
    assert_eq!(
        error(SetupRequest {
            parent: Some(r"C:\missing".into()),
            ..request.clone()
        }),
        ErrorCode::PathInvalid
    );
    assert_eq!(
        error(SetupRequest {
            preset: "other".into(),
            ..request
        }),
        ErrorCode::NameInvalid
    );

    let init = SetupRequest {
        kind: SetupKind::Init,
        parent: None,
        name: None,
        dir: Some(existing.into()),
        preset: "rust-cli".into(),
        allow_nested_repo: false,
    };
    let validated = validate_setup_request(&init, &presets, &probe).unwrap();
    assert_eq!(validated.parent, None);
    assert_eq!(
        args_for_setup(&validated, true).unwrap(),
        [
            "init",
            existing,
            "--preset",
            "rust-cli",
            "--dry-run",
            "--json"
        ]
    );
    assert_eq!(
        args_for_setup(&validated, false).unwrap(),
        ["init", existing, "--preset", "rust-cli", "--json"]
    );
    assert_eq!(
        error(SetupRequest {
            dir: Some(r"C:\missing".into()),
            ..init
        }),
        ErrorCode::PathInvalid
    );
}

#[test]
fn rejects_relative_and_unc_paths() {
    for unc in [
        r"\\server\share",
        r"\\server\share\proj",
        r"\\wsl$\Ubuntu\home\me",
        r"\\?\UNC\server\share",
        r"\\?\unc\server\share\proj",
        "//server/share",
    ] {
        assert!(is_unc_path(unc), "expected UNC: {unc}");
        assert!(!is_local_absolute_path(unc), "must not be local abs: {unc}");
        let err = validate_local_absolute_path(unc).expect_err("UNC must be rejected");
        assert_eq!(err.code, ErrorCode::PathInvalid);
    }

    for rel in [
        "",
        "foo",
        r".\foo",
        r"..\foo",
        r"\foo",
        "C:foo",
        "C:",
        r"\\?\C:\foo",
        "C:\\foo\0bar",
        "C:\\foo\nbar",
    ] {
        assert!(!is_local_absolute_path(rel), "must not be local abs: {rel}");
        let err = validate_local_absolute_path(rel).expect_err("relative must be rejected");
        assert_eq!(err.code, ErrorCode::PathInvalid);
    }

    for ok in [r"C:\", r"C:\foo", "d:/projects/app"] {
        assert!(!is_unc_path(ok));
        assert!(is_local_absolute_path(ok));
        assert!(validate_local_absolute_path(ok).is_ok());
    }
}

#[test]
fn within_root_checks_boundary_and_case_insensitively() {
    // Project itself
    assert!(is_within_root(r"C:\foo", r"C:\foo"));
    assert!(is_within_root(r"C:\foo", r"C:\foo\"));
    assert!(is_within_root(r"C:\foo\", r"C:\foo"));

    // Child and deep child
    assert!(is_within_root(r"C:\foo", r"C:\foo\bar"));
    assert!(is_within_root(r"C:\foo", r"C:\foo\bar\baz"));

    // Case-insensitive
    assert!(is_within_root(r"C:\Foo", r"c:\foo\Bar"));
    assert!(is_within_root(r"c:\FOO", r"C:\foo"));

    // Must NOT confuse C:\foo with C:\foobar
    assert!(!is_within_root(r"C:\foo", r"C:\foobar"));
    assert!(!is_within_root(r"C:\foo", r"C:\foobar\baz"));

    // Parent / sibling / other drive
    assert!(!is_within_root(r"C:\foo\bar", r"C:\foo"));
    assert!(!is_within_root(r"C:\foo", r"D:\foo\bar"));

    // Drive root
    assert!(is_within_root(r"C:\", r"C:\foo"));
    assert!(!is_within_root(r"C:\", r"D:\foo"));

    // Unnormalized dot / parent-traversal segments must be rejected
    assert!(!is_within_root(r"C:\foo", r"C:\foo\..\bar"));
    assert!(!is_within_root(r"C:\foo", r"C:\foo\..\foo"));
    assert!(!is_within_root(r"C:\foo", r"C:\foo\.\bar"));
    assert!(!is_within_root(r"C:\foo\..\bar", r"C:\bar\baz"));
    // Directory names containing dots (not "." or "..") are allowed
    assert!(is_within_root(r"C:\foo", r"C:\foo\.git"));
    assert!(is_within_root(r"C:\foo", r"C:\foo\v1..2"));
}

#[test]
fn resolve_within_root_rejects_symlink_escape() {
    let mut probe = MockProbe::default();
    probe.dirs.insert(r"c:\projects\app".to_string());
    probe.dirs.insert(r"c:\projects\app\sub".to_string());
    probe.dirs.insert(r"c:\outside".to_string());
    probe.canon.insert(
        r"c:\projects\app\escape".to_string(),
        r"C:\outside".to_string(),
    );

    let inside = resolve_within_root(r"C:\projects\app", r"C:\projects\app\sub", &probe)
        .expect("inside should succeed");
    assert_eq!(inside, r"C:\projects\app\sub");

    let err = resolve_within_root(r"C:\projects\app", r"C:\projects\app\escape", &probe)
        .expect_err("escape must fail");
    assert_eq!(err.code, ErrorCode::PathOutsideRoot);

    // Parent-traversal `..` resolving outside root must fail
    probe.canon.insert(
        r"c:\projects\app\..\outside".to_string(),
        r"C:\outside".to_string(),
    );
    let err = resolve_within_root(r"C:\projects\app", r"C:\projects\app\..\outside", &probe)
        .expect_err(".. escape must fail");
    assert_eq!(err.code, ErrorCode::PathOutsideRoot);

    // UNC candidate must be rejected
    let err = resolve_within_root(r"C:\projects\app", r"\\server\share\file", &probe)
        .expect_err("UNC candidate must fail");
    assert_eq!(err.code, ErrorCode::PathInvalid);

    // UNC cannot be registered via resolve_project_dir
    let err = resolve_project_dir(r"\\server\share\app", &probe).expect_err("UNC project");
    assert_eq!(err.code, ErrorCode::PathInvalid);
}

#[test]
fn validates_project_names_including_reserved_and_trailing_dot() {
    for valid in [
        "a",
        "my-app",
        "App_01.v2",
        "console",
        "null",
        "com10",
        "lpt0",
        &"a".repeat(64),
    ] {
        assert!(
            validate_project_name(valid).is_ok(),
            "expected valid name: {valid}"
        );
    }

    for invalid in [
        "",
        "-start",
        "_start",
        ".hidden",
        "end.",
        "a..b.",
        "has space",
        "bad/slash",
        r"bad\slash",
        "日本語",
        &"a".repeat(65),
        "CON",
        "con",
        "PRN",
        "aux",
        "NUL",
        "nul.txt",
        "CON.tar.gz",
        "COM1",
        "com9.rs",
        "LPT1",
        "lpt9.json",
    ] {
        let err =
            validate_project_name(invalid).expect_err(&format!("expected invalid name: {invalid}"));
        assert_eq!(err.code, ErrorCode::NameInvalid);
    }
}

#[test]
fn finds_nearest_parent_repo_directory() {
    let probe = MockProbe {
        dirs: [r"c:\work\.git", r"c:\work\parent\.git"]
            .map(String::from)
            .into(),
        ..Default::default()
    };
    assert_eq!(
        find_parent_repo(r"C:\work\parent\project", &probe).as_deref(),
        Some(r"C:\work\parent")
    );
    assert_eq!(
        find_parent_repo(r"C:\work\other\project", &probe).as_deref(),
        Some(r"C:\work")
    );
    assert_eq!(find_parent_repo(r"C:\work\parent", &probe), None);
}

#[test]
fn finds_git_file_without_reading_it() {
    let probe = MockProbe {
        files: [r"c:\work\.git".into()].into(),
        ..Default::default()
    };
    assert_eq!(
        find_parent_repo(r"C:\work\project", &probe).as_deref(),
        Some(r"C:\work")
    );
}

#[test]
fn checks_drive_root_and_stops_there() {
    let probe = MockProbe {
        dirs: [r"c:\.git".into()].into(),
        ..Default::default()
    };
    assert_eq!(
        find_parent_repo(r"C:\work\project", &probe).as_deref(),
        Some(r"C:\")
    );
    assert_eq!(find_parent_repo(r"C:\", &probe), None);
    assert_eq!(find_parent_repo(r"D:\work\project", &probe), None);
}

#[test]
fn setup_detects_parent_of_junction_destination() {
    let probe = MockProbe {
        dirs: [r"d:\repo\sub", r"d:\repo\.git"].map(String::from).into(),
        canon: [(r"c:\work\junction".into(), r"D:\repo\sub".into())].into(),
        ..Default::default()
    };
    let request: SetupRequest = serde_json::from_value(serde_json::json!({
        "kind": "new",
        "parent": r"C:\work\junction",
        "name": "project",
        "preset": "rust-cli"
    }))
    .unwrap();
    assert!(!request.allow_nested_repo);
    let setup = validate_setup_target(&request, &probe).unwrap();
    assert_eq!(
        find_parent_repo(&setup.target_dir, &probe).as_deref(),
        Some(r"D:\repo")
    );
}

#[test]
fn validates_worktree_names_with_boundaries_and_reserved_names() {
    for valid in [
        "a",
        "0",
        "feat-1",
        "feat_2",
        "main-2",
        "console",
        "com10",
        &"a".repeat(MAX_WORKTREE_NAME_LEN),
    ] {
        assert!(
            validate_worktree_name(valid).is_ok(),
            "expected valid worktree name: {valid}"
        );
    }

    for invalid in [
        "",
        &"a".repeat(MAX_WORKTREE_NAME_LEN + 1),
        "Feature",
        "A",
        "-feat",
        "_feat",
        "feat.1",
        "feat/1",
        "feat 1",
        "機能",
        "main",
        "master",
        "worktrees",
        "con",
        "prn",
        "aux",
        "nul",
        "com1",
        "com9",
        "lpt1",
        "lpt9",
    ] {
        let err = validate_worktree_name(invalid)
            .expect_err(&format!("expected invalid worktree name: {invalid}"));
        assert_eq!(err.code, ErrorCode::NameInvalid);
    }
}
