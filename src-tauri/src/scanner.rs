use rayon::prelude::*;
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use sysinfo::Disks;
use tauri::{AppHandle, Emitter};

static CANCEL_SCAN: AtomicBool = AtomicBool::new(false);

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct VolumeInfo {
    pub name: String,
    pub mount_point: String,
    pub file_system: String,
    pub total_bytes: u64,
    pub available_bytes: u64,
    pub used_bytes: u64,
    pub is_removable: bool,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct SpaceNode {
    pub name: String,
    pub path: String,
    pub size: u64,
    pub is_dir: bool,
    pub file_count: u64,
    pub children: Vec<SpaceNode>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct LargeFileEntry {
    pub name: String,
    pub path: String,
    pub size: u64,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ScanResult {
    pub root: SpaceNode,
    pub largest_files: Vec<LargeFileEntry>,
    pub elapsed_ms: u64,
    pub total_files: u64,
    pub total_dirs: u64,
    pub canceled: bool,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ScanProgress {
    pub files: u64,
    pub dirs: u64,
    pub bytes: u64,
    pub current_path: String,
}

pub fn list_volumes_inner() -> Vec<VolumeInfo> {
    let disks = Disks::new_with_refreshed_list();
    let mut out: Vec<VolumeInfo> = disks
        .list()
        .iter()
        .filter(|d| d.total_space() > 0)
        .map(|d| {
            let total = d.total_space();
            let avail = d.available_space();
            let used = total.saturating_sub(avail);
            let mount = d.mount_point().to_string_lossy().to_string();
            let name = d.name().to_string_lossy().trim().to_string();
            let fs_name = d.file_system().to_string_lossy().to_string();
            VolumeInfo {
                name: if name.is_empty() { mount.clone() } else { name },
                mount_point: mount,
                file_system: fs_name,
                total_bytes: total,
                available_bytes: avail,
                used_bytes: used,
                is_removable: d.is_removable(),
            }
        })
        .collect();
    out.sort_by(|a, b| a.mount_point.cmp(&b.mount_point));
    out
}

pub fn cancel_space_scan_inner() {
    CANCEL_SCAN.store(true, Ordering::Relaxed);
}

#[cfg(windows)]
fn is_cloud_placeholder(meta: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_OFFLINE: u32 = 0x0000_1000;
    const FILE_ATTRIBUTE_RECALL_ON_OPEN: u32 = 0x0004_0000;
    const FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS: u32 = 0x0040_0000;
    let attrs = meta.file_attributes();
    (attrs & (FILE_ATTRIBUTE_OFFLINE | FILE_ATTRIBUTE_RECALL_ON_OPEN | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS)) != 0
}

#[cfg(not(windows))]
fn is_cloud_placeholder(_meta: &fs::Metadata) -> bool {
    false
}

struct ScanCtx {
    files: AtomicU64,
    dirs: AtomicU64,
    bytes: AtomicU64,
    current_path: Mutex<String>,
    top_files: Mutex<Vec<LargeFileEntry>>,
}

impl ScanCtx {
    fn consider_large_file(&self, name: &str, path: &Path, size: u64) {
        // Track files >= 10 MB (or any if fewer than 60)
        if size < 1_048_576 {
            return;
        }
        if let Ok(mut list) = self.top_files.lock() {
            if list.len() >= 60 {
                if let Some(min_item) = list.last() {
                    if size <= min_item.size {
                        return;
                    }
                }
            }
            list.push(LargeFileEntry {
                name: name.to_string(),
                path: path.to_string_lossy().to_string(),
                size,
            });
            list.sort_unstable_by(|a, b| b.size.cmp(&a.size));
            if list.len() > 60 {
                list.truncate(60);
            }
        }
    }
}

/// Keep tree compact for silky-smooth 60 FPS ECharts rendering:
/// keep top 40 largest children per directory and fold the rest into an "Other items" bucket.
const MAX_CHILDREN_PER_DIR: usize = 40;
const MAX_TREE_DEPTH: usize = 6;

fn scan_dir(path: &Path, depth: usize, ctx: &ScanCtx) -> SpaceNode {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| path.to_string_lossy().to_string());

    if CANCEL_SCAN.load(Ordering::Relaxed) {
        return SpaceNode {
            name,
            path: path.to_string_lossy().to_string(),
            size: 0,
            is_dir: true,
            file_count: 0,
            children: Vec::new(),
        };
    }

    ctx.dirs.fetch_add(1, Ordering::Relaxed);
    if depth <= 2 {
        if let Ok(mut cp) = ctx.current_path.try_lock() {
            *cp = path.to_string_lossy().to_string();
        }
    }

    let entries = match fs::read_dir(path) {
        Ok(rd) => rd.filter_map(|e| e.ok()).collect::<Vec<_>>(),
        Err(_) => {
            return SpaceNode {
                name,
                path: path.to_string_lossy().to_string(),
                size: 0,
                is_dir: true,
                file_count: 0,
                children: Vec::new(),
            };
        }
    };

    let map_entry = |entry: fs::DirEntry| -> Option<SpaceNode> {
        if CANCEL_SCAN.load(Ordering::Relaxed) {
            return None;
        }
        let Ok(ft) = entry.file_type() else {
            return None;
        };
        // Skip symlinks / junctions to avoid infinite recursion & double counting
        if ft.is_symlink() {
            return None;
        }
        let child_path = entry.path();
        if ft.is_dir() {
            // Skip virtual/pseudo filesystems on Linux
            #[cfg(target_os = "linux")]
            {
                let p = child_path.to_string_lossy();
                if matches!(p.as_ref(), "/proc" | "/sys" | "/dev" | "/run") {
                    return None;
                }
            }
            Some(scan_dir(&child_path, depth + 1, ctx))
        } else if ft.is_file() {
            let Ok(meta) = entry.metadata() else {
                return None;
            };
            let size = if is_cloud_placeholder(&meta) {
                0
            } else {
                meta.len()
            };
            let fname = entry.file_name().to_string_lossy().to_string();
            ctx.files.fetch_add(1, Ordering::Relaxed);
            ctx.bytes.fetch_add(size, Ordering::Relaxed);
            ctx.consider_large_file(&fname, &child_path, size);
            Some(SpaceNode {
                name: fname,
                path: child_path.to_string_lossy().to_string(),
                size,
                is_dir: false,
                file_count: 1,
                children: Vec::new(),
            })
        } else {
            None
        }
    };

    // Parallelize top levels with rayon work-stealing for maximum NVMe/SSD throughput
    let mut children: Vec<SpaceNode> = if depth < 3 && entries.len() > 1 {
        entries.into_par_iter().filter_map(map_entry).collect()
    } else {
        entries.into_iter().filter_map(map_entry).collect()
    };

    let total_size: u64 = children.iter().map(|c| c.size).sum();
    let total_files: u64 = children.iter().map(|c| c.file_count).sum();

    if depth >= MAX_TREE_DEPTH {
        children.clear();
    } else {
        children.sort_unstable_by(|a, b| b.size.cmp(&a.size));
        if children.len() > MAX_CHILDREN_PER_DIR {
            let overflow = children.split_off(MAX_CHILDREN_PER_DIR);
            let other_size: u64 = overflow.iter().map(|c| c.size).sum();
            let other_files: u64 = overflow.iter().map(|c| c.file_count).sum();
            if other_size > 0 {
                children.push(SpaceNode {
                    name: format!("Other ({} items)", overflow.len()),
                    path: String::new(),
                    size: other_size,
                    is_dir: false,
                    file_count: other_files,
                    children: Vec::new(),
                });
            }
        }
    }

    SpaceNode {
        name,
        path: path.to_string_lossy().to_string(),
        size: total_size,
        is_dir: true,
        file_count: total_files,
        children,
    }
}

pub fn scan_path_inner(app: AppHandle, target: String) -> Result<ScanResult, String> {
    let root_path = PathBuf::from(&target);
    if !root_path.exists() {
        return Err(format!("Path does not exist: {target}"));
    }

    CANCEL_SCAN.store(false, Ordering::Relaxed);
    let started = Instant::now();
    let ctx = Arc::new(ScanCtx {
        files: AtomicU64::new(0),
        dirs: AtomicU64::new(0),
        bytes: AtomicU64::new(0),
        current_path: Mutex::new(target.clone()),
        top_files: Mutex::new(Vec::new()),
    });

    let done = Arc::new(AtomicBool::new(false));
    let prog_ctx = Arc::clone(&ctx);
    let prog_done = Arc::clone(&done);
    let prog_app = app.clone();
    let reporter = std::thread::spawn(move || {
        while !prog_done.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(120));
            let cp = prog_ctx
                .current_path
                .lock()
                .map(|g| g.clone())
                .unwrap_or_default();
            let _ = prog_app.emit(
                "space-scan-progress",
                ScanProgress {
                    files: prog_ctx.files.load(Ordering::Relaxed),
                    dirs: prog_ctx.dirs.load(Ordering::Relaxed),
                    bytes: prog_ctx.bytes.load(Ordering::Relaxed),
                    current_path: cp,
                },
            );
        }
    });

    let root = scan_dir(&root_path, 0, &ctx);
    done.store(true, Ordering::Relaxed);
    let _ = reporter.join();

    let largest_files = ctx
        .top_files
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default();

    Ok(ScanResult {
        root,
        largest_files,
        elapsed_ms: started.elapsed().as_millis() as u64,
        total_files: ctx.files.load(Ordering::Relaxed),
        total_dirs: ctx.dirs.load(Ordering::Relaxed),
        canceled: CANCEL_SCAN.load(Ordering::Relaxed),
    })
}

pub fn trash_paths_inner(paths: Vec<String>) -> Result<usize, String> {
    let valid: Vec<PathBuf> = paths
        .into_iter()
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
        .filter(|p| p.exists())
        .collect();
    let count = valid.len();
    if count == 0 {
        return Ok(0);
    }
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        trash::delete_all(&valid).map_err(|e| format!("Failed to move items to Trash: {e}"))?;
        Ok(count)
    }
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        let _ = valid;
        Err("System Trash is not available on mobile; use Permanent Delete instead".into())
    }
}

pub fn delete_paths_permanent_inner(paths: Vec<String>) -> Result<usize, String> {
    let mut deleted = 0usize;
    for raw in paths {
        if raw.is_empty() {
            continue;
        }
        let p = PathBuf::from(&raw);
        if !p.exists() {
            continue;
        }
        if p.is_dir() {
            fs::remove_dir_all(&p)
                .map_err(|e| format!("Failed to delete folder {}: {e}", p.display()))?;
        } else {
            fs::remove_file(&p)
                .map_err(|e| format!("Failed to delete file {}: {e}", p.display()))?;
        }
        deleted += 1;
    }
    Ok(deleted)
}

pub fn reveal_in_explorer_inner(path: String) -> Result<(), String> {
    let p = PathBuf::from(&path);
    if !p.exists() {
        return Err(format!("Path does not exist: {path}"));
    }

    #[cfg(windows)]
    {
        if p.is_dir() {
            std::process::Command::new("explorer")
                .arg(&p)
                .spawn()
                .map_err(|e| format!("Failed to open Explorer: {e}"))?;
        } else {
            std::process::Command::new("explorer")
                .arg(format!("/select,{}", p.display()))
                .spawn()
                .map_err(|e| format!("Failed to reveal file: {e}"))?;
        }
        return Ok(());
    }

    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .args(["-R", &path])
            .spawn()
            .map_err(|e| format!("Failed to reveal in Finder: {e}"))?;
        return Ok(());
    }

    #[cfg(target_os = "linux")]
    {
        let target = if p.is_dir() { p.as_path() } else { p.parent().unwrap_or(p.as_path()) };
        std::process::Command::new("xdg-open")
            .arg(target)
            .spawn()
            .map_err(|e| format!("Failed to open file manager: {e}"))?;
        return Ok(());
    }

    #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
    {
        let _ = p;
        Err("Reveal in file manager is only supported on desktop".into())
    }
}
