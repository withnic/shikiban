use std::collections::HashMap;

use shikiban_core::error::ErrorCode;
use shikiban_core::executables::{known_locations, InstallLocation};
use shikiban_core::setup::{
    append_to_user_path, build_git_config_get_args, build_git_config_set_args,
    build_npm_install_args, build_rustup_toolchain_args, build_vswhere_args,
    build_winget_install_args, classify_reifu_zip_entry, compose_process_path, evaluate_setup,
    expand_windows_env_vars, find_checksum_for_asset, has_missing_required, is_allowed_reifu_host,
    is_winget_success_exit_code, required_items_for_preset, resolve_redirect_url,
    select_reifu_release_assets, setup_item_spec, validate_git_user_email, validate_git_user_name,
    validate_reifu_download_url, AgentProbe, GitConfigKey, GitIdentityProbe, InstallMethod,
    NodeProbe, ReifuArch, RustProbe, SetupItemId, SetupItemStatus, SetupProbeResult,
    SetupRequirement, WingetPackage, ZipEntryAction, MAX_GIT_IDENTITY_LEN, NPM_PACKAGE_CODEX,
    NPM_PACKAGE_GEMINI, NPM_UNAVAILABLE_REASON, SETUP_ITEMS, VS_BUILD_TOOLS_OVERRIDE,
    WINGET_EXIT_ALREADY_INSTALLED, WINGET_UNAVAILABLE_REASON,
};

fn complete_probe() -> SetupProbeResult {
    SetupProbeResult {
        gemini_api_key_present: false,
        winget_path: Some(r"C:\Local\Microsoft\WindowsApps\winget.exe".into()),
        git_path: Some(r"C:\Program Files\Git\cmd\git.exe".into()),
        git_identity: GitIdentityProbe {
            name: Some("Alice".into()),
            email: Some("alice@example.com".into()),
        },
        reifu_path: Some(r"C:\Local\Programs\reifu\reifu.exe".into()),
        agents: vec![
            AgentProbe {
                id: "claude".into(),
                enabled: true,
                path: Some(r"C:\Tools\claude.exe".into()),
            },
            AgentProbe {
                id: "codex".into(),
                enabled: true,
                path: None,
            },
            AgentProbe {
                id: "antigravity".into(),
                enabled: true,
                path: None,
            },
            AgentProbe {
                id: "gemini".into(),
                enabled: true,
                path: None,
            },
        ],
        rust: RustProbe {
            cargo_path: Some(r"C:\Users\me\.cargo\bin\cargo.exe".into()),
            rustup_path: Some(r"C:\Users\me\.cargo\bin\rustup.exe".into()),
            has_msvc_tools: true,
        },
        go_path: Some(r"C:\Program Files\Go\bin\go.exe".into()),
        node: NodeProbe {
            node_path: Some(r"C:\Program Files\nodejs\node.exe".into()),
            npm_path: Some(r"C:\Program Files\nodejs\npm.cmd".into()),
        },
        wt_path: Some(r"C:\Local\Microsoft\WindowsApps\wt.exe".into()),
    }
}

#[test]
fn setup_items_table_matches_spec_ids_requirements_and_methods() {
    assert_eq!(SETUP_ITEMS.len(), 11);
    assert_eq!(
        setup_item_spec(SetupItemId::Git).install,
        InstallMethod::Winget(WingetPackage::Git)
    );
    assert_eq!(
        setup_item_spec(SetupItemId::GitIdentity).requirement,
        SetupRequirement::Required
    );
    assert_eq!(
        setup_item_spec(SetupItemId::Reifu).install,
        InstallMethod::ReifuRelease
    );
    assert_eq!(
        setup_item_spec(SetupItemId::AgentCodex).install,
        InstallMethod::NpmGlobal {
            package: NPM_PACKAGE_CODEX
        }
    );
    assert_eq!(
        build_npm_install_args(NPM_PACKAGE_CODEX),
        ["install", "-g", "@openai/codex"]
    );
    assert_eq!(
        setup_item_spec(SetupItemId::AgentGemini).install,
        InstallMethod::NpmGlobal {
            package: NPM_PACKAGE_GEMINI
        }
    );
    assert_eq!(
        setup_item_spec(SetupItemId::Rust).install,
        InstallMethod::RustToolchain
    );

    assert_eq!(
        required_items_for_preset("rust-cli"),
        vec![SetupItemId::Rust]
    );
    assert_eq!(required_items_for_preset("go-cli"), vec![SetupItemId::Go]);
    assert_eq!(
        required_items_for_preset("ts-web"),
        vec![SetupItemId::NodeJs]
    );
    assert_eq!(
        required_items_for_preset("ts-electron"),
        vec![SetupItemId::NodeJs]
    );
    assert!(required_items_for_preset("minimal").is_empty());
    assert!(required_items_for_preset("custom-preset").is_empty());
}

#[test]
fn evaluates_item_statuses_ok_missing_and_unavailable() {
    // すべて揃っていれば全行 ok で必須不足なし（未導入のエージェントは missing）。
    let report = evaluate_setup(&complete_probe());
    assert!(!report.has_missing_required);
    assert!(report.winget_available);
    assert!(report.npm_available);
    let status_of = |id| {
        report
            .items
            .iter()
            .find(|item| item.id == id)
            .unwrap()
            .status
    };
    assert_eq!(status_of(SetupItemId::Git), SetupItemStatus::Ok);
    assert_eq!(status_of(SetupItemId::GitIdentity), SetupItemStatus::Ok);
    assert_eq!(status_of(SetupItemId::Reifu), SetupItemStatus::Ok);
    assert_eq!(status_of(SetupItemId::AgentClaude), SetupItemStatus::Ok);
    assert_eq!(status_of(SetupItemId::AgentCodex), SetupItemStatus::Missing);
    assert_eq!(
        status_of(SetupItemId::AgentGemini),
        SetupItemStatus::Missing
    );
    assert_eq!(status_of(SetupItemId::Rust), SetupItemStatus::Ok);
    assert_eq!(status_of(SetupItemId::Go), SetupItemStatus::Ok);
    assert_eq!(status_of(SetupItemId::NodeJs), SetupItemStatus::Ok);
    assert_eq!(status_of(SetupItemId::WindowsTerminal), SetupItemStatus::Ok);

    // winget なし・npm なし・ツール全欠落時の判定
    let empty_report = evaluate_setup(&SetupProbeResult {
        gemini_api_key_present: true,
        ..SetupProbeResult::default()
    });
    assert!(empty_report.has_missing_required);
    assert!(!empty_report.winget_available);
    assert!(!empty_report.npm_available);

    let row = |id| empty_report.items.iter().find(|i| i.id == id).unwrap();
    assert_eq!(row(SetupItemId::Git).status, SetupItemStatus::Unavailable);
    assert_eq!(
        row(SetupItemId::Git).reason.as_deref(),
        Some(WINGET_UNAVAILABLE_REASON)
    );
    assert_eq!(
        row(SetupItemId::GitIdentity).status,
        SetupItemStatus::Unavailable
    );
    // reifu は GitHub Releases から取得するので winget なしでも missing
    assert_eq!(row(SetupItemId::Reifu).status, SetupItemStatus::Missing);
    assert_eq!(
        row(SetupItemId::AgentClaude).status,
        SetupItemStatus::Unavailable
    );
    assert_eq!(
        row(SetupItemId::AgentGemini).status,
        SetupItemStatus::Unavailable
    );
    assert_eq!(
        row(SetupItemId::AgentGemini).reason.as_deref(),
        Some(NPM_UNAVAILABLE_REASON)
    );
    assert_eq!(row(SetupItemId::Rust).status, SetupItemStatus::Unavailable);
    assert_eq!(row(SetupItemId::Go).status, SetupItemStatus::Unavailable);
    assert_eq!(
        row(SetupItemId::NodeJs).status,
        SetupItemStatus::Unavailable
    );
    assert_eq!(
        row(SetupItemId::WindowsTerminal).status,
        SetupItemStatus::Unavailable
    );

    // Rust: cargo と rustup はあるが MSVC ツールがなければ missing（winget あり）
    let mut no_msvc = complete_probe();
    no_msvc.rust.has_msvc_tools = false;
    let rust_row = evaluate_setup(&no_msvc)
        .items
        .into_iter()
        .find(|i| i.id == SetupItemId::Rust)
        .unwrap();
    assert_eq!(rust_row.status, SetupItemStatus::Missing);

    // Rust: rustup と MSVC があり cargo だけ欠けている場合、winget なしでも rustup で入れられるので missing
    let mut only_cargo_missing = complete_probe();
    only_cargo_missing.winget_path = None;
    only_cargo_missing.rust.cargo_path = None;
    let rust_row2 = evaluate_setup(&only_cargo_missing)
        .items
        .into_iter()
        .find(|i| i.id == SetupItemId::Rust)
        .unwrap();
    assert_eq!(rust_row2.status, SetupItemStatus::Missing);

    // Node.js: node だけあって npm がない場合は missing（かつ Gemini は unavailable）
    let mut no_npm = complete_probe();
    no_npm.node.npm_path = None;
    let no_npm_report = evaluate_setup(&no_npm);
    assert_eq!(
        no_npm_report
            .items
            .iter()
            .find(|i| i.id == SetupItemId::NodeJs)
            .unwrap()
            .status,
        SetupItemStatus::Missing
    );
    assert_eq!(
        no_npm_report
            .items
            .iter()
            .find(|i| i.id == SetupItemId::AgentGemini)
            .unwrap()
            .status,
        SetupItemStatus::Unavailable
    );
}

#[test]
fn determines_required_missing_and_enabled_agent_rule() {
    // 任意項目が全部欠けていても、必須項目と有効エージェント 1 つがあれば必須不足は false
    let mut minimal_ok = complete_probe();
    minimal_ok.rust = RustProbe::default();
    minimal_ok.go_path = None;
    minimal_ok.node = NodeProbe::default();
    minimal_ok.wt_path = None;
    let report = evaluate_setup(&minimal_ok);
    assert!(!report.has_missing_required);

    // エージェントが見つかっても enabled = false なら必須を満たさない
    let mut disabled_only = minimal_ok.clone();
    disabled_only.agents[0].enabled = false;
    let report_disabled = evaluate_setup(&disabled_only);
    assert!(report_disabled.has_missing_required);
    assert!(has_missing_required(
        &report_disabled.items,
        &disabled_only.agents
    ));

    // カスタムエージェントが有効かつ見つかれば必須を満たす
    let mut custom_agent = disabled_only.clone();
    custom_agent.agents.push(AgentProbe {
        id: "my-agent".into(),
        enabled: true,
        path: Some(r"C:\Tools\my-agent.exe".into()),
    });
    assert!(!evaluate_setup(&custom_agent).has_missing_required);

    // Git / GitIdentity / Reifu のいずれかが欠けていれば必須不足は true
    for missing_case in ["git", "git_name", "git_email", "reifu"] {
        let mut p = minimal_ok.clone();
        match missing_case {
            "git" => p.git_path = None,
            "git_name" => p.git_identity.name = Some("   ".into()),
            "git_email" => p.git_identity.email = None,
            "reifu" => p.reifu_path = None,
            _ => unreachable!(),
        }
        assert!(
            evaluate_setup(&p).has_missing_required,
            "expected missing required for case {missing_case}"
        );
    }
}

#[test]
fn builds_winget_args_override_and_checks_success_exit_codes() {
    let cases = [
        (WingetPackage::Git, "Git.Git"),
        (WingetPackage::ClaudeCode, "Anthropic.ClaudeCode"),
        (WingetPackage::Antigravity, "Google.AntigravityCLI"),
        (WingetPackage::Rustup, "Rustlang.Rustup"),
        (WingetPackage::Go, "GoLang.Go"),
        (WingetPackage::NodeJsLts, "OpenJS.NodeJS.LTS"),
        (WingetPackage::WindowsTerminal, "Microsoft.WindowsTerminal"),
    ];

    for (pkg, expected_id) in cases {
        assert_eq!(
            build_winget_install_args(pkg),
            vec![
                "install",
                "--id",
                expected_id,
                "--exact",
                "--source",
                "winget",
                "--accept-package-agreements",
                "--accept-source-agreements",
                "--disable-interactivity",
            ]
        );
    }

    assert_eq!(
        build_winget_install_args(WingetPackage::VsBuildTools),
        vec![
            "install",
            "--id",
            "Microsoft.VisualStudio.2022.BuildTools",
            "--exact",
            "--source",
            "winget",
            "--accept-package-agreements",
            "--accept-source-agreements",
            "--disable-interactivity",
            "--override",
            VS_BUILD_TOOLS_OVERRIDE,
        ]
    );

    assert_eq!(WINGET_EXIT_ALREADY_INSTALLED, 0x8A15002B_u32 as i32);
    assert!(is_winget_success_exit_code(Some(0)));
    assert!(is_winget_success_exit_code(Some(-1_978_335_189)));
    assert!(!is_winget_success_exit_code(Some(1)));
    assert!(!is_winget_success_exit_code(Some(-1)));
    assert!(!is_winget_success_exit_code(None));

    assert_eq!(
        build_npm_install_args(NPM_PACKAGE_GEMINI),
        vec!["install", "-g", "@google/gemini-cli"]
    );
    assert_eq!(
        build_rustup_toolchain_args(),
        vec![
            "toolchain",
            "install",
            "stable",
            "--profile",
            "minimal",
            "-c",
            "rustfmt",
            "-c",
            "clippy",
        ]
    );
    assert_eq!(
        build_vswhere_args(),
        vec![
            "-latest",
            "-products",
            "*",
            "-requires",
            "Microsoft.VisualStudio.Component.VC.Tools.x86.x64",
            "-property",
            "installationPath",
        ]
    );
}

#[test]
fn validates_git_identity_and_builds_global_config_args() {
    assert_eq!(
        validate_git_user_name("  Taro Yamada  ").unwrap(),
        "Taro Yamada"
    );
    assert_eq!(
        validate_git_user_name(&"あ".repeat(MAX_GIT_IDENTITY_LEN))
            .unwrap()
            .chars()
            .count(),
        MAX_GIT_IDENTITY_LEN
    );
    assert_eq!(
        validate_git_user_email(" 123+user@users.noreply.github.com ").unwrap(),
        "123+user@users.noreply.github.com"
    );

    // 異常系: 空・空白・201 文字・改行・NUL
    assert_eq!(
        validate_git_user_name("").unwrap_err().code,
        ErrorCode::GitFailed
    );
    assert_eq!(
        validate_git_user_name("   \t ").unwrap_err().code,
        ErrorCode::GitFailed
    );
    assert_eq!(
        validate_git_user_name(&"a".repeat(MAX_GIT_IDENTITY_LEN + 1))
            .unwrap_err()
            .code,
        ErrorCode::GitFailed
    );
    assert_eq!(
        validate_git_user_name("Alice\nBob").unwrap_err().code,
        ErrorCode::UnsafeArgument
    );
    assert_eq!(
        validate_git_user_name("Alice\r").unwrap_err().code,
        ErrorCode::UnsafeArgument
    );
    assert_eq!(
        validate_git_user_name("Alice\0").unwrap_err().code,
        ErrorCode::UnsafeArgument
    );

    // メールアドレス異常系: @ なし・@ が 2 つ・前後が空・201 文字・改行
    for bad_email in [
        "",
        "   ",
        "no-at-sign",
        "a@b@c.com",
        "@example.com",
        "user@",
        "@",
    ] {
        assert_eq!(
            validate_git_user_email(bad_email).unwrap_err().code,
            ErrorCode::GitFailed,
            "expected failure for email: {bad_email:?}"
        );
    }
    let long_email = format!("{}@b.com", "a".repeat(MAX_GIT_IDENTITY_LEN));
    assert_eq!(
        validate_git_user_email(&long_email).unwrap_err().code,
        ErrorCode::GitFailed
    );
    assert_eq!(
        validate_git_user_email("a@b.com\n").unwrap_err().code,
        ErrorCode::UnsafeArgument
    );

    assert_eq!(
        build_git_config_get_args(GitConfigKey::UserName),
        vec!["config", "--global", "--get", "user.name"]
    );
    assert_eq!(
        build_git_config_get_args(GitConfigKey::UserEmail),
        vec!["config", "--global", "--get", "user.email"]
    );
    assert_eq!(
        build_git_config_set_args(GitConfigKey::UserName, "  Alice  ").unwrap(),
        vec!["config", "--global", "user.name", "Alice"]
    );
    assert_eq!(
        build_git_config_set_args(GitConfigKey::UserEmail, "  alice@example.com  ").unwrap(),
        vec!["config", "--global", "user.email", "alice@example.com"]
    );
    assert!(build_git_config_set_args(GitConfigKey::UserEmail, "invalid").is_err());
}

#[test]
fn selects_reifu_release_assets_parses_checksums_and_validates_hosts_and_zip_entries() {
    let release_json = r#"{
        "tag_name": "v0.9.0",
        "assets": [
            {
                "name": "reifu_0.9.0_linux_amd64.tar.gz",
                "browser_download_url": "https://github.com/withnic/reifu/releases/download/v0.9.0/reifu_0.9.0_linux_amd64.tar.gz"
            },
            {
                "name": "reifu_0.9.0_windows_amd64.zip",
                "browser_download_url": "https://github.com/withnic/reifu/releases/download/v0.9.0/reifu_0.9.0_windows_amd64.zip"
            },
            {
                "name": "reifu_0.9.0_windows_arm64.zip",
                "browser_download_url": "https://github.com/withnic/reifu/releases/download/v0.9.0/reifu_0.9.0_windows_arm64.zip"
            },
            {
                "name": "checksums.txt",
                "browser_download_url": "https://github.com/withnic/reifu/releases/download/v0.9.0/checksums.txt"
            }
        ]
    }"#;

    let amd64 = select_reifu_release_assets(release_json, ReifuArch::Amd64).unwrap();
    assert_eq!(amd64.zip_name, "reifu_0.9.0_windows_amd64.zip");
    assert_eq!(amd64.tag_name.as_deref(), Some("v0.9.0"));

    let arm64 = select_reifu_release_assets(release_json, ReifuArch::Arm64).unwrap();
    assert_eq!(arm64.zip_name, "reifu_0.9.0_windows_arm64.zip");

    // checksums.txt がなければ失敗
    let no_checksums = r#"{"assets":[{"name":"reifu_0.9.0_windows_amd64.zip","browser_download_url":"https://github.com/withnic/reifu/releases/download/v0.9.0/reifu_0.9.0_windows_amd64.zip"}]}"#;
    assert_eq!(
        select_reifu_release_assets(no_checksums, ReifuArch::Amd64)
            .unwrap_err()
            .code,
        ErrorCode::SetupFailed
    );

    // checksums.txt 解析
    let hash_a = "A".repeat(64);
    let hash_b = "b".repeat(64);
    let checksums = format!(
        "{hash_a}  reifu_0.9.0_windows_amd64.zip\n{hash_b} *reifu_0.9.0_windows_arm64.zip\n"
    );
    assert_eq!(
        find_checksum_for_asset(&checksums, "reifu_0.9.0_windows_amd64.zip").unwrap(),
        "a".repeat(64)
    );
    assert_eq!(
        find_checksum_for_asset(&checksums, "reifu_0.9.0_windows_arm64.zip").unwrap(),
        hash_b
    );
    // 先頭 UTF-8 BOM 付き checksums.txt も解析できる
    let bom_checksums = format!("\u{FEFF}{hash_a}  reifu_0.9.0_windows_amd64.zip\n");
    assert_eq!(
        find_checksum_for_asset(&bom_checksums, "reifu_0.9.0_windows_amd64.zip").unwrap(),
        "a".repeat(64)
    );
    assert!(find_checksum_for_asset(&checksums, "missing.zip").is_err());

    // 許可ホストとリダイレクト検証
    for host in [
        "api.github.com",
        "github.com",
        "objects.githubusercontent.com",
        "release-assets.githubusercontent.com",
    ] {
        assert!(is_allowed_reifu_host(host));
        assert!(validate_reifu_download_url(&format!("https://{host}/a/b")).is_ok());
    }
    for bad_url in [
        "http://github.com/withnic/reifu",
        "https://evil.example.com/reifu.zip",
        "https://api.github.com.evil.com/reifu.zip",
        "https://api.github.com@evil.com/reifu.zip",
        "https://github.com:8443/reifu.zip",
        "https://github.com\\@evil.com/reifu.zip",
    ] {
        assert!(
            validate_reifu_download_url(bad_url).is_err(),
            "expected rejection for URL: {bad_url}"
        );
    }

    assert_eq!(
        resolve_redirect_url(
            "https://github.com/withnic/reifu/releases/download/v1/reifu.zip",
            "https://objects.githubusercontent.com/blob/123"
        )
        .unwrap(),
        "https://objects.githubusercontent.com/blob/123"
    );
    assert_eq!(
        resolve_redirect_url("https://github.com/a/b", "/c/d").unwrap(),
        "https://github.com/c/d"
    );
    assert_eq!(
        resolve_redirect_url("https://github.com/a/b", "?token=1").unwrap(),
        "https://github.com/a/b?token=1"
    );
    assert_eq!(
        resolve_redirect_url("https://github.com/a/b", "#sec").unwrap(),
        "https://github.com/a/b#sec"
    );
    assert!(resolve_redirect_url(
        "https://github.com/a/b",
        "https://attacker.example/reifu.zip"
    )
    .is_err());

    // zip エントリ検査
    assert_eq!(
        classify_reifu_zip_entry("reifu.exe").unwrap(),
        ZipEntryAction::ExtractReifuExe
    );
    assert_eq!(
        classify_reifu_zip_entry("reifu_0.9.0_windows_amd64/reifu.exe").unwrap(),
        ZipEntryAction::ExtractReifuExe
    );
    assert_eq!(
        classify_reifu_zip_entry("README.md").unwrap(),
        ZipEntryAction::Ignore
    );
    assert_eq!(
        classify_reifu_zip_entry("reifu.exe/").unwrap(),
        ZipEntryAction::Ignore
    );
    for dangerous in [
        "../reifu.exe",
        "foo/../reifu.exe",
        r"foo\..\bar",
        "/reifu.exe",
        r"\reifu.exe",
        r"C:\reifu.exe",
        "C:reifu.exe",
        "reifu.exe\0.txt",
    ] {
        assert!(
            classify_reifu_zip_entry(dangerous).is_err(),
            "expected rejection for zip entry: {dangerous:?}"
        );
    }
}

#[test]
fn handles_path_expansion_user_path_append_and_process_path_composition() {
    let env_map: HashMap<&str, &str> = HashMap::from([
        ("SystemRoot", r"C:\Windows"),
        ("USERPROFILE", r"C:\Users\Alice"),
        ("LOCALAPPDATA", r"C:\Users\Alice\AppData\Local"),
        ("APPDATA", r"C:\Users\Alice\AppData\Roaming"),
    ]);
    let get_env = |key: &str| {
        env_map
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(key))
            .map(|(_, v)| (*v).to_string())
    };

    // %VAR% 展開
    assert_eq!(
        expand_windows_env_vars(r"%SystemRoot%\System32;%UNKNOWN%\bin", get_env),
        r"C:\Windows\System32;%UNKNOWN%\bin"
    );

    // ユーザーの PATH への追加
    let target = r"C:\Users\Alice\AppData\Local\Programs\reifu";
    assert_eq!(
        append_to_user_path(None, target, get_env).as_deref(),
        Some(target)
    );
    assert_eq!(
        append_to_user_path(Some(""), target, get_env).as_deref(),
        Some(target)
    );
    assert_eq!(
        append_to_user_path(Some(r"C:\Tools"), target, get_env).as_deref(),
        Some(r"C:\Tools;C:\Users\Alice\AppData\Local\Programs\reifu")
    );
    // 末尾の `;` や空白があっても `;;` にならない
    assert_eq!(
        append_to_user_path(Some(r"C:\Tools;"), target, get_env).as_deref(),
        Some(r"C:\Tools;C:\Users\Alice\AppData\Local\Programs\reifu")
    );
    assert_eq!(
        append_to_user_path(Some(r"C:\Tools;  "), target, get_env).as_deref(),
        Some(r"C:\Tools;C:\Users\Alice\AppData\Local\Programs\reifu")
    );
    // 既にあれば足さない（大文字小文字・末尾の \・%VAR% 展開の違いを吸収）
    assert_eq!(
        append_to_user_path(
            Some(r"C:\Tools;c:\users\alice\appdata\local\programs\reifu\"),
            target,
            get_env
        ),
        None
    );
    assert_eq!(
        append_to_user_path(Some(r"%LOCALAPPDATA%\Programs\reifu;"), target, get_env),
        None
    );

    // プロセス PATH の組み立て（マシン → ユーザー、%VAR% 展開、.cargo\bin と %APPDATA%\npm の追加）
    let existing_dirs = [
        r"C:\Users\Alice\.cargo\bin",
        r"C:\Users\Alice\AppData\Roaming\npm",
    ];
    let composed = compose_process_path(
        Some(r"%SystemRoot%\System32;C:\MachineBin"),
        Some(r"%LOCALAPPDATA%\Programs\reifu;C:\UserBin"),
        get_env,
        |dir| existing_dirs.iter().any(|d| d.eq_ignore_ascii_case(dir)),
    );
    assert_eq!(
        composed,
        r"C:\Windows\System32;C:\MachineBin;C:\Users\Alice\AppData\Local\Programs\reifu;C:\UserBin;C:\Users\Alice\.cargo\bin;C:\Users\Alice\AppData\Roaming\npm"
    );

    // 存在しない .cargo\bin / npm は足さない
    let composed_without_extras =
        compose_process_path(Some(r"C:\MachineBin"), Some(r"C:\UserBin"), get_env, |_| {
            false
        });
    assert_eq!(composed_without_extras, r"C:\MachineBin;C:\UserBin");
}

#[test]
fn known_locations_table_includes_all_setup_tools_and_reifu_order() {
    let reifu = known_locations("reifu");
    assert_eq!(reifu.len(), 2);
    assert!(matches!(
        reifu[0],
        InstallLocation::File("LOCALAPPDATA", "Programs/reifu/reifu.exe")
    ));
    assert!(matches!(
        reifu[1],
        InstallLocation::File("USERPROFILE", "go/bin/reifu.exe")
    ));

    let expected_single = [
        ("cargo", "USERPROFILE", ".cargo/bin/cargo.exe"),
        ("rustup", "USERPROFILE", ".cargo/bin/rustup.exe"),
        ("go", "ProgramFiles", "Go/bin/go.exe"),
        ("node", "ProgramFiles", "nodejs/node.exe"),
        ("npm", "ProgramFiles", "nodejs/npm.cmd"),
        ("wt", "LOCALAPPDATA", "Microsoft/WindowsApps/wt.exe"),
        ("wt.exe", "LOCALAPPDATA", "Microsoft/WindowsApps/wt.exe"),
        ("winget", "LOCALAPPDATA", "Microsoft/WindowsApps/winget.exe"),
        (
            "winget.exe",
            "LOCALAPPDATA",
            "Microsoft/WindowsApps/winget.exe",
        ),
    ];
    for (cmd, expected_var, expected_rel) in expected_single {
        let locs = known_locations(cmd);
        assert_eq!(locs.len(), 1, "expected 1 known location for {cmd}");
        assert!(
            matches!(locs[0], InstallLocation::File(var, rel) if var == expected_var && rel == expected_rel),
            "unexpected known location for {cmd}"
        );
    }
}

#[test]
fn installable_missing_required_items_returns_git_and_reifu_in_table_order() {
    use shikiban_core::setup::{installable_missing_required_items, is_setup_agent_id};

    let mut probe = complete_probe();
    probe.git_path = None;
    probe.reifu_path = None;
    probe.git_identity = GitIdentityProbe::default();
    let report = evaluate_setup(&probe);
    assert_eq!(
        installable_missing_required_items(&report),
        vec![SetupItemId::Git, SetupItemId::Reifu]
    );

    // winget がなければ Git は unavailable となり、reifu のみが対象。
    probe.winget_path = None;
    let report_no_winget = evaluate_setup(&probe);
    assert_eq!(
        installable_missing_required_items(&report_no_winget),
        vec![SetupItemId::Reifu]
    );

    assert!(is_setup_agent_id("claude"));
    assert!(is_setup_agent_id("codex"));
    assert!(is_setup_agent_id("antigravity"));
    assert!(is_setup_agent_id("gemini"));
    assert!(!is_setup_agent_id("custom"));
}

#[test]
fn plan_agent_for_login_sets_userprofile_cwd_and_never_passes_prompt() {
    use shikiban_core::config::{Config, LauncherKind};
    use shikiban_core::launch::{plan_agent_for_login, LaunchError, LaunchMode};

    let config = Config::default();
    let gemini = config.agents.iter().find(|a| a.id == "gemini").unwrap();

    let wt_plan = plan_agent_for_login(
        gemini,
        r"C:\Tools\gemini.exe",
        r"C:\Users\alice",
        LauncherKind::WindowsTerminal,
        true,
    )
    .unwrap();
    assert_eq!(wt_plan.mode, LaunchMode::WindowsTerminal);
    assert_eq!(wt_plan.cwd, r"C:\Users\alice");
    assert_eq!(wt_plan.program, "wt.exe");
    assert!(!wt_plan.args.iter().any(|arg| arg == "-i"));
    assert_eq!(
        wt_plan.args.last().map(String::as_str),
        Some(r"C:\Tools\gemini.exe")
    );

    let unc_err = plan_agent_for_login(
        gemini,
        r"C:\Tools\gemini.exe",
        r"\\server\share\alice",
        LauncherKind::Console,
        false,
    )
    .unwrap_err();
    assert!(matches!(unc_err, LaunchError::PathOutsideRoot(_)));
}

#[test]
fn gemini_visibility_and_required_agent_status_are_independent() {
    let mut probe = complete_probe();
    for agent in &mut probe.agents {
        agent.path = None;
        agent.enabled = false;
    }

    for (key_present, installed, enabled, visible) in [
        (false, false, false, false),
        (true, false, false, true),
        (false, true, false, true),
        (false, false, true, true),
        (false, true, true, true),
    ] {
        probe.gemini_api_key_present = key_present;
        let gemini = probe
            .agents
            .iter_mut()
            .find(|agent| agent.id == "gemini")
            .unwrap();
        gemini.enabled = enabled;
        gemini.path = installed.then(|| r"C:\Tools\gemini.exe".into());

        let report = evaluate_setup(&probe);
        let mut agent_rows = report
            .items
            .iter()
            .filter(|row| row.requirement == SetupRequirement::RequiredAnyAgent);
        let last_agent = agent_rows.next_back().unwrap();
        assert_eq!(
            last_agent.id,
            if visible {
                SetupItemId::AgentGemini
            } else {
                SetupItemId::AgentAntigravity
            }
        );
        assert_eq!(
            report
                .items
                .iter()
                .any(|row| row.id == SetupItemId::AgentGemini),
            visible
        );
        assert_eq!(report.has_missing_required, !(installed && enabled));
    }
}

#[test]
fn reifu_minimum_version_comparison_handles_boundaries_and_uncomparable_versions() {
    use shikiban_core::setup::{compare_reifu_to_minimum, MIN_REIFU_VERSION};
    use std::cmp::Ordering;

    assert_eq!(MIN_REIFU_VERSION, "0.10.0");
    for (version, expected) in [
        ("0.9.0", Some(Ordering::Less)),
        ("v0.9.0", Some(Ordering::Less)),
        ("0.8.9", Some(Ordering::Less)),
        ("0.8.10", Some(Ordering::Less)),
        ("0.9.1", Some(Ordering::Less)),
        ("0.10.0", Some(Ordering::Equal)),
        ("v0.10.0", Some(Ordering::Equal)),
        ("0.10.1", Some(Ordering::Greater)),
        ("1.0.0", Some(Ordering::Greater)),
        ("dev", None),
        ("0.9", None),
        ("0.9.0.1", None),
        ("0.9.0-rc.1", None),
        ("", None),
    ] {
        assert_eq!(compare_reifu_to_minimum(version), expected, "{version}");
    }
}
