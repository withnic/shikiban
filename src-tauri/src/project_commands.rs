//! 作ったプログラムの起動・インストーラーの作成（仕様 016）。
//!
//! `.reifu.jsonc` の `workflow.commands` の `Start`・`Run`・`Package` をボタンにする。
//! UI からはコマンドの文字列を受け取らず、step だけを受け取って `.reifu.jsonc` を読み直す。

use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use shikiban_core::config::LauncherKind;
use shikiban_core::error::{ErrorCode, UiError};
use shikiban_core::launch::{plan_project_command, Launcher};
use shikiban_infra::app_icon::{read_project_icon, replace_project_icon, AppIcon, ProjectIcon};
use shikiban_infra::exec::resolve_executable;
use shikiban_infra::installer::{find_latest_installer, DetectedInstaller, ProjectInstaller};
use shikiban_infra::launch::{reveal_in_explorer, OsLauncher};
use tauri::State;

use crate::app::ManagedRuntime;
use crate::commands::{run_blocking, selected_project_target, LaunchResult};
use crate::error::{lock_error, CommandResult};
use crate::run_checks::{project_preset, read_project_config};

const MAX_WORDS: usize = 32;
const MAX_COMMAND_CHARS: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ProjectStep {
    Start,
    Run,
    Package,
}

impl ProjectStep {
    const ORDER: [Self; 3] = [Self::Start, Self::Run, Self::Package];

    fn reifu_name(self) -> &'static str {
        match self {
            Self::Start => "Start",
            Self::Run => "Run",
            Self::Package => "Package",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct ProjectCommand {
    pub step: ProjectStep,
    pub label: String,
    pub command: String,
    pub ready: bool,
    pub reason: Option<String>,
}

/// `.reifu.jsonc` の `Start`・`Run`・`Package` を、この順で返す（016 §3.1）。
pub(crate) fn read_project_commands(root: &str) -> Vec<ProjectCommand> {
    let Some(config) = read_project_config(root) else {
        return Vec::new();
    };
    let workflow = config.get("workflow");
    let entries: Vec<&Value> = workflow
        .and_then(|workflow| workflow.get("commands"))
        .and_then(Value::as_array)
        .map(|list| list.iter().collect())
        .unwrap_or_default();
    let find = |step: ProjectStep| {
        entries.iter().find_map(|entry| {
            (entry.get("step")?.as_str()? == step.reifu_name())
                .then(|| entry.get("run")?.as_str().map(ToString::to_string))
                .flatten()
        })
    };
    let has_start = find(ProjectStep::Start).is_some();
    let missing = missing_files(root, workflow);
    ProjectStep::ORDER
        .into_iter()
        .filter_map(|step| {
            let command = find(step)?;
            let label = match step {
                ProjectStep::Start => "起動",
                ProjectStep::Run if has_start => "開発者モードで起動",
                ProjectStep::Run => "起動",
                ProjectStep::Package => "インストーラーを作る",
            };
            let reason = if command_words(&command).is_none() {
                Some(format!(
                    "このコマンドは shikiban から動かせません: {command}"
                ))
            } else if !missing.is_empty() {
                Some(format!(
                    "まだ {} がありません（ランで作られます）",
                    missing.join("・")
                ))
            } else {
                None
            };
            Some(ProjectCommand {
                step,
                label: label.to_string(),
                command,
                ready: reason.is_none(),
                reason,
            })
        })
        .collect()
}

/// `workflow.require_files` のうち、プロジェクトにないもの。
fn missing_files(root: &str, workflow: Option<&Value>) -> Vec<String> {
    workflow
        .and_then(|workflow| workflow.get("require_files"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter(|file| {
            let relative = Path::new(file);
            relative.is_absolute()
                || relative
                    .components()
                    .any(|part| !matches!(part, std::path::Component::Normal(_)))
                || !Path::new(root).join(relative).exists()
        })
        .map(ToString::to_string)
        .collect()
}

/// 英数字と `. _ : / = @ + -` の語を空白で区切ったものだけを受け付ける（016 §3.1）。
fn command_words(command: &str) -> Option<Vec<String>> {
    if command.chars().count() > MAX_COMMAND_CHARS {
        return None;
    }
    let words: Vec<String> = command
        .split_whitespace()
        .map(ToString::to_string)
        .collect();
    let safe = |word: &String| {
        word.chars().all(|c| {
            c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | ':' | '/' | '=' | '@' | '+' | '-')
        })
    };
    (!words.is_empty() && words.len() <= MAX_WORDS && words.iter().all(safe)).then_some(words)
}

/// step のコマンドを外部ターミナルで動かす（016 §3.2）。
pub(crate) fn execute_project_command(
    root: &str,
    step: ProjectStep,
    launcher_kind: LauncherKind,
    resolver: &dyn Fn(&str) -> CommandResult<String>,
    launcher: &dyn Launcher,
) -> CommandResult<LaunchResult> {
    let command = read_project_commands(root)
        .into_iter()
        .find(|command| command.step == step)
        .ok_or_else(|| {
            UiError::new(
                ErrorCode::LaunchFailed,
                format!(
                    ".reifu.jsonc に {} のコマンドがありません",
                    step.reifu_name()
                ),
            )
        })?;
    if let Some(reason) = command.reason {
        return Err(UiError::new(ErrorCode::LaunchFailed, reason));
    }
    let words = command_words(&command.command)
        .ok_or_else(|| UiError::new(ErrorCode::UnsafeArgument, command.command.clone()))?;
    let resolved = resolver(&words[0])?;
    let project = Path::new(root)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(root);
    let title = format!("{project}: {}", command.label);
    let plan = plan_project_command(
        &title,
        &resolved,
        &words[1..],
        root,
        launcher_kind,
        launcher.is_wt_available(),
    )?;
    launcher.launch(&plan)?;
    Ok(LaunchResult {
        name: command.command,
        cwd: plan.cwd,
        mode: plan.mode,
    })
}

#[tauri::command]
pub async fn project_commands(
    project: String,
    runtime: State<'_, ManagedRuntime>,
) -> CommandResult<Vec<ProjectCommand>> {
    let root = {
        let guard = runtime.0.lock().map_err(|_| lock_error())?;
        selected_project_target(&guard, &project)?
    };
    run_blocking(move || Ok(read_project_commands(&root))).await
}

#[tauri::command]
pub async fn run_project_command(
    project: String,
    step: ProjectStep,
    runtime: State<'_, ManagedRuntime>,
) -> CommandResult<LaunchResult> {
    let (root, launcher_kind) = {
        let guard = runtime.0.lock().map_err(|_| lock_error())?;
        (
            selected_project_target(&guard, &project)?,
            guard.config.general.launcher,
        )
    };
    run_blocking(move || {
        execute_project_command(&root, step, launcher_kind, &resolve_executable, &OsLauncher)
    })
    .await
}

fn has_package_command(config: &Value) -> bool {
    config
        .get("workflow")
        .and_then(|workflow| workflow.get("commands"))
        .and_then(Value::as_array)
        .is_some_and(|entries| {
            entries.iter().any(|entry| {
                entry.get("step").and_then(Value::as_str) == Some(ProjectStep::Package.reifu_name())
                    && entry.get("run").and_then(Value::as_str).is_some()
            })
        })
}

fn package_output_setting(config: &Value) -> Option<&str> {
    config
        .get("workflow")
        .and_then(|workflow| workflow.get("package_output"))
        .and_then(Value::as_str)
}

fn detect_project_installer(root: &str) -> Option<DetectedInstaller> {
    let config = read_project_config(root)?;
    if !has_package_command(&config) {
        return None;
    }
    find_latest_installer(root, package_output_setting(&config))
}

/// `Package` コマンドがあるプロジェクトの最新インストーラー情報（021 §3.1）。
pub(crate) fn installer_for_project(root: &str) -> Option<ProjectInstaller> {
    detect_project_installer(root).map(|found| found.info)
}

/// 最新のインストーラーを再検出し、エクスプローラーで選択した状態で開く（021 §3.2）。
pub(crate) fn open_installer_folder_with(
    root: &str,
    opener: &dyn Fn(&Path) -> CommandResult<()>,
) -> CommandResult<String> {
    let found = detect_project_installer(root).ok_or_else(|| {
        UiError::new(
            ErrorCode::PathInvalid,
            "インストーラーが見つかりません。「インストーラーを作る」で作ってからもう一度試してください",
        )
    })?;
    opener(&found.path)?;
    Ok(found.info.name)
}

#[tauri::command]
pub async fn project_installer(
    project: String,
    runtime: State<'_, ManagedRuntime>,
) -> CommandResult<Option<ProjectInstaller>> {
    let root = project_root(&runtime, &project)?;
    run_blocking(move || Ok(installer_for_project(&root))).await
}

#[tauri::command]
pub async fn open_project_installer_folder(
    project: String,
    runtime: State<'_, ManagedRuntime>,
) -> CommandResult<String> {
    let root = project_root(&runtime, &project)?;
    run_blocking(move || open_installer_folder_with(&root, &reveal_in_explorer)).await
}

/// アイコンを扱うのは `ts-electron` のプロジェクトだけ（017 §3.1）。
const ICON_PRESET: &str = "ts-electron";

fn project_root(runtime: &State<'_, ManagedRuntime>, project: &str) -> CommandResult<String> {
    let guard = runtime.0.lock().map_err(|_| lock_error())?;
    selected_project_target(&guard, project)
}

/// `ts-electron` のプロジェクトなら今のアイコン、ほかは `None`。
pub(crate) fn icon_for_project(root: &str) -> Option<ProjectIcon> {
    (project_preset(root).as_deref() == Some(ICON_PRESET)).then(|| read_project_icon(root))
}

pub(crate) fn replace_icon_for_project(root: &str, source: &str) -> CommandResult<AppIcon> {
    if project_preset(root).as_deref() != Some(ICON_PRESET) {
        return Err(UiError::new(
            ErrorCode::PathInvalid,
            "アイコンを差し替えられるのは ts-electron のプロジェクトだけです",
        ));
    }
    replace_project_icon(root, source)
}

#[tauri::command]
pub async fn project_icon(
    project: String,
    runtime: State<'_, ManagedRuntime>,
) -> CommandResult<Option<ProjectIcon>> {
    let root = project_root(&runtime, &project)?;
    run_blocking(move || Ok(icon_for_project(&root))).await
}

/// 選んだ画像を確かめてから `build/icon.png` に置き換える（017 §3.2）。
#[tauri::command]
pub async fn replace_app_icon(
    project: String,
    path: String,
    runtime: State<'_, ManagedRuntime>,
) -> CommandResult<AppIcon> {
    let root = project_root(&runtime, &project)?;
    run_blocking(move || replace_icon_for_project(&root, &path)).await
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use shikiban_core::launch::{LaunchMode, LaunchPlan};

    use super::*;

    struct RecordingLauncher(RefCell<Vec<LaunchPlan>>);

    impl Launcher for RecordingLauncher {
        fn is_wt_available(&self) -> bool {
            true
        }

        fn launch(&self, plan: &LaunchPlan) -> Result<(), UiError> {
            self.0.borrow_mut().push(plan.clone());
            Ok(())
        }
    }

    fn project(config: &str, files: &[&str]) -> (tempfile::TempDir, String) {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join(".reifu.jsonc"), config).expect("config");
        for file in files {
            std::fs::write(dir.path().join(file), "{}").expect("file");
        }
        let root = dunce_root(dir.path());
        (dir, root)
    }

    fn dunce_root(path: &Path) -> String {
        let canonical = path.canonicalize().expect("canonicalize");
        let text = canonical.to_string_lossy().into_owned();
        text.strip_prefix(r"\\?\").unwrap_or(&text).to_string()
    }

    const ELECTRON: &str = r#"{
      // ts-electron
      "workflow": {
        "require_files": ["package.json"],
        "commands": [
          { "step": "Setup", "run": "npm install" },
          { "step": "Package", "run": "npm run package" },
          { "step": "Run", "run": "npm run dev" },
          { "step": "Start", "run": "npm start" },
          { "step": "Start", "run": "npm run other" },
        ],
      },
    }"#;

    fn summary(commands: &[ProjectCommand]) -> Vec<(ProjectStep, &str, &str, bool)> {
        commands
            .iter()
            .map(|c| (c.step, c.label.as_str(), c.command.as_str(), c.ready))
            .collect()
    }

    #[test]
    fn lists_start_run_and_package_in_order_with_labels() {
        let (_dir, root) = project(ELECTRON, &["package.json"]);
        assert_eq!(
            summary(&read_project_commands(&root)),
            vec![
                (ProjectStep::Start, "起動", "npm start", true),
                (ProjectStep::Run, "開発者モードで起動", "npm run dev", true),
                (
                    ProjectStep::Package,
                    "インストーラーを作る",
                    "npm run package",
                    true
                ),
            ]
        );

        let (_dir, root) = project(
            r#"{"workflow":{"commands":[{"step":"Run","run":"cargo run"},{"step":"Test","run":"cargo test"}]}}"#,
            &[],
        );
        assert_eq!(
            summary(&read_project_commands(&root)),
            vec![(ProjectStep::Run, "起動", "cargo run", true)]
        );
    }

    #[test]
    fn missing_files_and_unsafe_commands_are_not_ready_and_bad_configs_show_nothing() {
        let (_dir, root) = project(ELECTRON, &[]);
        let commands = read_project_commands(&root);
        assert_eq!(commands.len(), 3);
        for command in &commands {
            assert!(!command.ready);
            assert_eq!(
                command.reason.as_deref(),
                Some("まだ package.json がありません（ランで作られます）")
            );
        }

        let (_dir, root) = project(
            r#"{"workflow":{"commands":[{"step":"Start","run":"npm start & calc"},{"step":"Run","run":"npm run \"dev\""}]}}"#,
            &[],
        );
        let commands = read_project_commands(&root);
        assert!(commands.iter().all(|c| !c.ready));
        assert_eq!(
            commands[0].reason.as_deref(),
            Some("このコマンドは shikiban から動かせません: npm start & calc")
        );
        assert!(command_words(&"a ".repeat(MAX_WORDS + 1)).is_none());
        assert!(command_words(&"a".repeat(MAX_COMMAND_CHARS + 1)).is_none());
        assert!(command_words("").is_none());
        assert_eq!(
            command_words("npx electron-builder --win=nsis -c.extraMetadata.main=dist/main.js"),
            Some(vec![
                "npx".to_string(),
                "electron-builder".to_string(),
                "--win=nsis".to_string(),
                "-c.extraMetadata.main=dist/main.js".to_string()
            ])
        );

        let (_dir, root) = project(ELECTRON, &["package.json"]);
        let traversal = ELECTRON.replace(r#"["package.json"]"#, r#"["../package.json"]"#);
        std::fs::write(Path::new(&root).join(".reifu.jsonc"), traversal).expect("write");
        assert!(read_project_commands(&root).iter().all(|c| !c.ready));

        for broken in ["{", "[]", r#"{"workflow":{"commands":"npm start"}}"#] {
            let (_dir, root) = project(broken, &[]);
            assert!(read_project_commands(&root).is_empty());
        }
        let dir = tempfile::tempdir().expect("tempdir");
        assert!(read_project_commands(&dunce_root(dir.path())).is_empty());
    }

    #[test]
    fn csp_only_adds_data_images() {
        let config: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).expect("tauri.conf.json");
        assert_eq!(
            config["app"]["security"]["csp"],
            "default-src 'self'; img-src 'self' data:"
        );
    }

    #[test]
    fn icons_are_only_for_ts_electron_projects() {
        let (_dir, root) = project(r#"{"project":{"preset":"ts-electron"}}"#, &[]);
        let icon = icon_for_project(&root).expect("electron");
        assert_eq!((icon.icon, icon.problem), (None, None));
        let images = tempfile::tempdir().expect("images");
        let err =
            replace_icon_for_project(&root, &images.path().join("missing.png").to_string_lossy())
                .expect_err("missing");
        assert_eq!(err.code, ErrorCode::PathInvalid);

        let (_dir, root) = project(r#"{"project":{"preset":"rust-cli"}}"#, &[]);
        assert!(icon_for_project(&root).is_none());
        let err = replace_icon_for_project(&root, r"C:\x.png").expect_err("rust");
        assert!(err.message.contains("ts-electron"));
        assert!(!Path::new(&root).join("build").exists());
    }

    #[test]
    fn runs_only_ready_steps_through_cmd_k_in_the_project() {
        let (_dir, root) = project(ELECTRON, &["package.json"]);
        let launcher = RecordingLauncher(RefCell::new(Vec::new()));
        let npm = r"C:\Program Files\nodejs\npm.cmd".to_string();
        let resolver = |program: &str| -> CommandResult<String> {
            assert_eq!(program, "npm");
            Ok(npm.clone())
        };
        let result = execute_project_command(
            &root,
            ProjectStep::Package,
            LauncherKind::WindowsTerminal,
            &resolver,
            &launcher,
        )
        .expect("launch");
        assert_eq!(result.name, "npm run package");
        assert_eq!(result.mode, LaunchMode::WindowsTerminal);
        let plans = launcher.0.borrow();
        let args = &plans[0].args;
        let name = Path::new(&root)
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        assert_eq!(args[4], format!("{name}: インストーラーを作る"));
        assert_eq!(args[6], root);
        assert_eq!(
            &args[7..],
            ["cmd.exe", "/d", "/k", npm.as_str(), "run", "package"]
        );
        drop(plans);

        std::fs::remove_file(Path::new(&root).join("package.json")).expect("remove");
        let err = execute_project_command(
            &root,
            ProjectStep::Start,
            LauncherKind::Console,
            &resolver,
            &launcher,
        )
        .expect_err("not ready");
        assert!(err.message.contains("package.json"));
        let (_dir, root) = project(r#"{"workflow":{"commands":[]}}"#, &[]);
        let err = execute_project_command(
            &root,
            ProjectStep::Run,
            LauncherKind::Console,
            &resolver,
            &launcher,
        )
        .expect_err("no command");
        assert!(err.message.contains("Run"));
        assert_eq!(launcher.0.borrow().len(), 1);
    }

    #[test]
    fn installer_detection_requires_package_command_and_honors_package_output() {
        let (_dir, root) = project(ELECTRON, &["package.json"]);
        assert!(installer_for_project(&root).is_none());
        let err = open_installer_folder_with(&root, &|_| Ok(())).expect_err("missing installer");
        assert_eq!(err.code, ErrorCode::PathInvalid);

        let release = Path::new(&root).join("release");
        std::fs::create_dir_all(&release).expect("release");
        let exe = release.join("my-app Setup 1.0.0.exe");
        std::fs::write(&exe, b"exe").expect("exe");
        let info = installer_for_project(&root).expect("detected");
        assert_eq!(info.name, "my-app Setup 1.0.0.exe");
        assert!(info.modified_ms.is_some());

        let opened = RefCell::new(Vec::new());
        let opened_name = open_installer_folder_with(&root, &|path| {
            opened.borrow_mut().push(path.to_path_buf());
            Ok(())
        })
        .expect("open");
        assert_eq!(opened_name, "my-app Setup 1.0.0.exe");
        assert_eq!(
            opened.borrow().as_slice(),
            [std::path::PathBuf::from(dunce_root(&exe))]
        );

        // Package コマンドがないプロジェクトでは release/ に .exe があっても検出しない
        let (_dir, no_pkg) = project(
            r#"{"workflow":{"commands":[{"step":"Run","run":"cargo run"}]}}"#,
            &[],
        );
        std::fs::create_dir_all(Path::new(&no_pkg).join("release")).expect("release");
        std::fs::write(Path::new(&no_pkg).join("release").join("a.exe"), b"exe").expect("exe");
        assert!(installer_for_project(&no_pkg).is_none());

        // workflow.package_output を優先する
        let (_dir, custom) = project(
            r#"{"workflow":{"package_output":"out/installers","commands":[{"step":"Package","run":"npm run package"}]}}"#,
            &[],
        );
        std::fs::create_dir_all(Path::new(&custom).join("release")).expect("release");
        std::fs::write(
            Path::new(&custom).join("release").join("ignored.exe"),
            b"exe",
        )
        .expect("ignored");
        let out_dir = Path::new(&custom).join("out").join("installers");
        std::fs::create_dir_all(&out_dir).expect("out");
        std::fs::write(out_dir.join("custom.msi"), b"msi").expect("msi");
        assert_eq!(
            installer_for_project(&custom).expect("custom").name,
            "custom.msi"
        );
    }
}
