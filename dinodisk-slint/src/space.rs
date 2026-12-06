use rayon::prelude::*;
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use sysinfo::Disks;

static CANCEL_SCAN: AtomicBool = AtomicBool::new(false);

pub fn cancel_scan() {
    CANCEL_SCAN.store(true, Ordering::Relaxed);
}

#[derive(Clone)]
pub struct VolumeInfo {
    pub name: String,
    pub mount: String,
    pub fs: String,
    pub total_bytes: u64,
    pub used_bytes: u64,
}

#[derive(Clone)]
pub struct SpaceNode {
    pub name: String,
    pub path: String,
    pub size: u64,
    pub is_dir: bool,
    pub file_count: u64,
    pub children: Vec<SpaceNode>,
}

impl SpaceNode {
    pub fn find_by_path(&self, target: &str) -> Option<&SpaceNode> {
        if self.path.eq_ignore_ascii_case(target) {
            return Some(self);
        }
        for child in &self.children {
            if target
                .to_ascii_lowercase()
                .starts_with(&child.path.to_ascii_lowercase())
            {
                if let Some(found) = child.find_by_path(target) {
                    return Some(found);
                }
            }
        }
        None
    }

    pub fn remove_by_path(&mut self, target: &str) -> Option<(u64, u64)> {
        if let Some(pos) = self
            .children
            .iter()
            .position(|c| c.path.eq_ignore_ascii_case(target))
        {
            let removed = self.children.remove(pos);
            self.size = self.size.saturating_sub(removed.size);
            self.file_count = self.file_count.saturating_sub(removed.file_count);
            return Some((removed.size, removed.file_count));
        }
        for child in &mut self.children {
            if target
                .to_ascii_lowercase()
                .starts_with(&child.path.to_ascii_lowercase())
            {
                if let Some((sz, cnt)) = child.remove_by_path(target) {
                    self.size = self.size.saturating_sub(sz);
                    self.file_count = self.file_count.saturating_sub(cnt);
                    self.children.sort_by(|a, b| b.size.cmp(&a.size));
                    return Some((sz, cnt));
                }
            }
        }
        None
    }
}

pub fn list_volumes() -> Vec<VolumeInfo> {
    let disks = Disks::new_with_refreshed_list();
    let mut out: Vec<VolumeInfo> = disks
        .list()
        .iter()
        .filter(|d| d.total_space() > 0)
        .map(|d| {
            let total = d.total_space();
            let used = total.saturating_sub(d.available_space());
            let mount = d.mount_point().to_string_lossy().to_string();
            let name = d.name().to_string_lossy().trim().to_string();
            VolumeInfo {
                name: if name.is_empty() { "Local Disk".into() } else { name },
                mount,
                fs: d.file_system().to_string_lossy().to_string(),
                total_bytes: total,
                used_bytes: used,
            }
        })
        .collect();
    out.sort_by(|a, b| a.mount.cmp(&b.mount));
    out
}

#[cfg(windows)]
fn should_skip_meta(meta: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0000_0400; // NTFS junctions & symlinks
    const FILE_ATTRIBUTE_OFFLINE: u32 = 0x0000_1000;
    const FILE_ATTRIBUTE_RECALL_ON_OPEN: u32 = 0x0004_0000;
    const FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS: u32 = 0x0040_0000;
    let a = meta.file_attributes();
    (a & (FILE_ATTRIBUTE_REPARSE_POINT
        | FILE_ATTRIBUTE_OFFLINE
        | FILE_ATTRIBUTE_RECALL_ON_OPEN
        | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS))
        != 0
}

#[cfg(not(windows))]
fn should_skip_meta(_meta: &fs::Metadata) -> bool {
    false
}

fn scan_node(
    path: &Path,
    name: String,
    depth: u32,
    files_acc: &Arc<AtomicU64>,
    bytes_acc: &Arc<AtomicU64>,
) -> SpaceNode {
    if depth > 32 || CANCEL_SCAN.load(Ordering::Relaxed) {
        return SpaceNode {
            name,
            path: path.to_string_lossy().to_string(),
            size: 0,
            is_dir: true,
            file_count: 0,
            children: Vec::new(),
        };
    }

    let Ok(rd) = fs::read_dir(path) else {
        return SpaceNode {
            name,
            path: path.to_string_lossy().to_string(),
            size: 0,
            is_dir: true,
            file_count: 0,
            children: Vec::new(),
        };
    };

    let entries: Vec<_> = rd.filter_map(|e| e.ok()).collect();
    let mut children: Vec<SpaceNode> = entries
        .par_iter()
        .filter_map(|entry| {
            if CANCEL_SCAN.load(Ordering::Relaxed) {
                return None;
            }
            let ft = entry.file_type().ok()?;
            if ft.is_symlink() {
                return None;
            }
            let p = entry.path();
            let meta = fs::symlink_metadata(&p).ok()?;
            if should_skip_meta(&meta) {
                return None;
            }
            let child_name = entry.file_name().to_string_lossy().to_string();
            if ft.is_dir() {
                Some(scan_node(&p, child_name, depth + 1, files_acc, bytes_acc))
            } else if ft.is_file() {
                let sz = meta.len();
                files_acc.fetch_add(1, Ordering::Relaxed);
                bytes_acc.fetch_add(sz, Ordering::Relaxed);
                Some(SpaceNode {
                    name: child_name,
                    path: p.to_string_lossy().to_string(),
                    size: sz,
                    is_dir: false,
                    file_count: 1,
                    children: Vec::new(),
                })
            } else {
                None
            }
        })
        .collect();

    children.sort_by(|a, b| b.size.cmp(&a.size));
    let size: u64 = children.iter().map(|c| c.size).sum();
    let file_count: u64 = children.iter().map(|c| c.file_count).sum();

    // Keep memory lean on deep leaf directories by keeping top 200 entries per folder
    if depth >= 4 && children.len() > 200 {
        children.truncate(200);
    }

    SpaceNode {
        name,
        path: path.to_string_lossy().to_string(),
        size,
        is_dir: true,
        file_count,
        children,
    }
}

pub fn scan_tree<F>(path: &Path, on_progress: F) -> (SpaceNode, bool)
where
    F: Fn(u64, u64, Vec<SpaceNode>) + Send + Sync + 'static,
{
    CANCEL_SCAN.store(false, Ordering::Relaxed);
    let files_acc = Arc::new(AtomicU64::new(0));
    let bytes_acc = Arc::new(AtomicU64::new(0));
    let partial_children: Arc<std::sync::Mutex<Vec<SpaceNode>>> =
        Arc::new(std::sync::Mutex::new(Vec::new()));
    let done = Arc::new(AtomicBool::new(false));

    let f_p = Arc::clone(&files_acc);
    let b_p = Arc::clone(&bytes_acc);
    let c_p = Arc::clone(&partial_children);
    let d_p = Arc::clone(&done);
    let reporter = std::thread::spawn(move || {
        while !d_p.load(Ordering::Relaxed) {
            std::thread::sleep(std::time::Duration::from_millis(180));
            if d_p.load(Ordering::Relaxed) {
                break;
            }
            let snap = c_p.lock().unwrap().clone();
            on_progress(
                f_p.load(Ordering::Relaxed),
                b_p.load(Ordering::Relaxed),
                snap,
            );
        }
    });

    let root_name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| path.to_string_lossy().to_string());

    let mut children: Vec<SpaceNode> = if let Ok(rd) = fs::read_dir(path) {
        let entries: Vec<_> = rd.filter_map(|e| e.ok()).collect();
        entries
            .par_iter()
            .filter_map(|entry| {
                if CANCEL_SCAN.load(Ordering::Relaxed) {
                    return None;
                }
                let ft = entry.file_type().ok()?;
                if ft.is_symlink() {
                    return None;
                }
                let p = entry.path();
                let meta = fs::symlink_metadata(&p).ok()?;
                if should_skip_meta(&meta) {
                    return None;
                }
                let child_name = entry.file_name().to_string_lossy().to_string();
                let node = if ft.is_dir() {
                    scan_node(&p, child_name, 1, &files_acc, &bytes_acc)
                } else if ft.is_file() {
                    let sz = meta.len();
                    files_acc.fetch_add(1, Ordering::Relaxed);
                    bytes_acc.fetch_add(sz, Ordering::Relaxed);
                    SpaceNode {
                        name: child_name,
                        path: p.to_string_lossy().to_string(),
                        size: sz,
                        is_dir: false,
                        file_count: 1,
                        children: Vec::new(),
                    }
                } else {
                    return None;
                };
                if node.size > 0 {
                    partial_children.lock().unwrap().push(node.clone());
                }
                Some(node)
            })
            .collect()
    } else {
        Vec::new()
    };

    children.sort_by(|a, b| b.size.cmp(&a.size));
    let size: u64 = children.iter().map(|c| c.size).sum();
    let file_count: u64 = children.iter().map(|c| c.file_count).sum();

    let root = SpaceNode {
        name: root_name,
        path: path.to_string_lossy().to_string(),
        size,
        is_dir: true,
        file_count,
        children,
    };

    done.store(true, Ordering::Relaxed);
    let _ = reporter.join();

    (root, CANCEL_SCAN.load(Ordering::Relaxed))
}
