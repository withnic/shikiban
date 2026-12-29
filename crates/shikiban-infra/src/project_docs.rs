//! プロジェクト内の仕様書・設計書（`docs/specs/*.md`・`docs/design/*.md`）の列挙と読み取り（仕様 022 §3.5）。

use std::collections::HashSet;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use shikiban_core::error::{ErrorCode, UiError};
use shikiban_core::path_policy::{
    has_control_chars, is_local_absolute_path, is_unc_path, is_within_root, resolve_project_dir,
    validate_local_absolute_path,
};
use shikiban_core::reifu::validate_phase_name;

use crate::fs::{is_symlink_or_junction, OsFsProbe};

/// 読み取れる文書ファイルの大きさの上限（1 MiB）。
pub const MAX_DOC_BYTES: u64 = 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DocCategory {
    Specs,
    Design,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectDocItem {
    pub path: String,
    pub category: DocCategory,
    pub title: String,
    pub checked: u32,
    pub total: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectDocsListing {
    pub project: String,
    pub docs: Vec<ProjectDocItem>,
    pub default_doc: Option<String>,
}

fn is_md_filename(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains([':', '/', '\\'])
        && !has_control_chars(name)
        && Path::new(name)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("md"))
}

fn read_file_lossy_bounded(path: &Path) -> Result<String, UiError> {
    let meta = fs::symlink_metadata(path).map_err(|err| {
        UiError::new(
            ErrorCode::PathInvalid,
            format!("文書が見つかりません: {err}"),
        )
    })?;
    if !meta.is_file() {
        return Err(UiError::new(
            ErrorCode::PathInvalid,
            "通常のファイルではありません",
        ));
    }
    if meta.len() > MAX_DOC_BYTES {
        return Err(UiError::new(
            ErrorCode::PathInvalid,
            "1 MiB を超える文書は開けません",
        ));
    }
    let file = fs::File::open(path).map_err(|err| {
        UiError::new(
            ErrorCode::PathInvalid,
            format!("文書を開けませんでした: {err}"),
        )
    })?;
    let mut buf = Vec::new();
    file.take(MAX_DOC_BYTES + 1)
        .read_to_end(&mut buf)
        .map_err(|err| {
            UiError::new(
                ErrorCode::PathInvalid,
                format!("文書を読み取れませんでした: {err}"),
            )
        })?;
    if buf.len() as u64 > MAX_DOC_BYTES {
        return Err(UiError::new(
            ErrorCode::PathInvalid,
            "1 MiB を超える文書は開けません",
        ));
    }
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

fn ensure_non_link_within_root(canon_root: &str, path: &Path) -> Result<PathBuf, UiError> {
    let outside = || {
        UiError::new(
            ErrorCode::PathOutsideRoot,
            "プロジェクトの外またはリンク先の文書は開けません",
        )
    };
    if is_symlink_or_junction(path) {
        return Err(outside());
    }
    let canonical = dunce::canonicalize(path).map_err(|_| {
        UiError::new(
            ErrorCode::PathInvalid,
            "文書またはフォルダーが見つかりません",
        )
    })?;
    let Some(canon_str) = canonical.to_str() else {
        return Err(outside());
    };
    if validate_local_absolute_path(canon_str).is_err() || !is_within_root(canon_root, canon_str) {
        return Err(outside());
    }
    Ok(canonical)
}

fn validate_doc_rel_path(rel_path: &str) -> Result<(&'static str, String), UiError> {
    let invalid = |msg: &str| UiError::new(ErrorCode::PathInvalid, msg);
    if rel_path.is_empty() {
        return Err(invalid("文書のパスが空です"));
    }
    if has_control_chars(rel_path) {
        return Err(invalid("文書のパスに制御文字を含めることはできません"));
    }
    if rel_path.starts_with('/')
        || rel_path.starts_with('\\')
        || is_unc_path(rel_path)
        || is_local_absolute_path(rel_path)
    {
        return Err(invalid("相対パスで指定してください"));
    }

    let segments: Vec<&str> = rel_path.split(['/', '\\']).collect();
    if segments
        .iter()
        .any(|seg| seg.is_empty() || *seg == "." || *seg == "..")
    {
        return Err(invalid(
            "docs/specs/ または docs/design/ 直下の .md だけを開けます",
        ));
    }
    if segments.len() != 3 || segments[0] != "docs" {
        return Err(invalid(
            "docs/specs/ または docs/design/ 直下の .md だけを開けます",
        ));
    }
    let subdir = match segments[1] {
        "specs" => "specs",
        "design" => "design",
        _ => {
            return Err(invalid(
                "docs/specs/ または docs/design/ 直下の .md だけを開けます",
            ));
        }
    };
    let filename = segments[2];
    if !is_md_filename(filename) {
        return Err(invalid("拡張子が .md の文書だけを開けます"));
    }
    Ok((subdir, filename.to_string()))
}

/// 選択中のプロジェクトの `docs/specs/<name>.md` または `docs/design/<name>.md` を読み取る。
pub fn read_project_doc(root: &str, rel_path: &str) -> Result<String, UiError> {
    let canon_root = resolve_project_dir(root, &OsFsProbe)?;
    let (subdir, filename) = validate_doc_rel_path(rel_path)?;

    let root_path = Path::new(&canon_root);
    let docs_dir = root_path.join("docs");
    let sub_dir = docs_dir.join(subdir);
    let target = sub_dir.join(&filename);

    let _ = ensure_non_link_within_root(&canon_root, &docs_dir)?;
    let _ = ensure_non_link_within_root(&canon_root, &sub_dir)?;
    let canon_file = ensure_non_link_within_root(&canon_root, &target)?;

    read_file_lossy_bounded(&canon_file)
}

fn fence_marker(trimmed: &str) -> Option<(char, usize)> {
    let first = trimmed.chars().next()?;
    if first != '`' && first != '~' {
        return None;
    }
    let count = trimmed.chars().take_while(|c| *c == first).count();
    (count >= 3).then_some((first, count))
}

fn extract_title_and_checkboxes(content: &str, filename: &str) -> (String, u32, u32) {
    let mut title: Option<String> = None;
    let mut checked = 0u32;
    let mut total = 0u32;
    let mut open_fence: Option<(char, usize)> = None;

    for line in content.lines() {
        let trimmed = line.trim_start();
        if let Some((ch, len)) = fence_marker(trimmed) {
            match open_fence {
                None => open_fence = Some((ch, len)),
                Some((open_ch, open_len)) if open_ch == ch && len >= open_len => {
                    open_fence = None;
                }
                _ => {}
            }
            continue;
        }
        if open_fence.is_some() {
            continue;
        }

        if title.is_none() {
            let hash_count = trimmed.chars().take_while(|c| *c == '#').count();
            if (1..=6).contains(&hash_count) {
                let rest = &trimmed[hash_count..];
                if rest.starts_with([' ', '\t']) {
                    let heading = rest.trim().trim_end_matches('#').trim();
                    if !heading.is_empty() {
                        title = Some(heading.to_string());
                    }
                }
            }
        }

        if let Some(after_bullet) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
            .or_else(|| trimmed.strip_prefix("+ "))
        {
            if after_bullet.starts_with("[ ] ") || after_bullet == "[ ]" {
                total += 1;
            } else if after_bullet.starts_with("[x] ")
                || after_bullet.starts_with("[X] ")
                || after_bullet == "[x]"
                || after_bullet == "[X]"
            {
                checked += 1;
                total += 1;
            }
        }
    }

    let fallback = Path::new(filename)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(filename)
        .to_string();
    (title.unwrap_or(fallback), checked, total)
}

fn leading_number(filename: &str) -> Option<u64> {
    let digits: String = filename
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    if digits.is_empty() {
        return None;
    }
    digits.parse::<u64>().ok()
}

fn is_spec_delimiter(ch: char) -> bool {
    ch.is_whitespace()
        || matches!(
            ch,
            '`' | '"'
                | '\''
                | '('
                | ')'
                | '['
                | ']'
                | '<'
                | '>'
                | '（'
                | '）'
                | '「'
                | '」'
                | '、'
                | '。'
                | ','
                | ';'
                | ':'
        )
}

fn find_first_spec_reference(content: &str, docs: &[ProjectDocItem]) -> Option<String> {
    let prefix = "docs/specs/";
    let mut search_from = 0;
    while let Some(rel_pos) = content[search_from..].find(prefix) {
        let start = search_from + rel_pos + prefix.len();
        let rest = &content[start..];
        let name: String = rest
            .chars()
            .take_while(|c| !is_spec_delimiter(*c))
            .collect();
        search_from = start;
        if !name.is_empty() && name.to_ascii_lowercase().ends_with(".md") {
            let candidate = format!("docs/specs/{name}");
            if let Some(found) = docs.iter().find(|d| {
                d.category == DocCategory::Specs && d.path.eq_ignore_ascii_case(&candidate)
            }) {
                return Some(found.path.clone());
            }
        }
    }
    None
}

fn load_completed_phase_names(phases_dir: &Path, canon_root: &str) -> HashSet<String> {
    let completed_path = phases_dir.join("completed.json");
    if !completed_path.exists() {
        return HashSet::new();
    }
    let Ok(canon_file) = ensure_non_link_within_root(canon_root, &completed_path) else {
        return HashSet::new();
    };
    let Ok(text) = read_file_lossy_bounded(&canon_file) else {
        return HashSet::new();
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
        return HashSet::new();
    };
    let mut completed = HashSet::new();
    if let Some(phases) = value.get("phases").and_then(|v| v.as_object()) {
        for (name, entry) in phases {
            if entry.get("status").and_then(|s| s.as_str()) == Some("completed") {
                completed.insert(name.clone());
            }
        }
    }
    completed
}

fn resolve_candidate_phase_file(canon_root: &str, active_phase: Option<&str>) -> Option<PathBuf> {
    let root_path = Path::new(canon_root);
    let prompts_dir = root_path.join("prompts");
    let phases_dir = prompts_dir.join("phases");
    if !prompts_dir.exists() || !phases_dir.exists() {
        return None;
    }
    let _ = ensure_non_link_within_root(canon_root, &prompts_dir).ok()?;
    let canon_phases = ensure_non_link_within_root(canon_root, &phases_dir).ok()?;

    if let Some(name) = active_phase {
        if validate_phase_name(name).is_ok() {
            let candidate = canon_phases.join(format!("{name}.md"));
            if candidate.exists() {
                if let Ok(canon_file) = ensure_non_link_within_root(canon_root, &candidate) {
                    return Some(canon_file);
                }
            }
        }
    }

    let completed = load_completed_phase_names(&canon_phases, canon_root);
    let mut md_files: Vec<(String, PathBuf)> = Vec::new();
    if let Ok(entries) = fs::read_dir(&canon_phases) {
        for entry in entries.flatten() {
            let path = entry.path();
            if is_symlink_or_junction(&path) {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            if !is_md_filename(&name) {
                continue;
            }
            let stem = Path::new(&name)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or(&name)
                .to_string();
            md_files.push((stem, path));
        }
    }
    md_files.sort_by(|a, b| {
        a.0.to_lowercase()
            .cmp(&b.0.to_lowercase())
            .then_with(|| a.0.cmp(&b.0))
    });

    for (stem, path) in md_files {
        if !completed.contains(&stem) {
            if let Ok(canon_file) = ensure_non_link_within_root(canon_root, &path) {
                return Some(canon_file);
            }
        }
    }
    None
}

fn select_default_doc(
    canon_root: &str,
    docs: &[ProjectDocItem],
    active_phase: Option<&str>,
) -> Option<String> {
    if docs.is_empty() {
        return None;
    }

    if let Some(phase_file) = resolve_candidate_phase_file(canon_root, active_phase) {
        if let Ok(content) = read_file_lossy_bounded(&phase_file) {
            if let Some(spec) = find_first_spec_reference(&content, docs) {
                return Some(spec);
            }
        }
    }

    let highest_spec = docs
        .iter()
        .filter(|d| d.category == DocCategory::Specs)
        .max_by(|a, b| {
            let a_name = Path::new(&a.path)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or(&a.path);
            let b_name = Path::new(&b.path)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or(&b.path);
            match (leading_number(a_name), leading_number(b_name)) {
                (Some(an), Some(bn)) => an.cmp(&bn).then_with(|| a_name.cmp(b_name)),
                (Some(_), None) => std::cmp::Ordering::Greater,
                (None, Some(_)) => std::cmp::Ordering::Less,
                (None, None) => a_name.cmp(b_name),
            }
        });

    highest_spec
        .or_else(|| docs.first())
        .map(|d| d.path.clone())
}

/// 選択中のプロジェクトの `docs/specs/*.md` と `docs/design/*.md` を列挙し、既定で開く文書を選ぶ。
pub fn list_project_docs(
    root: &str,
    active_phase: Option<&str>,
) -> Result<ProjectDocsListing, UiError> {
    let canon_root = resolve_project_dir(root, &OsFsProbe)?;
    let docs_dir = Path::new(&canon_root).join("docs");
    if !docs_dir.exists() || ensure_non_link_within_root(&canon_root, &docs_dir).is_err() {
        return Ok(ProjectDocsListing {
            project: canon_root,
            docs: Vec::new(),
            default_doc: None,
        });
    }

    let mut docs = Vec::new();
    for (subdir, category) in [
        ("specs", DocCategory::Specs),
        ("design", DocCategory::Design),
    ] {
        let dir = docs_dir.join(subdir);
        if !dir.exists() {
            continue;
        }
        let Ok(canon_dir) = ensure_non_link_within_root(&canon_root, &dir) else {
            continue;
        };
        if !canon_dir.is_dir() {
            continue;
        }
        let Ok(entries) = fs::read_dir(&canon_dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let child = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if !is_md_filename(&name) {
                continue;
            }
            let Ok(canon_file) = ensure_non_link_within_root(&canon_root, &child) else {
                continue;
            };
            let Ok(content) = read_file_lossy_bounded(&canon_file) else {
                continue;
            };
            let (title, checked, total) = extract_title_and_checkboxes(&content, &name);
            docs.push(ProjectDocItem {
                path: format!("docs/{subdir}/{name}"),
                category,
                title,
                checked,
                total,
            });
        }
    }

    docs.sort_by(|a, b| {
        a.category
            .cmp(&b.category)
            .then_with(|| a.path.to_lowercase().cmp(&b.path.to_lowercase()))
            .then_with(|| a.path.cmp(&b.path))
    });

    let default_doc = select_default_doc(&canon_root, &docs, active_phase);

    Ok(ProjectDocsListing {
        project: canon_root,
        docs,
        default_doc,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn write_file(path: &Path, content: &[u8]) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, content).unwrap();
    }

    #[test]
    fn rejects_traversal_absolute_subdir_other_dirs_and_extensions() {
        let tmp = tempdir().unwrap();
        let root = tmp.path().join("proj");
        write_file(&root.join("docs/specs/001_a.md"), b"# A\n");
        write_file(&root.join("docs/design/01_arch.md"), b"# Arch\n");
        write_file(&root.join("docs/specs/sub/nested.md"), b"# Nested\n");
        write_file(&root.join("docs/references/ref.md"), b"# Ref\n");
        write_file(&root.join("docs/specs/note.txt"), b"txt");
        write_file(&root.join("docs/specs/data.json"), b"{}");
        write_file(&root.join("README.md"), b"# Readme\n");
        write_file(&tmp.path().join("secret.md"), b"secret");

        let root_str = root.to_str().unwrap();
        let abs_inside = root.join("docs/specs/001_a.md");
        let rejected = [
            "",
            "docs/specs/../design/01_arch.md",
            "docs/specs/../../secret.md",
            "docs/../docs/specs/001_a.md",
            "docs/specs/./001_a.md",
            abs_inside.to_str().unwrap(),
            r"C:\foo\bar.md",
            "/etc/passwd",
            r"\\server\share\a.md",
            "docs/specs/sub/nested.md",
            "docs/references/ref.md",
            "README.md",
            "docs/specs/note.txt",
            "docs/specs/data.json",
            "docs/specs/001_a.md\n",
        ];

        for path in rejected {
            let err = read_project_doc(root_str, path)
                .expect_err(&format!("expected rejection for {path:?}"));
            assert_eq!(err.code, ErrorCode::PathInvalid, "path={path:?}");
        }

        assert_eq!(
            read_project_doc(root_str, "docs/specs/001_a.md").unwrap(),
            "# A\n"
        );
        assert_eq!(
            read_project_doc(root_str, "docs/design/01_arch.md").unwrap(),
            "# Arch\n"
        );
    }

    #[test]
    fn rejects_files_over_1_mib_and_allows_exact_1_mib() {
        let tmp = tempdir().unwrap();
        let root = tmp.path().join("proj");
        let exact = vec![b'a'; MAX_DOC_BYTES as usize];
        let over = vec![b'b'; MAX_DOC_BYTES as usize + 1];
        write_file(&root.join("docs/specs/001_exact.md"), &exact);
        write_file(&root.join("docs/specs/002_over.md"), &over);

        let root_str = root.to_str().unwrap();
        assert_eq!(
            read_project_doc(root_str, "docs/specs/001_exact.md")
                .unwrap()
                .len(),
            MAX_DOC_BYTES as usize
        );
        let err = read_project_doc(root_str, "docs/specs/002_over.md")
            .expect_err("over 1 MiB must be rejected");
        assert_eq!(err.code, ErrorCode::PathInvalid);

        let listing = list_project_docs(root_str, None).unwrap();
        let paths: Vec<&str> = listing.docs.iter().map(|d| d.path.as_str()).collect();
        assert_eq!(paths, vec!["docs/specs/001_exact.md"]);
    }

    #[test]
    fn replaces_invalid_utf8_bytes() {
        let tmp = tempdir().unwrap();
        let root = tmp.path().join("proj");
        write_file(
            &root.join("docs/specs/001_bad_utf8.md"),
            b"# Title\n\xff\xfeOK",
        );

        let text = read_project_doc(root.to_str().unwrap(), "docs/specs/001_bad_utf8.md").unwrap();
        assert!(text.contains('\u{FFFD}'));
        assert!(text.ends_with("OK"));
    }

    #[cfg(windows)]
    #[test]
    fn rejects_junction_directories() {
        let tmp = tempdir().unwrap();
        let outside = tmp.path().join("outside");
        write_file(&outside.join("leak.md"), b"# Leak\n");

        let root = tmp.path().join("proj");
        fs::create_dir_all(root.join("docs")).unwrap();
        junction::create(&outside, root.join("docs/specs")).unwrap();

        let root_str = root.to_str().unwrap();
        let err = read_project_doc(root_str, "docs/specs/leak.md")
            .expect_err("junction specs dir must be rejected");
        assert_eq!(err.code, ErrorCode::PathOutsideRoot);

        let listing = list_project_docs(root_str, None).unwrap();
        assert!(listing.docs.is_empty());

        // Also test docs itself being a junction.
        let root2 = tmp.path().join("proj2");
        fs::create_dir_all(&root2).unwrap();
        let outside_docs = tmp.path().join("outside_docs");
        write_file(&outside_docs.join("specs/leak.md"), b"# Leak\n");
        junction::create(&outside_docs, root2.join("docs")).unwrap();

        let root2_str = root2.to_str().unwrap();
        let err2 = read_project_doc(root2_str, "docs/specs/leak.md")
            .expect_err("junction docs dir must be rejected");
        assert_eq!(err2.code, ErrorCode::PathOutsideRoot);
        assert!(list_project_docs(root2_str, None).unwrap().docs.is_empty());
    }

    #[test]
    fn extracts_title_and_counts_checkboxes_outside_code_fences() {
        let tmp = tempdir().unwrap();
        let root = tmp.path().join("proj");
        let md = "\
```markdown
# Fake Heading
- [x] ignored
```

# Real Title #

- [x] done one
- [X] done two
- [ ] todo one
* [ ] todo two
";
        write_file(&root.join("docs/specs/001_sample.md"), md.as_bytes());
        write_file(&root.join("docs/specs/002_no_heading.md"), b"just text\n");

        let listing = list_project_docs(root.to_str().unwrap(), None).unwrap();
        assert_eq!(listing.docs.len(), 2);
        assert_eq!(listing.docs[0].title, "Real Title");
        assert_eq!(listing.docs[0].checked, 2);
        assert_eq!(listing.docs[0].total, 4);
        assert_eq!(listing.docs[1].title, "002_no_heading");
        assert_eq!(listing.docs[1].checked, 0);
        assert_eq!(listing.docs[1].total, 0);
    }

    #[test]
    fn selects_default_doc_from_active_phase_next_phase_or_max_number() {
        let tmp = tempdir().unwrap();
        let root = tmp.path().join("proj");
        write_file(&root.join("docs/specs/009_old.md"), b"# Old\n");
        write_file(&root.join("docs/specs/022_dash.md"), b"# Dash\n");
        write_file(&root.join("docs/specs/100_big.md"), b"# Big\n");
        write_file(&root.join("docs/design/01_overview.md"), b"# Overview\n");

        write_file(
            &root.join("prompts/phases/01_first.md"),
            b"see `docs/specs/009_old.md` and `docs/specs/022_dash.md`\n",
        );
        write_file(
            &root.join("prompts/phases/02_second.md"),
            b"ref docs/specs/022_dash.md then docs/specs/009_old.md\n",
        );
        write_file(
            &root.join("prompts/phases/completed.json"),
            br#"{"version":1,"phases":{"01_first":{"status":"completed"}}}"#,
        );

        let root_str = root.to_str().unwrap();

        // Active phase explicitly specified picks its first referenced spec.
        let active = list_project_docs(root_str, Some("01_first")).unwrap();
        assert_eq!(active.default_doc.as_deref(), Some("docs/specs/009_old.md"));

        // Without active phase, picks first non-completed phase (02_second).
        let next = list_project_docs(root_str, None).unwrap();
        assert_eq!(next.default_doc.as_deref(), Some("docs/specs/022_dash.md"));

        // When all phases are completed, picks highest numeric prefix (100_big > 022_dash > 009_old).
        write_file(
            &root.join("prompts/phases/completed.json"),
            br#"{"version":1,"phases":{"01_first":{"status":"completed"},"02_second":{"status":"completed"}}}"#,
        );
        let fallback = list_project_docs(root_str, None).unwrap();
        assert_eq!(
            fallback.default_doc.as_deref(),
            Some("docs/specs/100_big.md")
        );
    }
}
