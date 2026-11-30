use std::collections::{HashMap, HashSet};

use shikiban_core::config::{
    builtin_agents, builtin_editors, parse_config, serialize_config, validate_config, AgentDef,
    Config, ConfigError, EditorDef, LauncherKind, MAX_ARG_LEN, MAX_NAME_LEN, MAX_PROMPT_LEN,
    MAX_WORKSPACE_DIRS,
};
use shikiban_core::path_policy::FsProbe;

#[derive(Default)]
struct FakeFsProbe {
    files: HashSet<String>,
    dirs: HashSet<String>,
    canon_map: HashMap<String, String>,
}

impl FakeFsProbe {
    fn add_dir(&mut self, path: &str) {
        self.dirs.insert(path.to_lowercase());
    }

    fn add_file(&mut self, path: &str) {
        self.files.insert(path.to_lowercase());
    }

    fn map_canonical(&mut self, from: &str, to: &str) {
        self.canon_map.insert(from.to_lowercase(), to.to_string());
    }
}

impl FsProbe for FakeFsProbe {
    fn canonicalize(&self, path: &str) -> Result<String, String> {
        let key = path.to_lowercase();
        if let Some(mapped) = self.canon_map.get(&key) {
            return Ok(mapped.clone());
        }
        if self.dirs.contains(&key) || self.files.contains(&key) {
            Ok(path.to_string())
        } else {
            Err(format!("not found: {path}"))
        }
    }

    fn exists(&self, path: &str) -> bool {
        let key = path.to_lowercase();
        self.dirs.contains(&key) || self.files.contains(&key)
    }

    fn is_file(&self, path: &str) -> bool {
        self.files.contains(&path.to_lowercase())
    }

    fn is_dir(&self, path: &str) -> bool {
        self.dirs.contains(&path.to_lowercase())
    }
}

#[test]
fn defaults_match_design_spec() {
    let probe = FakeFsProbe::default();
    let cfg = parse_config("", &probe).expect("empty config should parse to defaults");

    assert_eq!(cfg.version, 1);
    assert_eq!(cfg.general.reifu_path, "");
    assert_eq!(cfg.general.git_path, "");
    assert_eq!(cfg.general.launcher, LauncherKind::WindowsTerminal);
    assert!(cfg.general.workspace_dirs.is_empty());
    assert!(!cfg.general.show_details);
    assert_eq!(
        cfg.tree.hidden,
        vec![".git", "node_modules", "target", ".reifu"]
    );
    assert_eq!(
        cfg.prompts.phase0,
        "Read prompts/phase0.md and follow the instructions in it."
    );
    assert_eq!(
        cfg.prompts.add_feature,
        "Read prompts/add_feature.md and follow the instructions in it."
    );

    assert_eq!(cfg.agents.len(), 4);
    assert_eq!(cfg.agents[0].id, "claude");
    assert_eq!(cfg.agents[0].name, "Claude");
    assert_eq!(cfg.agents[0].command, vec!["claude"]);
    assert_eq!(cfg.agents[0].prompt_args, vec!["{prompt}"]);
    assert!(cfg.agents[0].enabled);

    assert_eq!(cfg.agents[1].id, "codex");
    assert_eq!(cfg.agents[1].name, "Codex");
    assert_eq!(cfg.agents[1].command, vec!["codex"]);
    assert_eq!(cfg.agents[1].prompt_args, vec!["{prompt}"]);
    assert!(cfg.agents[1].enabled);

    assert_eq!(cfg.agents[2].id, "antigravity");
    assert_eq!(cfg.agents[2].name, "Antigravity");
    assert_eq!(cfg.agents[2].command, vec!["agy"]);
    assert_eq!(cfg.agents[2].prompt_args, vec!["-i", "{prompt}"]);
    assert!(cfg.agents[2].enabled);

    assert_eq!(cfg.agents[3].id, "gemini");
    assert_eq!(cfg.agents[3].name, "Gemini");
    assert_eq!(cfg.agents[3].command, vec!["gemini"]);
    assert_eq!(cfg.agents[3].prompt_args, vec!["-i", "{prompt}"]);
    assert!(!cfg.agents[3].enabled);

    assert_eq!(cfg.editors.len(), 3);
    assert_eq!(cfg.editors[0].id, "zed");
    assert_eq!(cfg.editors[0].name, "Zed");
    assert_eq!(cfg.editors[0].command, vec!["zed"]);
    assert!(cfg.editors[0].enabled);

    assert_eq!(cfg.editors[1].id, "vscode");
    assert_eq!(cfg.editors[1].name, "VS Code");
    assert_eq!(cfg.editors[1].command, vec!["code"]);
    assert!(cfg.editors[1].enabled);

    assert_eq!(cfg.editors[2].id, "goland");
    assert_eq!(cfg.editors[2].name, "GoLand");
    assert_eq!(cfg.editors[2].command, vec!["goland"]);
    assert!(cfg.editors[2].enabled);
}

#[test]
fn merge_replaces_builtin_adds_custom_disables_and_preserves_order() {
    let probe = FakeFsProbe::default();
    let toml = r#"
version = 1

[[agents]]
id = "custom1"
name = "Custom One"
command = ["custom1", "--flag"]
prompt_args = ["-p", "{prompt}"]

[[agents]]
id = "codex"
name = "Codex Custom"
command = ['C:\Tools\codex.exe']
prompt_args = []
enabled = false

[[editors]]
id = "vscode"
name = "VS Code Insiders"
command = ["code-insiders"]
enabled = false

[[editors]]
id = "nvim"
name = "Neovim"
command = ["nvim"]
"#;

    let cfg = parse_config(toml, &probe).expect("valid merged config");

    let agent_ids: Vec<&str> = cfg.agents.iter().map(|a| a.id.as_str()).collect();
    assert_eq!(
        agent_ids,
        vec!["claude", "codex", "antigravity", "gemini", "custom1"]
    );
    assert_eq!(cfg.agents[1].name, "Codex Custom");
    assert_eq!(cfg.agents[1].command, vec![r"C:\Tools\codex.exe"]);
    assert!(cfg.agents[1].prompt_args.is_empty());
    assert!(!cfg.agents[1].enabled);
    assert_eq!(cfg.agents[4].name, "Custom One");
    assert!(cfg.agents[4].enabled);

    let editor_ids: Vec<&str> = cfg.editors.iter().map(|e| e.id.as_str()).collect();
    assert_eq!(editor_ids, vec!["zed", "vscode", "goland", "nvim"]);
    assert_eq!(cfg.editors[1].name, "VS Code Insiders");
    assert!(!cfg.editors[1].enabled);
    assert_eq!(cfg.editors[3].command, vec!["nvim"]);
}

#[test]
fn syntax_error_reports_line_and_column() {
    let probe = FakeFsProbe::default();
    let bad = "version = 1\n[general]\nlauncher = \"windows_terminal\"\nreifu_path = [\n";
    let err = parse_config(bad, &probe).expect_err("syntax error");
    match err {
        ConfigError::Parse { line, col, .. } => {
            assert!(line >= 4, "expected line >= 4, got {line}");
            assert!(col >= 1, "expected col >= 1, got {col}");
        }
        other => panic!("expected Parse error, got {other:?}"),
    }
}

#[test]
fn validates_version_and_ids() {
    let probe = FakeFsProbe::default();

    let err = parse_config("version = 2\n", &probe).expect_err("bad version");
    assert!(matches!(err, ConfigError::Validation { ref key, .. } if key == "version"));

    // Invalid id formats
    for bad_id in ["", "Claude", "-abc", "_abc", "a.b", &"a".repeat(33)] {
        let toml = format!(
            r#"
[[agents]]
id = "{bad_id}"
name = "Test"
command = ["test"]
"#
        );
        let err = parse_config(&toml, &probe).expect_err("bad id should fail");
        assert!(
            matches!(err, ConfigError::Validation { ref key, .. } if key == "agents[0].id"),
            "bad_id={bad_id:?}, err={err:?}"
        );
    }

    // Duplicate id
    let dup = r#"
[[agents]]
id = "my_agent"
name = "A"
command = ["a"]

[[agents]]
id = "my_agent"
name = "B"
command = ["b"]
"#;
    let err = parse_config(dup, &probe).expect_err("duplicate id");
    assert!(matches!(err, ConfigError::Validation { ref key, .. } if key == "agents[1].id"));

    // Duplicate editor id
    let dup_ed = r#"
[[editors]]
id = "zed"
name = "Z1"
command = ["zed"]

[[editors]]
id = "zed"
name = "Z2"
command = ["zed"]
"#;
    let err = parse_config(dup_ed, &probe).expect_err("duplicate editor id");
    assert!(matches!(err, ConfigError::Validation { ref key, .. } if key == "editors[1].id"));
}

#[test]
fn validates_name_and_control_chars() {
    let probe = FakeFsProbe::default();

    // Exact boundary 40 chars succeeds
    let ok_name = "a".repeat(MAX_NAME_LEN);
    let ok_toml = format!(
        r#"
[[agents]]
id = "ok"
name = "{ok_name}"
command = ["ok"]
"#
    );
    assert!(parse_config(&ok_toml, &probe).is_ok());

    // Empty and 41 chars fail
    for bad_name in ["".to_string(), "a".repeat(MAX_NAME_LEN + 1)] {
        let toml = format!(
            r#"
[[agents]]
id = "bad"
name = "{bad_name}"
command = ["ok"]
"#
        );
        let err = parse_config(&toml, &probe).expect_err("invalid name length");
        assert!(matches!(err, ConfigError::Validation { ref key, .. } if key == "agents[0].name"));
    }

    // Control characters rejected (security test)
    let mut cfg = Config::default();
    cfg.agents[0].name = "Claude\u{0000}Evil".to_string();
    let err = validate_config(&cfg, &probe).expect_err("NUL in name");
    assert!(matches!(err, ConfigError::Validation { ref key, .. } if key == "agents[0].name"));

    let mut cfg = Config::default();
    cfg.agents[0].name = "Claude\nLine2".to_string();
    let err = validate_config(&cfg, &probe).expect_err("LF in name");
    assert!(matches!(err, ConfigError::Validation { ref key, .. } if key == "agents[0].name"));
}

#[test]
fn validates_command_rules() {
    let probe = FakeFsProbe::default();

    // Empty command array
    let empty_cmd = r#"
[[agents]]
id = "a"
name = "A"
command = []
"#;
    let err = parse_config(empty_cmd, &probe).expect_err("empty command");
    assert!(matches!(err, ConfigError::Validation { ref key, .. } if key == "agents[0].command"));

    // Control char in command
    let mut cfg = Config::default();
    cfg.agents[0].command = vec!["claude".to_string(), "arg\r\ninjected".to_string()];
    let err = validate_config(&cfg, &probe).expect_err("CRLF in command");
    assert!(
        matches!(err, ConfigError::Validation { ref key, .. } if key == "agents[0].command[1]")
    );

    // Arg too long
    let mut cfg = Config::default();
    cfg.agents[0].command = vec!["claude".to_string(), "x".repeat(MAX_ARG_LEN + 1)];
    let err = validate_config(&cfg, &probe).expect_err("arg too long");
    assert!(
        matches!(err, ConfigError::Validation { ref key, .. } if key == "agents[0].command[1]")
    );

    // Relative / UNC head rejected
    for bad_head in [
        r".\claude.exe",
        "bin/claude",
        r"..\claude.exe",
        "C:claude.exe",
        r"\claude.exe",
        r"\\server\share\claude.exe",
        "..",
    ] {
        let mut cfg = Config::default();
        cfg.agents[0].command = vec![bad_head.to_string()];
        let err = validate_config(&cfg, &probe).expect_err("bad command head");
        assert!(
            matches!(err, ConfigError::Validation { ref key, .. } if key == "agents[0].command[0]"),
            "bad_head={bad_head:?}, err={err:?}"
        );
    }

    // Local absolute head allowed
    let mut cfg = Config::default();
    cfg.agents[0].command = vec![r"C:\Tools\claude.exe".to_string()];
    assert!(validate_config(&cfg, &probe).is_ok());
}

#[test]
fn validates_prompt_args_placeholders_and_reports_exact_key_path() {
    let probe = FakeFsProbe::default();

    // Unknown placeholder at agents[3].prompt_args[0]
    let mut cfg = Config::default();
    cfg.agents[3].prompt_args = vec!["{unknown}".to_string()];
    let err = validate_config(&cfg, &probe).expect_err("unknown placeholder");
    assert!(
        matches!(err, ConfigError::Validation { ref key, .. } if key == "agents[3].prompt_args[0]"),
        "got {err:?}"
    );

    // Duplicate {prompt} within same element
    let mut cfg = Config::default();
    cfg.agents[0].prompt_args = vec!["{prompt} {prompt}".to_string()];
    let err = validate_config(&cfg, &probe).expect_err("two prompts in one arg");
    assert!(
        matches!(err, ConfigError::Validation { ref key, .. } if key == "agents[0].prompt_args[0]")
    );

    // Duplicate {prompt} across elements
    let mut cfg = Config::default();
    cfg.agents[0].prompt_args = vec!["{prompt}".to_string(), "{prompt}".to_string()];
    let err = validate_config(&cfg, &probe).expect_err("two prompts across args");
    assert!(
        matches!(err, ConfigError::Validation { ref key, .. } if key == "agents[0].prompt_args[1]")
    );

    // Control char in prompt_args
    let mut cfg = Config::default();
    cfg.agents[2].prompt_args = vec!["-i\x07".to_string(), "{prompt}".to_string()];
    let err = validate_config(&cfg, &probe).expect_err("control char in prompt_args");
    assert!(
        matches!(err, ConfigError::Validation { ref key, .. } if key == "agents[2].prompt_args[0]")
    );

    // Empty prompt_args and zero-{prompt} args allowed
    let mut cfg = Config::default();
    cfg.agents[0].prompt_args = vec![];
    assert!(validate_config(&cfg, &probe).is_ok());
}

#[test]
fn validates_prompts_length_and_control_chars() {
    let probe = FakeFsProbe::default();

    let mut cfg = Config::default();
    cfg.prompts.phase0 = "a".repeat(MAX_PROMPT_LEN);
    assert!(validate_config(&cfg, &probe).is_ok());

    cfg.prompts.phase0 = String::new();
    let err = validate_config(&cfg, &probe).expect_err("empty phase0");
    assert!(matches!(err, ConfigError::Validation { ref key, .. } if key == "prompts.phase0"));

    cfg.prompts.phase0 = "a".repeat(MAX_PROMPT_LEN + 1);
    let err = validate_config(&cfg, &probe).expect_err("overlong phase0");
    assert!(matches!(err, ConfigError::Validation { ref key, .. } if key == "prompts.phase0"));

    cfg = Config::default();
    cfg.prompts.add_feature = "line1\nline2".to_string();
    let err = validate_config(&cfg, &probe).expect_err("newline in add_feature");
    assert!(matches!(err, ConfigError::Validation { ref key, .. } if key == "prompts.add_feature"));
}

#[test]
fn validates_exe_paths_and_workspace_dirs() {
    let mut probe = FakeFsProbe::default();
    probe.add_file(r"C:\Tools\reifu.exe");
    probe.add_file(r"C:\Tools\git.exe");
    probe.add_file(r"C:\Tools\reifu.bat");
    probe.add_dir(r"C:\Tools\dir.exe");
    for i in 0..=MAX_WORKSPACE_DIRS {
        probe.add_dir(&format!(r"C:\ws\dir{i}"));
    }

    // Valid exe paths and workspace_dirs
    let valid_toml = r#"
version = 1
[general]
reifu_path = 'C:\Tools\reifu.exe'
git_path = 'C:\Tools\git.exe'
workspace_dirs = ['C:\ws\dir0', 'C:\ws\dir1']
"#;
    assert!(parse_config(valid_toml, &probe).is_ok());

    // Relative reifu_path
    let err = parse_config("[general]\nreifu_path = 'reifu.exe'\n", &probe)
        .expect_err("relative reifu_path");
    assert!(matches!(err, ConfigError::Validation { ref key, .. } if key == "general.reifu_path"));

    // Non-.exe reifu_path
    let err = parse_config("[general]\nreifu_path = 'C:\\Tools\\reifu.bat'\n", &probe)
        .expect_err("non-exe reifu_path");
    assert!(matches!(err, ConfigError::Validation { ref key, .. } if key == "general.reifu_path"));

    // Symlink named *.exe resolving to *.bat must also be rejected
    probe.add_file(r"C:\Tools\evil.bat");
    probe.map_canonical(r"C:\Tools\fake.exe", r"C:\Tools\evil.bat");
    let err = parse_config("[general]\nreifu_path = 'C:\\Tools\\fake.exe'\n", &probe)
        .expect_err("symlink .exe -> .bat must be rejected");
    assert!(matches!(err, ConfigError::Validation { ref key, .. } if key == "general.reifu_path"));

    // Directory named *.exe
    let err = parse_config("[general]\nreifu_path = 'C:\\Tools\\dir.exe'\n", &probe)
        .expect_err("dir as reifu_path");
    assert!(matches!(err, ConfigError::Validation { ref key, .. } if key == "general.reifu_path"));

    // Nonexistent git_path
    let err = parse_config("[general]\ngit_path = 'C:\\Tools\\missing.exe'\n", &probe)
        .expect_err("missing git_path");
    assert!(matches!(err, ConfigError::Validation { ref key, .. } if key == "general.git_path"));

    // UNC workspace_dir
    let err = parse_config(
        "[general]\nworkspace_dirs = ['\\\\server\\share']\n",
        &probe,
    )
    .expect_err("UNC workspace_dir");
    assert!(
        matches!(err, ConfigError::Validation { ref key, .. } if key == "general.workspace_dirs[0]")
    );

    // Verbatim UNC workspace_dir
    let err = parse_config(
        "[general]\nworkspace_dirs = ['\\\\?\\UNC\\server\\share']\n",
        &probe,
    )
    .expect_err("verbatim UNC workspace_dir");
    assert!(
        matches!(err, ConfigError::Validation { ref key, .. } if key == "general.workspace_dirs[0]")
    );

    // Mapped symlink resolving to UNC is also rejected
    probe.map_canonical(r"C:\ws\unc_link", r"\\server\share");
    let err = parse_config("[general]\nworkspace_dirs = ['C:\\ws\\unc_link']\n", &probe)
        .expect_err("symlink resolving to UNC");
    assert!(
        matches!(err, ConfigError::Validation { ref key, .. } if key == "general.workspace_dirs[0]")
    );

    // 20 workspace_dirs allowed, 21 rejected
    let mut cfg = Config::default();
    cfg.general.workspace_dirs = (0..MAX_WORKSPACE_DIRS)
        .map(|i| format!(r"C:\ws\dir{i}"))
        .collect();
    assert!(validate_config(&cfg, &probe).is_ok());

    cfg.general
        .workspace_dirs
        .push(format!(r"C:\ws\dir{MAX_WORKSPACE_DIRS}"));
    let err = validate_config(&cfg, &probe).expect_err("21 workspace_dirs");
    assert!(
        matches!(err, ConfigError::Validation { ref key, .. } if key == "general.workspace_dirs")
    );
}

#[test]
fn serialize_and_parse_round_trip() {
    let mut probe = FakeFsProbe::default();
    probe.add_file(r"C:\Tools\reifu.exe");
    probe.add_dir(r"C:\Users\me\projects");

    // Default config omits unmodified builtins and round-trips identically
    let default_cfg = Config::default();
    let default_toml = serialize_config(&default_cfg);
    assert!(!default_toml.contains("[[agents]]"));
    assert!(!default_toml.contains("[[editors]]"));
    assert!(!default_toml.contains('\r'));
    let reparsed_default = parse_config(&default_toml, &probe).expect("reparse default");
    assert_eq!(reparsed_default, default_cfg);

    // Modified config preserves overrides and additions
    let mut custom = Config::default();
    custom.general.reifu_path = r"C:\Tools\reifu.exe".to_string();
    custom.general.launcher = LauncherKind::Console;
    custom.general.workspace_dirs = vec![r"C:\Users\me\projects".to_string()];
    custom.general.show_details = true;
    custom.tree.hidden.push("dist".to_string());
    custom.prompts.phase0 = "Custom phase0 prompt".to_string();
    custom.agents[0].enabled = false;
    custom.agents.push(AgentDef {
        id: "aider".to_string(),
        name: "Aider".to_string(),
        command: vec!["aider".to_string()],
        prompt_args: vec!["--message".to_string(), "{prompt}".to_string()],
        enabled: true,
    });
    custom.editors[2].command = vec![r"C:\Tools\goland64.exe".to_string()];
    custom.editors.push(EditorDef {
        id: "helix".to_string(),
        name: "Helix".to_string(),
        command: vec!["hx".to_string()],
        enabled: true,
    });

    let serialized = serialize_config(&custom);
    assert!(!serialized.contains('\r'));
    // Unmodified builtins should not be emitted
    assert!(!serialized.contains("id = \"codex\""));
    assert!(!serialized.contains("id = \"zed\""));
    // Modified / custom entries should be emitted
    assert!(serialized.contains("id = \"claude\""));
    assert!(serialized.contains("id = \"aider\""));
    assert!(serialized.contains("id = \"goland\""));
    assert!(serialized.contains("id = \"helix\""));

    let reparsed = parse_config(&serialized, &probe).expect("reparse custom");
    assert_eq!(reparsed, custom);

    // Builtins helper sanity
    assert_eq!(builtin_agents().len(), 4);
    assert_eq!(builtin_editors().len(), 3);
}

#[test]
fn validates_tree_hidden_and_multibyte_syntax_errors() {
    let probe = FakeFsProbe::default();

    let err =
        parse_config("[tree]\nhidden = [\"ok\", \"\"]\n", &probe).expect_err("empty hidden entry");
    assert!(matches!(err, ConfigError::Validation { ref key, .. } if key == "tree.hidden[1]"));

    let mut cfg = Config::default();
    cfg.tree.hidden = vec!["bad\u{0000}name".to_string()];
    let err = validate_config(&cfg, &probe).expect_err("control char in tree.hidden");
    assert!(matches!(err, ConfigError::Validation { ref key, .. } if key == "tree.hidden[0]"));

    // Multibyte UTF-8 text before syntax error does not panic and reports line/col
    let bad_utf8 = "# 日本語コメント\nversion = 1\n[general]\nunknown_key = 123\n";
    let err = parse_config(bad_utf8, &probe).expect_err("unknown field");
    match err {
        ConfigError::Parse { line, col, message } => {
            assert_eq!(line, 4);
            assert!(col >= 1);
            assert!(message.contains("unknown_key"), "got {message}");
        }
        other => panic!("expected Parse error, got {other:?}"),
    }
}

#[test]
fn enabling_gemini_saves_an_explicit_override() {
    let mut config = Config::default();
    assert!(!serialize_config(&config).contains("gemini"));
    config.agents[3].enabled = true;

    let saved = serialize_config(&config);
    assert!(saved.contains("id = \"gemini\""));
    assert!(saved.contains("enabled = true"));
    assert_eq!(
        parse_config(&saved, &FakeFsProbe::default()).unwrap(),
        config
    );
}
