use rayon::prelude::*;
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
#[cfg(not(target_os = "android"))]
use sysinfo::Disks;

static CANCEL_SCAN: AtomicBool = AtomicBool::new(false);

pub fn cancel_scan() {
    CANCEL_SCAN.store(true, Ordering::Relaxed);
}

#[derive(Clone)]
pub struct VolumeInfo {
    pub name: String,
    pub mount: String,
    pub device: String,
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

fn is_primary_disk_volume(mount: &str, removable: bool) -> bool {
    if removable {
        return true;
    }
    #[cfg(target_os = "android")]
    {
        return mount == "/data"
            || mount == "/sdcard"
            || mount == "/storage/emulated/0"
            || mount == "/storage/emulated"
            || (mount.starts_with("/storage/") && !mount.starts_with("/storage/self"));
    }
    #[cfg(not(target_os = "android"))]
    {
        let m = mount.trim_end_matches(['/', '\\']);
        m.is_empty()
            || m.eq_ignore_ascii_case("C:")
            || mount == "/"
            || mount == "/System/Volumes/Data"
    }
}

fn friendly_volume_name(raw_name: &str, mount: &str) -> String {
    #[cfg(target_os = "android")]
    {
        if mount == "/data" || mount == "/storage/emulated/0" || mount == "/storage/emulated" || mount == "/sdcard" {
            return "Internal Storage".into();
        }
        if mount.starts_with("/storage/") {
            let seg = mount.trim_start_matches("/storage/").split('/').next().unwrap_or("External");
            return format!("External Disk ({seg})");
        }
        if raw_name.is_empty() || raw_name.starts_with("/dev/block/") {
            let label = mount.trim_start_matches('/');
            return if label.is_empty() {
                "System Root".into()
            } else {
                format!("Partition · {label}")
            };
        }
    }
    if raw_name.is_empty() {
        "Local Disk".into()
    } else {
        raw_name.to_string()
    }
}

#[cfg(target_os = "android")]
pub fn list_volumes() -> Vec<VolumeInfo> {
    let mut internal: Option<VolumeInfo> = None;
    let mut externals: Vec<VolumeInfo> = Vec::new();
    let mut seen_mounts = std::collections::HashSet::new();

    // 1. Primary source: Android StorageManager + getExternalFilesDirs (matches Android File Manager)
    for (name, path, removable, total, used) in crate::android_storage::list_android_volumes() {
        if !removable || path == "/storage/emulated/0" || path == "/data" {
            if internal.is_none() {
                internal = Some(VolumeInfo {
                    name: "Internal Storage".into(),
                    mount: "/storage/emulated/0".into(),
                    device: "internal".into(),
                    fs: "Internal".into(),
                    total_bytes: total,
                    used_bytes: used,
                });
                seen_mounts.insert("/storage/emulated/0".to_string());
            }
        } else if seen_mounts.insert(path.clone()) {
            externals.push(VolumeInfo {
                name,
                mount: path.clone(),
                device: path,
                fs: "USB / External".into(),
                total_bytes: total,
                used_bytes: used,
            });
        }
    }

    // 2. Secondary source: sysinfo::Disks (also maps /mnt/media_rw/<UUID> -> /storage/<UUID>)
    let disks = Disks::new_with_refreshed_list();
    for d in disks.list().iter().filter(|d| d.total_space() > 0) {
        let total = d.total_space();
        let used = total.saturating_sub(d.available_space());
        let raw_mount = d.mount_point().to_string_lossy().to_string();
        let raw_name = d.name().to_string_lossy().trim().to_string();
        let fs_raw = d.file_system().to_string_lossy().to_string();

        if raw_mount == "/storage/emulated" || raw_mount == "/storage/emulated/0" || raw_mount == "/data" {
            let prefer_fs = if fs_raw.eq_ignore_ascii_case("fuse") {
                internal.as_ref().map(|v| v.fs.clone()).unwrap_or_else(|| "Internal".into())
            } else {
                fs_raw
            };
            internal = Some(VolumeInfo {
                name: "Internal Storage".into(),
                mount: "/storage/emulated/0".into(),
                device: raw_name,
                fs: prefer_fs,
                total_bytes: total,
                used_bytes: used,
            });
            seen_mounts.insert("/storage/emulated/0".to_string());
            continue;
        }

        let mapped_mount = if let Some(uuid) = raw_mount.strip_prefix("/mnt/media_rw/") {
            let uuid_root = uuid.split('/').next().unwrap_or(uuid);
            let candidate = format!("/storage/{uuid_root}");
            if Path::new(&candidate).exists() {
                candidate
            } else {
                raw_mount.clone()
            }
        } else {
            raw_mount.clone()
        };

        if (mapped_mount.starts_with("/storage/")
            && !mapped_mount.starts_with("/storage/emulated")
            && !mapped_mount.starts_with("/storage/self"))
            || mapped_mount.starts_with("/mnt/media_rw/")
        {
            if seen_mounts.insert(mapped_mount.clone()) {
                externals.push(VolumeInfo {
                    name: friendly_volume_name(&raw_name, &mapped_mount),
                    mount: mapped_mount,
                    device: raw_name,
                    fs: if fs_raw.is_empty() || fs_raw.eq_ignore_ascii_case("fuse") {
                        "USB / External".into()
                    } else {
                        fs_raw
                    },
                    total_bytes: total,
                    used_bytes: used,
                });
            }
        }
    }

    // Order: Internal Storage first, then External Disks sorted largest -> smallest
    externals.sort_by(|a, b| {
        b.total_bytes
            .cmp(&a.total_bytes)
            .then_with(|| a.mount.cmp(&b.mount))
    });

    let mut out = Vec::new();
    if let Some(int) = internal {
        out.push(int);
    }
    out.extend(externals);
    out
}

#[cfg(not(target_os = "android"))]
pub fn list_volumes() -> Vec<VolumeInfo> {
    let disks = Disks::new_with_refreshed_list();
    let mut rows: Vec<(u8, VolumeInfo)> = disks
        .list()
        .iter()
        .filter(|d| d.total_space() > 0)
        .filter(|d| {
            let mount = d.mount_point().to_string_lossy();
            let fs = d.file_system().to_string_lossy().to_ascii_lowercase();
            // Skip virtual/pseudo/APEX loopback mounts
            if matches!(fs.as_str(), "tmpfs" | "devtmpfs" | "ramfs" | "proc" | "sysfs") {
                return false;
            }
            if mount.starts_with("/apex/")
                || mount == "/apex"
                || mount.starts_with("/bootstrap-apex/")
                || mount == "/bootstrap-apex"
                || mount == "/dev"
                || mount == "/tmp"
            {
                return false;
            }
            true
        })
        .map(|d| {
            let total = d.total_space();
            let used = total.saturating_sub(d.available_space());
            let mount = d.mount_point().to_string_lossy().to_string();
            let raw_name = d.name().to_string_lossy().trim().to_string();
            let tier = if is_primary_disk_volume(&mount, d.is_removable()) {
                0u8 // Disks first
            } else {
                1u8 // Partitions next
            };
            let info = VolumeInfo {
                name: friendly_volume_name(&raw_name, &mount),
                mount,
                device: raw_name,
                fs: d.file_system().to_string_lossy().to_string(),
                total_bytes: total,
                used_bytes: used,
            };
            (tier, info)
        })
        .collect();

    // Order: Disks first (tier 0), then Partitions (tier 1), each sorted largest -> smallest
    rows.sort_by(|(t_a, a), (t_b, b)| {
        t_a.cmp(t_b)
            .then_with(|| b.total_bytes.cmp(&a.total_bytes))
            .then_with(|| a.mount.cmp(&b.mount))
    });

    rows.into_iter().map(|(_, v)| v).collect()
}

/// Returns volumes belonging to the currently selected disk in the Drives sidebar,
/// ordered Disks first -> Partitions next, largest -> smallest.
pub fn list_volumes_for_disk(disk_device: Option<&str>, disk_protocol: Option<&str>) -> Vec<VolumeInfo> {
    let all = list_volumes();
    let Some(dev) = disk_device.map(str::trim).filter(|s| !s.is_empty()) else {
        return all;
    };

    #[cfg(target_os = "android")]
    {
        let _ = disk_protocol;
        let is_internal = dev == "internal"
            || dev == "/data"
            || dev == "/storage/emulated/0"
            || dev == "/storage/emulated"
            || dev.starts_with("/dev/block/sda")
            || dev.starts_with("/dev/block/mmcblk")
            || dev.starts_with("/dev/block/dm-");

        if !is_internal {
            return all
                .into_iter()
                .filter(|v| {
                    if dev.starts_with("/storage/") {
                        v.mount == dev || v.mount.starts_with(&format!("{dev}/"))
                    } else {
                        v.mount != "/storage/emulated/0" && v.mount != "/data"
                    }
                })
                .collect();
        } else {
            return all
                .into_iter()
                .filter(|v| v.mount == "/storage/emulated/0" || v.mount == "/data")
                .collect();
        }
    }

    #[cfg(not(target_os = "android"))]
    {
        let _ = disk_protocol;
        let dev_norm = dev.trim_end_matches('/');
        let matched: Vec<VolumeInfo> = all
            .iter()
            .filter(|v| {
                !v.device.is_empty()
                    && (v.device == dev_norm
                        || v.device.starts_with(dev_norm)
                        || v.mount.eq_ignore_ascii_case(dev_norm))
            })
            .cloned()
            .collect();
        if !matched.is_empty() {
            matched
        } else {
            all
        }
    }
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
    let leaf_bytes = AtomicU64::new(0);
    let leaf_files = AtomicU64::new(0);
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
            if ft.is_dir() {
                let child_name = entry.file_name().to_string_lossy().to_string();
                Some(scan_node(&p, child_name, depth + 1, files_acc, bytes_acc))
            } else if ft.is_file() {
                let sz = meta.len();
                files_acc.fetch_add(1, Ordering::Relaxed);
                bytes_acc.fetch_add(sz, Ordering::Relaxed);
                // Keep memory lean: past depth 3, aggregate small leaf files into parent totals
                // instead of allocating hundreds of thousands of heap Strings.
                if depth >= 4 && sz < 1_048_576 {
                    leaf_bytes.fetch_add(sz, Ordering::Relaxed);
                    leaf_files.fetch_add(1, Ordering::Relaxed);
                    return None;
                }
                let child_name = entry.file_name().to_string_lossy().to_string();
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
    let size: u64 = children.iter().map(|c| c.size).sum::<u64>() + leaf_bytes.load(Ordering::Relaxed);
    let file_count: u64 =
        children.iter().map(|c| c.file_count).sum::<u64>() + leaf_files.load(Ordering::Relaxed);

    // Keep memory lean on deep directories by retaining only the top entries per folder
    let max_keep = if depth >= 4 { 64 } else if depth >= 2 { 150 } else { usize::MAX };
    if children.len() > max_keep {
        children.truncate(max_keep);
        children.shrink_to_fit();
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
