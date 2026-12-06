use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;
use winreg::enums::*;
use winreg::RegKey;

use crate::payload::{extract_payload, load_embedded_payload};

pub const APP_NAME: &str = "DinoDisk";
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\DinoDisk";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Install,
    Update,
    Repair,
    Uninstall,
}

impl Action {
    pub fn button_label(self) -> &'static str {
        match self {
            Action::Install => "Install DinoDisk",
            Action::Update => "Update DinoDisk",
            Action::Repair => "Reinstall DinoDisk",
            Action::Uninstall => "Uninstall DinoDisk",
        }
    }
}

#[derive(Clone)]
pub struct ExistingInstall {
    pub installed: bool,
    pub dir: PathBuf,
    pub version: Option<String>,
}

pub fn default_install_dir() -> PathBuf {
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        return PathBuf::from(local).join("Programs").join(APP_NAME);
    }
    PathBuf::from(r"C:\DinoDisk")
}

pub fn detect_existing() -> ExistingInstall {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    if let Ok(key) = hkcu.open_subkey(UNINSTALL_KEY) {
        let dir_str: Result<String, _> = key.get_value("InstallLocation");
        let ver: Option<String> = key.get_value("DisplayVersion").ok();
        if let Ok(d) = dir_str {
            let p = PathBuf::from(d);
            if p.exists() {
                return ExistingInstall {
                    installed: true,
                    dir: p,
                    version: ver,
                };
            }
        }
    }
    ExistingInstall {
        installed: false,
        dir: default_install_dir(),
        version: None,
    }
}

pub fn action_for(existing: &ExistingInstall, force_uninstall: bool) -> Action {
    if force_uninstall {
        return Action::Uninstall;
    }
    if !existing.installed {
        return Action::Install;
    }
    match &existing.version {
        Some(v) if v == APP_VERSION => Action::Repair,
        Some(_) => Action::Update,
        None => Action::Update,
    }
}

pub struct InstallPlan {
    pub action: Action,
    pub dir: PathBuf,
    pub start_menu: bool,
    pub desktop_shortcut: bool,
    pub launch_after: bool,
}

fn close_running_dinodisk() {
    let mut cmd = Command::new("taskkill");
    cmd.creation_flags(CREATE_NO_WINDOW);
    let _ = cmd.args(["/IM", "dinodisk.exe", "/F"]).output();
    let mut cmd2 = Command::new("taskkill");
    cmd2.creation_flags(CREATE_NO_WINDOW);
    let _ = cmd2.args(["/IM", "DinoDisk.exe", "/F"]).output();
    std::thread::sleep(Duration::from_millis(250));
}

fn create_shortcut(lnk_path: &Path, target_exe: &Path, working_dir: &Path) -> Result<(), String> {
    if let Some(parent) = lnk_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let lnk = lnk_path.to_string_lossy().replace('\'', "''");
    let target = target_exe.to_string_lossy().replace('\'', "''");
    let work = working_dir.to_string_lossy().replace('\'', "''");
    let ps = format!(
        "$ws = New-Object -ComObject WScript.Shell; \
         $s = $ws.CreateShortcut('{lnk}'); \
         $s.TargetPath = '{target}'; \
         $s.WorkingDirectory = '{work}'; \
         $s.IconLocation = '{target},0'; \
         $s.Description = 'DinoDisk — Drive Health & Space Analyzer'; \
         $s.Save()"
    );
    let mut cmd = Command::new("powershell");
    cmd.creation_flags(CREATE_NO_WINDOW);
    let out = cmd
        .args(["-NoProfile", "-NonInteractive", "-Command", &ps])
        .output()
        .map_err(|e| format!("Failed to create shortcut: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "Shortcut creation failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(())
}

fn start_menu_lnk() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|a| {
        PathBuf::from(a)
            .join("Microsoft")
            .join("Windows")
            .join("Start Menu")
            .join("Programs")
            .join(format!("{APP_NAME}.lnk"))
    })
}

fn desktop_lnk() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE").map(|u| {
        PathBuf::from(u)
            .join("Desktop")
            .join(format!("{APP_NAME}.lnk"))
    })
}

fn register_uninstall(install_dir: &Path, exe_path: &Path, uninstaller_path: &Path) -> Result<(), String> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let (key, _) = hkcu
        .create_subkey(UNINSTALL_KEY)
        .map_err(|e| format!("Failed to write Uninstall registry key: {e}"))?;

    let _ = key.set_value("DisplayName", &APP_NAME);
    let _ = key.set_value("DisplayVersion", &APP_VERSION);
    let _ = key.set_value("Publisher", &"DinoDisk");
    let _ = key.set_value("InstallLocation", &install_dir.to_string_lossy().to_string());
    let _ = key.set_value("DisplayIcon", &format!("{},0", exe_path.display()));
    let _ = key.set_value(
        "UninstallString",
        &format!("\"{}\" --uninstall", uninstaller_path.display()),
    );
    let _ = key.set_value(
        "QuietUninstallString",
        &format!("\"{}\" --uninstall /S", uninstaller_path.display()),
    );
    let _ = key.set_value("NoModify", &1u32);
    let _ = key.set_value("NoRepair", &1u32);
    let _ = key.set_value("EstimatedSize", &14_000u32); // ~14 MB unpacked
    Ok(())
}

pub fn run_install<F>(plan: &InstallPlan, mut on_progress: F) -> Result<PathBuf, String>
where
    F: FnMut(&str, f32),
{
    on_progress("Verifying installer package (SHA-256)…", 0.10);
    let payload = load_embedded_payload()?;

    on_progress("Closing any running DinoDisk instances…", 0.20);
    close_running_dinodisk();

    on_progress("Extracting files (zstd)…", 0.30);
    extract_payload(&payload, &plan.dir, |name, frac| {
        let overall = 0.30 + frac * 0.45;
        on_progress(&format!("Extracting {name}…"), overall);
    })?;

    // Locate installed main executable
    let exe_path = if plan.dir.join("DinoDisk.exe").exists() {
        plan.dir.join("DinoDisk.exe")
    } else {
        plan.dir.join("dinodisk.exe")
    };

    // Copy setup executable as Uninstall.exe (without payload? keeping self works cleanly too)
    on_progress("Registering in Windows Installed Apps…", 0.80);
    let uninstaller_path = plan.dir.join("Uninstall.exe");
    if let Ok(self_exe) = std::env::current_exe() {
        if self_exe != uninstaller_path {
            let _ = fs::copy(&self_exe, &uninstaller_path);
        }
    }
    register_uninstall(&plan.dir, &exe_path, &uninstaller_path)?;

    on_progress("Creating shortcuts…", 0.90);
    if plan.start_menu {
        if let Some(lnk) = start_menu_lnk() {
            let _ = create_shortcut(&lnk, &exe_path, &plan.dir);
        }
    }
    if plan.desktop_shortcut {
        if let Some(lnk) = desktop_lnk() {
            let _ = create_shortcut(&lnk, &exe_path, &plan.dir);
        }
    }

    on_progress("Installation complete!", 1.0);

    if plan.launch_after && exe_path.exists() {
        let _ = Command::new(&exe_path).spawn();
    }

    Ok(exe_path)
}

pub fn run_uninstall<F>(install_dir: &Path, mut on_progress: F) -> Result<(), String>
where
    F: FnMut(&str, f32),
{
    on_progress("Closing running DinoDisk…", 0.15);
    close_running_dinodisk();

    on_progress("Removing shortcuts…", 0.40);
    if let Some(lnk) = start_menu_lnk() {
        let _ = fs::remove_file(lnk);
    }
    if let Some(lnk) = desktop_lnk() {
        let _ = fs::remove_file(lnk);
    }

    on_progress("Removing registry entries…", 0.65);
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let _ = hkcu.delete_subkey_all(UNINSTALL_KEY);

    on_progress("Cleaning installation files…", 0.85);
    // Remove all files except ourselves (Uninstall.exe) if running from inside install_dir
    let self_exe = std::env::current_exe().ok();
    if let Ok(rd) = fs::read_dir(install_dir) {
        for entry in rd.flatten() {
            let p = entry.path();
            if self_exe.as_ref() == Some(&p) {
                continue;
            }
            if p.is_dir() {
                let _ = fs::remove_dir_all(&p);
            } else {
                let _ = fs::remove_file(&p);
            }
        }
    }

    // Schedule self-deletion of Uninstall.exe and empty folder after exit
    let dir_str = install_dir.to_string_lossy().replace('\'', "''");
    let mut cmd = Command::new("powershell");
    cmd.creation_flags(CREATE_NO_WINDOW);
    let _ = cmd
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-Command",
            &format!("Start-Sleep -Seconds 1; Remove-Item -Recurse -Force '{dir_str}' -ErrorAction SilentlyContinue"),
        ])
        .spawn();

    on_progress("DinoDisk has been uninstalled.", 1.0);
    Ok(())
}
