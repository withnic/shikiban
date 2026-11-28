use std::fs;

use shikiban_core::config::{Config, LauncherKind};
use shikiban_core::error::ErrorCode;
use shikiban_core::state::AppState;
use shikiban_infra::fs::OsFsProbe;
use shikiban_infra::store::{ConfigStore, StateStore};
use tempfile::tempdir;

#[test]
fn config_store_returns_defaults_when_missing() {
    let dir = tempdir().expect("tempdir");
    let mut store = ConfigStore::new(dir.path());
    let cfg = store.load(&OsFsProbe).expect("load default");
    assert_eq!(cfg, Config::default());
    assert!(!store.config_path().exists());
    assert!(!store.is_broken());
}

#[test]
fn config_store_refuses_to_overwrite_broken_config() {
    let dir = tempdir().expect("tempdir");
    let mut store = ConfigStore::new(dir.path());
    let broken_text = "version = 1\n[general\nbroken = true\n";
    fs::write(store.config_path(), broken_text).expect("write broken config");

    let err = store.load(&OsFsProbe).expect_err("broken config must fail");
    assert_eq!(err.code, ErrorCode::ConfigInvalid);
    assert!(store.is_broken());

    // Saving while broken must be refused and original file must remain intact
    let save_err = store
        .save(&Config::default(), &OsFsProbe)
        .expect_err("save must be refused when broken");
    assert_eq!(save_err.code, ErrorCode::ConfigInvalid);
    let on_disk = fs::read_to_string(store.config_path()).expect("read broken file");
    assert_eq!(on_disk, broken_text);

    // Once user fixes the file and reloads, saving succeeds again
    fs::write(store.config_path(), "version = 1\n").expect("fix config");
    let reloaded = store.load(&OsFsProbe).expect("reload fixed config");
    assert!(!store.is_broken());
    assert_eq!(reloaded, Config::default());
    store
        .save(&reloaded, &OsFsProbe)
        .expect("save after fix succeeds");
}

#[test]
fn config_store_saves_atomically_utf8_no_bom_lf_without_leftover_tmp() {
    let dir = tempdir().expect("tempdir");
    let ws = tempdir().expect("workspace tempdir");
    let ws_canon = dunce::canonicalize(ws.path())
        .expect("canon ws")
        .to_string_lossy()
        .into_owned();

    let mut store = ConfigStore::new(dir.path());
    let mut cfg = Config::default();
    cfg.general.launcher = LauncherKind::Console;
    cfg.general.workspace_dirs = vec![ws_canon];
    cfg.agents[0].enabled = false;

    store.save(&cfg, &OsFsProbe).expect("first save");
    // Save a second time to verify atomic replacement of existing file
    cfg.prompts.phase0 = "Custom phase0".to_string();
    store.save(&cfg, &OsFsProbe).expect("second save");

    let bytes = fs::read(store.config_path()).expect("read raw bytes");
    assert!(
        !bytes.starts_with(&[0xEF, 0xBB, 0xBF]),
        "config.toml must not have UTF-8 BOM"
    );
    assert!(
        !bytes.contains(&b'\r'),
        "config.toml must use LF line endings only"
    );

    // Verify no leftover temp files exist
    let entries: Vec<String> = fs::read_dir(dir.path())
        .expect("read_dir")
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(entries, vec!["config.toml"]);

    let reloaded = store.load(&OsFsProbe).expect("reload saved config");
    assert_eq!(reloaded, cfg);
}

#[test]
fn state_store_defaults_broken_warning_and_atomic_round_trip() {
    let dir = tempdir().expect("tempdir");
    let store = StateStore::new(dir.path());

    // Missing file -> empty state without warning
    let initial = store.load();
    assert_eq!(initial.state, AppState::default());
    assert!(initial.warning.is_none());

    // Corrupted JSON -> empty state with warning
    fs::write(store.state_path(), "{not valid json").expect("write broken state");
    let broken = store.load();
    assert_eq!(broken.state, AppState::default());
    assert!(broken.warning.is_some());

    // Unsupported version -> empty state with warning
    fs::write(store.state_path(), r#"{"version": 99}"#).expect("write bad version");
    let bad_ver = store.load();
    assert_eq!(bad_ver.state, AppState::default());
    assert!(bad_ver.warning.is_some());

    // Save & reload round-trip, BOM-free LF, no leftover temp files
    let mut state = AppState::default();
    state
        .select_project(r"C:\Users\me\projects\demo", "2026-11-28T08:00:00Z")
        .expect("select");
    store.save(&state).expect("save state");
    store.save(&state).expect("overwrite state");

    let bytes = fs::read(store.state_path()).expect("read state bytes");
    assert!(
        !bytes.starts_with(&[0xEF, 0xBB, 0xBF]),
        "state.json must not have UTF-8 BOM"
    );
    assert!(
        !bytes.contains(&b'\r'),
        "state.json must use LF line endings only"
    );

    let entries: Vec<String> = fs::read_dir(dir.path())
        .expect("read_dir")
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(entries, vec!["state.json"]);

    let reloaded = store.load();
    assert!(reloaded.warning.is_none());
    assert_eq!(reloaded.state, state);

    // State with UNC path -> rejected with warning (prevents network probing on startup)
    fs::write(
        store.state_path(),
        r#"{"version":1,"projects":[{"path":"\\\\evil\\share\\app","added_at":"2026-11-28T00:00:00Z","last_opened_at":"2026-11-28T00:00:00Z"}]}"#,
    )
    .expect("write unc state");
    let unc_loaded = store.load();
    assert_eq!(unc_loaded.state, AppState::default());
    assert!(unc_loaded.warning.is_some());

    // State with duplicate project keys -> rejected with warning
    fs::write(
        store.state_path(),
        r#"{"version":1,"projects":[{"path":"C:\\ws\\App","added_at":"2026-11-28T00:00:00Z","last_opened_at":"2026-11-28T00:00:00Z"},{"path":"c:\\ws\\app","added_at":"2026-11-28T00:00:00Z","last_opened_at":"2026-11-28T00:00:00Z"}]}"#,
    )
    .expect("write dup state");
    let dup_loaded = store.load();
    assert_eq!(dup_loaded.state, AppState::default());
    assert!(dup_loaded.warning.is_some());
}
