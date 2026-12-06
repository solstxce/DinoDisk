use serde::{Deserialize, Serialize};
use serde_json::Value;
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use std::sync::OnceLock;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Serialize, Deserialize, Clone, Default, Debug)]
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

#[derive(Serialize, Deserialize, Clone, Default, Debug)]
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

#[derive(Serialize, Deserialize, Clone, Default, Debug)]
pub struct DiskInfo {
    pub device: String,
    pub info_name: String,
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
    pub status: String,
    pub error: Option<String>,
}

impl DiskInfo {
    pub fn display_name(&self) -> &str {
        if !self.model.is_empty() {
            &self.model
        } else if !self.info_name.is_empty() {
            &self.info_name
        } else {
            &self.device
        }
    }

    pub fn drive_type_label(&self) -> &'static str {
        if self.protocol == "NVMe" {
            "NVMe SSD"
        } else if self.is_ssd {
            "SSD"
        } else {
            "HDD"
        }
    }

    pub fn key_attribute(&self, id: u32) -> Option<u64> {
        self.attributes.iter().find(|a| a.id == id)?.raw_value
    }

    pub fn history_key(&self) -> String {
        if !self.serial.is_empty() {
            self.serial.clone()
        } else {
            self.device.clone()
        }
    }
}

fn smartctl_cmd(program: &PathBuf) -> Command {
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd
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
                    candidates.push(dir.join("smartctl"));
                }
            }
        }
        // Also check repo's bundled smartctl during local dev
        #[cfg(windows)]
        {
            let dev_path = PathBuf::from("../src-tauri/resources/smartmontools/smartctl.exe");
            candidates.push(dev_path);
            let dev_path2 = PathBuf::from("src-tauri/resources/smartmontools/smartctl.exe");
            candidates.push(dev_path2);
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
            candidates.push(PathBuf::from("/opt/homebrew/bin/smartctl"));
            candidates.push(PathBuf::from("/opt/homebrew/sbin/smartctl"));
            candidates.push(PathBuf::from("/usr/local/bin/smartctl"));
        }
        #[cfg(target_os = "linux")]
        {
            candidates.push(PathBuf::from("/usr/sbin/smartctl"));
            candidates.push(PathBuf::from("/sbin/smartctl"));
            candidates.push(PathBuf::from("/usr/bin/smartctl"));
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

pub fn smartctl_version() -> Option<String> {
    static VER: OnceLock<Option<String>> = OnceLock::new();
    VER.get_or_init(|| {
        run_smartctl(&["--version"])
            .ok()
            .and_then(|s| s.lines().next().map(|l| l.trim().to_string()))
    })
    .clone()
}

pub fn run_self_test(device: &str, dev_type: &str, kind: &str) -> Result<String, String> {
    if !matches!(kind, "short" | "long" | "conveyance" | "offline" | "abort") {
        return Err(format!("unknown test kind: {kind}"));
    }
    let out = run_smartctl(&["-t", kind, "-d", dev_type, device])?;
    let tail: Vec<&str> = out.lines().rev().take(6).collect();
    Ok(tail.into_iter().rev().collect::<Vec<_>>().join("\n"))
}

#[cfg(windows)]
pub fn restart_as_admin() -> Result<(), String> {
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
        .map_err(|e| format!("Elevation failed: {e}"))?;
    if !status.success() {
        return Err("Elevation canceled".into());
    }
    std::process::exit(0);
}

#[cfg(not(windows))]
pub fn restart_as_admin() -> Result<(), String> {
    Err("Admin elevation restart is only supported on Windows".into())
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
        temperature: log.get("temperature").and_then(as_f64).map(|t| if t > 200.0 { t - 273.15 } else { t }),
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
            if !a.when_failed.is_empty() && a.when_failed != "-" {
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

fn disk_is_nvme(json: &Value) -> bool {
    json.get("nvme_smart_health_information_log").is_some()
        || json.pointer("/device/type").and_then(|x| x.as_str()) == Some("nvme")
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
                !attributes.iter().any(|a| matches!(a.id, 3 | 7 | 193))
            } else {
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
        device: device.get("name").and_then(|x| x.as_str()).unwrap_or("").to_string(),
        info_name: device.get("info_name").and_then(|x| x.as_str()).unwrap_or("").to_string(),
        dev_type: device.get("type").and_then(|x| x.as_str()).unwrap_or("ata").to_string(),
        protocol: device.get("protocol").and_then(|x| x.as_str()).unwrap_or("").to_string(),
        model: json.get("model_name").and_then(|x| x.as_str()).unwrap_or("").to_string(),
        family: json.get("model_family").and_then(|x| x.as_str()).unwrap_or("").to_string(),
        serial: json.get("serial_number").and_then(|x| x.as_str()).unwrap_or("").to_string(),
        firmware: json.get("firmware_version").and_then(|x| x.as_str()).unwrap_or("").to_string(),
        capacity_bytes: json
            .pointer("/user_capacity/bytes")
            .and_then(|x| x.as_u64())
            .or_else(|| json.pointer("/nvme_total_capacity").and_then(|x| x.as_u64()))
            .or_else(|| json.pointer("/scsi_capacity/bytes").and_then(|x| x.as_u64())),
        rotation_rate: rotation,
        is_ssd,
        temperature: json.pointer("/temperature/current").and_then(as_f64),
        smart_passed: json.pointer("/smart_status/passed").and_then(|x| x.as_bool()),
        power_on_hours: json.pointer("/power_on_time/hours").and_then(|x| x.as_u64()),
        power_cycles: json.pointer("/power_cycle_count").and_then(|x| x.as_u64()),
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
        let ps = r#"
$pd = @(Get-PhysicalDisk -ErrorAction SilentlyContinue | Select-Object SerialNumber,FriendlyName,Size,MediaType,SpindleSpeed)
if ($pd.Count -gt 0) {
  $pd | ConvertTo-Json -Compress
} else {
  @(Get-CimInstance Win32_DiskDrive -ErrorAction SilentlyContinue | Select-Object SerialNumber,@{N='FriendlyName';E={$_.Model}},Size,@{N='MediaType';E={''}},@{N='SpindleSpeed';E={0}}) | ConvertTo-Json -Compress
}
"#;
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
            let media_str = item
                .get("MediaType")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_ascii_uppercase();
            let media_num = item.get("MediaType").and_then(|v| v.as_u64());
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
            let meta = WinDiskMeta { size, is_ssd, spindle_speed };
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

fn enrich_from_os(disks: &mut [DiskInfo]) {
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
                    if let Ok(raw) = std::fs::read_to_string(format!("/sys/block/{dev_name}/size")) {
                        if let Ok(sectors) = raw.trim().parse::<u64>() {
                            d.capacity_bytes = Some(sectors.saturating_mul(512));
                        }
                    }
                }
                if d.rotation_rate.is_none() && d.protocol != "NVMe" {
                    if let Ok(raw) =
                        std::fs::read_to_string(format!("/sys/block/{dev_name}/queue/rotational"))
                    {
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

pub fn scan_disks() -> Result<Vec<DiskInfo>, String> {
    let scan = run_smartctl(&["--scan", "--json"])?;
    let json: Value = serde_json::from_str(&scan).map_err(|e| format!("bad scan json: {e}"))?;
    let devices: Vec<Value> = json
        .get("devices")
        .and_then(|d| d.as_array())
        .cloned()
        .unwrap_or_default();

    let mut disks = Vec::new();
    std::thread::scope(|s| {
        let handles: Vec<_> = devices
            .iter()
            .map(|device| {
                s.spawn(move || {
                    let name = device.get("name").and_then(|x| x.as_str()).unwrap_or("");
                    let dtype = device.get("type").and_then(|x| x.as_str()).unwrap_or("ata");
                    match run_smartctl(&["-a", "--json", "-d", dtype, name]) {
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
    enrich_from_os(&mut disks);
    Ok(disks)
}

pub fn format_capacity(bytes: Option<u64>) -> String {
    let Some(b) = bytes else {
        return "—".into();
    };
    format_bytes(b)
}

pub fn format_bytes(bytes: u64) -> String {
    let units = ["B", "KB", "MB", "GB", "TB"];
    let mut v = bytes as f64;
    let mut i = 0;
    while v >= 1024.0 && i < units.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if v >= 100.0 {
        format!("{:.0} {}", v, units[i])
    } else {
        format!("{:.1} {}", v, units[i])
    }
}

pub fn format_hours(hours: Option<u64>) -> String {
    let Some(h) = hours else {
        return "—".into();
    };
    let days = h / 24;
    let rem = h % 24;
    if days > 0 {
        format!("{days}d {rem}h")
    } else {
        format!("{h}h")
    }
}

pub fn format_nvme_units(units: Option<u64>) -> String {
    let Some(u) = units else {
        return "—".into();
    };
    format_bytes(u.saturating_mul(512_000))
}
