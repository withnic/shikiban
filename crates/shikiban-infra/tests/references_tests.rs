use std::fs;
use std::path::Path;

use shikiban_core::error::ErrorCode;
use shikiban_infra::references::{
    add_references, has_references, MAX_REFERENCE_BYTES, MAX_REFERENCE_FILES,
};
use tempfile::tempdir;

fn canonical(path: &Path) -> String {
    dunce::canonicalize(path)
        .expect("canonicalize")
        .to_str()
        .expect("utf-8")
        .to_string()
}

fn write(path: &Path, text: &str) -> String {
    fs::write(path, text).expect("write");
    path.to_str().expect("utf-8").to_string()
}

fn reference_names(root: &str) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(Path::new(root).join("docs/references"))
        .map(|entries| {
            entries
                .flatten()
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

#[test]
fn copies_files_into_docs_references_and_numbers_same_names() {
    let project = tempdir().expect("project");
    let root = canonical(project.path());
    let source = tempdir().expect("source");
    let other = tempdir().expect("other");
    let first = write(&source.path().join("要件.md"), "要件 1");
    let second = write(&other.path().join("要件.md"), "要件 2");
    let image = write(&source.path().join("画面"), "png");

    assert!(!has_references(&root));
    let added = add_references(&root, &[first.clone(), second, image]).expect("add");
    assert_eq!(
        added,
        vec![
            "docs/references/要件.md",
            "docs/references/要件 (2).md",
            "docs/references/画面",
        ]
    );
    assert!(has_references(&root));

    // An existing name is never overwritten.
    let again = add_references(&root, &[first]).expect("add again");
    assert_eq!(again, vec!["docs/references/要件 (3).md"]);
    let read = |name: &str| {
        fs::read_to_string(Path::new(&root).join("docs/references").join(name)).expect("read")
    };
    assert_eq!(read("要件.md"), "要件 1");
    assert_eq!(read("要件 (2).md"), "要件 2");
    assert_eq!(read("要件 (3).md"), "要件 1");
    assert!(add_references(&root, &[]).expect("empty").is_empty());
}

#[test]
fn refuses_non_files_large_files_and_too_many_without_copying() {
    let project = tempdir().expect("project");
    let root = canonical(project.path());
    let source = tempdir().expect("source");
    let good = write(&source.path().join("memo.txt"), "memo");

    let folder = source.path().to_str().expect("utf-8").to_string();
    let missing = source
        .path()
        .join("missing.txt")
        .to_str()
        .expect("utf-8")
        .to_string();
    for bad in [folder, missing, "relative.txt".to_string()] {
        let err = add_references(&root, &[good.clone(), bad]).expect_err("not a file");
        assert_eq!(err.code, ErrorCode::PathInvalid);
    }

    let large = source.path().join("large.bin");
    fs::File::create(&large)
        .and_then(|file| file.set_len(MAX_REFERENCE_BYTES + 1))
        .expect("large file");
    let err = add_references(
        &root,
        &[good.clone(), large.to_str().expect("utf-8").to_string()],
    )
    .expect_err("too large");
    assert_eq!(err.code, ErrorCode::PathInvalid);
    assert!(err.message.contains("50 MB"));

    let many = vec![good; MAX_REFERENCE_FILES + 1];
    let err = add_references(&root, &many).expect_err("too many");
    assert_eq!(err.code, ErrorCode::PathInvalid);

    assert!(reference_names(&root).is_empty());
    assert!(!has_references(&root));
}

#[test]
fn refuses_docs_references_pointing_outside_the_project() {
    let project = tempdir().expect("project");
    let root = canonical(project.path());
    let outside = tempdir().expect("outside");
    let source = tempdir().expect("source");
    let good = write(&source.path().join("memo.txt"), "memo");
    fs::create_dir_all(project.path().join("docs")).expect("docs");
    junction::create(outside.path(), project.path().join("docs/references")).expect("junction");

    let err = add_references(&root, &[good]).expect_err("outside");
    assert_eq!(err.code, ErrorCode::PathOutsideRoot);
    assert_eq!(fs::read_dir(outside.path()).expect("read").count(), 0);
    assert!(!has_references(&root));
}
