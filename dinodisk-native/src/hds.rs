use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::smart::DiskInfo;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct TempSample {
    pub t: i64,
    pub temp: f64,
    #[serde(default)]
    pub max: Option<f64>,
}

pub type TempHistory = HashMap<String, Vec<TempSample>>;

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn history_file() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("DinoDisk")
        .join("history.json")
}

pub fn load_history() -> TempHistory {
    let path = history_file();
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_history(history: &TempHistory) {
    let path = history_file();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string(history) {
        let _ = fs::write(path, json);
    }
}

pub fn record_temps(history: &mut TempHistory, disks: &[DiskInfo]) {
    let now = now_ms();
    let cutoff = now - 400 * 86_400_000;
    let mut dirty = false;
    for d in disks {
        let Some(temp) = d.temperature else {
            continue;
        };
        let key = d.history_key();
        let entry = history.entry(key).or_default();
        let should_push = match entry.last() {
            None => true,
            Some(last) => (last.temp - temp).abs() > 0.4 || (now - last.t) > 60_000,
        };
        if should_push {
            entry.push(TempSample { t: now, temp, max: None });
            entry.retain(|s| s.t >= cutoff);
            if entry.len() > 20_000 {
                let drain = entry.len() - 20_000;
                entry.drain(0..drain);
            }
            dirty = true;
        }
    }
    if dirty {
        save_history(history);
    }
}

pub fn default_hds_sta_path() -> String {
    std::env::var("DINODISK_HDS_STA").unwrap_or_else(|_| {
        "C:\\Program Files (x86)\\Hard Disk Sentinel\\HDSentinel.sta".to_string()
    })
}

pub fn has_hds_database() -> bool {
    std::path::Path::new(&default_hds_sta_path()).is_file()
}

fn delphi_day_to_ms(day: u64) -> i64 {
    const DELPHI_UNIX_EPOCH: u64 = 25569;
    if day < DELPHI_UNIX_EPOCH {
        return 0;
    }
    ((day - DELPHI_UNIX_EPOCH) as i64) * 86_400_000 + 12 * 3_600_000
}

fn parse_section_header(line: &str) -> Option<String> {
    let rest = line.strip_prefix("[Sta_")?.strip_suffix(']')?;
    let mb = rest.rfind(" MB)_")?;
    Some(rest[mb + " MB)_".len()..].to_string())
}

pub fn import_hds_into(history: &mut TempHistory) -> Result<usize, String> {
    let path = default_hds_sta_path();
    let content = fs::read_to_string(&path).map_err(|e| format!("Cannot read {path}: {e}"))?;
    let mut serial = String::new();
    let mut imported = 0usize;

    for raw in content.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') {
            serial = parse_section_header(line).unwrap_or_default();
            continue;
        }
        if serial.is_empty() || serial == "?" {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        if key.is_empty() || !key.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let Ok(day) = key.parse::<u64>() else {
            continue;
        };
        let mut parts = value.split(',');
        let Some(max_t) = parts.next().and_then(|p| p.parse::<f64>().ok()) else {
            continue;
        };
        let Some(avg_t) = parts.next().and_then(|p| p.parse::<f64>().ok()) else {
            continue;
        };
        let t = delphi_day_to_ms(day);
        let list = history.entry(serial.clone()).or_default();
        if let Some(existing) = list.iter_mut().find(|x| (x.t - t).abs() < 43_200_000) {
            if existing.max.is_none() {
                existing.max = Some(max_t);
            }
        } else {
            list.push(TempSample {
                t,
                temp: avg_t,
                max: Some(max_t),
            });
            imported += 1;
        }
    }

    for list in history.values_mut() {
        list.sort_by_key(|s| s.t);
    }
    save_history(history);
    Ok(imported)
}
