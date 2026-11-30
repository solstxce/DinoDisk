use serde::{Deserialize, Serialize};
#[cfg(target_os = "android")]
mod android_storage;
mod hds;
mod scanner;
#[cfg(desktop)]
mod tray;
mod updater;
use serde_json::Value;
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use std::sync::OnceLock;
use tauri::AppHandle;
#[cfg(desktop)]
use tauri::{Manager, WindowEvent};

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn smartctl_cmd(program: &PathBuf) -> Command {
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd
}

#[derive(Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SmartAttribute {
    pub(crate) id: u32,
    pub(crate) name: String,
    pub(crate) value: Option<u64>,
    pub(crate) worst: Option<u64>,
    pub(crate) thresh: Option<u64>,
    pub(crate) raw_value: Option<u64>,
    pub(crate) raw_string: String,
    pub(crate) when_failed: String,
}

#[derive(Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub(crate) struct NvmeHealth {
    pub(crate) critical_warning: u64,
    pub(crate) temperature: Option<f64>,
    pub(crate) percentage_used: Option<f64>,
    pub(crate) media_errors: Option<u64>,
    pub(crate) available_spare: Option<f64>,
    pub(crate) data_units_written: Option<u64>,
    pub(crate) data_units_read: Option<u64>,
    pub(crate) power_cycles: Option<u64>,
}

#[derive(Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DiskInfo {
    pub(crate) device: String,
    pub(crate) info_name: String,
    pub(crate) dev_type: String,
    pub(crate) protocol: String,
    pub(crate) model: String,
    pub(crate) family: String,
    pub(crate) serial: String,
    pub(crate) firmware: String,
    pub(crate) capacity_bytes: Option<u64>,
    pub(crate) rotation_rate: Option<i64>,
    pub(crate) is_ssd: bool,
    pub(crate) temperature: Option<f64>,
    pub(crate) smart_passed: Option<bool>,
    pub(crate) power_on_hours: Option<u64>,
    pub(crate) power_cycles: Option<u64>,
    pub(crate) attributes: Vec<SmartAttribute>,
    pub(crate) nvme: Option<NvmeHealth>,
    pub(crate) status: String,
    pub(crate) error: Option<String>,
}

fn smartctl_path() -> &'static PathBuf {
    static SMARTCTL: OnceLock<PathBuf> = OnceLock::new();
    SMARTCTL.get_or_init(|| {
        if let Ok(explicit) = std::env::var("DINODISK_SMARTCTL") {
            return PathBuf::from(explicit);
        }
        let mut candidates: Vec<PathBuf> = Vec::new();
        // Prefer bundled smartctl shipped with the standalone DinoDisk package on all OSes
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                #[cfg(windows)]
                {
                    candidates.push(dir.join("resources").join("smartmontools").join("smartctl.exe"));
                    candidates.push(dir.join("smartmontools").join("smartctl.exe"));
                    candidates.push(dir.join("smartctl.exe"));
                }
                #[cfg(target_os = "macos")]
                {
                    // Inside DinoDisk.app/Contents/MacOS -> ../Resources/resources/smartmontools/smartctl
                    if let Some(contents) = dir.parent() {
                        candidates.push(
                            contents
                                .join("Resources")
                                .join("resources")
                                .join("smartmontools")
                                .join("smartctl"),
                        );
                    }
                    candidates.push(dir.join("resources").join("smartmontools").join("smartctl"));
                }
                #[cfg(target_os = "linux")]
                {
                    candidates.push(dir.join("resources").join("smartmontools").join("smartctl"));
                    candidates.push(PathBuf::from("/usr/lib/DinoDisk/resources/smartmontools/smartctl"));
                    candidates.push(PathBuf::from("/usr/lib/dinodisk/resources/smartmontools/smartctl"));
                }
            }
        }
        candidates.push(PathBuf::from("smartctl"));
        #[cfg(windows)]
        {
            if let Some(home) = std::env::var_os("USERPROFILE") {
                candidates.push(PathBuf::from(&home).join("scoop").join("shims").join("smartctl.exe"));
            }
            candidates.push(PathBuf::from("C:\\Program Files\\smartmontools\\smartctl.exe"));
        }
        #[cfg(target_os = "macos")]
        {
            candidates.push(PathBuf::from("/opt/homebrew/sbin/smartctl"));
            candidates.push(PathBuf::from("/opt/homebrew/bin/smartctl"));
            candidates.push(PathBuf::from("/usr/local/sbin/smartctl"));
            candidates.push(PathBuf::from("/usr/local/bin/smartctl"));
        }
        #[cfg(target_os = "linux")]
        {
            candidates.push(PathBuf::from("/usr/sbin/smartctl"));
            candidates.push(PathBuf::from("/sbin/smartctl"));
            candidates.push(PathBuf::from("/usr/bin/smartctl"));
        }
        #[cfg(target_os = "android")]
        {
            candidates.push(PathBuf::from("/data/data/com.termux/files/usr/bin/smartctl"));
            candidates.push(PathBuf::from("/system/xbin/smartctl"));
            candidates.push(PathBuf::from("/system/bin/smartctl"));
        }
        candidates
            .into_iter()
            .find(|c| {
                if c.is_file() {
                    return true;
                }
                smartctl_cmd(c)
                    .arg("--version")
                    .output()
                    .map(|o| o.status.success())
                    .unwrap_or(false)
            })
            .unwrap_or_else(|| PathBuf::from("smartctl"))
    })
}

fn run_smartctl(args: &[&str]) -> Result<String, String> {
    #[cfg(target_os = "android")]
    {
        if android_storage::has_root_access() {
            return android_storage::run_smartctl_as_root(smartctl_path(), args);
        }
        return Err("root access not available on Android".into());
    }

    #[cfg(not(target_os = "android"))]
    {
        let out = smartctl_cmd(smartctl_path())
            .args(args)
            .output()
            .map_err(|e| format!("failed to launch smartctl: {e}"))?;
        let stdout = String::from_utf8_lossy(&out.stdout).to_string();
        // smartctl uses exit codes 0-7 as bitmask for detected conditions, so
        // any non-empty stdout is a success; absence of it is an error.
        if stdout.trim().is_empty() {
            let stderr = String::from_utf8_lossy(&out.stderr);
            return Err(format!("smartctl error: {}", stderr.trim()));
        }
        Ok(stdout)
    }
}

fn as_f64(v: &Value) -> Option<f64> {
    v.as_f64().or_else(|| v.as_i64().map(|x| x as f64))
}

fn parse_ata_attributes(json: &Value) -> Vec<SmartAttribute> {
    let mut attrs = Vec::new();
    if let Some(table) = json
        .pointer("/ata_smart_attributes/table")
        .and_then(|t| t.as_array())
    {
        for a in table {
            let raw = a.get("raw").unwrap_or(&Value::Null);
            attrs.push(SmartAttribute {
                id: a.get("id").and_then(|x| x.as_u64()).unwrap_or(0) as u32,
                name: a
                    .get("name")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string(),
                value: a.get("value").and_then(|x| x.as_u64()),
                worst: a.get("worst").and_then(|x| x.as_u64()),
                thresh: a.get("thresh").and_then(|x| x.as_u64()),
                raw_value: raw.get("value").and_then(|x| x.as_u64()),
                raw_string: raw
                    .get("string")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string(),
                when_failed: a
                    .get("when_failed")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string(),
            });
        }
    }
    attrs
}

fn parse_nvme(json: &Value) -> Option<NvmeHealth> {
    let log = json
        .pointer("/nvme_smart_health_information_log")
        .or_else(|| json.pointer("/nvme_smart_health_information_log/current"))?;
    Some(NvmeHealth {
        critical_warning: log
            .get("critical_warning")
            .and_then(|x| x.as_u64())
            .unwrap_or(0),
        temperature: as_f64(log.get("temperature")?).map(|t| t - 273.15),
        percentage_used: as_f64(log.get("percentage_used")?),
        media_errors: log.get("media_errors").and_then(|x| x.as_u64()),
        available_spare: as_f64(log.get("available_spare")?),
        data_units_written: log
            .get("data_units_written")
            .and_then(|x| x.as_u64()),
        data_units_read: log.get("data_units_read").and_then(|x| x.as_u64()),
        power_cycles: log.get("power_cycles").and_then(|x| x.as_u64()),
    })
}

fn compute_status(disk: &mut DiskInfo) {
    let mut status = "good".to_string();
    if disk.smart_passed == Some(false) {
        status = "critical".into();
    } else if let Some(nvme) = &disk.nvme {
        if nvme.critical_warning > 0 {
            status = "critical".into();
        } else if nvme.media_errors.unwrap_or(0) > 0
            || nvme.percentage_used.unwrap_or(0.0) >= 90.0
        {
            status = "warning".into();
        }
    } else {
        for a in &disk.attributes {
            let raw = a.raw_value.unwrap_or(0);
            if !a.when_failed.is_empty() {
                status = "critical".into();
                break;
            }
            if matches!(a.id, 5 | 197 | 198) && raw > 0 {
                status = "warning".into();
            }
            if matches!(a.id, 187 | 188 | 196) && raw > 0 {
                status = "warning".into();
            }
        }
    }
    if (disk.error.is_some() || disk.smart_passed.is_none())
        && disk.attributes.is_empty()
        && disk.nvme.is_none()
    {
        status = "unknown".into();
    }
    disk.status = status;
}

fn disk_is_nvme(json: &Value) -> bool {
    json
        .get("nvme_smart_health_information_log")
        .is_some()
        || json.get("device").and_then(|d| d.get("type")).and_then(|x| x.as_str()) == Some("nvme")
}

fn parse_detail(device: &Value, json: &Value, error: Option<String>) -> DiskInfo {
    let rotation = json.get("rotation_rate").and_then(|x| x.as_i64());
    let attributes = parse_ata_attributes(json);
    let is_ssd = match rotation {
        Some(0) => true,
        Some(_) => false,
        None => {
            if disk_is_nvme(json) {
                true
            } else if !attributes.is_empty() {
                // Only infer SSD from ATA attributes when attributes were actually read
                !attributes.iter().any(|a| matches!(a.id, 3 | 7 | 193))
            } else {
                // Default to false (HDD) until OS metadata confirms SSD; never mislabel unreadable SATA HDDs as SSD
                let model_upper = json
                    .get("model_name")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_ascii_uppercase();
                model_upper.contains("SSD") || model_upper.contains("NVME")
            }
        }
    };
    let mut disk = DiskInfo {
        device: device
            .get("name")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string(),
        info_name: device
            .get("info_name")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string(),
        dev_type: device
            .get("type")
            .and_then(|x| x.as_str())
            .unwrap_or("ata")
            .to_string(),
        protocol: device
            .get("protocol")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string(),
        model: json
            .get("model_name")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string(),
        family: json
            .get("model_family")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string(),
        serial: json
            .get("serial_number")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string(),
        firmware: json
            .get("firmware_version")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string(),
        capacity_bytes: json
            .pointer("/user_capacity/bytes")
            .and_then(|x| x.as_u64())
            .or_else(|| json.pointer("/nvme_total_capacity").and_then(|x| x.as_u64()))
            .or_else(|| json.pointer("/scsi_capacity/bytes").and_then(|x| x.as_u64()))
            .or_else(|| {
                let blocks = json.pointer("/user_capacity/blocks").and_then(|x| x.as_u64())?;
                let blk_size = json
                    .get("logical_block_size")
                    .and_then(|x| x.as_u64())
                    .unwrap_or(512);
                Some(blocks.saturating_mul(blk_size))
            }),
        rotation_rate: rotation,
        is_ssd,
        temperature: json
            .pointer("/temperature/current")
            .and_then(|x| x.as_f64()),
        smart_passed: json.pointer("/smart_status/passed").and_then(|x| x.as_bool()),
        power_on_hours: json
            .pointer("/power_on_time/hours")
            .and_then(|x| x.as_u64()),
        power_cycles: json
            .pointer("/power_cycle_count")
            .and_then(|x| x.as_u64()),
        attributes,
        nvme: parse_nvme(json),
        status: "unknown".into(),
        error,
    };
    compute_status(&mut disk);
    disk
}

#[cfg(windows)]
#[derive(Clone)]
struct WinDiskMeta {
    size: Option<u64>,
    is_ssd: Option<bool>,
    spindle_speed: Option<i64>,
}

#[cfg(windows)]
fn windows_disk_meta() -> &'static std::collections::HashMap<String, WinDiskMeta> {
    static META: OnceLock<std::collections::HashMap<String, WinDiskMeta>> = OnceLock::new();
    META.get_or_init(|| {
        let mut map = std::collections::HashMap::new();
        let mut cmd = Command::new("powershell");
        cmd.creation_flags(CREATE_NO_WINDOW);
        let ps_script = r#"
$pd = @(Get-PhysicalDisk -ErrorAction SilentlyContinue | Select-Object SerialNumber,FriendlyName,Size,MediaType,SpindleSpeed)
if ($pd.Count -gt 0) {
  $pd | ConvertTo-Json -Compress
} else {
  @(Get-CimInstance Win32_DiskDrive -ErrorAction SilentlyContinue | Select-Object SerialNumber,@{N='FriendlyName';E={$_.Model}},Size,@{N='MediaType';E={''}},@{N='SpindleSpeed';E={0}}) | ConvertTo-Json -Compress
}
"#;
        let out = cmd
            .args(["-NoProfile", "-NonInteractive", "-Command", ps_script])
            .output();
        let Ok(out) = out else {
            return map;
        };
        let Ok(val) = serde_json::from_slice::<Value>(&out.stdout) else {
            return map;
        };
        let items: Vec<&Value> = match &val {
            Value::Array(arr) => arr.iter().collect(),
            Value::Object(_) => vec![&val],
            _ => Vec::new(),
        };
        for item in items {
            let size = item.get("Size").and_then(|v| v.as_u64());
            let media_str = item
                .get("MediaType")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_ascii_uppercase();
            let media_num = item.get("MediaType").and_then(|v| v.as_u64());
            // MSFT_PhysicalDisk MediaType: 3 = HDD, 4 = SSD
            let is_ssd = if media_str == "SSD" || media_num == Some(4) {
                Some(true)
            } else if media_str == "HDD" || media_num == Some(3) {
                Some(false)
            } else {
                None
            };
            let spindle_speed = item
                .get("SpindleSpeed")
                .and_then(|v| v.as_i64())
                .filter(|&rpm| rpm > 0 && rpm < 100_000);

            let meta = WinDiskMeta {
                size,
                is_ssd,
                spindle_speed,
            };
            if let Some(serial) = item.get("SerialNumber").and_then(|v| v.as_str()) {
                let key = serial.trim().to_ascii_uppercase();
                if !key.is_empty() {
                    map.insert(format!("S:{key}"), meta.clone());
                }
            }
            if let Some(model) = item.get("FriendlyName").and_then(|v| v.as_str()) {
                let key = model.trim().to_ascii_uppercase();
                if !key.is_empty() {
                    map.insert(format!("M:{key}"), meta);
                }
            }
        }
        map
    })
}

fn fill_missing_capacities(disks: &mut [DiskInfo]) {
    #[cfg(windows)]
    {
        let meta_map = windows_disk_meta();
        for d in disks.iter_mut() {
            let serial_key = format!("S:{}", d.serial.trim().to_ascii_uppercase());
            let model_key = format!("M:{}", d.model.trim().to_ascii_uppercase());
            if let Some(meta) = meta_map.get(&serial_key).or_else(|| meta_map.get(&model_key)) {
                if d.capacity_bytes.is_none() {
                    d.capacity_bytes = meta.size;
                }
                // Authoritative OS MediaType overrides heuristic when smartctl didn't report rotation_rate
                if d.rotation_rate.is_none() && d.protocol != "NVMe" {
                    if let Some(ssd) = meta.is_ssd {
                        d.is_ssd = ssd;
                    }
                }
                if d.rotation_rate.is_none() {
                    if let Some(rpm) = meta.spindle_speed {
                        d.rotation_rate = Some(rpm);
                    }
                }
            }
        }
    }

    #[cfg(target_os = "linux")]
    {
        for d in disks.iter_mut() {
            if let Some(dev_name) = d.device.rsplit('/').next() {
                if d.capacity_bytes.is_none() {
                    let sys_path = format!("/sys/block/{dev_name}/size");
                    if let Ok(raw) = std::fs::read_to_string(sys_path) {
                        if let Ok(sectors) = raw.trim().parse::<u64>() {
                            d.capacity_bytes = Some(sectors.saturating_mul(512));
                        }
                    }
                }
                if d.rotation_rate.is_none() && d.protocol != "NVMe" {
                    let rot_path = format!("/sys/block/{dev_name}/queue/rotational");
                    if let Ok(raw) = std::fs::read_to_string(rot_path) {
                        match raw.trim() {
                            "0" => d.is_ssd = true,
                            "1" => d.is_ssd = false,
                            _ => {}
                        }
                    }
                }
            }
        }
    }
}

pub(crate) fn scan_disks_inner() -> Result<Vec<DiskInfo>, String> {
    let scan = match run_smartctl(&["--scan", "--json"]) {
        Ok(s) => s,
        Err(e) => {
            #[cfg(target_os = "android")]
            {
                let _ = e;
                return Ok(android_storage::scan_android_storage());
            }
            #[cfg(not(target_os = "android"))]
            {
                return Err(e);
            }
        }
    };
    let json: Value =
        serde_json::from_str(&scan).map_err(|e| format!("bad scan json: {e}"))?;

    let devices: Vec<Value> = json
        .get("devices")
        .and_then(|d| d.as_array())
        .cloned()
        .unwrap_or_default();

    #[cfg(target_os = "android")]
    if devices.is_empty() {
        return Ok(android_storage::scan_android_storage());
    }

    let mut disks = Vec::new();
    std::thread::scope(|s| {
        let handles: Vec<_> = devices
            .iter()
            .map(|device| {
                s.spawn(move || {
                    let name = device.get("name").and_then(|x| x.as_str()).unwrap_or("");
                    let dtype = device.get("type").and_then(|x| x.as_str()).unwrap_or("ata");
                    let detail = run_smartctl(&["-a", "--json", "-d", dtype, name]);
                    match detail {
                        Ok(out) => match serde_json::from_str::<Value>(&out) {
                            Ok(j) => parse_detail(device, &j, None),
                            Err(e) => parse_detail(device, &Value::Null, Some(e.to_string())),
                        },
                        Err(e) => parse_detail(device, &Value::Null, Some(e)),
                    }
                })
            })
            .collect();
        for h in handles {
            if let Ok(d) = h.join() {
                disks.push(d);
            }
        }
    });
    fill_missing_capacities(&mut disks);
    Ok(disks)
}

#[tauri::command]
fn scan_disks(app: AppHandle) -> Result<Vec<DiskInfo>, String> {
    let disks = scan_disks_inner()?;
    #[cfg(desktop)]
    tray::sync_tray(&app, &disks);
    #[cfg(not(desktop))]
    let _ = app;
    Ok(disks)
}

#[derive(Deserialize)]
struct TestArgs {
    device: String,
    #[serde(default, alias = "devType")]
    dev_type: String,
    kind: String,
}

#[tauri::command]
async fn run_self_test(args: TestArgs) -> Result<String, String> {
    if !matches!(
        args.kind.as_str(),
        "short" | "long" | "conveyance" | "offline" | "abort"
    ) {
        return Err(format!("unknown test kind: {}", args.kind));
    }
    tauri::async_runtime::spawn_blocking(move || {
        #[cfg(target_os = "android")]
        {
            if args.device.starts_with("/dev/bus/usb") && !android_storage::has_root_access() {
                return android_storage::run_usb_self_test(&args.device, &args.kind);
            }
            if !android_storage::has_root_access() {
                return android_storage::run_internal_storage_self_test(&args.kind);
            }
        }
        run_smartctl(&["-t", &args.kind, "-d", &args.dev_type, &args.device])
    })
    .await
    .map_err(|e| format!("self-test task failed: {e}"))?
}

#[tauri::command]
fn smartctl_version() -> Result<String, String> {
    static VERSION: OnceLock<String> = OnceLock::new();
    if let Some(cached) = VERSION.get() {
        return Ok(cached.clone());
    }
    let ver = match run_smartctl(&["--version"]) {
        Ok(out) => {
            let line = out
                .lines()
                .next()
                .unwrap_or("smartctl")
                .trim()
                .to_string();
            #[cfg(target_os = "android")]
            {
                format!("{line} (Root)")
            }
            #[cfg(not(target_os = "android"))]
            {
                line
            }
        }
        Err(e) => {
            #[cfg(target_os = "android")]
            {
                let _ = e;
                if android_storage::has_root_access() {
                    "Android Fallback (Root, no smartctl)".to_string()
                } else {
                    "Android Native Storage & Thermal (No Root)".to_string()
                }
            }
            #[cfg(not(target_os = "android"))]
            {
                return Err(e);
            }
        }
    };
    let _ = VERSION.set(ver.clone());
    Ok(ver)
}

#[tauri::command]
fn has_hds_database() -> bool {
    std::path::Path::new(&hds::default_sta_path()).is_file()
}

#[tauri::command]
fn import_hds_history() -> Result<Vec<hds::HdsDaySample>, String> {
    hds::parse_sta(&hds::default_sta_path())
}

#[tauri::command]
fn restart_as_admin(app: AppHandle) -> Result<(), String> {
    #[cfg(windows)]
    {
        let exe = std::env::current_exe().map_err(|e| format!("Failed to locate exe: {e}"))?;
        let exe_ps = exe.to_string_lossy().replace('\'', "''");
        let mut cmd = Command::new("powershell");
        cmd.creation_flags(CREATE_NO_WINDOW);
        let status = cmd
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                &format!("Start-Process -FilePath '{exe_ps}' -Verb RunAs"),
            ])
            .status()
            .map_err(|e| format!("Failed to request admin elevation: {e}"))?;
        if !status.success() {
            return Err("Elevation was canceled".into());
        }
        app.exit(0);
        return Ok(());
    }
    #[cfg(not(windows))]
    {
        let _ = app;
        Err("Elevation restart is only supported on Windows".into())
    }
}

#[tauri::command]
fn list_volumes() -> Vec<scanner::VolumeInfo> {
    scanner::list_volumes_inner()
}

#[tauri::command]
async fn scan_disk_space(app: AppHandle, path: String) -> Result<scanner::ScanResult, String> {
    tauri::async_runtime::spawn_blocking(move || scanner::scan_path_inner(app, path))
        .await
        .map_err(|e| format!("Scan task failed: {e}"))?
}

#[tauri::command]
fn cancel_space_scan() {
    scanner::cancel_space_scan_inner();
}

#[tauri::command]
async fn trash_paths(paths: Vec<String>) -> Result<usize, String> {
    tauri::async_runtime::spawn_blocking(move || scanner::trash_paths_inner(paths))
        .await
        .map_err(|e| format!("Trash task failed: {e}"))?
}

#[tauri::command]
async fn delete_paths_permanent(paths: Vec<String>) -> Result<usize, String> {
    tauri::async_runtime::spawn_blocking(move || scanner::delete_paths_permanent_inner(paths))
        .await
        .map_err(|e| format!("Delete task failed: {e}"))?
}

#[tauri::command]
fn reveal_in_explorer(path: String) -> Result<(), String> {
    scanner::reveal_in_explorer_inner(path)
}

#[tauri::command]
async fn check_for_update() -> Result<updater::UpdateInfo, String> {
    tauri::async_runtime::spawn_blocking(updater::check_update_inner)
        .await
        .map_err(|e| format!("Update check failed: {e}"))?
}

#[tauri::command]
async fn download_and_install_update(
    app: AppHandle,
    asset_url: String,
    asset_name: String,
    asset_size: Option<u64>,
) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        updater::download_and_install_inner(app, asset_url, asset_name, asset_size)
    })
    .await
    .map_err(|e| format!("Update download failed: {e}"))?
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default().plugin(tauri_plugin_opener::init());

    #[cfg(desktop)]
    let builder = builder
        .setup(|app| {
            tray::init_tray(app.handle())?;

            // Keep tray temperature badges accurate & live every 15s (even when minimized/hidden)
            // and push live updates to the frontend so UI and tray stay 100% in sync.
            let handle = app.handle().clone();
            std::thread::spawn(move || loop {
                std::thread::sleep(std::time::Duration::from_secs(15));
                if let Ok(disks) = scan_disks_inner() {
                    tray::sync_tray(&handle, &disks);
                    if let Some(window) = handle.get_webview_window("main") {
                        let _ = tauri::Emitter::emit(&window, "disks-updated", &disks);
                    }
                }
            });
            Ok(())
        })
        .on_window_event(|window, event| {
            // Minimize to system tray instead of exiting so tray temp widgets stay live
            if let WindowEvent::CloseRequested { api, .. } = event {
                let _ = window.hide();
                api.prevent_close();
            }
        });

    builder
        .invoke_handler(tauri::generate_handler![
            scan_disks,
            run_self_test,
            smartctl_version,
            has_hds_database,
            import_hds_history,
            restart_as_admin,
            list_volumes,
            scan_disk_space,
            cancel_space_scan,
            trash_paths,
            delete_paths_permanent,
            reveal_in_explorer,
            check_for_update,
            download_and_install_update
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
