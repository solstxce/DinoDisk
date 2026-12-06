#![windows_subsystem = "windows"]

mod engine;
mod payload;
mod ui;

use std::path::PathBuf;

fn main() {
    let mut silent = false;
    let mut uninstall = false;
    let mut custom_dir: Option<PathBuf> = None;

    for arg in std::env::args().skip(1) {
        let lower = arg.to_ascii_lowercase();
        if lower == "/s" || lower == "--silent" || lower == "-s" {
            silent = true;
        } else if lower == "--uninstall" || lower == "/uninstall" {
            uninstall = true;
        } else if let Some(rest) = arg.strip_prefix("--dir=") {
            custom_dir = Some(PathBuf::from(rest.trim_matches('"')));
        }
    }

    if silent {
        let existing = engine::detect_existing();
        let dir = custom_dir.unwrap_or_else(|| existing.dir.clone());
        let res = if uninstall {
            engine::run_uninstall(&dir, |_, _| {})
        } else {
            let plan = engine::InstallPlan {
                action: engine::action_for(&existing, false),
                dir,
                start_menu: true,
                desktop_shortcut: false,
                launch_after: false,
            };
            engine::run_install(&plan, |_, _| {}).map(|_| ())
        };
        if res.is_err() {
            std::process::exit(1);
        }
        return;
    }

    ui::run_gui(uninstall, custom_dir);
}
