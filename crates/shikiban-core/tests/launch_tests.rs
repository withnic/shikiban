use shikiban_core::config::{AgentDef, EditorDef, LauncherKind, Prompts};
use shikiban_core::error::{ErrorCode, UiError};
use shikiban_core::launch::{
    plan_agent, plan_editor, plan_project_command, LaunchError, LaunchMode, PromptKind,
};

fn claude_agent() -> AgentDef {
    AgentDef {
        id: "claude".to_string(),
        name: "Claude".to_string(),
        command: vec![
            "claude".to_string(),
            "--model".to_string(),
            "sonnet".to_string(),
        ],
        prompt_args: vec!["{prompt}".to_string()],
        enabled: true,
    }
}

fn gemini_agent() -> AgentDef {
    AgentDef {
        id: "gemini".to_string(),
        name: "Gemini".to_string(),
        command: vec!["gemini".to_string()],
        prompt_args: vec!["-i".to_string(), "{prompt}".to_string()],
        enabled: true,
    }
}

fn no_prompt_agent() -> AgentDef {
    AgentDef {
        id: "plain".to_string(),
        name: "Plain".to_string(),
        command: vec!["plain".to_string()],
        prompt_args: vec![],
        enabled: true,
    }
}

#[test]
fn plan_agent_exe_in_windows_terminal_with_and_without_prompt() {
    let prompts = Prompts::default();
    let root = r"C:\Users\me\projects\app";
    let sub = r"C:\Users\me\projects\app\crates\core";
    let exe = r"C:\Tools\claude.exe";

    let without = plan_agent(
        &claude_agent(),
        None,
        &prompts,
        exe,
        root,
        sub,
        LauncherKind::WindowsTerminal,
        true,
    )
    .expect("plan without prompt");

    assert_eq!(without.mode, LaunchMode::WindowsTerminal);
    assert_eq!(without.program, "wt.exe");
    assert_eq!(without.cwd, sub);
    assert_eq!(
        without.args,
        vec!["-w", "0", "new-tab", "--title", "Claude", "-d", sub, exe, "--model", "sonnet",]
    );

    let with_phase0 = plan_agent(
        &claude_agent(),
        Some(PromptKind::Phase0),
        &prompts,
        exe,
        root,
        root,
        LauncherKind::WindowsTerminal,
        true,
    )
    .expect("plan with phase0 prompt");

    assert_eq!(
        with_phase0.args,
        vec![
            "-w",
            "0",
            "new-tab",
            "--title",
            "Claude",
            "-d",
            root,
            exe,
            "--model",
            "sonnet",
            &prompts.phase0,
        ]
    );

    let with_add_feature = plan_agent(
        &gemini_agent(),
        Some(PromptKind::AddFeature),
        &prompts,
        r"C:\Tools\gemini.exe",
        root,
        root,
        LauncherKind::WindowsTerminal,
        true,
    )
    .expect("plan with -i {prompt}");

    assert_eq!(
        with_add_feature.args,
        vec![
            "-w",
            "0",
            "new-tab",
            "--title",
            "Gemini",
            "-d",
            root,
            r"C:\Tools\gemini.exe",
            "-i",
            &prompts.add_feature,
        ]
    );
}

#[test]
fn plan_agent_falls_back_to_console_when_wt_unavailable_or_launcher_console() {
    let prompts = Prompts::default();
    let root = r"C:\Users\me\projects\app";
    let exe = r"C:\Tools\claude.exe";

    let wt_missing = plan_agent(
        &claude_agent(),
        Some(PromptKind::Phase0),
        &prompts,
        exe,
        root,
        root,
        LauncherKind::WindowsTerminal,
        false,
    )
    .expect("fallback to console");
    assert_eq!(wt_missing.mode, LaunchMode::Console);
    assert_eq!(wt_missing.program, exe);
    assert_eq!(wt_missing.cwd, root);
    assert_eq!(wt_missing.args, vec!["--model", "sonnet", &prompts.phase0]);

    let explicit_console = plan_agent(
        &claude_agent(),
        None,
        &prompts,
        exe,
        root,
        root,
        LauncherKind::Console,
        true,
    )
    .expect("explicit console ignores wt_available");
    assert_eq!(explicit_console.mode, LaunchMode::Console);
    assert_eq!(explicit_console.program, exe);
    assert_eq!(explicit_console.args, vec!["--model", "sonnet"]);
}

#[test]
fn plan_agent_empty_prompt_args_returns_prompt_unsupported() {
    let prompts = Prompts::default();
    let root = r"C:\Users\me\projects\app";
    let exe = r"C:\Tools\plain.exe";

    // 最初の指示なしなら成功する
    let ok_plan = plan_agent(
        &no_prompt_agent(),
        None,
        &prompts,
        exe,
        root,
        root,
        LauncherKind::Console,
        false,
    )
    .expect("launch without prompt should succeed");
    assert_eq!(ok_plan.program, exe);
    assert!(ok_plan.args.is_empty());

    // 最初の指示ありだと PromptUnsupported
    let err = plan_agent(
        &no_prompt_agent(),
        Some(PromptKind::Phase0),
        &prompts,
        exe,
        root,
        root,
        LauncherKind::WindowsTerminal,
        true,
    )
    .expect_err("empty prompt_args must return PromptUnsupported");
    assert_eq!(err, LaunchError::PromptUnsupported);
    let ui_err: UiError = err.into();
    assert_eq!(ui_err.code, ErrorCode::PromptUnsupported);
}

#[test]
fn plan_agent_wraps_cmd_and_bat_and_allows_default_prompts() {
    let prompts = Prompts::default();
    let root = r"C:\Users\me\projects\app";

    for (batch_path, kind) in [
        (r"C:\npm\gemini.cmd", PromptKind::Phase0),
        (r"C:\npm\GEMINI.CMD", PromptKind::AddFeature),
        (r"C:\npm\gemini.bat", PromptKind::Phase0),
        (r"C:\npm\GEMINI.BAT", PromptKind::AddFeature),
    ] {
        let console_plan = plan_agent(
            &gemini_agent(),
            Some(kind),
            &prompts,
            batch_path,
            root,
            root,
            LauncherKind::Console,
            false,
        )
        .expect("default prompts must be accepted via .cmd/.bat");

        assert_eq!(console_plan.mode, LaunchMode::Console);
        assert_eq!(console_plan.program, "cmd.exe");
        assert_eq!(
            console_plan.args,
            vec!["/d", "/c", batch_path, "-i", kind.resolve(&prompts)]
        );

        let wt_plan = plan_agent(
            &gemini_agent(),
            Some(kind),
            &prompts,
            batch_path,
            root,
            root,
            LauncherKind::WindowsTerminal,
            true,
        )
        .expect("default prompts via .cmd/.bat in wt");

        assert_eq!(wt_plan.mode, LaunchMode::WindowsTerminal);
        assert_eq!(wt_plan.program, "wt.exe");
        assert_eq!(
            wt_plan.args,
            vec![
                "-w",
                "0",
                "new-tab",
                "--title",
                "Gemini",
                "-d",
                root,
                "cmd.exe",
                "/d",
                "/c",
                batch_path,
                "-i",
                kind.resolve(&prompts),
            ]
        );
    }
}

#[test]
fn plan_agent_escapes_semicolons_in_wt_and_handles_trailing_backslash_and_spaces() {
    let prompts = Prompts {
        phase0: "Read prompts/phase0.md; then summarize".to_string(),
        ..Prompts::default()
    };
    let agent = AgentDef {
        id: "semi".to_string(),
        name: "Agent;Name".to_string(),
        command: vec!["agent".to_string(), "--tag=a;b".to_string()],
        prompt_args: vec!["{prompt}".to_string()],
        enabled: true,
    };

    // `;` と空白を含むパスと引数
    let root = r"C:\My Projects\dir;semi";
    let sub = r"C:\My Projects\dir;semi\sub dir;2";
    let exe = r"C:\Program Files\Tool;1\agent.exe";

    let wt_plan = plan_agent(
        &agent,
        Some(PromptKind::Phase0),
        &prompts,
        exe,
        root,
        sub,
        LauncherKind::WindowsTerminal,
        true,
    )
    .expect("wt plan with semicolons and spaces");

    assert_eq!(wt_plan.cwd, sub);
    assert_eq!(
        wt_plan.args,
        vec![
            "-w",
            "0",
            "new-tab",
            "--title",
            r"Agent\;Name",
            "-d",
            r"C:\My Projects\dir\;semi\sub dir\;2",
            r"C:\Program Files\Tool\;1\agent.exe",
            r"--tag=a\;b",
            r"Read prompts/phase0.md\; then summarize",
        ]
    );

    // console 方式では `;` をエスケープしない
    let console_plan = plan_agent(
        &agent,
        Some(PromptKind::Phase0),
        &prompts,
        exe,
        root,
        sub,
        LauncherKind::Console,
        false,
    )
    .expect("console plan does not escape semicolons");
    assert_eq!(
        console_plan.args,
        vec!["--tag=a;b", "Read prompts/phase0.md; then summarize"]
    );

    // 末尾が `\` のパス（ドライブ直下 `C:\`）
    let drive_root = r"C:\";
    let drive_plan = plan_agent(
        &claude_agent(),
        None,
        &prompts,
        r"C:\Program Files\Claude\claude.exe",
        drive_root,
        drive_root,
        LauncherKind::WindowsTerminal,
        true,
    )
    .expect("drive root C:\\ should be accepted");
    assert_eq!(drive_plan.cwd, r"C:\");
    assert_eq!(drive_plan.args[5], "-d");
    assert_eq!(drive_plan.args[6], r"C:\");
}

#[test]
fn cmd_rejects_all_unsafe_chars_while_exe_allows_them() {
    let root = r"C:\Users\me\projects\app";
    let cmd_path = r"C:\npm\agent.cmd";
    let exe_path = r"C:\bin\agent.exe";

    let unsafe_chars = [
        "&", "|", "<", ">", "^", "%", "!", "\"", "(", ")", "\n", "\r", "\0", "\t", "\x1b",
    ];

    for ch in unsafe_chars {
        // 1. プロンプト内の危険文字
        let prompts = Prompts {
            phase0: format!("hello{ch}world"),
            ..Prompts::default()
        };
        let err = plan_agent(
            &gemini_agent(),
            Some(PromptKind::Phase0),
            &prompts,
            cmd_path,
            root,
            root,
            LauncherKind::Console,
            false,
        )
        .expect_err("unsafe char in prompt must be rejected for .cmd");
        assert!(matches!(err, LaunchError::UnsafeArgument(_)), "char={ch:?}");
        let ui_err: UiError = err.into();
        assert_eq!(ui_err.code, ErrorCode::UnsafeArgument);

        // .exe 経由では拒否しない
        plan_agent(
            &gemini_agent(),
            Some(PromptKind::Phase0),
            &prompts,
            exe_path,
            root,
            root,
            LauncherKind::Console,
            false,
        )
        .expect(".exe must allow metacharacters in prompt");

        // 2. command 引数内の危険文字
        let bad_arg_agent = AgentDef {
            id: "bad".to_string(),
            name: "Bad".to_string(),
            command: vec!["agent".to_string(), format!("--flag=x{ch}y")],
            prompt_args: vec![],
            enabled: true,
        };
        let err = plan_agent(
            &bad_arg_agent,
            None,
            &Prompts::default(),
            cmd_path,
            root,
            root,
            LauncherKind::Console,
            false,
        )
        .expect_err("unsafe char in command arg must be rejected for .cmd");
        assert!(matches!(err, LaunchError::UnsafeArgument(_)), "char={ch:?}");
    }

    // 3. cwd に危険文字（例: `C:\proj\a&b` や `C:\proj\dir(1)`）が含まれる場合も .cmd で拒否
    for unsafe_dir in [
        r"C:\Users\me\projects\app\a&b",
        r"C:\Users\me\projects\app\dir(1)",
        r"C:\Users\me\projects\app\100%done",
        r"C:\Users\me\projects\app\hi!there",
    ] {
        let err = plan_agent(
            &gemini_agent(),
            None,
            &Prompts::default(),
            cmd_path,
            root,
            unsafe_dir,
            LauncherKind::Console,
            false,
        )
        .expect_err("unsafe char in cwd must be rejected for .cmd");
        assert!(matches!(err, LaunchError::UnsafeArgument(_)));

        // .exe 経由なら許可される
        plan_agent(
            &gemini_agent(),
            None,
            &Prompts::default(),
            exe_path,
            root,
            unsafe_dir,
            LauncherKind::Console,
            false,
        )
        .expect(".exe allows special chars in cwd");
    }
}

#[test]
fn plan_agent_rejects_cwd_outside_project_root() {
    let prompts = Prompts::default();
    let root = r"C:\Users\me\projects\app";
    let exe = r"C:\Tools\claude.exe";

    for outside in [
        r"C:\Users\me\projects\other",
        r"C:\Users\me\projects\app2",
        r"C:\Users\me\projects",
        r"C:\Users\me\projects\app\..\other",
        r"\\server\share\app",
        "relative/path",
    ] {
        let err = plan_agent(
            &claude_agent(),
            None,
            &prompts,
            exe,
            root,
            outside,
            LauncherKind::WindowsTerminal,
            true,
        )
        .expect_err("cwd outside root must be rejected");
        assert!(
            matches!(err, LaunchError::PathOutsideRoot(_)),
            "expected PathOutsideRoot for {outside}, got {err:?}"
        );
        let ui_err: UiError = err.into();
        assert_eq!(ui_err.code, ErrorCode::PathOutsideRoot);
    }
}

#[test]
fn plan_editor_appends_project_path_and_handles_cmd() {
    let project = r"C:\Users\me\projects\my app";

    let zed = EditorDef {
        id: "zed".to_string(),
        name: "Zed".to_string(),
        command: vec!["zed".to_string(), "--new".to_string()],
        enabled: true,
    };
    let zed_plan = plan_editor(&zed, r"C:\Tools\zed.exe", project).expect("zed plan");
    assert_eq!(zed_plan.mode, LaunchMode::DetachedGui);
    assert_eq!(zed_plan.program, r"C:\Tools\zed.exe");
    assert_eq!(zed_plan.args, vec!["--new", project]);
    assert_eq!(zed_plan.cwd, project);

    // VS Code (code.cmd)
    let vscode = EditorDef {
        id: "vscode".to_string(),
        name: "VS Code".to_string(),
        command: vec!["code".to_string()],
        enabled: true,
    };
    let code_cmd = r"C:\Program Files\Microsoft VS Code\bin\code.cmd";
    let code_plan = plan_editor(&vscode, code_cmd, project).expect("vscode cmd plan");
    assert_eq!(code_plan.mode, LaunchMode::DetachedGui);
    assert_eq!(code_plan.program, "cmd.exe");
    assert_eq!(code_plan.args, vec!["/d", "/c", code_cmd, project]);
    assert_eq!(code_plan.cwd, project);

    // .cmd 経由でプロジェクトパスに危険文字があれば拒否
    let err = plan_editor(&vscode, code_cmd, r"C:\Users\me\projects\a&b")
        .expect_err("unsafe project path must be rejected for .cmd editor");
    assert!(matches!(err, LaunchError::UnsafeArgument(_)));
}

#[test]
fn prompt_kind_only_accepts_known_variants() {
    assert_eq!(
        serde_json::from_str::<PromptKind>(r#""phase0""#).unwrap(),
        PromptKind::Phase0
    );
    assert_eq!(
        serde_json::from_str::<PromptKind>(r#""add_feature""#).unwrap(),
        PromptKind::AddFeature
    );

    for invalid in [
        r#""Read secret.txt""#,
        r#""Phase0""#,
        r#""""#,
        r#""custom""#,
        r#""phase0; calc.exe""#,
    ] {
        assert!(
            serde_json::from_str::<PromptKind>(invalid).is_err(),
            "arbitrary prompt string must be rejected: {invalid}"
        );
    }
}

#[test]
fn plan_project_command_keeps_the_terminal_open_in_the_project() {
    let args = vec!["start".to_string()];
    let npm = r"C:\Program Files\nodejs\npm.cmd";
    let root = r"C:\work\demo";
    let plan = plan_project_command(
        "demo: 起動",
        npm,
        &args,
        root,
        LauncherKind::WindowsTerminal,
        true,
    )
    .expect("wt plan");
    assert_eq!(plan.program, "wt.exe");
    assert_eq!(plan.mode, LaunchMode::WindowsTerminal);
    assert_eq!(plan.cwd, root);
    assert_eq!(
        plan.args,
        vec![
            "-w",
            "0",
            "new-tab",
            "--title",
            "demo: 起動",
            "-d",
            root,
            "cmd.exe",
            "/d",
            "/k",
            npm,
            "start"
        ]
    );

    let console = plan_project_command(
        "demo: 起動",
        npm,
        &args,
        root,
        LauncherKind::WindowsTerminal,
        false,
    )
    .expect("console plan");
    assert_eq!(console.program, "cmd.exe");
    assert_eq!(console.mode, LaunchMode::Console);
    assert_eq!(console.args, vec!["/d", "/k", npm, "start"]);
    let console = plan_project_command("demo: 起動", npm, &args, root, LauncherKind::Console, true)
        .expect("console launcher");
    assert_eq!(console.mode, LaunchMode::Console);
}

#[test]
fn plan_project_command_rejects_cmd_unsafe_values_and_bad_paths() {
    let npm = r"C:\nodejs\npm.cmd";
    let root = r"C:\work\demo";
    for args in [
        vec!["start&calc".to_string()],
        vec!["\"x\"".to_string()],
        vec!["%PATH%".to_string()],
    ] {
        let err = plan_project_command("demo", npm, &args, root, LauncherKind::Console, false)
            .expect_err("unsafe arg");
        assert!(matches!(err, LaunchError::UnsafeArgument(_)), "{err:?}");
    }
    let err = plan_project_command(
        "demo",
        npm,
        &[],
        r"C:\work\a&b",
        LauncherKind::Console,
        false,
    )
    .expect_err("unsafe root");
    assert!(matches!(err, LaunchError::UnsafeArgument(_)));
    let err = plan_project_command("demo", "npm", &[], root, LauncherKind::Console, false)
        .expect_err("relative program");
    assert!(matches!(err, LaunchError::InvalidCommand(_)));
    let err = plan_project_command("demo", npm, &[], r"work\demo", LauncherKind::Console, false)
        .expect_err("relative root");
    assert!(matches!(err, LaunchError::PathOutsideRoot(_)));
}

#[test]
fn resolve_merge_prompt_validates_branch_and_is_cmd_safe() {
    use shikiban_core::launch::{
        build_resolve_merge_prompt, contains_cmd_unsafe_chars, plan_agent_with_merge_branch,
        validate_prompt_branch_name,
    };

    assert!(validate_prompt_branch_name("main"));
    assert!(validate_prompt_branch_name("release/v1.0_rc-1"));
    assert!(!validate_prompt_branch_name(""));
    assert!(!validate_prompt_branch_name("-bad"));
    assert!(!validate_prompt_branch_name("main&calc"));
    assert!(!validate_prompt_branch_name("main;echo"));
    assert!(!validate_prompt_branch_name(&"a".repeat(201)));

    let with_valid = build_resolve_merge_prompt(Some("main"));
    assert!(with_valid.contains("Merge branch main into this branch"));
    assert!(!contains_cmd_unsafe_chars(&with_valid));

    let with_invalid = build_resolve_merge_prompt(Some("main&calc"));
    assert!(!with_invalid.contains("main&calc"));
    assert!(with_invalid.contains("Merge the base branch into this branch"));
    assert!(!contains_cmd_unsafe_chars(&with_invalid));

    let plan = plan_agent_with_merge_branch(
        &gemini_agent(),
        Some(PromptKind::ResolveMerge),
        &Prompts::default(),
        Some("main"),
        r"C:\npm\gemini.cmd",
        r"C:\hub\feat",
        r"C:\hub\feat",
        LauncherKind::Console,
        false,
    )
    .expect("resolve_merge via .cmd should succeed");
    assert_eq!(plan.cwd, r"C:\hub\feat");
    assert!(plan.args.iter().any(|a| a.contains("Merge branch main")));
}
