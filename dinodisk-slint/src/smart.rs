use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use std::sync::OnceLock;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct SmartAttribute {
    pub id: u32,
    pub name: String,
    pub value: Option<u64>,
    pub worst: Option<u64>,
    pub thresh: Option<u64>,
    pub raw_value: Option<u64>,
    pub raw_string: String,
    pub when_failed: String,
}

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct NvmeHealth {
    pub critical_warning: u64,
    pub temperature: Option<f64>,
    pub percentage_used: Option<f64>,
    pub media_errors: Option<u64>,
    pub available_spare: Option<f64>,
    pub data_units_written: Option<u64>,
    pub data_units_read: Option<u64>,
    pub power_cycles: Option<u64>,
}

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct SelfTestEntry {
    pub test_type: String,
    pub status: String,
    pub lifetime_hours: String,
}

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct DiskInfo {
    pub device: String,
    pub dev_type: String,
    pub protocol: String,
    pub model: String,
    pub family: String,
    pub serial: String,
    pub firmware: String,
    pub capacity_bytes: Option<u64>,
    pub rotation_rate: Option<i64>,
    pub is_ssd: bool,
    pub temperature: Option<f64>,
    pub smart_passed: Option<bool>,
    pub power_on_hours: Option<u64>,
    pub power_cycles: Option<u64>,
    pub attributes: Vec<SmartAttribute>,
    pub nvme: Option<NvmeHealth>,
    pub self_tests: Vec<SelfTestEntry>,
    pub status: String,
    pub error: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct TempSample {
    pub ts_ms: i64,
    pub temp: f64,
    pub max_temp: Option<f64>,
}

#[cfg(target_os = "android")]
static ANDROID_DATA_DIR: OnceLock<PathBuf> = OnceLock::new();

#[cfg(target_os = "android")]
pub fn set_android_data_dir(dir: PathBuf) {
    let _ = ANDROID_DATA_DIR.set(dir);
}

pub fn data_dir() -> PathBuf {
    #[cfg(target_os = "android")]
    let base = ANDROID_DATA_DIR
        .get()
        .cloned()
        .unwrap_or_else(std::env::temp_dir);
    #[cfg(windows)]
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    #[cfg(not(any(windows, target_os = "android")))]
    let base = std::env::var_os("HOME")
        .map(|h| PathBuf::from(h).join(".local/share"))
        .unwrap_or_else(|| PathBuf::from("."));
    let dir = base.join("DinoDisk");
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn load_cached_disks() -> Vec<DiskInfo> {
    let p = data_dir().join("disks-cache.json");
    fs::read_to_string(p)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_cached_disks(disks: &[DiskInfo]) {
    let p = data_dir().join("disks-cache.json");
    if let Ok(s) = serde_json::to_string(disks) {
        let _ = fs::write(p, s);
    }
}

pub fn load_history() -> HashMap<String, Vec<TempSample>> {
    let p = data_dir().join("temp-history.json");
    fs::read_to_string(p)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_history(map: &HashMap<String, Vec<TempSample>>) {
    let p = data_dir().join("temp-history.json");
    if let Ok(s) = serde_json::to_string(map) {
        let _ = fs::write(p, s);
    }
}

pub fn drive_key(d: &DiskInfo) -> String {
    if !d.serial.trim().is_empty() {
        d.serial.trim().to_ascii_uppercase()
    } else if !d.model.trim().is_empty() {
        d.model.trim().to_ascii_uppercase()
    } else {
        d.device.clone()
    }
}

fn smartctl_cmd(program: &PathBuf) -> Command {
    #[cfg(windows)]
    {
        let mut cmd = Command::new(program);
        cmd.creation_flags(CREATE_NO_WINDOW);
        cmd
    }
    #[cfg(not(windows))]
    {
        Command::new(program)
    }
}

pub fn smartctl_path() -> &'static PathBuf {
    static SMARTCTL: OnceLock<PathBuf> = OnceLock::new();
    SMARTCTL.get_or_init(|| {
        if let Ok(explicit) = std::env::var("DINODISK_SMARTCTL") {
            return PathBuf::from(explicit);
        }
        let mut candidates: Vec<PathBuf> = Vec::new();
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                #[cfg(windows)]
                {
                    candidates.push(dir.join("resources").join("smartmontools").join("smartctl.exe"));
                    candidates.push(dir.join("smartmontools").join("smartctl.exe"));
                    candidates.push(dir.join("smartctl.exe"));
                }
                #[cfg(not(windows))]
                {
                    candidates.push(dir.join("resources").join("smartmontools").join("smartctl"));
                }
            }
        }
        candidates.push(PathBuf::from("smartctl"));
        #[cfg(windows)]
        {
            if let Some(home) = std::env::var_os("USERPROFILE") {
                candidates.push(PathBuf::from(&home).join("scoop").join("shims").join("smartctl.exe"));
            }
            if let Some(local) = std::env::var_os("LOCALAPPDATA") {
                candidates.push(
                    PathBuf::from(&local)
                        .join("Programs")
                        .join("DinoDisk")
                        .join("resources")
                        .join("smartmontools")
                        .join("smartctl.exe"),
                );
            }
            candidates.push(PathBuf::from("C:\\Program Files\\smartmontools\\smartctl.exe"));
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
    let out = smartctl_cmd(smartctl_path())
        .args(args)
        .output()
        .map_err(|e| format!("failed to launch smartctl: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    if stdout.trim().is_empty() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(format!("smartctl error: {}", stderr.trim()));
    }
    Ok(stdout)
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
                name: a.get("name").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                value: a.get("value").and_then(|x| x.as_u64()),
                worst: a.get("worst").and_then(|x| x.as_u64()),
                thresh: a.get("thresh").and_then(|x| x.as_u64()),
                raw_value: raw.get("value").and_then(|x| x.as_u64()),
                raw_string: raw.get("string").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                when_failed: a.get("when_failed").and_then(|x| x.as_str()).unwrap_or("").to_string(),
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
        critical_warning: log.get("critical_warning").and_then(|x| x.as_u64()).unwrap_or(0),
        temperature: log.get("temperature").and_then(as_f64).map(|t| t - 273.15),
        percentage_used: log.get("percentage_used").and_then(as_f64),
        media_errors: log.get("media_errors").and_then(|x| x.as_u64()),
        available_spare: log.get("available_spare").and_then(as_f64),
        data_units_written: log.get("data_units_written").and_then(|x| x.as_u64()),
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
        } else if nvme.media_errors.unwrap_or(0) > 0 || nvme.percentage_used.unwrap_or(0.0) >= 90.0 {
            status = "warning".into();
        }
    } else {
        for a in &disk.attributes {
            let raw = a.raw_value.unwrap_or(0);
            if !a.when_failed.is_empty() {
                status = "critical".into();
                break;
            }
            if matches!(a.id, 5 | 197 | 198 | 187 | 188 | 196) && raw > 0 {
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

#[cfg(windows)]
#[derive(Clone)]
struct WinDiskMeta {
    size: Option<u64>,
    is_ssd: Option<bool>,
    spindle_speed: Option<i64>,
}

#[cfg(windows)]
fn windows_disk_meta() -> &'static HashMap<String, WinDiskMeta> {
    static META: OnceLock<HashMap<String, WinDiskMeta>> = OnceLock::new();
    META.get_or_init(|| {
        let mut map = HashMap::new();
        let mut cmd = Command::new("powershell");
        cmd.creation_flags(CREATE_NO_WINDOW);
        let ps = r#"@(Get-PhysicalDisk -ErrorAction SilentlyContinue | Select-Object SerialNumber,FriendlyName,Size,MediaType,SpindleSpeed) | ConvertTo-Json -Compress"#;
        let Ok(out) = cmd.args(["-NoProfile", "-NonInteractive", "-Command", ps]).output() else {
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
            let media_str = item.get("MediaType").and_then(|v| v.as_str()).unwrap_or("").to_ascii_uppercase();
            let media_num = item.get("MediaType").and_then(|v| v.as_u64());
            let is_ssd = if media_str == "SSD" || media_num == Some(4) {
                Some(true)
            } else if media_str == "HDD" || media_num == Some(3) {
                Some(false)
            } else {
                None
            };
            let spindle_speed = item.get("SpindleSpeed").and_then(|v| v.as_i64()).filter(|&r| r > 0 && r < 100_000);
            let meta = WinDiskMeta { size, is_ssd, spindle_speed };
            if let Some(serial) = item.get("SerialNumber").and_then(|v| v.as_str()) {
                let k = serial.trim().to_ascii_uppercase();
                if !k.is_empty() { map.insert(format!("S:{k}"), meta.clone()); }
            }
            if let Some(model) = item.get("FriendlyName").and_then(|v| v.as_str()) {
                let k = model.trim().to_ascii_uppercase();
                if !k.is_empty() { map.insert(format!("M:{k}"), meta); }
            }
        }
        map
    })
}

fn parse_self_tests(json: &Value) -> Vec<SelfTestEntry> {
    let mut out = Vec::new();
    let table = json
        .pointer("/ata_smart_self_test_log/standard/table")
        .or_else(|| json.pointer("/nvme_self_test_log/table"))
        .and_then(|t| t.as_array());
    if let Some(arr) = table {
        for item in arr.iter().take(20) {
            let test_type = item
                .pointer("/type/string")
                .or_else(|| item.pointer("/self_test_code/string"))
                .and_then(|v| v.as_str())
                .unwrap_or("Self-test")
                .to_string();
            let status = item
                .pointer("/status/string")
                .or_else(|| item.pointer("/self_test_result/string"))
                .and_then(|v| v.as_str())
                .unwrap_or("Unknown")
                .to_string();
            let hrs = item
                .get("lifetime_hours")
                .or_else(|| item.get("power_on_hours"))
                .and_then(|v| v.as_u64())
                .map(|h| format!("{h}h"))
                .unwrap_or_else(|| "—".into());
            out.push(SelfTestEntry {
                test_type,
                status,
                lifetime_hours: hrs,
            });
        }
    }
    out
}

pub fn run_self_test(device: &str, dev_type: &str, kind: &str) -> Result<String, String> {
    #[cfg(target_os = "android")]
    {
        if !crate::android_storage::has_root_access() {
            if device.starts_with("/dev/bus/usb") {
                return crate::android_storage::run_usb_self_test(device, kind);
            }
            return crate::android_storage::run_internal_storage_self_test(kind);
        }
    }
    let mut args = vec!["-t", kind];
    if !dev_type.is_empty() {
        args.push("-d");
        args.push(dev_type);
    }
    args.push(device);
    run_smartctl(&args)
}

pub fn scan_disks() -> Result<Vec<DiskInfo>, String> {
    #[cfg(target_os = "android")]
    {
        if !crate::android_storage::has_root_access() {
            return Ok(crate::android_storage::scan_android_storage());
        }
    }
    let scan_raw = match run_smartctl(&["--scan-open", "-j"]) {
        Ok(s) => s,
        Err(e) => {
            #[cfg(target_os = "android")]
            {
                let _ = e;
                return Ok(crate::android_storage::scan_android_storage());
            }
            #[cfg(not(target_os = "android"))]
            {
                return Err(e);
            }
        }
    };
    let scan_json: Value = serde_json::from_str(&scan_raw).map_err(|e| e.to_string())?;
    let devices = scan_json
        .get("devices")
        .and_then(|d| d.as_array())
        .cloned()
        .unwrap_or_default();

    let mut out = Vec::new();
    for dev in devices {
        let name = dev.get("name").and_then(|x| x.as_str()).unwrap_or("");
        let dev_type = dev.get("type").and_then(|x| x.as_str()).unwrap_or("");
        if name.is_empty() {
            continue;
        }
        let mut args = vec!["-a", "-j"];
        if !dev_type.is_empty() {
            args.push("-d");
            args.push(dev_type);
        }
        args.push(name);

        let (json, err) = match run_smartctl(&args) {
            Ok(s) => match serde_json::from_str::<Value>(&s) {
                Ok(v) => (v, None),
                Err(e) => (Value::Null, Some(e.to_string())),
            },
            Err(e) => (Value::Null, Some(e)),
        };

        let rotation = json.get("rotation_rate").and_then(|x| x.as_i64());
        let attributes = parse_ata_attributes(&json);
        let nvme = parse_nvme(&json);
        let is_ssd = match rotation {
            Some(0) => true,
            Some(_) => false,
            None => {
                if nvme.is_some() || dev_type == "nvme" {
                    true
                } else if !attributes.is_empty() {
                    !attributes.iter().any(|a| matches!(a.id, 3 | 7 | 193))
                } else {
                    let m = json.get("model_name").and_then(|x| x.as_str()).unwrap_or("").to_ascii_uppercase();
                    m.contains("SSD") || m.contains("NVME")
                }
            }
        };

        let mut disk = DiskInfo {
            device: name.to_string(),
            dev_type: dev_type.to_string(),
            protocol: dev.get("protocol").and_then(|x| x.as_str()).unwrap_or("").to_string(),
            model: json.get("model_name").and_then(|x| x.as_str()).unwrap_or(name).to_string(),
            family: json.get("model_family").and_then(|x| x.as_str()).unwrap_or("").to_string(),
            serial: json.get("serial_number").and_then(|x| x.as_str()).unwrap_or("").to_string(),
            firmware: json.get("firmware_version").and_then(|x| x.as_str()).unwrap_or("").to_string(),
            capacity_bytes: json
                .pointer("/user_capacity/bytes")
                .and_then(|x| x.as_u64())
                .or_else(|| json.pointer("/nvme_total_capacity").and_then(|x| x.as_u64())),
            rotation_rate: rotation,
            is_ssd,
            temperature: json.pointer("/temperature/current").and_then(as_f64),
            smart_passed: json.pointer("/smart_status/passed").and_then(|x| x.as_bool()),
            power_on_hours: json.pointer("/power_on_time/hours").and_then(|x| x.as_u64()),
            power_cycles: json.pointer("/power_cycle_count").and_then(|x| x.as_u64()),
            attributes,
            nvme,
            self_tests: parse_self_tests(&json),
            status: "unknown".into(),
            error: err,
        };

        #[cfg(windows)]
        {
            let meta_map = windows_disk_meta();
            let found = meta_map
                .get(&format!("S:{}", disk.serial.trim().to_ascii_uppercase()))
                .or_else(|| meta_map.get(&format!("M:{}", disk.model.trim().to_ascii_uppercase())));
            if let Some(m) = found {
                if disk.capacity_bytes.is_none() {
                    disk.capacity_bytes = m.size;
                }
                if let Some(ssd) = m.is_ssd {
                    disk.is_ssd = ssd;
                }
                if disk.rotation_rate.is_none() {
                    disk.rotation_rate = m.spindle_speed;
                }
            }
        }

        compute_status(&mut disk);
        out.push(disk);
    }
    Ok(out)
}

pub fn default_hds_path() -> PathBuf {
    std::env::var("DINODISK_HDS_STA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("C:\\Program Files (x86)\\Hard Disk Sentinel\\HDSentinel.sta"))
}

pub fn import_hds_into_history(history: &mut HashMap<String, Vec<TempSample>>) -> Result<usize, String> {
    let path = default_hds_path();
    let content = fs::read_to_string(&path).map_err(|e| format!("Cannot read {}: {e}", path.display()))?;
    let mut serial = String::new();
    let mut imported = 0usize;

    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') {
            serial.clear();
            if let Some(rest) = line.strip_prefix("[Sta_").and_then(|s| s.strip_suffix(']')) {
                if let Some(mb) = rest.rfind(" MB)_") {
                    let s = rest[mb + " MB)_".len()..].trim().to_ascii_uppercase();
                    if !s.is_empty() && s != "?" {
                        serial = s;
                    }
                }
            }
            continue;
        }
        if serial.is_empty() {
            continue;
        }
        let Some((key, val)) = line.split_once('=') else { continue };
        if key.is_empty() || !key.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let Ok(day) = key.parse::<u64>() else { continue };
        if day < 25569 {
            continue;
        }
        let mut parts = val.split(',');
        let max_t: f64 = parts.next().and_then(|p| p.parse().ok()).unwrap_or(0.0);
        let avg_t: f64 = parts.next().and_then(|p| p.parse().ok()).unwrap_or(0.0);
        if avg_t <= 0.0 || avg_t > 120.0 {
            continue;
        }
        let ts_ms = ((day - 25569) as i64) * 86_400_000 + 12 * 3_600_000;
        let entry = history.entry(serial.clone()).or_default();
        if !entry.iter().any(|x| x.ts_ms == ts_ms) {
            entry.push(TempSample {
                ts_ms,
                temp: avg_t,
                max_temp: if max_t > 0.0 && max_t <= 120.0 { Some(max_t) } else { None },
            });
            imported += 1;
        }
    }

    for list in history.values_mut() {
        list.sort_by_key(|s| s.ts_ms);
    }
    Ok(imported)
}
