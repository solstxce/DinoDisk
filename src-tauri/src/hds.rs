use serde::Serialize;
use std::fs;

#[derive(Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct HdsDaySample {
    pub serial: String,
    pub model: String,
    pub day_ms: i64,
    pub max_temp: Option<f64>,
    pub avg_temp: Option<f64>,
    pub health: Option<u64>,
    pub power_on_seconds: Option<u64>,
}

fn delphi_day_to_ms(day: u64) -> i64 {
    // Delphi TDateTime day 25569 = 1970-01-01. Center the sample at noon UTC.
    const DELPHI_UNIX_EPOCH: u64 = 25569;
    if day < DELPHI_UNIX_EPOCH {
        return 0;
    }
    let unix_day = day - DELPHI_UNIX_EPOCH;
    (unix_day as i64) * 86_400_000 + 12 * 3_600_000
}

fn parse_section_header(line: &str) -> Option<(String, String)> {
    let rest = line.strip_prefix("[Sta_")?.strip_suffix(']')?;
    // Format: MODEL (SIZE MB)_SERIAL
    let mb = rest.rfind(" MB)_")?;
    let open = rest[..mb].rfind(" (")?;
    let model = rest[..open].to_string();
    let serial = rest[mb + " MB)_".len()..].to_string();
    Some((model, serial))
}

fn parse_day_line(key: &str, value: &str) -> Option<(u64, HdsDayRaw)> {
    let day: u64 = key.parse().ok()?;
    let mut parts = value.split(',');
    let max_temp = parts.next()?.parse().ok()?;
    let avg_temp = parts.next()?.parse().ok()?;
    let _samples: u64 = parts.next()?.parse().unwrap_or(0);
    let health = parts.next().and_then(|p| p.parse().ok());
    let _unknown = parts.next().and_then(|p| p.parse::<u64>().ok());
    let power_on = parts.next().and_then(|p| p.parse::<u64>().ok());
    Some((
        day,
        HdsDayRaw {
            max_temp,
            avg_temp,
            health,
            power_on,
        },
    ))
}

#[derive(Default)]
struct HdsDayRaw {
    max_temp: f64,
    avg_temp: f64,
    health: Option<u64>,
    power_on: Option<u64>,
}

pub fn parse_sta(path: &str) -> Result<Vec<HdsDaySample>, String> {
    let content = fs::read_to_string(path).map_err(|e| format!("cannot read {path}: {e}"))?;
    let mut out = Vec::new();
    let mut model = String::new();
    let mut serial = String::new();

    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') {
            if let Some((m, s)) = parse_section_header(line) {
                model = m;
                serial = s;
            } else {
                serial.clear();
            }
            continue;
        }
        if serial.is_empty() || serial == "?" {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        // Day lines have a purely numeric key; skip MaxTempEverC etc.
        if !key.bytes().all(|b| b.is_ascii_digit()) || key.is_empty() {
            continue;
        }
        if let Some((day, raw)) = parse_day_line(key, value) {
            if raw.avg_temp <= 0.0 || raw.avg_temp > 120.0 {
                continue;
            }
            let max_temp = if raw.max_temp > 0.0 && raw.max_temp <= 120.0 {
                Some(raw.max_temp)
            } else {
                None
            };
            out.push(HdsDaySample {
                serial: serial.clone(),
                model: model.clone(),
                day_ms: delphi_day_to_ms(day),
                max_temp,
                avg_temp: Some(raw.avg_temp),
                health: raw.health,
                power_on_seconds: raw.power_on,
            });
        }
    }
    out.sort_by_key(|s| s.day_ms);
    Ok(out)
}

pub fn default_sta_path() -> String {
    std::env::var("DINODISK_HDS_STA").unwrap_or_else(|_| {
        "C:\\Program Files (x86)\\Hard Disk Sentinel\\HDSentinel.sta".to_string()
    })
}
