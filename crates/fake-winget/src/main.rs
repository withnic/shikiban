use std::env;
use std::fs;
use std::io::{self, Write};
use std::path::Path;
use std::process;
use std::thread;
use std::time::Duration;

const WINGET_EXIT_ALREADY_INSTALLED: i32 = -1_978_335_189;

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();

    if let Ok(path) = env::var("FAKE_WINGET_ARGS_FILE") {
        if !path.is_empty() {
            if let Ok(serialized) = serde_json::to_string_pretty(&args) {
                let _ = fs::write(&path, serialized);
            }
        }
    }

    let scenario = env::var("FAKE_WINGET_SCENARIO").unwrap_or_else(|_| "ok".to_string());
    let sleep_ms = env::var("FAKE_WINGET_SLEEP_MS")
        .ok()
        .and_then(|s| s.parse::<u64>().ok());

    match scenario.as_str() {
        "ok" => {
            println!("Found package");
            let _ = io::stdout().flush();
            create_configured_file();
            println!("Successfully installed");
            let _ = io::stdout().flush();
            process::exit(0);
        }
        "already_installed" => {
            println!("Found an existing package already installed.");
            let _ = io::stdout().flush();
            create_configured_file();
            process::exit(WINGET_EXIT_ALREADY_INSTALLED);
        }
        "success_no_file" => {
            println!("Installer exited with code 0");
            let _ = io::stdout().flush();
            process::exit(0);
        }
        "fail" => {
            println!("Starting package install...");
            let _ = io::stdout().flush();
            eprintln!("Installer failed with exit code 1");
            let _ = io::stderr().flush();
            process::exit(1);
        }
        "hang" => {
            println!("READY");
            let _ = io::stdout().flush();
            if let Ok(ready_file) = env::var("FAKE_WINGET_READY_FILE") {
                if !ready_file.is_empty() {
                    let _ = fs::write(ready_file, "ready");
                }
            }
            thread::sleep(Duration::from_millis(sleep_ms.unwrap_or(30_000)));
            process::exit(0);
        }
        other => {
            eprintln!("unknown FAKE_WINGET_SCENARIO: {other}");
            process::exit(2);
        }
    }
}

fn create_configured_file() {
    if let Ok(path_str) = env::var("FAKE_WINGET_CREATE_FILE") {
        if !path_str.is_empty() {
            let path = Path::new(&path_str);
            if let Some(parent) = path.parent() {
                let _ = fs::create_dir_all(parent);
            }
            let _ = fs::write(path, b"fake binary");
        }
    }
}
