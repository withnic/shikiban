use std::collections::HashSet;

use shikiban_core::error::ErrorCode;
use shikiban_core::path_policy::FsProbe;
use shikiban_core::state::{
    build_project_list, validate_state, AppState, ProjectEntry, MAX_PROJECTS,
};

#[derive(Default)]
struct DirProbe {
    dirs: HashSet<String>,
}

impl DirProbe {
    fn add_dir(&mut self, path: &str) {
        self.dirs.insert(path.to_lowercase());
    }
}

impl FsProbe for DirProbe {
    fn canonicalize(&self, path: &str) -> Result<String, String> {
        if self.dirs.contains(&path.to_lowercase()) {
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
fn setup_defaults_distinguish_new_from_init_and_keep_agent_selection() {
    let mut state = AppState::default();
    assert!(state.set_default_agent("codex"));
    assert!(!state.set_default_agent("codex"));
    assert!(!state.set_default_agent(""));
    state.update_new_defaults_for_setup(Some(r"C:\work"), "rust-cli");
    assert_eq!(state.new_defaults.parent, r"C:\work");
    assert_eq!(state.new_defaults.preset, "rust-cli");
    state.update_new_defaults_for_setup(None, "go-cli");
    assert_eq!(state.new_defaults.parent, r"C:\work");
    assert_eq!(state.new_defaults.preset, "go-cli");
    assert!(state.new_defaults.preset_chosen, "saved from 011 on");
    assert_eq!(state.new_defaults.agent, "codex");
    state.new_defaults.parent = r"\\server\share".into();
    assert!(validate_state(&state)
        .unwrap_err()
        .contains("new_defaults.parent"));
}

#[test]
fn upsert_adds_updates_case_insensitively_and_enforces_limit() {
    let mut state = AppState::default();

    state
        .upsert_project(r"C:\Users\me\projects\Alpha", "2026-11-28T07:00:00Z")
        .expect("add alpha");
    assert_eq!(state.projects.len(), 1);
    assert_eq!(state.projects[0].added_at, "2026-11-28T07:00:00Z");
    assert_eq!(state.projects[0].last_opened_at, "2026-11-28T07:00:00Z");

    // Re-adding same path with different case updates existing entry without duplicating
    state
        .upsert_project(r"c:\users\me\projects\alpha\", "2026-11-28T08:00:00Z")
        .expect("update alpha");
    assert_eq!(state.projects.len(), 1);
    assert_eq!(state.projects[0].added_at, "2026-11-28T07:00:00Z");
    assert_eq!(state.projects[0].last_opened_at, "2026-11-28T08:00:00Z");

    // Fill up to MAX_PROJECTS
    for i in 1..MAX_PROJECTS {
        state
            .upsert_project(&format!(r"C:\ws\p{i:03}"), "2026-11-28T07:00:00Z")
            .expect("within limit");
    }
    assert_eq!(state.projects.len(), MAX_PROJECTS);

    // Updating an existing entry still works at the limit
    state
        .upsert_project(r"C:\ws\p001", "2026-11-28T09:00:00Z")
        .expect("update existing at limit");

    // 501st distinct project is rejected
    let err = state
        .upsert_project(r"C:\ws\overflow", "2026-11-28T09:00:00Z")
        .expect_err("exceeding 500 projects must fail");
    assert_eq!(err.code, ErrorCode::ProjectLimitReached);
}

#[test]
fn select_and_remove_update_state() {
    let mut state = AppState::default();

    state
        .select_project(r"C:\ws\app1", "2026-11-28T07:00:00Z")
        .expect("select registers project");
    assert_eq!(state.selected.as_deref(), Some(r"C:\ws\app1"));
    assert_eq!(state.projects.len(), 1);

    assert!(state.remove_project(r"c:\ws\APP1"));
    assert!(state.projects.is_empty());
    assert_eq!(state.selected, None);
    assert!(!state.remove_project(r"C:\ws\app1"));
}

#[test]
fn build_project_list_orders_registered_by_last_opened_then_workspace_by_name() {
    let mut state = AppState::default();
    state
        .upsert_project(r"C:\ws\older", "2026-11-28T06:00:00Z")
        .unwrap();
    state
        .upsert_project(r"C:\ws\newest", "2026-11-28T09:00:00Z")
        .unwrap();
    state
        .upsert_project(r"C:\ws\missing_app", "2026-11-28T07:30:00Z")
        .unwrap();

    let mut probe = DirProbe::default();
    probe.add_dir(r"C:\ws\older");
    probe.add_dir(r"C:\ws\newest");
    probe.add_dir(r"C:\ws\zebra");
    probe.add_dir(r"C:\ws\alpha");

    let workspace = vec![
        r"C:\ws\zebra".to_string(),
        r"C:\ws\OLDER".to_string(), // duplicate of registered (different case)
        r"C:\ws\alpha".to_string(),
        r"C:\ws\alpha".to_string(), // duplicate within workspace list
    ];

    let list = build_project_list(&state, &workspace, &probe);
    let summary: Vec<(&str, bool, bool)> = list
        .iter()
        .map(|p| (p.name.as_str(), p.registered, p.missing))
        .collect();

    assert_eq!(
        summary,
        vec![
            ("newest", true, false),
            ("missing_app", true, true),
            ("older", true, false),
            ("alpha", false, false),
            ("zebra", false, false),
        ]
    );
}

#[test]
fn validate_state_rejects_unc_duplicates_and_overflow() {
    let valid = AppState {
        projects: vec![ProjectEntry {
            path: r"C:\ws\ok".to_string(),
            added_at: "2026-11-28T07:00:00Z".to_string(),
            last_opened_at: "2026-11-28T07:00:00Z".to_string(),
        }],
        selected: Some(r"C:\ws\ok".to_string()),
        ..AppState::default()
    };
    assert!(validate_state(&valid).is_ok());

    let mut unc_state = AppState::default();
    unc_state.projects.push(ProjectEntry {
        path: r"\\evil\share\app".to_string(),
        added_at: "2026-11-28T07:00:00Z".to_string(),
        last_opened_at: "2026-11-28T07:00:00Z".to_string(),
    });
    assert!(validate_state(&unc_state).is_err());

    let unc_selected = AppState {
        selected: Some(r"\\evil\share\app".to_string()),
        ..AppState::default()
    };
    assert!(validate_state(&unc_selected).is_err());

    let mut dup_state = AppState::default();
    dup_state.projects.push(ProjectEntry {
        path: r"C:\ws\App".to_string(),
        added_at: "2026-11-28T07:00:00Z".to_string(),
        last_opened_at: "2026-11-28T07:00:00Z".to_string(),
    });
    dup_state.projects.push(ProjectEntry {
        path: r"c:\ws\app\".to_string(),
        added_at: "2026-11-28T07:00:00Z".to_string(),
        last_opened_at: "2026-11-28T07:00:00Z".to_string(),
    });
    assert!(validate_state(&dup_state).is_err());

    let mut overflow_state = AppState::default();
    for i in 0..=MAX_PROJECTS {
        overflow_state.projects.push(ProjectEntry {
            path: format!(r"C:\ws\p{i:03}"),
            added_at: "2026-11-28T07:00:00Z".to_string(),
            last_opened_at: "2026-11-28T07:00:00Z".to_string(),
        });
    }
    assert!(validate_state(&overflow_state).is_err());
}

#[test]
fn build_project_list_never_probes_unc_paths() {
    struct PanicOnUncProbe;
    impl FsProbe for PanicOnUncProbe {
        fn canonicalize(&self, _path: &str) -> Result<String, String> {
            Err("unused".to_string())
        }
        fn exists(&self, _path: &str) -> bool {
            false
        }
        fn is_file(&self, _path: &str) -> bool {
            false
        }
        fn is_dir(&self, path: &str) -> bool {
            assert!(!path.starts_with(r"\\"), "UNC must never be probed: {path}");
            false
        }
    }

    let mut state = AppState::default();
    state.projects.push(ProjectEntry {
        path: r"\\evil\share\app".to_string(),
        added_at: "2026-11-28T07:00:00Z".to_string(),
        last_opened_at: "2026-11-28T07:00:00Z".to_string(),
    });
    let list = build_project_list(&state, &[], &PanicOnUncProbe);
    assert_eq!(list.len(), 1);
    assert!(list[0].missing);
}

#[test]
fn remembers_run_roles_and_notify_without_persisting_per_run_permissions() {
    use shikiban_core::reifu::RunOptions;
    use shikiban_core::state::RunDefaults;

    let mut defaults = RunDefaults::default();
    assert!(defaults.no_review);
    let deserialized_empty: RunDefaults = serde_json::from_str("{}").unwrap();
    assert!(deserialized_empty.no_review);
    let mut options = RunOptions {
        implementer: "gemini".into(),
        reviewer: Some("codex".into()),
        no_review: false,
        resume: true,
        allow_dirty: true,
        notify: false,
        timeout_minutes: None,
        phase: None,
    };
    defaults.remember(&options);
    assert_eq!(defaults.implementer, "gemini");
    assert_eq!(defaults.reviewer, "codex");
    assert!(!defaults.notify);
    let json = serde_json::to_value(&defaults).unwrap();
    assert!(json.get("resume").is_none());
    assert!(json.get("allow_dirty").is_none());
    options.reviewer = None;
    defaults.remember(&options);
    assert_eq!(defaults.reviewer, "gemini");
    options.no_review = true;
    defaults.remember(&options);
    assert!(defaults.no_review);
    assert!(defaults.reviewer.is_empty());
}

#[test]
fn new_defaults_saved_before_011_are_not_chosen() {
    let defaults: shikiban_core::state::NewDefaults =
        serde_json::from_str(r#"{"parent":"C:/w","preset":"rust-cli","agent":"codex"}"#).unwrap();
    assert!(!defaults.preset_chosen);
}

#[test]
fn formats_bare_hub_worktree_display_names_for_registered_and_workspace_items() {
    struct BareProbe;
    impl FsProbe for BareProbe {
        fn canonicalize(&self, path: &str) -> Result<String, String> {
            Ok(path.to_string())
        }
        fn exists(&self, path: &str) -> bool {
            self.is_dir(path)
        }
        fn is_file(&self, _path: &str) -> bool {
            false
        }
        fn is_dir(&self, path: &str) -> bool {
            let lower = path.to_lowercase();
            lower == r"c:\ws\myhub\.bare"
                || lower == r"c:\ws\myhub\main"
                || lower == r"c:\ws\myhub\worktrees\feat-a"
                || lower == r"c:\ws\plain"
        }
    }

    let mut state = AppState::default();
    state
        .upsert_project(r"C:\ws\myhub\main", "2026-12-29T10:00:00Z")
        .unwrap();
    let list = build_project_list(
        &state,
        &[
            r"C:\ws\myhub\worktrees\feat-a".to_string(),
            r"C:\ws\plain".to_string(),
        ],
        &BareProbe,
    );
    let name_of = |path: &str| list.iter().find(|p| p.path == path).unwrap().name.as_str();
    assert_eq!(name_of(r"C:\ws\myhub\main"), "myhub / main");
    assert_eq!(name_of(r"C:\ws\myhub\worktrees\feat-a"), "myhub / feat-a");
    assert_eq!(name_of(r"C:\ws\plain"), "plain");
}
