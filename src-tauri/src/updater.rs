use reqwest::blocking::Client;
use reqwest::header::{ACCEPT_RANGES, CONTENT_LENGTH, RANGE, USER_AGENT};
use serde::{Deserialize, Serialize};
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

const REPO_LATEST_URL: &str = "https://api.github.com/repos/solstxce/DinoDisk/releases/latest";
const UA: &str = concat!("DinoDisk/", env!("CARGO_PKG_VERSION"));
const DOWNLOAD_THREADS: usize = 6;
const MIN_MULTITHREAD_BYTES: u64 = 512 * 1024;

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    pub current_version: String,
    pub latest_version: String,
    pub update_available: bool,
    pub release_notes: String,
    pub release_url: String,
    pub asset_name: Option<String>,
    pub asset_url: Option<String>,
    pub asset_size: Option<u64>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct UpdateProgress {
    pub downloaded: u64,
    pub total: u64,
    pub percent: f64,
    pub speed_bps: u64,
    pub threads: usize,
    pub stage: String,
    pub file_path: Option<String>,
}

#[derive(Serialize, Deserialize, Clone)]
struct ChunkState {
    start: u64,
    end: u64,
    downloaded: u64,
}

#[derive(Serialize, Deserialize)]
struct DownloadState {
    total_size: u64,
    chunks: Vec<ChunkState>,
}

#[derive(Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
    size: u64,
}

#[derive(Deserialize)]
struct GhRelease {
    tag_name: String,
    html_url: String,
    body: Option<String>,
    assets: Vec<GhAsset>,
}

fn parse_semver(v: &str) -> (u64, u64, u64) {
    let clean = v.trim().trim_start_matches('v');
    let mut parts = clean.split('.');
    let major = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    let minor = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    let patch = parts
        .next()
        .and_then(|s| s.split('-').next())
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    (major, minor, patch)
}

fn is_newer(latest: &str, current: &str) -> bool {
    parse_semver(latest) > parse_semver(current)
}

fn pick_platform_asset(assets: &[GhAsset]) -> Option<&GhAsset> {
    let os = std::env::consts::OS;
    let arch = std::env::consts::ARCH;

    match (os, arch) {
        ("windows", "x86_64") => assets
            .iter()
            .find(|a| {
                let n = a.name.to_lowercase();
                n.ends_with(".zip") && n.contains("portable") && (n.contains("x64") || n.contains("x86_64"))
            })
            .or_else(|| {
                assets.iter().find(|a| {
                    let n = a.name.to_lowercase();
                    n.ends_with("-setup.exe") && (n.contains("x64") || n.contains("x86_64"))
                })
            })
            .or_else(|| assets.iter().find(|a| a.name.to_lowercase().ends_with("-setup.exe"))),
        ("windows", "aarch64") => assets
            .iter()
            .find(|a| {
                let n = a.name.to_lowercase();
                n.ends_with(".zip") && n.contains("portable") && (n.contains("arm64") || n.contains("aarch64"))
            })
            .or_else(|| {
                assets.iter().find(|a| {
                    let n = a.name.to_lowercase();
                    n.ends_with("-setup.exe") && (n.contains("arm64") || n.contains("aarch64"))
                })
            })
            .or_else(|| assets.iter().find(|a| a.name.to_lowercase().ends_with("-setup.exe"))),
        ("macos", "aarch64") => assets
            .iter()
            .find(|a| {
                let n = a.name.to_lowercase();
                n.ends_with(".dmg") && (n.contains("aarch64") || n.contains("arm64"))
            })
            .or_else(|| assets.iter().find(|a| a.name.to_lowercase().ends_with(".dmg"))),
        ("macos", "x86_64") => assets
            .iter()
            .find(|a| {
                let n = a.name.to_lowercase();
                n.ends_with(".dmg")
                    && (n.contains("x64") || n.contains("x86_64") || n.contains("intel"))
            })
            .or_else(|| assets.iter().find(|a| a.name.to_lowercase().ends_with(".dmg"))),
        ("linux", "aarch64") => assets
            .iter()
            .find(|a| {
                let n = a.name.to_lowercase();
                n.ends_with(".appimage") && (n.contains("aarch64") || n.contains("arm64"))
            })
            .or_else(|| assets.iter().find(|a| a.name.to_lowercase().ends_with(".appimage"))),
        ("linux", _) => assets
            .iter()
            .find(|a| {
                let n = a.name.to_lowercase();
                n.ends_with(".appimage")
                    && (n.contains("amd64") || n.contains("x86_64") || !n.contains("arm"))
            })
            .or_else(|| assets.iter().find(|a| a.name.to_lowercase().ends_with(".appimage"))),
        ("android", "aarch64") => assets
            .iter()
            .find(|a| {
                let n = a.name.to_lowercase();
                n.ends_with(".apk") && (n.contains("arm64") || n.contains("aarch64") || n.contains("universal"))
            })
            .or_else(|| assets.iter().find(|a| a.name.to_lowercase().ends_with(".apk"))),
        ("android", _) => assets
            .iter()
            .find(|a| a.name.to_lowercase().ends_with(".apk")),
        _ => None,
    }
}

fn build_client() -> Result<Client, String> {
    Client::builder()
        .user_agent(UA)
        .timeout(Duration::from_secs(300))
        .connect_timeout(Duration::from_secs(15))
        .build()
        .map_err(|e| format!("http client error: {e}"))
}

pub fn check_update_inner() -> Result<UpdateInfo, String> {
    let client = build_client()?;
    let resp = client
        .get(REPO_LATEST_URL)
        .header(USER_AGENT, UA)
        .send()
        .map_err(|e| format!("Failed to reach GitHub Releases: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!("GitHub API returned status {}", resp.status()));
    }

    let release: GhRelease = resp
        .json()
        .map_err(|e| format!("Failed to parse release metadata: {e}"))?;

    let current = env!("CARGO_PKG_VERSION").to_string();
    let latest = release.tag_name.trim_start_matches('v').to_string();
    let available = is_newer(&latest, &current);
    let asset = pick_platform_asset(&release.assets);

    Ok(UpdateInfo {
        current_version: current,
        latest_version: latest,
        update_available: available,
        release_notes: release.body.unwrap_or_default(),
        release_url: release.html_url,
        asset_name: asset.map(|a| a.name.clone()),
        asset_url: asset.map(|a| a.browser_download_url.clone()),
        asset_size: asset.map(|a| a.size),
    })
}

fn part_path(dest: &Path) -> PathBuf {
    PathBuf::from(format!("{}.part", dest.display()))
}

fn state_path(dest: &Path) -> PathBuf {
    PathBuf::from(format!("{}.state.json", dest.display()))
}

fn load_resume_state(state_file: &Path, part_file: &Path, total_size: u64) -> Option<Vec<ChunkState>> {
    let meta = std::fs::metadata(part_file).ok()?;
    if meta.len() != total_size {
        return None;
    }
    let raw = std::fs::read_to_string(state_file).ok()?;
    let parsed: DownloadState = serde_json::from_str(&raw).ok()?;
    if parsed.total_size != total_size || parsed.chunks.is_empty() {
        return None;
    }
    Some(parsed.chunks)
}

fn persist_state(state_file: &Path, total_size: u64, ranges: &[(u64, u64)], counters: &[Arc<AtomicU64>]) {
    let chunks: Vec<ChunkState> = ranges
        .iter()
        .zip(counters.iter())
        .map(|(&(start, end), c)| ChunkState {
            start,
            end,
            downloaded: c.load(Ordering::Relaxed),
        })
        .collect();
    let state = DownloadState { total_size, chunks };
    if let Ok(json) = serde_json::to_string(&state) {
        let _ = std::fs::write(state_file, json);
    }
}

fn download_multithreaded(
    app: &AppHandle,
    url: &str,
    dest: &PathBuf,
    expected_size: Option<u64>,
) -> Result<(), String> {
    let client = build_client()?;

    // Probe headers & resolve redirect URL (GitHub -> objects.githubusercontent.com)
    let head = client
        .head(url)
        .header(USER_AGENT, UA)
        .send()
        .map_err(|e| format!("Failed to probe update URL: {e}"))?;

    let final_url = head.url().to_string();
    let total_size = head
        .headers()
        .get(CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<u64>().ok())
        .or(expected_size)
        .unwrap_or(0);

    // 1. Verified temp cache hit: if completed installer is already cached with exact size, reuse it!
    if total_size > 0 {
        if let Ok(meta) = std::fs::metadata(dest) {
            if meta.len() == total_size {
                let _ = app.emit(
                    "update-progress",
                    UpdateProgress {
                        downloaded: total_size,
                        total: total_size,
                        percent: 100.0,
                        speed_bps: 0,
                        threads: DOWNLOAD_THREADS,
                        stage: "cached".into(),
                        file_path: Some(dest.to_string_lossy().to_string()),
                    },
                );
                return Ok(());
            }
        }
    }

    let supports_ranges = head
        .headers()
        .get(ACCEPT_RANGES)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_lowercase().contains("bytes"))
        .unwrap_or(false);

    let threads = if supports_ranges && total_size >= MIN_MULTITHREAD_BYTES {
        DOWNLOAD_THREADS
    } else {
        1
    };

    let part_file = part_path(dest);
    let state_file = state_path(dest);

    if threads == 1 {
        download_single(&client, app, &final_url, &part_file, total_size)?;
        let _ = std::fs::remove_file(&state_file);
        std::fs::rename(&part_file, dest)
            .map_err(|e| format!("Failed to finalize update file: {e}"))?;
        return Ok(());
    }

    // 2. Resume from existing chunk manifest if available, otherwise create fresh chunk plan
    let chunks: Vec<ChunkState> = match load_resume_state(&state_file, &part_file, total_size) {
        Some(existing) => existing,
        None => {
            let file =
                File::create(&part_file).map_err(|e| format!("Failed to create temp file: {e}"))?;
            file.set_len(total_size)
                .map_err(|e| format!("Failed to pre-allocate update file: {e}"))?;
            drop(file);

            let chunk_size = total_size.div_ceil(threads as u64);
            let mut fresh = Vec::with_capacity(threads);
            for i in 0..threads {
                let start = i as u64 * chunk_size;
                if start >= total_size {
                    break;
                }
                let end = ((start + chunk_size).min(total_size)) - 1;
                fresh.push(ChunkState {
                    start,
                    end,
                    downloaded: 0,
                });
            }
            fresh
        }
    };

    let ranges: Vec<(u64, u64)> = chunks.iter().map(|c| (c.start, c.end)).collect();
    let chunk_counters: Vec<Arc<AtomicU64>> = chunks
        .iter()
        .map(|c| Arc::new(AtomicU64::new(c.downloaded)))
        .collect();
    let initial_downloaded: u64 = chunks.iter().map(|c| c.downloaded).sum();
    let session_downloaded = Arc::new(AtomicU64::new(0));
    let done = Arc::new(AtomicBool::new(false));
    let start_time = Instant::now();

    let _ = app.emit(
        "update-progress",
        UpdateProgress {
            downloaded: initial_downloaded,
            total: total_size,
            percent: if total_size > 0 {
                (initial_downloaded as f64 / total_size as f64 * 100.0).min(100.0)
            } else {
                0.0
            },
            speed_bps: 0,
            threads: chunks.len(),
            stage: if initial_downloaded > 0 {
                "resuming".into()
            } else {
                "downloading".into()
            },
            file_path: None,
        },
    );

    // Background progress reporter & periodic resume-state checkpointing
    let prog_counters = chunk_counters.clone();
    let prog_ranges = ranges.clone();
    let prog_state_file = state_file.clone();
    let prog_session = Arc::clone(&session_downloaded);
    let prog_done = Arc::clone(&done);
    let prog_app = app.clone();
    let active_threads = chunks.len();
    let reporter = std::thread::spawn(move || {
        let mut tick: u32 = 0;
        while !prog_done.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(100));
            tick += 1;
            let total_dl: u64 = prog_counters.iter().map(|c| c.load(Ordering::Relaxed)).sum();
            let sess_dl = prog_session.load(Ordering::Relaxed);
            let elapsed = start_time.elapsed().as_secs_f64().max(0.05);
            let speed = (sess_dl as f64 / elapsed) as u64;
            let pct = if total_size > 0 {
                (total_dl as f64 / total_size as f64 * 100.0).min(100.0)
            } else {
                0.0
            };
            let _ = prog_app.emit(
                "update-progress",
                UpdateProgress {
                    downloaded: total_dl,
                    total: total_size,
                    percent: pct,
                    speed_bps: speed,
                    threads: active_threads,
                    stage: "downloading".into(),
                    file_path: None,
                },
            );
            // Checkpoint chunk offsets to disk every 500ms for crash/disconnect resume
            if tick % 5 == 0 {
                persist_state(&prog_state_file, total_size, &prog_ranges, &prog_counters);
            }
        }
    });

    let mut errors: Vec<String> = Vec::new();

    std::thread::scope(|s| {
        let mut handles = Vec::with_capacity(chunks.len());
        for (i, chunk) in chunks.iter().enumerate() {
            let chunk_len = chunk.end - chunk.start + 1;
            if chunk.downloaded >= chunk_len {
                continue; // Already finished in a previous session!
            }
            let resume_from = chunk.start + chunk.downloaded;
            let end = chunk.end;
            let url_ref = final_url.as_str();
            let part_ref = part_file.as_path();
            let chunk_counter = Arc::clone(&chunk_counters[i]);
            let sess_counter = Arc::clone(&session_downloaded);
            let client_clone = client.clone();

            handles.push(s.spawn(move || -> Result<(), String> {
                let mut resp = client_clone
                    .get(url_ref)
                    .header(USER_AGENT, UA)
                    .header(RANGE, format!("bytes={resume_from}-{end}"))
                    .send()
                    .map_err(|e| format!("Chunk {i} request failed: {e}"))?;

                if !resp.status().is_success() {
                    return Err(format!("Chunk {i} returned HTTP {}", resp.status()));
                }

                let mut out = OpenOptions::new()
                    .write(true)
                    .open(part_ref)
                    .map_err(|e| format!("Chunk {i} open failed: {e}"))?;
                out.seek(SeekFrom::Start(resume_from))
                    .map_err(|e| format!("Chunk {i} seek failed: {e}"))?;

                let mut buf = [0u8; 64 * 1024];
                loop {
                    let n = resp
                        .read(&mut buf)
                        .map_err(|e| format!("Chunk {i} read failed: {e}"))?;
                    if n == 0 {
                        break;
                    }
                    out.write_all(&buf[..n])
                        .map_err(|e| format!("Chunk {i} write failed: {e}"))?;
                    chunk_counter.fetch_add(n as u64, Ordering::Relaxed);
                    sess_counter.fetch_add(n as u64, Ordering::Relaxed);
                }
                Ok(())
            }));
        }

        for h in handles {
            match h.join() {
                Ok(Ok(())) => {}
                Ok(Err(e)) => errors.push(e),
                Err(_) => errors.push("Download worker panicked".into()),
            }
        }
    });

    done.store(true, Ordering::Relaxed);
    let _ = reporter.join();

    if !errors.is_empty() {
        // Persist partial progress so next retry resumes seamlessly instead of restarting!
        persist_state(&state_file, total_size, &ranges, &chunk_counters);
        return Err(errors.join("; "));
    }

    // Atomically promote verified .part file into cached final installer
    let _ = std::fs::remove_file(&state_file);
    std::fs::rename(&part_file, dest)
        .map_err(|e| format!("Failed to finalize update file: {e}"))?;

    let elapsed = start_time.elapsed().as_secs_f64().max(0.05);
    let sess_dl = session_downloaded.load(Ordering::Relaxed);
    let _ = app.emit(
        "update-progress",
        UpdateProgress {
            downloaded: total_size,
            total: total_size,
            percent: 100.0,
            speed_bps: (sess_dl as f64 / elapsed) as u64,
            threads: active_threads,
            stage: "installing".into(),
            file_path: Some(dest.to_string_lossy().to_string()),
        },
    );

    Ok(())
}

fn download_single(
    client: &Client,
    app: &AppHandle,
    url: &str,
    part_file: &PathBuf,
    total_size: u64,
) -> Result<(), String> {
    let mut resp = client
        .get(url)
        .header(USER_AGENT, UA)
        .send()
        .map_err(|e| format!("Download failed: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!("Download returned HTTP {}", resp.status()));
    }

    let mut out = File::create(part_file).map_err(|e| format!("Failed to create file: {e}"))?;
    let mut buf = [0u8; 64 * 1024];
    let mut dl: u64 = 0;
    let start = Instant::now();
    let mut last_emit = Instant::now();

    loop {
        let n = resp.read(&mut buf).map_err(|e| format!("Read error: {e}"))?;
        if n == 0 {
            break;
        }
        out.write_all(&buf[..n])
            .map_err(|e| format!("Write error: {e}"))?;
        dl += n as u64;
        if last_emit.elapsed() >= Duration::from_millis(100) {
            let elapsed = start.elapsed().as_secs_f64().max(0.05);
            let pct = if total_size > 0 {
                (dl as f64 / total_size as f64 * 100.0).min(100.0)
            } else {
                0.0
            };
            let _ = app.emit(
                "update-progress",
                UpdateProgress {
                    downloaded: dl,
                    total: total_size,
                    percent: pct,
                    speed_bps: (dl as f64 / elapsed) as u64,
                    threads: 1,
                    stage: "downloading".into(),
                    file_path: None,
                },
            );
            last_emit = Instant::now();
        }
    }

    Ok(())
}

#[cfg(windows)]
fn dir_is_writable(dir: &Path) -> bool {
    let probe = dir.join(".dinodisk_write_test");
    match OpenOptions::new().write(true).create(true).truncate(true).open(&probe) {
        Ok(_) => {
            let _ = std::fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

fn launch_installer(dest: &PathBuf) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;

        let lower = dest.to_string_lossy().to_lowercase();
        let dest_ps = dest.to_string_lossy().replace('\'', "''");

        // Preferred path: in-place file replacement from portable .zip (no uninstall!)
        if lower.ends_with(".zip") {
            let current_exe = std::env::current_exe()
                .map_err(|e| format!("Failed to resolve current exe path: {e}"))?;
            let install_dir = current_exe
                .parent()
                .ok_or_else(|| "Failed to resolve install directory".to_string())?;
            let pid = std::process::id();
            let needs_elevation = !dir_is_writable(install_dir);

            let update_dir = dest.parent().unwrap_or_else(|| Path::new("."));
            let script_path = update_dir.join("apply-update.ps1");
            let stage_dir = update_dir.join("stage");

            let exe_ps = current_exe.to_string_lossy().replace('\'', "''");
            let install_ps = install_dir.to_string_lossy().replace('\'', "''");
            let stage_ps = stage_dir.to_string_lossy().replace('\'', "''");

            let script = format!(
                r#"$ErrorActionPreference = 'Stop'
$targetPid = {pid}
for ($i = 0; $i -lt 100; $i++) {{
  if (-not (Get-Process -Id $targetPid -ErrorAction SilentlyContinue)) {{ break }}
  Start-Sleep -Milliseconds 150
}}
if (Test-Path '{stage_ps}') {{ Remove-Item -Recurse -Force '{stage_ps}' }}
Expand-Archive -Path '{dest_ps}' -DestinationPath '{stage_ps}' -Force

# Replace executable in-place without uninstalling
$newExe = Get-ChildItem -Path '{stage_ps}' -Filter '*.exe' -File | Select-Object -First 1
if ($newExe) {{
  Copy-Item -Path $newExe.FullName -Destination '{exe_ps}' -Force
}}

# Replace bundled resources in-place if present
$newRes = Join-Path '{stage_ps}' 'resources'
if (Test-Path $newRes) {{
  Copy-Item -Path $newRes -Destination '{install_ps}' -Recurse -Force
}}

Remove-Item -Recurse -Force '{stage_ps}' -ErrorAction SilentlyContinue
Start-Process -FilePath '{exe_ps}'
"#,
                pid = pid,
                stage_ps = stage_ps,
                dest_ps = dest_ps,
                exe_ps = exe_ps,
                install_ps = install_ps
            );

            std::fs::write(&script_path, script)
                .map_err(|e| format!("Failed to write updater script: {e}"))?;

            let script_ps = script_path.to_string_lossy().replace('\'', "''");
            let mut cmd = std::process::Command::new("powershell");
            cmd.creation_flags(CREATE_NO_WINDOW);
            if needs_elevation {
                // Uses ShellExecute with RunAs so UAC prompts cleanly (fixes os error 740!)
                let status = cmd
                    .args([
                        "-NoProfile",
                        "-NonInteractive",
                        "-Command",
                        &format!(
                            "Start-Process -FilePath 'powershell.exe' -ArgumentList '-NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File \"{script_ps}\"' -Verb RunAs"
                        ),
                    ])
                    .status()
                    .map_err(|e| format!("Failed to request elevation: {e}"))?;
                if !status.success() {
                    return Err("Elevation was canceled or denied".into());
                }
            } else {
                cmd.args([
                    "-NoProfile",
                    "-ExecutionPolicy",
                    "Bypass",
                    "-WindowStyle",
                    "Hidden",
                    "-File",
                    &script_path.to_string_lossy(),
                ])
                .spawn()
                .map_err(|e| format!("Failed to launch in-place updater: {e}"))?;
            }
            return Ok(());
        }

        // Fallback for -setup.exe / .msi: launch via ShellExecute RunAs (prevents os error 740)
        let mut cmd = std::process::Command::new("powershell");
        cmd.creation_flags(CREATE_NO_WINDOW);
        cmd.args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            &format!("Start-Process -FilePath '{dest_ps}' -Verb RunAs"),
        ]);
        cmd.spawn()
            .map_err(|e| format!("Failed to launch installer: {e}"))?;
        return Ok(());
    }

    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(dest)
            .spawn()
            .map_err(|e| format!("Failed to open DMG: {e}"))?;
        return Ok(());
    }

    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = std::fs::metadata(dest) {
            let mut perms = meta.permissions();
            perms.set_mode(0o755);
            let _ = std::fs::set_permissions(dest, perms);
        }
        if let Some(parent) = dest.parent() {
            let _ = std::process::Command::new("xdg-open").arg(parent).spawn();
        }
        return Ok(());
    }

    #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
    {
        let _ = dest;
        Ok(())
    }
}

pub fn download_and_install_inner(
    app: AppHandle,
    asset_url: String,
    asset_name: String,
    asset_size: Option<u64>,
) -> Result<String, String> {
    let dir = std::env::temp_dir().join("dinodisk-updates");
    std::fs::create_dir_all(&dir).map_err(|e| format!("Failed to create temp dir: {e}"))?;
    let dest = dir.join(&asset_name);

    download_multithreaded(&app, &asset_url, &dest, asset_size)?;
    launch_installer(&dest)?;

    let path_str = dest.to_string_lossy().to_string();
    let _ = app.emit(
        "update-progress",
        UpdateProgress {
            downloaded: asset_size.unwrap_or(0),
            total: asset_size.unwrap_or(0),
            percent: 100.0,
            speed_bps: 0,
            threads: DOWNLOAD_THREADS,
            stage: "launched".into(),
            file_path: Some(path_str.clone()),
        },
    );

    #[cfg(windows)]
    {
        // Give the installer a moment to start, then exit DinoDisk so files can be replaced cleanly
        let app_exit = app.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(800));
            app_exit.exit(0);
        });
    }

    Ok(path_str)
}
