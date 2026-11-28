use std::collections::{HashMap, HashSet};

use shikiban_core::error::ErrorCode;
use shikiban_core::path_policy::{
    is_local_absolute_path, is_unc_path, is_within_root, resolve_project_dir, resolve_within_root,
    validate_local_absolute_path, validate_project_name, FsProbe,
};

#[derive(Default)]
struct MockProbe {
    dirs: HashSet<String>,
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
        self.dirs.contains(&path.to_lowercase())
    }

    fn is_file(&self, _path: &str) -> bool {
        false
    }

    fn is_dir(&self, path: &str) -> bool {
        self.dirs.contains(&path.to_lowercase())
    }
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
