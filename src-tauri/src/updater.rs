use reqwest::blocking::Client;
use reqwest::header::{ACCEPT_RANGES, CONTENT_LENGTH, RANGE, USER_AGENT};
use serde::{Deserialize, Serialize};
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::PathBuf;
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
                n.ends_with("-setup.exe") && (n.contains("x64") || n.contains("x86_64"))
            })
            .or_else(|| assets.iter().find(|a| a.name.to_lowercase().ends_with("-setup.exe")))
            .or_else(|| assets.iter().find(|a| a.name.to_lowercase().ends_with(".msi"))),
        ("windows", "aarch64") => assets
            .iter()
            .find(|a| {
                let n = a.name.to_lowercase();
                n.ends_with("-setup.exe") && (n.contains("arm64") || n.contains("aarch64"))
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
                n.ends_with(".dmg") && (n.contains("x64") || n.contains("x86_64") || n.contains("intel"))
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
                n.ends_with(".appimage") && (n.contains("amd64") || n.contains("x86_64") || !n.contains("arm"))
            })
            .or_else(|| assets.iter().find(|a| a.name.to_lowercase().ends_with(".appimage"))),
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

    let _ = app.emit(
        "update-progress",
        UpdateProgress {
            downloaded: 0,
            total: total_size,
            percent: 0.0,
            speed_bps: 0,
            threads,
            stage: "downloading".into(),
            file_path: None,
        },
    );

    if threads == 1 {
        return download_single(&client, app, &final_url, dest, total_size);
    }

    // Pre-allocate destination file so parallel threads can write directly to their byte offsets
    let file = File::create(dest).map_err(|e| format!("Failed to create temp file: {e}"))?;
    file.set_len(total_size)
        .map_err(|e| format!("Failed to pre-allocate update file: {e}"))?;
    drop(file);

    let downloaded = Arc::new(AtomicU64::new(0));
    let done = Arc::new(AtomicBool::new(false));
    let start_time = Instant::now();

    // Background progress reporter emitting ~10 updates/sec
    let prog_downloaded = Arc::clone(&downloaded);
    let prog_done = Arc::clone(&done);
    let prog_app = app.clone();
    let reporter = std::thread::spawn(move || {
        while !prog_done.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(100));
            let dl = prog_downloaded.load(Ordering::Relaxed);
            let elapsed = start_time.elapsed().as_secs_f64().max(0.05);
            let speed = (dl as f64 / elapsed) as u64;
            let pct = if total_size > 0 {
                (dl as f64 / total_size as f64 * 100.0).min(100.0)
            } else {
                0.0
            };
            let _ = prog_app.emit(
                "update-progress",
                UpdateProgress {
                    downloaded: dl,
                    total: total_size,
                    percent: pct,
                    speed_bps: speed,
                    threads,
                    stage: "downloading".into(),
                    file_path: None,
                },
            );
        }
    });

    let chunk_size = total_size.div_ceil(threads as u64);
    let mut errors: Vec<String> = Vec::new();

    std::thread::scope(|s| {
        let mut handles = Vec::with_capacity(threads);
        for i in 0..threads {
            let start = i as u64 * chunk_size;
            if start >= total_size {
                break;
            }
            let end = ((start + chunk_size).min(total_size)) - 1;
            let url_ref = final_url.as_str();
            let dest_ref = dest.as_path();
            let dl_counter = Arc::clone(&downloaded);
            let client_clone = client.clone();

            handles.push(s.spawn(move || -> Result<(), String> {
                let mut resp = client_clone
                    .get(url_ref)
                    .header(USER_AGENT, UA)
                    .header(RANGE, format!("bytes={start}-{end}"))
                    .send()
                    .map_err(|e| format!("Chunk {i} request failed: {e}"))?;

                if !resp.status().is_success() {
                    return Err(format!("Chunk {i} returned HTTP {}", resp.status()));
                }

                let mut out = OpenOptions::new()
                    .write(true)
                    .open(dest_ref)
                    .map_err(|e| format!("Chunk {i} open failed: {e}"))?;
                out.seek(SeekFrom::Start(start))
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
                    dl_counter.fetch_add(n as u64, Ordering::Relaxed);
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
        let _ = std::fs::remove_file(dest);
        return Err(errors.join("; "));
    }

    let elapsed = start_time.elapsed().as_secs_f64().max(0.05);
    let final_dl = downloaded.load(Ordering::Relaxed);
    let _ = app.emit(
        "update-progress",
        UpdateProgress {
            downloaded: final_dl,
            total: total_size,
            percent: 100.0,
            speed_bps: (final_dl as f64 / elapsed) as u64,
            threads,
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
    dest: &PathBuf,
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

    let mut out = File::create(dest).map_err(|e| format!("Failed to create file: {e}"))?;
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

fn launch_installer(dest: &PathBuf) -> Result<(), String> {
    #[cfg(windows)]
    {
        std::process::Command::new(dest)
            .spawn()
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
