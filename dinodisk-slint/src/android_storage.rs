use std::ffi::CString;
use std::fs;
use std::io::{Read, Write};
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;
use std::time::Instant;

use jni::objects::{JClass, JObject, JString, JValue};
use jni::JavaVM;
use serde::Deserialize;

use crate::smart::{DiskInfo, NvmeHealth, SmartAttribute};

/// Detects whether root (`su`) is available on Android.
pub fn has_root_access() -> bool {
    static IS_ROOTED: OnceLock<bool> = OnceLock::new();
    *IS_ROOTED.get_or_init(|| {
        let su_paths = [
            "/system/bin/su",
            "/system/xbin/su",
            "/sbin/su",
            "/su/bin/su",
            "/data/adb/magisk/su",
            "/data/adb/ksu/bin/su",
            "/data/adb/ap/bin/su",
            "su",
        ];
        for su in su_paths {
            if let Ok(out) = Command::new(su).args(["-c", "id"]).output() {
                if out.status.success() {
                    let stdout = String::from_utf8_lossy(&out.stdout);
                    if stdout.contains("uid=0") {
                        return true;
                    }
                }
            }
        }
        false
    })
}

/// Runs `smartctl` through `su -c` when root is available.
pub fn run_smartctl_as_root(program: &Path, args: &[&str]) -> Result<String, String> {
    let mut cmdline = shell_escape(&program.to_string_lossy());
    for a in args {
        cmdline.push(' ');
        cmdline.push_str(&shell_escape(a));
    }
    let out = Command::new("su")
        .args(["-c", &cmdline])
        .output()
        .map_err(|e| format!("failed to launch su smartctl: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    if stdout.trim().is_empty() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(format!("su smartctl error: {}", stderr.trim()));
    }
    Ok(stdout)
}

fn shell_escape(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct AndroidVolume {
    id: String,
    name: String,
    path: String,
    removable: bool,
    total_bytes: u64,
    used_bytes: u64,
    avail_bytes: u64,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct UsbSmartAttr {
    id: u32,
    name: String,
    value: Option<u64>,
    worst: Option<u64>,
    raw_value: Option<u64>,
    #[serde(default)]
    raw_string: String,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct UsbNvmeHealth {
    #[serde(default)]
    critical_warning: u64,
    temperature: Option<f64>,
    percentage_used: Option<f64>,
    media_errors: Option<u64>,
    available_spare: Option<f64>,
    data_units_written: Option<u64>,
    data_units_read: Option<u64>,
    power_cycles: Option<u64>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct UsbDeviceInfo {
    #[serde(default)]
    device_name: String,
    vendor_id: u32,
    product_id: u32,
    #[serde(default)]
    manufacturer: String,
    #[serde(default)]
    product: String,
    #[serde(default)]
    serial: String,
    #[serde(default)]
    is_uas: bool,
    #[serde(default)]
    usb_version: String,
    #[serde(default)]
    has_permission: bool,
    #[serde(default)]
    scsi_vendor: String,
    #[serde(default)]
    scsi_product: String,
    #[serde(default)]
    scsi_rev: String,
    capacity_bytes: Option<u64>,
    block_size: Option<u64>,
    #[serde(default)]
    ata_model: String,
    #[serde(default)]
    ata_serial: String,
    #[serde(default)]
    ata_firmware: String,
    is_ssd: Option<bool>,
    rotation_rate: Option<i64>,
    #[serde(default)]
    sat_supported: bool,
    smart_passed: Option<bool>,
    temperature: Option<f64>,
    power_on_hours: Option<u64>,
    power_cycles: Option<u64>,
    #[serde(default)]
    smart_attributes: Vec<UsbSmartAttr>,
    nvme: Option<UsbNvmeHealth>,
    #[serde(default)]
    probe_info: String,
    error: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct SdkTelemetry {
    #[serde(default)]
    manufacturer: String,
    #[serde(default)]
    model: String,
    #[serde(default)]
    hardware: String,
    #[serde(default)]
    board: String,
    #[serde(default)]
    soc_model: String,
    #[serde(default)]
    android_version: String,
    #[serde(default)]
    display_id: String,
    uptime_ms: Option<u64>,
    boot_count: Option<u64>,
    battery_temp_c: Option<f64>,
    battery_percent: Option<u64>,
    battery_voltage_mv: Option<u64>,
    battery_health: Option<String>,
    battery_status: Option<String>,
    battery_cycle_count: Option<u64>,
    thermal_status: Option<String>,
    thermal_status_code: Option<u64>,
    thermal_headroom: Option<f64>,
    #[serde(default)]
    volumes: Vec<AndroidVolume>,
    #[serde(default)]
    usb_devices: Vec<UsbDeviceInfo>,
}

/// Invokes `com.admin.dinodisk.AndroidTelemetry.collectJson(context)` via JNI.
/// Works on 100% of non-rooted Android phones with zero extra permissions.
fn collect_sdk_telemetry() -> Option<SdkTelemetry> {
    let ctx = ndk_context::android_context();
    let vm_ptr = ctx.vm();
    let context_ptr = ctx.context();
    if vm_ptr.is_null() || context_ptr.is_null() {
        return None;
    }

    let vm = unsafe { JavaVM::from_raw(vm_ptr.cast()) }.ok()?;
    let mut env = vm.attach_current_thread().ok()?;
    let context_obj = unsafe { JObject::from_raw(context_ptr.cast()) };

    // Load app class via context.getClassLoader().loadClass(...) so it works on any thread
    let class_loader = env
        .call_method(&context_obj, "getClassLoader", "()Ljava/lang/ClassLoader;", &[])
        .ok()?
        .l()
        .ok()?;
    let class_name = env
        .new_string("com.admin.dinodisk.AndroidTelemetry")
        .ok()?;
    let loaded_cls_obj = env
        .call_method(
            &class_loader,
            "loadClass",
            "(Ljava/lang/String;)Ljava/lang/Class;",
            &[JValue::Object(&class_name)],
        )
        .ok()?
        .l()
        .ok()?;

    let telemetry_cls: JClass = loaded_cls_obj.into();
    let json_obj = env
        .call_static_method(
            telemetry_cls,
            "collectJson",
            "(Landroid/content/Context;)Ljava/lang/String;",
            &[JValue::Object(&context_obj)],
        )
        .ok()?
        .l()
        .ok()?;

    // Prevent dropping the global context reference held by ndk_context
    std::mem::forget(context_obj);

    let jstr = JString::from(json_obj);
    let rust_str: String = env.get_string(&jstr).ok()?.into();
    serde_json::from_str::<SdkTelemetry>(&rust_str).ok()
}

#[derive(Deserialize, Default)]
struct SafeInsetsDp {
    #[serde(default)]
    top: f32,
    #[serde(default)]
    bottom: f32,
    #[serde(default)]
    left: f32,
    #[serde(default)]
    right: f32,
}

/// Queries Android status bar / cutout / navigation bar insets in logical dp via JNI.
pub fn get_safe_insets_dp() -> (f32, f32, f32, f32) {
    let result = (|| -> Option<SafeInsetsDp> {
        let ctx = ndk_context::android_context();
        let vm_ptr = ctx.vm();
        let context_ptr = ctx.context();
        if vm_ptr.is_null() || context_ptr.is_null() {
            return None;
        }
        let vm = unsafe { JavaVM::from_raw(vm_ptr.cast()) }.ok()?;
        let mut env = vm.attach_current_thread().ok()?;
        let context_obj = unsafe { JObject::from_raw(context_ptr.cast()) };

        let class_loader = env
            .call_method(&context_obj, "getClassLoader", "()Ljava/lang/ClassLoader;", &[])
            .ok()?
            .l()
            .ok()?;
        let class_name = env
            .new_string("com.admin.dinodisk.AndroidTelemetry")
            .ok()?;
        let loaded_cls_obj = env
            .call_method(
                &class_loader,
                "loadClass",
                "(Ljava/lang/String;)Ljava/lang/Class;",
                &[JValue::Object(&class_name)],
            )
            .ok()?
            .l()
            .ok()?;

        let telemetry_cls: JClass = loaded_cls_obj.into();
        let json_obj = env
            .call_static_method(
                telemetry_cls,
                "getSafeInsetsDp",
                "(Landroid/content/Context;)Ljava/lang/String;",
                &[JValue::Object(&context_obj)],
            )
            .ok()?
            .l()
            .ok()?;
        std::mem::forget(context_obj);

        let jstr = JString::from(json_obj);
        let rust_str: String = env.get_string(&jstr).ok()?.into();
        serde_json::from_str::<SafeInsetsDp>(&rust_str).ok()
    })();

    match result {
        Some(ins) => (
            ins.top.max(0.0),
            ins.bottom.max(0.0),
            ins.left.max(0.0),
            ins.right.max(0.0),
        ),
        None => (36.0, 48.0, 0.0, 0.0),
    }
}

/// Checks Android All-Files-Access (`MANAGE_EXTERNAL_STORAGE`) permission and opens
/// the system toggle screen if not yet granted. Returns `true` when ready to scan.
pub fn ensure_storage_permission() -> bool {
    let result = (|| -> Option<bool> {
        let ctx = ndk_context::android_context();
        let vm_ptr = ctx.vm();
        let context_ptr = ctx.context();
        if vm_ptr.is_null() || context_ptr.is_null() {
            return None;
        }
        let vm = unsafe { JavaVM::from_raw(vm_ptr.cast()) }.ok()?;
        let mut env = vm.attach_current_thread().ok()?;
        let context_obj = unsafe { JObject::from_raw(context_ptr.cast()) };

        let class_loader = env
            .call_method(&context_obj, "getClassLoader", "()Ljava/lang/ClassLoader;", &[])
            .ok()?
            .l()
            .ok()?;
        let class_name = env
            .new_string("com.admin.dinodisk.AndroidTelemetry")
            .ok()?;
        let loaded_cls_obj = env
            .call_method(
                &class_loader,
                "loadClass",
                "(Ljava/lang/String;)Ljava/lang/Class;",
                &[JValue::Object(&class_name)],
            )
            .ok()?
            .l()
            .ok()?;

        let telemetry_cls: JClass = loaded_cls_obj.into();
        let granted = env
            .call_static_method(
                telemetry_cls,
                "ensureStoragePermission",
                "(Landroid/content/Context;)Z",
                &[JValue::Object(&context_obj)],
            )
            .ok()?
            .z()
            .ok()?;
        std::mem::forget(context_obj);
        Some(granted)
    })();
    result.unwrap_or(true)
}

/// Returns `true` when Android Battery Saver (`PowerManager.isPowerSaveMode`) is active.
pub fn is_battery_saver_on() -> bool {
    let result = (|| -> Option<bool> {
        let ctx = ndk_context::android_context();
        let vm_ptr = ctx.vm();
        let context_ptr = ctx.context();
        if vm_ptr.is_null() || context_ptr.is_null() {
            return None;
        }
        let vm = unsafe { JavaVM::from_raw(vm_ptr.cast()) }.ok()?;
        let mut env = vm.attach_current_thread().ok()?;
        let context_obj = unsafe { JObject::from_raw(context_ptr.cast()) };

        let class_loader = env
            .call_method(&context_obj, "getClassLoader", "()Ljava/lang/ClassLoader;", &[])
            .ok()?
            .l()
            .ok()?;
        let class_name = env
            .new_string("com.admin.dinodisk.AndroidTelemetry")
            .ok()?;
        let loaded_cls_obj = env
            .call_method(
                &class_loader,
                "loadClass",
                "(Ljava/lang/String;)Ljava/lang/Class;",
                &[JValue::Object(&class_name)],
            )
            .ok()?
            .l()
            .ok()?;

        let telemetry_cls: JClass = loaded_cls_obj.into();
        let active = env
            .call_static_method(
                telemetry_cls,
                "isPowerSaveMode",
                "(Landroid/content/Context;)Z",
                &[JValue::Object(&context_obj)],
            )
            .ok()?
            .z()
            .ok()?;
        std::mem::forget(context_obj);
        Some(active)
    })();
    result.unwrap_or(false)
}

/// Lists mounted Internal + External SD / USB OTG volumes directly via Android StorageManager
/// and `getExternalFilesDirs(null)` so external USB drives accessible in File Manager always show up.
pub fn list_android_volumes() -> Vec<(String, String, bool, u64, u64)> {
    let result = (|| -> Option<Vec<AndroidVolume>> {
        let ctx = ndk_context::android_context();
        let vm_ptr = ctx.vm();
        let context_ptr = ctx.context();
        if vm_ptr.is_null() || context_ptr.is_null() {
            return None;
        }
        let vm = unsafe { JavaVM::from_raw(vm_ptr.cast()) }.ok()?;
        let mut env = vm.attach_current_thread().ok()?;
        let context_obj = unsafe { JObject::from_raw(context_ptr.cast()) };

        let class_loader = env
            .call_method(&context_obj, "getClassLoader", "()Ljava/lang/ClassLoader;", &[])
            .ok()?
            .l()
            .ok()?;
        let class_name = env
            .new_string("com.admin.dinodisk.AndroidTelemetry")
            .ok()?;
        let loaded_cls_obj = env
            .call_method(
                &class_loader,
                "loadClass",
                "(Ljava/lang/String;)Ljava/lang/Class;",
                &[JValue::Object(&class_name)],
            )
            .ok()?
            .l()
            .ok()?;

        let telemetry_cls: JClass = loaded_cls_obj.into();
        let json_obj = env
            .call_static_method(
                telemetry_cls,
                "listVolumesJson",
                "(Landroid/content/Context;)Ljava/lang/String;",
                &[JValue::Object(&context_obj)],
            )
            .ok()?
            .l()
            .ok()?;
        std::mem::forget(context_obj);

        let jstr = JString::from(json_obj);
        let rust_str: String = env.get_string(&jstr).ok()?.into();
        serde_json::from_str::<Vec<AndroidVolume>>(&rust_str).ok()
    })();

    result
        .unwrap_or_default()
        .into_iter()
        .filter(|v| v.total_bytes > 0)
        .map(|v| (v.name, v.path, v.removable, v.total_bytes, v.used_bytes))
        .collect()
}

/// Invokes `com.admin.dinodisk.UsbSmartReader.runSelfTest(context, deviceName, kind)` via JNI.
pub fn run_usb_self_test(device: &str, kind: &str) -> Result<String, String> {
    let ctx = ndk_context::android_context();
    let vm_ptr = ctx.vm();
    let context_ptr = ctx.context();
    if vm_ptr.is_null() || context_ptr.is_null() {
        return Err("Android context unavailable".into());
    }

    let vm = unsafe { JavaVM::from_raw(vm_ptr.cast()) }
        .map_err(|e| format!("JNI VM error: {e}"))?;
    let mut env = vm
        .attach_current_thread()
        .map_err(|e| format!("JNI attach error: {e}"))?;
    let context_obj = unsafe { JObject::from_raw(context_ptr.cast()) };

    let res = (|| -> Result<String, String> {
        let class_loader = env
            .call_method(&context_obj, "getClassLoader", "()Ljava/lang/ClassLoader;", &[])
            .map_err(|e| format!("getClassLoader failed: {e}"))?
            .l()
            .map_err(|e| format!("getClassLoader obj failed: {e}"))?;
        let class_name = env
            .new_string("com.admin.dinodisk.UsbSmartReader")
            .map_err(|e| format!("new_string failed: {e}"))?;
        let loaded_cls_obj = env
            .call_method(
                &class_loader,
                "loadClass",
                "(Ljava/lang/String;)Ljava/lang/Class;",
                &[JValue::Object(&class_name)],
            )
            .map_err(|e| format!("loadClass failed: {e}"))?
            .l()
            .map_err(|e| format!("loadClass obj failed: {e}"))?;

        let reader_cls: JClass = loaded_cls_obj.into();
        let j_dev = env
            .new_string(device)
            .map_err(|e| format!("new_string device failed: {e}"))?;
        let j_kind = env
            .new_string(kind)
            .map_err(|e| format!("new_string kind failed: {e}"))?;

        let ret_obj = env
            .call_static_method(
                reader_cls,
                "runSelfTest",
                "(Landroid/content/Context;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
                &[
                    JValue::Object(&context_obj),
                    JValue::Object(&j_dev),
                    JValue::Object(&j_kind),
                ],
            )
            .map_err(|e| format!("runSelfTest JNI failed: {e}"))?
            .l()
            .map_err(|e| format!("runSelfTest ret failed: {e}"))?;

        let jstr = JString::from(ret_obj);
        let msg: String = env
            .get_string(&jstr)
            .map_err(|e| format!("get_string failed: {e}"))?
            .into();
        if let Some(ok_msg) = msg.strip_prefix("OK:") {
            Ok(ok_msg.to_string())
        } else if let Some(err_msg) = msg.strip_prefix("ERR:") {
            Err(err_msg.to_string())
        } else {
            Ok(msg)
        }
    })();

    std::mem::forget(context_obj);
    res
}

static INTERNAL_TEST_ABORT: AtomicBool = AtomicBool::new(false);

/// Non-destructive storage integrity & throughput self-test for Android internal flash (no root required).
/// Writes a deterministic pattern to a temp file in the app cache dir, syncs to flash, verifies
/// every byte on read-back, measures sequential Write/Read MB/s, and removes the temp file.
pub fn run_internal_storage_self_test(kind: &str) -> Result<String, String> {
    if kind == "abort" {
        INTERNAL_TEST_ABORT.store(true, Ordering::SeqCst);
        return Ok("Abort requested for internal storage self-test.".into());
    }

    INTERNAL_TEST_ABORT.store(false, Ordering::SeqCst);

    let total_mb: usize = match kind {
        "short" | "conveyance" | "offline" => 16,
        "long" => 64,
        _ => return Err(format!("unknown test kind: {kind}")),
    };

    let test_dir = std::env::temp_dir();
    let test_path = test_dir.join("dinodisk_selftest.tmp");

    // 1 MB deterministic non-zero pattern block
    let chunk_size: usize = 1024 * 1024;
    let mut pattern = vec![0u8; chunk_size];
    for (i, b) in pattern.iter_mut().enumerate() {
        *b = ((i.wrapping_mul(31).wrapping_add(0xA5)) & 0xFF) as u8;
    }

    let write_start = Instant::now();
    {
        let mut f = fs::File::create(&test_path)
            .map_err(|e| format!("Failed to create self-test file: {e}"))?;
        for _ in 0..total_mb {
            if INTERNAL_TEST_ABORT.load(Ordering::SeqCst) {
                drop(f);
                let _ = fs::remove_file(&test_path);
                return Ok("Internal storage self-test aborted.".into());
            }
            f.write_all(&pattern)
                .map_err(|e| format!("Write error during self-test: {e}"))?;
        }
        f.sync_all()
            .map_err(|e| format!("Flash sync error during self-test: {e}"))?;
    }
    let write_secs = write_start.elapsed().as_secs_f64().max(0.001);
    let write_mbps = total_mb as f64 / write_secs;

    let read_start = Instant::now();
    let mut verified_bytes: usize = 0;
    let mut mismatches: usize = 0;
    {
        let mut f = fs::File::open(&test_path)
            .map_err(|e| format!("Failed to reopen self-test file: {e}"))?;
        let mut buf = vec![0u8; chunk_size];
        for _ in 0..total_mb {
            if INTERNAL_TEST_ABORT.load(Ordering::SeqCst) {
                drop(f);
                let _ = fs::remove_file(&test_path);
                return Ok("Internal storage self-test aborted.".into());
            }
            f.read_exact(&mut buf)
                .map_err(|e| format!("Read error during self-test: {e}"))?;
            if buf != pattern {
                mismatches += 1;
            }
            verified_bytes += buf.len();
        }
    }
    let read_secs = read_start.elapsed().as_secs_f64().max(0.001);
    let read_mbps = total_mb as f64 / read_secs;

    let _ = fs::remove_file(&test_path);

    if mismatches > 0 {
        return Err(format!(
            "Integrity check FAILED: {mismatches} block mismatch(es) out of {total_mb} MB"
        ));
    }

    Ok(format!(
        "PASSED ({kind} · {} MB verified, 0 errors)\nSequential Write: {:.1} MB/s · Sequential Read: {:.1} MB/s",
        verified_bytes / (1024 * 1024),
        write_mbps,
        read_mbps
    ))
}

fn getprop(key: &str) -> String {
    Command::new("getprop")
        .arg(key)
        .output()
        .ok()
        .and_then(|o| {
            if o.status.success() {
                Some(String::from_utf8_lossy(&o.stdout).trim().to_string())
            } else {
                None
            }
        })
        .unwrap_or_default()
}

fn read_trimmed(path: impl AsRef<Path>) -> Option<String> {
    fs::read_to_string(path)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

pub fn statvfs_bytes(path: &str) -> Option<(u64, u64, u64)> {
    let c_path = CString::new(path).ok()?;
    let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
    let rc = unsafe { libc::statvfs(c_path.as_ptr(), &mut stat) };
    if rc != 0 {
        return None;
    }
    let frsize = if stat.f_frsize > 0 {
        stat.f_frsize as u64
    } else {
        stat.f_bsize as u64
    };
    let total = (stat.f_blocks as u64).saturating_mul(frsize);
    let avail = (stat.f_bavail as u64).saturating_mul(frsize);
    let free = (stat.f_bfree as u64).saturating_mul(frsize);
    let used = total.saturating_sub(free);
    Some((total, used, avail))
}

fn format_bytes_short(bytes: u64) -> String {
    let units = ["B", "KB", "MB", "GB", "TB"];
    let mut val = bytes as f64;
    let mut idx = 0;
    while val >= 1024.0 && idx < units.len() - 1 {
        val /= 1024.0;
        idx += 1;
    }
    if val >= 100.0 {
        format!("{val:.0} {}", units[idx])
    } else {
        format!("{val:.1} {}", units[idx])
    }
}

fn format_uptime_ms(ms: u64) -> String {
    let total_mins = ms / 60_000;
    let days = total_mins / (24 * 60);
    let hours = (total_mins % (24 * 60)) / 60;
    let mins = total_mins % 60;
    if days > 0 {
        format!("{days}d {hours}h {mins}m")
    } else if hours > 0 {
        format!("{hours}h {mins}m")
    } else {
        format!("{mins}m")
    }
}

fn read_uptime_hours_proc() -> Option<u64> {
    let raw = read_trimmed("/proc/uptime")?;
    let secs: f64 = raw.split_whitespace().next()?.parse().ok()?;
    Some((secs / 3600.0).floor() as u64)
}

#[derive(Clone)]
struct ThermalReading {
    label: String,
    temp_c: f64,
}

fn normalize_temp(raw: f64) -> Option<f64> {
    let c = if raw.abs() > 1000.0 {
        raw / 1000.0
    } else if raw.abs() > 150.0 {
        raw / 10.0
    } else {
        raw
    };
    if (-10.0..=125.0).contains(&c) {
        Some((c * 10.0).round() / 10.0)
    } else {
        None
    }
}

fn read_thermal_sensors() -> Vec<ThermalReading> {
    let mut readings = Vec::new();

    if let Some(raw) = read_trimmed("/sys/class/power_supply/battery/temp") {
        if let Ok(v) = raw.parse::<f64>() {
            if let Some(c) = normalize_temp(v) {
                readings.push(ThermalReading {
                    label: "battery".to_string(),
                    temp_c: c,
                });
            }
        }
    }

    if let Ok(entries) = fs::read_dir("/sys/class/thermal") {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if !name.starts_with("thermal_zone") {
                continue;
            }
            let base = entry.path();
            let zone_type = read_trimmed(base.join("type")).unwrap_or_else(|| name.clone());
            let Some(temp_raw) = read_trimmed(base.join("temp")) else {
                continue;
            };
            let Ok(v) = temp_raw.parse::<f64>() else {
                continue;
            };
            if let Some(c) = normalize_temp(v) {
                readings.push(ThermalReading {
                    label: zone_type,
                    temp_c: c,
                });
            }
        }
    }

    readings
}

fn pick_storage_temp(readings: &[ThermalReading], sdk_battery_temp: Option<f64>) -> Option<f64> {
    let preferred_keywords = [
        "ufs", "emmc", "storage", "flash", "nand", "battery", "skin", "xo", "soc", "cpu",
    ];
    for kw in preferred_keywords {
        if let Some(r) = readings
            .iter()
            .find(|r| r.label.to_ascii_lowercase().contains(kw))
        {
            return Some(r.temp_c);
        }
    }
    sdk_battery_temp.or_else(|| readings.first().map(|r| r.temp_c))
}

struct BlockMeta {
    dev_name: String,
    protocol: String,
    model: String,
    firmware: String,
    capacity_bytes: Option<u64>,
    life_time_a: Option<u64>,
    life_time_b: Option<u64>,
    pre_eol: Option<u64>,
}

fn parse_hex_or_dec(s: &str) -> Option<u64> {
    let trimmed = s.trim();
    if let Some(hex) = trimmed.strip_prefix("0x").or_else(|| trimmed.strip_prefix("0X")) {
        u64::from_str_radix(hex, 16).ok()
    } else {
        trimmed.parse::<u64>().ok()
    }
}

fn probe_block_meta() -> Option<BlockMeta> {
    let candidates = [("sda", "UFS"), ("mmcblk0", "eMMC"), ("nvme0n1", "NVMe")];

    for (dev, proto) in candidates {
        let base = Path::new("/sys/block").join(dev);
        if !base.exists() {
            continue;
        }
        let dev_dir = base.join("device");
        let vendor = read_trimmed(dev_dir.join("vendor")).unwrap_or_default();
        let model_part = read_trimmed(dev_dir.join("model"))
            .or_else(|| read_trimmed(dev_dir.join("name")))
            .unwrap_or_default();
        let model = format!("{vendor} {model_part}").trim().to_string();
        let firmware = read_trimmed(dev_dir.join("rev"))
            .or_else(|| read_trimmed(dev_dir.join("fwrev")))
            .unwrap_or_default();
        let capacity_bytes = read_trimmed(base.join("size"))
            .and_then(|s| s.parse::<u64>().ok())
            .map(|sectors| sectors.saturating_mul(512))
            .filter(|&b| b > 0);

        let life_time_a = read_trimmed(dev_dir.join("health_descriptor/life_time_estimation_a"))
            .and_then(|s| parse_hex_or_dec(&s));
        let life_time_b = read_trimmed(dev_dir.join("health_descriptor/life_time_estimation_b"))
            .and_then(|s| parse_hex_or_dec(&s));
        let pre_eol = read_trimmed(dev_dir.join("health_descriptor/eol_info"))
            .or_else(|| read_trimmed(dev_dir.join("pre_eol_info")))
            .and_then(|s| parse_hex_or_dec(&s));

        return Some(BlockMeta {
            dev_name: format!("/dev/block/{dev}"),
            protocol: proto.to_string(),
            model,
            firmware,
            capacity_bytes,
            life_time_a,
            life_time_b,
            pre_eol,
        });
    }

    None
}

fn ufs_lifetime_percent_remaining(code: u64) -> Option<u64> {
    if (1..=10).contains(&code) {
        Some(100u64.saturating_sub(code * 10))
    } else if code >= 11 {
        Some(0)
    } else {
        None
    }
}

pub fn scan_android_storage() -> Vec<DiskInfo> {
    let sdk = collect_sdk_telemetry().unwrap_or_default();

    let manufacturer = if !sdk.manufacturer.is_empty() {
        sdk.manufacturer.clone()
    } else {
        getprop("ro.product.manufacturer")
    };
    let product_model = if !sdk.model.is_empty() {
        sdk.model.clone()
    } else {
        getprop("ro.product.model")
    };
    let android_ver = if !sdk.android_version.is_empty() {
        sdk.android_version.clone()
    } else {
        getprop("ro.build.version.release")
    };
    let hardware = if !sdk.soc_model.is_empty() {
        sdk.soc_model.clone()
    } else if !sdk.hardware.is_empty() {
        sdk.hardware.clone()
    } else {
        getprop("ro.hardware")
    };
    let bootdevice = getprop("ro.boot.bootdevice");

    let block = probe_block_meta();
    let thermals = read_thermal_sensors();
    let primary_temp = pick_storage_temp(&thermals, sdk.battery_temp_c);

    // Power-On Time: SystemClock.elapsedRealtime() works on 100% of non-rooted phones
    let uptime_hours = sdk
        .uptime_ms
        .map(|ms| ms / 3_600_000)
        .or_else(read_uptime_hours_proc);

    // Power Cycles: Settings.Global.BOOT_COUNT (non-root) -> batteryCycleCount (Android 14+) -> sysfs
    let power_cycles = sdk
        .boot_count
        .or(sdk.battery_cycle_count)
        .or_else(|| {
            read_trimmed("/sys/class/power_supply/battery/cycle_count")
                .and_then(|s| s.parse::<u64>().ok())
        });

    let internal_vol = sdk.volumes.iter().find(|v| !v.removable);
    let (fs_total, fs_used, fs_avail) = internal_vol
        .map(|v| (v.total_bytes, v.used_bytes, v.avail_bytes))
        .or_else(|| statvfs_bytes("/data"))
        .or_else(|| statvfs_bytes("/storage/emulated/0"))
        .unwrap_or((0, 0, 0));

    let capacity_bytes = block
        .as_ref()
        .and_then(|b| b.capacity_bytes)
        .or_else(|| (fs_total > 0).then_some(fs_total));

    let inferred_protocol = if let Some(b) = &block {
        b.protocol.clone()
    } else if bootdevice.to_ascii_lowercase().contains("ufs") {
        "UFS".to_string()
    } else if bootdevice.to_ascii_lowercase().contains("mmc")
        || bootdevice.to_ascii_lowercase().contains("sdhci")
    {
        "eMMC".to_string()
    } else {
        "Flash".to_string()
    };

    let device_label = {
        let m = format!("{manufacturer} {product_model}").trim().to_string();
        if let Some(b) = &block {
            if !b.model.is_empty() {
                b.model.clone()
            } else if !m.is_empty() {
                format!("{m} Internal {inferred_protocol}")
            } else {
                format!("Android Internal {inferred_protocol}")
            }
        } else if !m.is_empty() {
            format!("{m} Internal {inferred_protocol}")
        } else {
            format!("Android Internal {inferred_protocol}")
        }
    };

    let mut attributes = Vec::new();
    let mut status = "good".to_string();
    let mut smart_passed = Some(true);

    if fs_total > 0 {
        let used_pct = ((fs_used as f64 / fs_total as f64) * 100.0).round() as u64;
        let free_pct = 100u64.saturating_sub(used_pct);
        if used_pct >= 95 {
            status = "warning".to_string();
        }
        attributes.push(SmartAttribute {
            id: 241,
            name: "Internal_Storage_Used".to_string(),
            value: Some(free_pct),
            worst: Some(free_pct),
            thresh: Some(5),
            raw_value: Some(fs_used),
            raw_string: format!(
                "{} / {} ({used_pct}%)",
                format_bytes_short(fs_used),
                format_bytes_short(fs_total)
            ),
            when_failed: String::new(),
        });
        attributes.push(SmartAttribute {
            id: 242,
            name: "Internal_Storage_Available".to_string(),
            value: Some(free_pct),
            worst: Some(free_pct),
            thresh: Some(5),
            raw_value: Some(fs_avail),
            raw_string: format_bytes_short(fs_avail),
            when_failed: String::new(),
        });
    }

    if let Some(ms) = sdk.uptime_ms {
        let hours = ms / 3_600_000;
        attributes.push(SmartAttribute {
            id: 9,
            name: "Power_On_Uptime".to_string(),
            value: Some(100),
            worst: Some(100),
            thresh: None,
            raw_value: Some(hours),
            raw_string: format_uptime_ms(ms),
            when_failed: String::new(),
        });
    }

    if let Some(boots) = sdk.boot_count {
        attributes.push(SmartAttribute {
            id: 12,
            name: "Device_Boot_Count".to_string(),
            value: Some(100),
            worst: Some(100),
            thresh: None,
            raw_value: Some(boots),
            raw_string: format!("{boots} boots"),
            when_failed: String::new(),
        });
    }

    if let Some(cycles) = sdk.battery_cycle_count {
        attributes.push(SmartAttribute {
            id: 13,
            name: "Battery_Cycle_Count".to_string(),
            value: Some(100),
            worst: Some(100),
            thresh: None,
            raw_value: Some(cycles),
            raw_string: format!("{cycles} charge cycles"),
            when_failed: String::new(),
        });
    }

    if let Some(b) = &block {
        if let Some(a) = b.life_time_a {
            let rem = ufs_lifetime_percent_remaining(a);
            if a >= 10 {
                status = "critical".to_string();
                smart_passed = Some(false);
            } else if a >= 8 && status == "good" {
                status = "warning".to_string();
            }
            attributes.push(SmartAttribute {
                id: 231,
                name: "Flash_Life_Remaining_A".to_string(),
                value: rem,
                worst: rem,
                thresh: Some(10),
                raw_value: Some(a),
                raw_string: rem
                    .map(|r| format!("{r}% remaining (est 0x{a:02X})"))
                    .unwrap_or_else(|| format!("0x{a:02X}")),
                when_failed: if a >= 10 {
                    "FAILING_NOW".to_string()
                } else {
                    String::new()
                },
            });
        }
        if let Some(b_est) = b.life_time_b {
            let rem = ufs_lifetime_percent_remaining(b_est);
            attributes.push(SmartAttribute {
                id: 232,
                name: "Flash_Life_Remaining_B".to_string(),
                value: rem,
                worst: rem,
                thresh: Some(10),
                raw_value: Some(b_est),
                raw_string: rem
                    .map(|r| format!("{r}% remaining (est 0x{b_est:02X})"))
                    .unwrap_or_else(|| format!("0x{b_est:02X}")),
                when_failed: String::new(),
            });
        }
        if let Some(eol) = b.pre_eol {
            let label = match eol {
                1 => "Normal",
                2 => "Warning (80% reserved blocks consumed)",
                3 => "Urgent (90% reserved blocks consumed)",
                _ => "Unknown",
            };
            if eol >= 3 {
                status = "critical".to_string();
                smart_passed = Some(false);
            } else if eol == 2 && status == "good" {
                status = "warning".to_string();
            }
            attributes.push(SmartAttribute {
                id: 233,
                name: "Pre_EOL_Status".to_string(),
                value: Some(match eol {
                    1 => 100,
                    2 => 50,
                    3 => 10,
                    _ => 0,
                }),
                worst: None,
                thresh: Some(20),
                raw_value: Some(eol),
                raw_string: label.to_string(),
                when_failed: if eol >= 3 {
                    "FAILING_NOW".to_string()
                } else {
                    String::new()
                },
            });
        }
    }

    // Battery telemetry from non-root ACTION_BATTERY_CHANGED (or sysfs fallback)
    if let Some(temp_c) = sdk.battery_temp_c {
        attributes.push(SmartAttribute {
            id: 194,
            name: "Battery_Temperature".to_string(),
            value: Some(temp_c.round().clamp(0.0, 100.0) as u64),
            worst: None,
            thresh: Some(55),
            raw_value: Some(temp_c.round().max(0.0) as u64),
            raw_string: format!("{temp_c:.1} °C"),
            when_failed: if temp_c >= 55.0 {
                "OVERHEAT".to_string()
            } else {
                String::new()
            },
        });
    }

    let batt_health = sdk
        .battery_health
        .clone()
        .or_else(|| read_trimmed("/sys/class/power_supply/battery/health"));
    let batt_cap = sdk.battery_percent.or_else(|| {
        read_trimmed("/sys/class/power_supply/battery/capacity").and_then(|s| s.parse::<u64>().ok())
    });
    if let Some(health) = batt_health {
        let state_suffix = sdk
            .battery_status
            .as_deref()
            .filter(|s| *s != "Unknown")
            .map(|s| format!(" · {s}"))
            .unwrap_or_default();
        attributes.push(SmartAttribute {
            id: 190,
            name: "Battery_Health".to_string(),
            value: batt_cap,
            worst: None,
            thresh: None,
            raw_value: batt_cap,
            raw_string: match batt_cap {
                Some(c) => format!("{health} ({c}%{state_suffix})"),
                None => format!("{health}{state_suffix}"),
            },
            when_failed: if health == "Overheat" || health == "Dead" {
                health
            } else {
                String::new()
            },
        });
    }

    if let Some(mv) = sdk.battery_voltage_mv {
        attributes.push(SmartAttribute {
            id: 191,
            name: "Battery_Voltage".to_string(),
            value: Some(100),
            worst: None,
            thresh: None,
            raw_value: Some(mv),
            raw_string: format!("{:.2} V ({mv} mV)", mv as f64 / 1000.0),
            when_failed: String::new(),
        });
    }

    if let Some(t_status) = &sdk.thermal_status {
        let code = sdk.thermal_status_code.unwrap_or(0);
        if code >= 4 {
            status = "critical".to_string();
        } else if code >= 2 && status == "good" {
            status = "warning".to_string();
        }
        let headroom_str = sdk
            .thermal_headroom
            .map(|h| format!(" · {:.0}% load", (h * 100.0).clamp(0.0, 100.0)))
            .unwrap_or_default();
        attributes.push(SmartAttribute {
            id: 192,
            name: "Thermal_Throttle_Status".to_string(),
            value: Some(100u64.saturating_sub(code * 15)),
            worst: None,
            thresh: Some(25),
            raw_value: Some(code),
            raw_string: format!("{t_status}{headroom_str}"),
            when_failed: if code >= 4 {
                "THROTTLING".to_string()
            } else {
                String::new()
            },
        });
    }

    // Add up to 6 distinct kernel thermal zone readings if readable
    let mut seen_labels = std::collections::HashSet::new();
    for (idx, t) in thermals.iter().enumerate() {
        let key = t.label.to_ascii_lowercase();
        if key == "battery" && sdk.battery_temp_c.is_some() {
            continue;
        }
        if !seen_labels.insert(key) {
            continue;
        }
        if seen_labels.len() > 6 {
            break;
        }
        attributes.push(SmartAttribute {
            id: 195 + idx as u32,
            name: format!("Thermal_{}", t.label.replace([' ', '-'], "_")),
            value: Some(t.temp_c.round().clamp(0.0, 100.0) as u64),
            worst: None,
            thresh: Some(60),
            raw_value: Some(t.temp_c.round().max(0.0) as u64),
            raw_string: format!("{:.1} °C", t.temp_c),
            when_failed: String::new(),
        });
    }

    if let Some(t) = primary_temp {
        if t >= 55.0 && status == "good" {
            status = "warning".to_string();
        }
    }

    let mut disks = vec![DiskInfo {
        device: block
            .as_ref()
            .map(|b| b.dev_name.clone())
            .unwrap_or_else(|| "/data".to_string()),
        dev_type: inferred_protocol.to_ascii_lowercase(),
        protocol: inferred_protocol,
        model: device_label,
        family: if !hardware.is_empty() {
            format!("Android {android_ver} · {hardware}")
        } else {
            format!("Android {android_ver}")
        },
        serial: {
            let s = getprop("ro.serialno");
            if !s.is_empty() {
                s
            } else {
                sdk.board.clone()
            }
        },
        firmware: block
            .as_ref()
            .map(|b| b.firmware.clone())
            .filter(|f| !f.is_empty())
            .unwrap_or_else(|| {
                if !sdk.display_id.is_empty() {
                    sdk.display_id.clone()
                } else {
                    getprop("ro.build.display.id")
                }
            }),
        capacity_bytes,
        rotation_rate: Some(0),
        is_ssd: true,
        temperature: primary_temp,
        smart_passed,
        power_on_hours: uptime_hours,
        power_cycles,
        attributes,
        nvme: None,
        self_tests: Vec::new(),
        status,
        error: None,
    }];

    // USB OTG Mass Storage / SAT SMART drives (via Android UsbManager, no root!)
    for usb in &sdk.usb_devices {
        let model = if !usb.ata_model.is_empty() {
            usb.ata_model.clone()
        } else if !usb.scsi_product.is_empty() {
            format!("{} {}", usb.scsi_vendor, usb.scsi_product)
                .trim()
                .to_string()
        } else if !usb.product.is_empty() {
            format!("{} {}", usb.manufacturer, usb.product)
                .trim()
                .to_string()
        } else {
            format!("USB Drive ({:04X}:{:04X})", usb.vendor_id, usb.product_id)
        };

        let serial = if !usb.ata_serial.is_empty() {
            usb.ata_serial.clone()
        } else {
            usb.serial.clone()
        };

        let firmware = if !usb.ata_firmware.is_empty() {
            usb.ata_firmware.clone()
        } else {
            usb.scsi_rev.clone()
        };

        let protocol = if usb.nvme.is_some() {
            "USB-NVMe".to_string()
        } else if usb.sat_supported {
            "USB-SAT".to_string()
        } else if usb.is_uas {
            "USB-UAS".to_string()
        } else {
            "USB Mass Storage".to_string()
        };

        let mut attrs: Vec<SmartAttribute> = usb
            .smart_attributes
            .iter()
            .map(|a| SmartAttribute {
                id: a.id,
                name: a.name.clone(),
                value: a.value,
                worst: a.worst,
                thresh: None,
                raw_value: a.raw_value,
                raw_string: a.raw_string.clone(),
                when_failed: String::new(),
            })
            .collect();

        // Always expose USB hardware metadata when no ATA SMART table is returned (e.g. USB flash / non-SAT bridge)
        if attrs.is_empty() && usb.has_permission {
            attrs.push(SmartAttribute {
                id: 240,
                name: "USB_Device_ID".to_string(),
                value: Some(100),
                worst: None,
                thresh: None,
                raw_value: Some(((usb.vendor_id as u64) << 16) | (usb.product_id as u64)),
                raw_string: format!("{:04X}:{:04X} ({protocol})", usb.vendor_id, usb.product_id),
                when_failed: String::new(),
            });
            if !usb.usb_version.is_empty() {
                attrs.push(SmartAttribute {
                    id: 241,
                    name: "USB_Specification".to_string(),
                    value: Some(100),
                    worst: None,
                    thresh: None,
                    raw_value: None,
                    raw_string: format!("USB {}", usb.usb_version),
                    when_failed: String::new(),
                });
            }
            if let Some(blk) = usb.block_size {
                attrs.push(SmartAttribute {
                    id: 242,
                    name: "Logical_Block_Size".to_string(),
                    value: Some(100),
                    worst: None,
                    thresh: None,
                    raw_value: Some(blk),
                    raw_string: format!("{blk} bytes"),
                    when_failed: String::new(),
                });
            }
            if !usb.probe_info.is_empty() {
                attrs.push(SmartAttribute {
                    id: 243,
                    name: "USB_Bridge_Probe".to_string(),
                    value: Some(100),
                    worst: None,
                    thresh: None,
                    raw_value: None,
                    raw_string: usb.probe_info.clone(),
                    when_failed: String::new(),
                });
            }
        }

        let nvme = usb.nvme.as_ref().map(|n| NvmeHealth {
            critical_warning: n.critical_warning,
            temperature: n.temperature,
            percentage_used: n.percentage_used,
            media_errors: n.media_errors,
            available_spare: n.available_spare,
            data_units_written: n.data_units_written,
            data_units_read: n.data_units_read,
            power_cycles: n.power_cycles,
        });

        let is_ssd = usb.is_ssd.unwrap_or_else(|| {
            let up = model.to_ascii_uppercase();
            usb.nvme.is_some()
                || up.contains("SSD")
                || up.contains("NVME")
                || up.contains("FLASH")
                || up.contains("SANDISK")
        });

        let mut usb_status = if !usb.has_permission {
            "unknown".to_string()
        } else if usb.smart_passed == Some(false) {
            "critical".to_string()
        } else {
            "good".to_string()
        };

        if let Some(n) = &nvme {
            if n.critical_warning > 0 {
                usb_status = "critical".to_string();
            } else if n.media_errors.unwrap_or(0) > 0 || n.percentage_used.unwrap_or(0.0) >= 90.0 {
                usb_status = "warning".to_string();
            }
        }

        for a in &attrs {
            let raw = a.raw_value.unwrap_or(0);
            if matches!(a.id, 5 | 187 | 188 | 196 | 197 | 198) && raw > 0 && usb_status == "good" {
                usb_status = "warning".to_string();
            }
        }
        if let Some(t) = usb.temperature {
            if t >= 55.0 && usb_status == "good" {
                usb_status = "warning".to_string();
            }
        }

        disks.push(DiskInfo {
            device: usb.device_name.clone(),
            dev_type: if nvme.is_some() {
                "nvme".to_string()
            } else if usb.sat_supported {
                "sat".to_string()
            } else {
                "sd".to_string()
            },
            protocol,
            model,
            family: if !usb.manufacturer.is_empty() {
                format!("USB OTG · {}", usb.manufacturer)
            } else {
                "USB OTG External Drive".to_string()
            },
            serial,
            firmware,
            capacity_bytes: usb.capacity_bytes,
            rotation_rate: usb.rotation_rate,
            is_ssd,
            temperature: usb.temperature,
            smart_passed: usb.smart_passed,
            power_on_hours: usb.power_on_hours,
            power_cycles: usb.power_cycles,
            attributes: attrs,
            nvme,
            self_tests: Vec::new(),
            status: usb_status,
            error: usb.error.clone(),
        });
    }

    // Removable SD card / USB OTG volumes from Android StorageManager (non-root)
    let mut added_paths = std::collections::HashSet::new();
    for vol in sdk.volumes.iter().filter(|v| v.removable && v.total_bytes > 0) {
        added_paths.insert(vol.path.clone());
        let used_pct = ((vol.used_bytes as f64 / vol.total_bytes as f64) * 100.0).round() as u64;
        let free_pct = 100u64.saturating_sub(used_pct);
        disks.push(DiskInfo {
            device: vol.path.clone(),
            dev_type: "sd".to_string(),
            protocol: "SD / USB".to_string(),
            model: vol.name.clone(),
            family: "Removable Media".to_string(),
            serial: vol.id.clone(),
            firmware: String::new(),
            capacity_bytes: Some(vol.total_bytes),
            rotation_rate: Some(0),
            is_ssd: true,
            temperature: primary_temp,
            smart_passed: Some(true),
            power_on_hours: uptime_hours,
            power_cycles,
            attributes: vec![
                SmartAttribute {
                    id: 241,
                    name: "Volume_Used".to_string(),
                    value: Some(free_pct),
                    worst: Some(free_pct),
                    thresh: Some(5),
                    raw_value: Some(vol.used_bytes),
                    raw_string: format!(
                        "{} / {} ({used_pct}%)",
                        format_bytes_short(vol.used_bytes),
                        format_bytes_short(vol.total_bytes)
                    ),
                    when_failed: String::new(),
                },
                SmartAttribute {
                    id: 242,
                    name: "Volume_Available".to_string(),
                    value: Some(free_pct),
                    worst: Some(free_pct),
                    thresh: Some(5),
                    raw_value: Some(vol.avail_bytes),
                    raw_string: format_bytes_short(vol.avail_bytes),
                    when_failed: String::new(),
                },
            ],
            nvme: None,
            self_tests: Vec::new(),
            status: if used_pct >= 95 {
                "warning".to_string()
            } else {
                "good".to_string()
            },
            error: None,
        });
    }

    // Fallback probe for /storage/* volumes not already reported by StorageManager
    if let Ok(entries) = fs::read_dir("/storage") {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name == "emulated" || name == "self" || name.starts_with('.') {
                continue;
            }
            let path = format!("/storage/{name}");
            if added_paths.contains(&path) {
                continue;
            }
            let Some((total, used, avail)) = statvfs_bytes(&path) else {
                continue;
            };
            if total == 0 {
                continue;
            }
            let used_pct = ((used as f64 / total as f64) * 100.0).round() as u64;
            let free_pct = 100u64.saturating_sub(used_pct);
            disks.push(DiskInfo {
                device: path.clone(),
                dev_type: "sd".to_string(),
                protocol: "SD / USB".to_string(),
                model: format!("External Storage ({name})"),
                family: "Removable Media".to_string(),
                serial: name,
                firmware: String::new(),
                capacity_bytes: Some(total),
                rotation_rate: Some(0),
                is_ssd: true,
                temperature: primary_temp,
                smart_passed: Some(true),
                power_on_hours: uptime_hours,
                power_cycles,
                attributes: vec![
                    SmartAttribute {
                        id: 241,
                        name: "Volume_Used".to_string(),
                        value: Some(free_pct),
                        worst: Some(free_pct),
                        thresh: Some(5),
                        raw_value: Some(used),
                        raw_string: format!(
                            "{} / {} ({used_pct}%)",
                            format_bytes_short(used),
                            format_bytes_short(total)
                        ),
                        when_failed: String::new(),
                    },
                    SmartAttribute {
                        id: 242,
                        name: "Volume_Available".to_string(),
                        value: Some(free_pct),
                        worst: Some(free_pct),
                        thresh: Some(5),
                        raw_value: Some(avail),
                        raw_string: format_bytes_short(avail),
                        when_failed: String::new(),
                    },
                ],
                nvme: None,
                self_tests: Vec::new(),
                status: if used_pct >= 95 {
                    "warning".to_string()
                } else {
                    "good".to_string()
                },
                error: None,
            });
        }
    }

    disks
}

/// Fetches raw bytes over HTTPS via Android's built-in HttpURLConnection (0 KB Rust TLS bloat).
pub fn fetch_url_bytes(url: &str, user_agent: &str) -> Result<Vec<u8>, String> {
    let ctx = ndk_context::android_context();
    let vm_ptr = ctx.vm();
    let context_ptr = ctx.context();
    if vm_ptr.is_null() || context_ptr.is_null() {
        return Err("Android JNI context unavailable".into());
    }
    let vm = unsafe { JavaVM::from_raw(vm_ptr.cast()) }.map_err(|e| e.to_string())?;
    let mut env = vm.attach_current_thread().map_err(|e| e.to_string())?;
    let context_obj = unsafe { JObject::from_raw(context_ptr.cast()) };

    let class_loader = env
        .call_method(&context_obj, "getClassLoader", "()Ljava/lang/ClassLoader;", &[])
        .and_then(|v| v.l())
        .map_err(|e| e.to_string())?;
    let class_name = env
        .new_string("com.admin.dinodisk.AndroidTelemetry")
        .map_err(|e| e.to_string())?;
    let loaded_cls_obj = env
        .call_method(
            &class_loader,
            "loadClass",
            "(Ljava/lang/String;)Ljava/lang/Class;",
            &[JValue::Object(&class_name)],
        )
        .and_then(|v| v.l())
        .map_err(|e| e.to_string())?;
    let cls = JClass::from(loaded_cls_obj);

    let j_url = env.new_string(url).map_err(|e| e.to_string())?;
    let j_ua = env.new_string(user_agent).map_err(|e| e.to_string())?;
    let res = env
        .call_static_method(
            cls,
            "fetchUrlBytes",
            "(Ljava/lang/String;Ljava/lang/String;)[B",
            &[JValue::Object(&j_url), JValue::Object(&j_ua)],
        )
        .and_then(|v| v.l())
        .map_err(|e| e.to_string())?;

    if res.is_null() {
        return Err(format!("HTTP fetch returned null for {url}"));
    }
    let arr = jni::objects::JByteArray::from(res);
    env.convert_byte_array(arr).map_err(|e| e.to_string())
}
