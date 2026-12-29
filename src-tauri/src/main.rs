#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod chat;
mod commands;
mod error;
mod executables;
mod overview;
mod project_commands;
mod project_docs;
mod run_checks;
mod runs;
mod settings;
mod setup;
mod updates;

fn main() {
    if let Err(err) = app::run() {
        eprintln!("shikiban の起動に失敗しました: {err}");
        std::process::exit(1);
    }
}
