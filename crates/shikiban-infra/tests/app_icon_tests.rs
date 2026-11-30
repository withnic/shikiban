use std::fs;
use std::path::Path;

use shikiban_core::error::ErrorCode;
use shikiban_infra::app_icon::{check_icon, read_project_icon, replace_project_icon};
use tempfile::tempdir;

fn png(width: u32, height: u32) -> Vec<u8> {
    let mut bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut bytes, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().expect("header");
        writer
            .write_image_data(&vec![200; (width * height * 4) as usize])
            .expect("data");
    }
    bytes
}

fn canonical(path: &Path) -> String {
    dunce::canonicalize(path)
        .expect("canonicalize")
        .to_str()
        .expect("utf-8")
        .to_string()
}

fn save(dir: &Path, name: &str, bytes: &[u8]) -> String {
    let path = dir.join(name);
    fs::write(&path, bytes).expect("write");
    path.to_str().expect("utf-8").to_string()
}

#[test]
fn replaces_build_icon_png_and_reads_it_back() {
    let project = tempdir().expect("project");
    let root = canonical(project.path());
    let images = tempdir().expect("images");

    let none = read_project_icon(&root);
    assert_eq!((none.icon, none.problem), (None, None));

    let first = save(images.path(), "cat.png", &png(256, 256));
    let icon = replace_project_icon(&root, &first).expect("replace");
    assert_eq!((icon.width, icon.height), (256, 256));
    assert!(icon
        .data_url
        .starts_with("data:image/png;base64,iVBORw0KGgo"));
    assert_eq!(read_project_icon(&root).icon, Some(icon));

    let second = save(images.path(), "big.png", &png(512, 512));
    replace_project_icon(&root, &second).expect("replace again");
    let read = read_project_icon(&root).icon.expect("icon");
    assert_eq!((read.width, read.height), (512, 512));
    assert_eq!(
        fs::read(project.path().join("build/icon.png")).expect("read"),
        png(512, 512)
    );
    // No temporary file is left next to the icon.
    assert_eq!(
        fs::read_dir(project.path().join("build"))
            .expect("dir")
            .count(),
        1
    );
}

#[test]
fn refuses_bad_images_and_keeps_the_previous_icon() {
    let project = tempdir().expect("project");
    let root = canonical(project.path());
    let images = tempdir().expect("images");
    let good = save(images.path(), "good.png", &png(300, 300));
    replace_project_icon(&root, &good).expect("good");
    let before = fs::read(project.path().join("build/icon.png")).expect("read");

    let mut broken = png(256, 256);
    broken.truncate(broken.len() - 20);
    let mut corrupted = png(256, 256);
    let middle = corrupted.len() / 2;
    corrupted[middle..middle + 8].fill(0);
    let cases = [
        (
            "photo.jpg",
            vec![
                0xff, 0xd8, 0xff, 0xe0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
            ],
            "PNG の画像を選んでください",
        ),
        ("broken.png", broken, "PNG の画像を選んでください"),
        ("corrupted.png", corrupted, "PNG の画像を選んでください"),
        (
            "wide.png",
            png(640, 480),
            "正方形の画像を選んでください（今は 640×480）",
        ),
        (
            "small.png",
            png(128, 128),
            "256×256 から 4096×4096 の画像を選んでください（今は 128×128）",
        ),
    ];
    for (name, bytes, message) in cases {
        let path = save(images.path(), name, &bytes);
        let err = replace_project_icon(&root, &path).expect_err(name);
        assert_eq!(err.code, ErrorCode::PathInvalid, "{name}");
        assert_eq!(err.message, message, "{name}");
    }

    // A huge size is refused from the header, before decoding.
    let mut huge = png(256, 256);
    huge[16..24].copy_from_slice(&[0, 0, 0x20, 0, 0, 0, 0x20, 0]);
    assert_eq!(
        check_icon(&huge),
        Err("256×256 から 4096×4096 の画像を選んでください（今は 8192×8192）".to_string())
    );

    let large = images.path().join("large.png");
    fs::File::create(&large)
        .and_then(|file| file.set_len(10 * 1024 * 1024 + 1))
        .expect("large");
    let err = replace_project_icon(&root, large.to_str().expect("utf-8")).expect_err("large");
    assert_eq!(err.message, "10 MB 以下の画像を選んでください");
    let err = replace_project_icon(&root, images.path().to_str().expect("utf-8")).expect_err("dir");
    assert_eq!(err.code, ErrorCode::PathInvalid);

    assert_eq!(
        fs::read(project.path().join("build/icon.png")).expect("read"),
        before
    );
}

#[test]
fn reports_a_bad_current_icon_and_refuses_build_outside_the_project() {
    let project = tempdir().expect("project");
    let root = canonical(project.path());
    fs::create_dir_all(project.path().join("build")).expect("build");
    fs::write(project.path().join("build/icon.png"), png(100, 100)).expect("write");
    let current = read_project_icon(&root);
    assert_eq!(current.icon, None);
    assert_eq!(
        current.problem.as_deref(),
        Some("build/icon.png を使えません: 256×256 から 4096×4096 の画像を選んでください（今は 100×100）")
    );

    let other = tempdir().expect("other");
    let root = canonical(other.path());
    let outside = tempdir().expect("outside");
    junction::create(outside.path(), other.path().join("build")).expect("junction");
    let images = tempdir().expect("images");
    let good = save(images.path(), "good.png", &png(256, 256));
    let err = replace_project_icon(&root, &good).expect_err("outside");
    assert_eq!(err.code, ErrorCode::PathOutsideRoot);
    assert_eq!(fs::read_dir(outside.path()).expect("read").count(), 0);
    assert!(read_project_icon(&root).problem.is_some());
}
