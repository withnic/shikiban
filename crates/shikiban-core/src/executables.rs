#[derive(Clone, Copy)]
pub enum InstallLocation {
    File(&'static str, &'static str),
    VersionedGoLand,
}

use InstallLocation::{File, VersionedGoLand};

pub fn known_locations(command: &str) -> &'static [InstallLocation] {
    let name = command.to_ascii_lowercase();
    match name.as_str() {
        "reifu" | "reifu.exe" => &[
            File("LOCALAPPDATA", "Programs/reifu/reifu.exe"),
            File("USERPROFILE", "go/bin/reifu.exe"),
        ],
        "git" | "git.exe" => &[
            File("ProgramFiles", "Git/cmd/git.exe"),
            File("LOCALAPPDATA", "Programs/Git/cmd/git.exe"),
        ],
        "cargo" | "cargo.exe" => &[File("USERPROFILE", ".cargo/bin/cargo.exe")],
        "rustup" | "rustup.exe" => &[File("USERPROFILE", ".cargo/bin/rustup.exe")],
        "go" | "go.exe" => &[File("ProgramFiles", "Go/bin/go.exe")],
        "node" | "node.exe" => &[File("ProgramFiles", "nodejs/node.exe")],
        "npm" | "npm.cmd" => &[File("ProgramFiles", "nodejs/npm.cmd")],
        "wt" | "wt.exe" => &[File("LOCALAPPDATA", "Microsoft/WindowsApps/wt.exe")],
        "winget" | "winget.exe" => &[File("LOCALAPPDATA", "Microsoft/WindowsApps/winget.exe")],
        "goland" => &[
            File("LOCALAPPDATA", "JetBrains/Toolbox/scripts/goland.cmd"),
            VersionedGoLand,
            File("LOCALAPPDATA", "Programs/GoLand/bin/goland64.exe"),
        ],
        "zed" => &[
            File("LOCALAPPDATA", "Programs/Zed/bin/Zed.exe"),
            File("LOCALAPPDATA", "Programs/Zed/Zed.exe"),
        ],
        "code" => &[
            File("LOCALAPPDATA", "Programs/Microsoft VS Code/bin/code.cmd"),
            File("ProgramFiles", "Microsoft VS Code/bin/code.cmd"),
        ],
        "claude" => &[File("APPDATA", "npm/claude.cmd")],
        "codex" => &[File("APPDATA", "npm/codex.cmd")],
        "gemini" => &[File("APPDATA", "npm/gemini.cmd")],
        "agy" => &[File("LOCALAPPDATA", "agy/bin/agy.exe")],
        _ => &[],
    }
}

pub fn goland_version(folder: &str) -> Option<Vec<u32>> {
    folder
        .strip_prefix("GoLand ")?
        .split('.')
        .map(|part| {
            if part.is_empty() || !part.bytes().all(|byte| byte.is_ascii_digit()) {
                return None;
            }
            part.parse().ok()
        })
        .collect()
}
