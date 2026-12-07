#[cfg(target_os = "android")]
mod android_platform;
#[cfg(target_os = "android")]
pub mod android_storage;
#[cfg(not(target_os = "android"))]
mod fonts;
mod smart;
mod space;
mod themes;
#[cfg(not(target_os = "android"))]
mod tray;
mod tweakcn_presets;

#[cfg(not(target_os = "android"))]
use chrono::{DateTime, Local};
#[cfg(not(target_os = "android"))]
use slint::{CloseRequestResponse, TimerMode};
use slint::{ComponentHandle, ModelRc, SharedString, Timer, VecModel};
#[cfg(not(target_os = "android"))]
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
#[cfg(not(target_os = "android"))]
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

slint::include_modules!();

#[derive(Clone)]
struct StagedEntry {
    name: String,
    path: String,
    size: u64,
    is_dir: bool,
}

#[derive(Clone)]
struct WedgeMeta {
    r0: f64,
    r1: f64,
    start_deg: f64,
    end_deg: f64,
    name: String,
    path: String,
    size_label: String,
    pct_label: String,
    is_dir: bool,
}

struct AppState {
    disks: Vec<smart::DiskInfo>,
    history: HashMap<String, Vec<smart::TempSample>>,
    cur_chart_samples: Vec<smart::TempSample>,
    selected: usize,
    timeframe: i32,
    settings: themes::UserSettings,
    theme_idx: usize,
    cur_space_mount: Option<String>,
    cur_space_path: Option<String>,
    space_trees: HashMap<String, space::SpaceNode>,
    sunburst_meta: Vec<WedgeMeta>,
    sunburst_default_title: String,
    sunburst_default_size: String,
    staged: Vec<StagedEntry>,
    pending_delete: Vec<StagedEntry>,
    pending_from_staged: bool,
    tray_dirty: bool,
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn fmt_bytes(b: u64) -> String {
    const TB: f64 = 1_000_000_000_000.0;
    const GB: f64 = 1_000_000_000.0;
    const MB: f64 = 1_000_000.0;
    const KB: f64 = 1_000.0;
    let bf = b as f64;
    if bf >= TB {
        format!("{:.2} TB", bf / TB)
    } else if bf >= GB {
        format!("{:.1} GB", bf / GB)
    } else if bf >= MB {
        format!("{:.1} MB", bf / MB)
    } else if bf >= KB {
        format!("{:.0} KB", bf / KB)
    } else {
        format!("{b} B")
    }
}

fn fmt_capacity(bytes: Option<u64>) -> String {
    match bytes {
        Some(b) if b > 0 => {
            let gb = b as f64 / 1_073_741_824.0;
            if gb >= 1024.0 {
                format!("{:.2} TiB", gb / 1024.0)
            } else {
                format!("{:.0} GB", gb)
            }
        }
        _ => "—".into(),
    }
}

fn fmt_hours(hours: Option<u64>) -> String {
    match hours {
        Some(h) if h >= 24 => format!("{}d {}h", h / 24, h % 24),
        Some(h) => format!("{h}h"),
        None => "—".into(),
    }
}

fn temp_level(t: Option<f64>) -> i32 {
    match t {
        Some(v) if v >= 55.0 => 3,
        Some(v) if v >= 45.0 => 2,
        Some(v) if v > 0.0 => 1,
        _ => 0,
    }
}

fn attr_raw(d: &smart::DiskInfo, id: u32) -> String {
    d.attributes
        .iter()
        .find(|a| a.id == id)
        .and_then(|a| a.raw_value)
        .map(|v| v.to_string())
        .unwrap_or_else(|| "0".into())
}

fn build_spark_paths(samples: &[smart::TempSample], fallback: Option<f64>) -> (String, String) {
    let mut vals: Vec<f64> = samples
        .iter()
        .rev()
        .take(48)
        .rev()
        .map(|s| s.temp)
        .filter(|&v| v > 0.0 && v <= 120.0)
        .collect();
    if vals.is_empty() {
        if let Some(t) = fallback.filter(|&v| v > 0.0) {
            vals = vec![t, t];
        } else {
            return (String::new(), String::new());
        }
    } else if vals.len() == 1 {
        vals.push(vals[0]);
    }

    let min_v = vals.iter().copied().fold(f64::INFINITY, f64::min) - 3.0;
    let max_v = vals.iter().copied().fold(f64::NEG_INFINITY, f64::max) + 3.0;
    let span = (max_v - min_v).max(4.0);
    let w = 200.0;
    let h = 28.0;
    let n = (vals.len() - 1) as f64;

    let mut line = String::new();
    for (i, &v) in vals.iter().enumerate() {
        let x = (i as f64 / n) * w;
        let y = h - 3.0 - ((v - min_v) / span) * (h - 6.0);
        if i == 0 {
            line.push_str(&format!("M {:.1} {:.1}", x, y));
        } else {
            line.push_str(&format!(" L {:.1} {:.1}", x, y));
        }
    }
    let area = format!("{line} L {w:.1} {h:.1} L 0.0 {h:.1} Z");
    (line, area)
}

fn build_arc_path(cx: f64, cy: f64, r: f64, start_deg: f64, end_deg: f64) -> String {
    let sweep = (end_deg - start_deg).clamp(0.5, 359.5);
    let s_rad = start_deg.to_radians();
    let e_rad = (start_deg + sweep).to_radians();
    let x1 = cx + r * s_rad.cos();
    let y1 = cy + r * s_rad.sin();
    let x2 = cx + r * e_rad.cos();
    let y2 = cy + r * e_rad.sin();
    let large_arc = if sweep > 180.0 { 1 } else { 0 };
    format!("M {x1:.3} {y1:.3} A {r:.3} {r:.3} 0 {large_arc} 1 {x2:.3} {y2:.3}")
}

fn to_drive_item(d: &smart::DiskInfo, samples: &[smart::TempSample]) -> DriveItem {
    let (spark_line, spark_area) = build_spark_paths(samples, d.temperature);
    let media_label = if d.nvme.is_some() {
        "NVMe SSD"
    } else if d.is_ssd {
        "SSD"
    } else {
        "HDD"
    };
    let status_label = match d.status.as_str() {
        "good" => "Healthy",
        "warning" => "Warning",
        "critical" => "Critical",
        _ => "Unknown",
    };
    let sub_badge = if let Some(nvme) = &d.nvme {
        nvme.percentage_used
            .map(|p| format!("{p:.0}% wear"))
            .unwrap_or_default()
    } else {
        let realloc: u64 = attr_raw(d, 5).parse().unwrap_or(0);
        if realloc > 0 {
            format!("{realloc} sectors")
        } else {
            String::new()
        }
    };

    let (nvme_wear, nvme_spare, nvme_written, nvme_read, nvme_media_errors, nvme_critical) =
        if let Some(n) = &d.nvme {
            (
                n.percentage_used.map(|v| format!("{v:.0}%")).unwrap_or_else(|| "—".into()),
                n.available_spare.map(|v| format!("{v:.0}%")).unwrap_or_else(|| "—".into()),
                n.data_units_written
                    .map(|u| fmt_bytes(u.saturating_mul(512_000)))
                    .unwrap_or_else(|| "—".into()),
                n.data_units_read
                    .map(|u| fmt_bytes(u.saturating_mul(512_000)))
                    .unwrap_or_else(|| "—".into()),
                n.media_errors.unwrap_or(0).to_string(),
                n.critical_warning.to_string(),
            )
        } else {
            ("—".into(), "—".into(), "—".into(), "—".into(), "0".into(), "0".into())
        };

    DriveItem {
        id: smart::drive_key(d).into(),
        model: if d.model.is_empty() { d.device.clone() } else { d.model.clone() }.into(),
        family: d.family.clone().into(),
        device: d.device.clone().into(),
        serial: if d.serial.is_empty() { "—".into() } else { d.serial.clone() }.into(),
        firmware: if d.firmware.is_empty() { "—".into() } else { d.firmware.clone() }.into(),
        protocol: if d.protocol.is_empty() {
            if d.nvme.is_some() { "NVMe" } else { "ATA" }.into()
        } else {
            d.protocol.clone()
        }
        .into(),
        media_label: media_label.into(),
        capacity_label: fmt_capacity(d.capacity_bytes).into(),
        temp_label: d.temperature.map(|t| format!("{t:.0}°C")).unwrap_or_else(|| "—".into()).into(),
        temp_level: temp_level(d.temperature),
        status: d.status.clone().into(),
        status_label: status_label.into(),
        sub_badge: sub_badge.into(),
        power_on_label: fmt_hours(d.power_on_hours).into(),
        power_cycles_label: d
            .power_cycles
            .map(|c| format!("{c} power cycles"))
            .unwrap_or_else(|| "—".into())
            .into(),
        smart_label: match d.smart_passed {
            Some(true) => "PASSED",
            Some(false) => "FAILED",
            None => "UNKNOWN",
        }
        .into(),
        attr_count: d.attributes.len() as i32,
        has_nvme: d.nvme.is_some(),
        spark_line: spark_line.into(),
        spark_area: spark_area.into(),
        reallocated: attr_raw(d, 5).into(),
        pending: attr_raw(d, 197).into(),
        uncorrectable: attr_raw(d, 198).into(),
        crc_errors: attr_raw(d, 199).into(),
        nvme_wear: nvme_wear.into(),
        nvme_spare: nvme_spare.into(),
        nvme_written: nvme_written.into(),
        nvme_read: nvme_read.into(),
        nvme_media_errors: nvme_media_errors.into(),
        nvme_critical: nvme_critical.into(),
    }
}

fn sync_theme_list(ui: &AppWindow, active_idx: usize, query: &str) {
    let q = query.trim().to_ascii_lowercase();
    let opts: Vec<ThemeOption> = themes::TWEAKCN_THEMES
        .iter()
        .enumerate()
        .filter(|(_, td)| q.is_empty() || td.name.to_ascii_lowercase().contains(&q) || td.id.to_ascii_lowercase().contains(&q))
        .map(|(i, td)| ThemeOption {
            index: i as i32,
            name: td.name.into(),
            sw0: themes::rgb(td.swatches[0]),
            sw1: themes::rgb(td.swatches[1]),
            sw2: themes::rgb(td.swatches[2]),
            active: i == active_idx,
        })
        .collect();
    ui.set_theme_options(ModelRc::new(VecModel::from(opts)));
}

fn apply_theme(ui: &AppWindow, theme_idx: usize, is_dark: bool) {
    let idx = theme_idx % themes::TWEAKCN_THEMES.len();
    let def = &themes::TWEAKCN_THEMES[idx];
    let p = if is_dark { &def.dark } else { &def.light };
    let t = ui.global::<Theme>();
    t.set_is_dark(is_dark);
    t.set_theme_name(def.name.into());
    t.set_bg(themes::rgb(p.bg));
    t.set_topbar(themes::rgb(p.topbar));
    t.set_sidebar(themes::rgb(p.sidebar));
    t.set_card(themes::rgb(p.card));
    t.set_card_hover(themes::rgb(p.card_hover));
    t.set_card_selected(themes::rgb(p.card_selected));
    t.set_surface_recessed(themes::rgb(p.recessed));
    t.set_border(themes::rgb(p.border));
    t.set_border_strong(themes::rgb(p.border_strong));
    t.set_text(themes::rgb(p.text));
    t.set_text_muted(themes::rgb(p.text_muted));
    t.set_text_dim(themes::rgb(p.text_dim));
    t.set_primary(themes::rgb(p.primary));
    t.set_primary_fg(themes::rgb(p.primary_fg));
    t.set_accent(themes::rgb(p.accent));
    t.set_good(themes::rgb(p.good));
    t.set_good_soft(themes::rgba(p.good, if is_dark { 36 } else { 28 }));
    t.set_warn(themes::rgb(p.warn));
    t.set_warn_soft(themes::rgba(p.warn, if is_dark { 36 } else { 28 }));
    t.set_crit(themes::rgb(p.crit));
    t.set_crit_soft(themes::rgba(p.crit, if is_dark { 36 } else { 28 }));
    t.set_radius_card(p.radius_card);
    t.set_radius_sm(p.radius_sm);
    t.set_border_w(p.border_w);
    t.set_shadow_x(p.shadow_x);
    t.set_shadow_y(p.shadow_y);
    t.set_shadow_blur(p.shadow_blur);
    t.set_shadow_color(slint::Color::from_argb_u8(
        p.shadow_rgba.3,
        p.shadow_rgba.0,
        p.shadow_rgba.1,
        p.shadow_rgba.2,
    ));

    // On-demand font loading with instant Montserrat fallback + disk caching (desktop only;
    // Android uses pre-rasterized embedded Montserrat to eliminate fontique/parley bloat)
    #[cfg(target_os = "android")]
    {
        t.set_font_family("Montserrat".into());
    }
    #[cfg(not(target_os = "android"))]
    {
        let want_font = def.font_sans;
        if want_font == "Montserrat" || fonts::is_loaded(want_font) {
            t.set_font_family(want_font.into());
        } else {
            let cached = fonts::load_cached_blobs(want_font);
            if !cached.is_empty() && fonts::register_blobs_on_ui_thread(want_font, cached) {
                t.set_font_family(want_font.into());
            } else {
                // Instant fallback to embedded Montserrat while fetching in background
                t.set_font_family("Montserrat".into());
                let ui_weak = ui.as_weak();
                let fam = want_font.to_string();
                let theme_name = def.name.to_string();
                std::thread::spawn(move || {
                    if let Ok(blobs) = fonts::download_and_cache(&fam) {
                        let _ = slint::invoke_from_event_loop(move || {
                            if let Some(ui) = ui_weak.upgrade() {
                                if fonts::register_blobs_on_ui_thread(&fam, blobs) {
                                    let t = ui.global::<Theme>();
                                    if t.get_theme_name().as_str() == theme_name {
                                        t.set_font_family(fam.into());
                                    }
                                }
                            }
                        });
                    }
                });
            }
        }
    }

    let query = ui.get_theme_search();
    sync_theme_list(ui, idx, query.as_str());
}

fn sync_volumes_for_selected(ui: &AppWindow, disk: Option<&smart::DiskInfo>) {
    let vols: Vec<VolumeItem> = space::list_volumes_for_disk(
        disk.map(|d| d.device.as_str()),
        disk.map(|d| d.protocol.as_str()),
    )
    .into_iter()
    .map(|v| VolumeItem {
        name: v.name.into(),
        mount: v.mount.into(),
        fs: v.fs.into(),
        used_label: fmt_bytes(v.used_bytes).into(),
        total_label: fmt_bytes(v.total_bytes).into(),
        percent: if v.total_bytes > 0 {
            (v.used_bytes as f32 / v.total_bytes as f32).clamp(0.0, 1.0)
        } else {
            0.0
        },
    })
    .collect();
    ui.set_volumes(ModelRc::new(VecModel::from(vols)));
}

fn sync_ui(ui: &AppWindow, st: &mut AppState) {
    let items: Vec<DriveItem> = st
        .disks
        .iter()
        .map(|d| {
            let key = smart::drive_key(d);
            let hist = st.history.get(&key).map(|v| v.as_slice()).unwrap_or(&[]);
            to_drive_item(d, hist)
        })
        .collect();

    let healthy = st.disks.iter().filter(|d| d.status == "good").count() as i32;
    let warn = st
        .disks
        .iter()
        .filter(|d| d.status == "warning" || d.status == "critical")
        .count() as i32;

    ui.set_healthy_count(healthy);
    ui.set_warn_count(warn);
    ui.set_drives(ModelRc::new(VecModel::from(items.clone())));

    if items.is_empty() {
        return;
    }
    let idx = st.selected.min(items.len() - 1);
    ui.set_selected_drive(idx as i32);
    ui.set_cur_drive(items[idx].clone());

    let disk = &st.disks[idx];

    // Attributes model
    let attrs: Vec<AttrRow> = disk
        .attributes
        .iter()
        .map(|a| {
            let raw = a.raw_value.unwrap_or(0);
            let sev = if !a.when_failed.is_empty() {
                2
            } else if matches!(a.id, 5 | 197 | 198 | 187 | 188 | 196) && raw > 0 {
                1
            } else {
                0
            };
            AttrRow {
                id: a.id.to_string().into(),
                name: a.name.clone().into(),
                value: a.value.map(|v| v.to_string()).unwrap_or_else(|| "—".into()).into(),
                worst: a.worst.map(|v| v.to_string()).unwrap_or_else(|| "—".into()).into(),
                thresh: a.thresh.map(|v| v.to_string()).unwrap_or_else(|| "—".into()).into(),
                raw: if !a.raw_string.is_empty() {
                    a.raw_string.clone()
                } else {
                    raw.to_string()
                }
                .into(),
                severity: sev,
            }
        })
        .collect();
    ui.set_attributes(ModelRc::new(VecModel::from(attrs)));

    // Self-tests model
    let st_rows: Vec<SelfTestRow> = disk
        .self_tests
        .iter()
        .map(|t| SelfTestRow {
            test_type: t.test_type.clone().into(),
            status: t.status.clone().into(),
            hours: t.lifetime_hours.clone().into(),
        })
        .collect();
    ui.set_self_tests(ModelRc::new(VecModel::from(st_rows)));

    // Keep Space tab partitions scoped to the selected disk
    sync_volumes_for_selected(ui, Some(disk));

    // Radial Thermal Gauge (135° to 405° = 270° sweep)
    ui.set_gauge_bg_arc(build_arc_path(80.0, 80.0, 62.0, 135.0, 405.0).into());
    if let Some(t) = disk.temperature.filter(|&v| v > 0.0) {
        let frac = ((t - 15.0) / 60.0).clamp(0.03, 1.0);
        let end_deg = 135.0 + 270.0 * frac;
        ui.set_gauge_fg_arc(build_arc_path(80.0, 80.0, 62.0, 135.0, end_deg).into());
        ui.set_gauge_temp(format!("{t:.0}°C").into());
        let lvl = temp_level(Some(t));
        ui.set_gauge_level(lvl);
        ui.set_gauge_label(
            match lvl {
                3 => "Hot",
                2 => "Warm",
                _ => "Optimal",
            }
            .into(),
        );
    } else {
        ui.set_gauge_fg_arc("".into());
        ui.set_gauge_temp("—".into());
        ui.set_gauge_level(0);
        ui.set_gauge_label("No sensor".into());
    }

    // Temperature Trend Chart
    let key = smart::drive_key(disk);
    let now = now_ms();
    let cutoff = match st.timeframe {
        0 => now - 86_400_000,
        1 => now - 7 * 86_400_000,
        2 => now - 30 * 86_400_000,
        _ => 0,
    };
    let mut samples: Vec<smart::TempSample> = st
        .history
        .get(&key)
        .map(|v| {
            v.iter()
                .filter(|s| s.ts_ms >= cutoff && s.temp > 0.0 && s.temp <= 120.0)
                .cloned()
                .collect()
        })
        .unwrap_or_default();

    if samples.is_empty() {
        if let Some(t) = disk.temperature.filter(|&v| v > 0.0) {
            samples.push(smart::TempSample { ts_ms: now - 60_000, temp: t, max_temp: None });
            samples.push(smart::TempSample { ts_ms: now, temp: t, max_temp: None });
        }
    } else if samples.len() == 1 {
        let mut dup = samples[0].clone();
        dup.ts_ms += 1000;
        samples.push(dup);
    }

    // Downsample to max 160 points for silky-smooth rendering
    if samples.len() > 160 {
        let step = samples.len() as f64 / 160.0;
        let mut ds = Vec::with_capacity(160);
        for i in 0..160 {
            let idx = ((i as f64) * step).floor() as usize;
            ds.push(samples[idx.min(samples.len() - 1)].clone());
        }
        samples = ds;
    }

    ui.set_chart_samples(format!("{} samples", samples.len()).into());
    if samples.is_empty() {
        ui.set_chart_line("".into());
        ui.set_chart_area("".into());
        ui.set_chart_max_line("".into());
        ui.set_chart_min("—".into());
        ui.set_chart_avg("—".into());
        ui.set_chart_max("—".into());
        return;
    }

    let min_t = samples.iter().map(|s| s.temp).fold(f64::INFINITY, f64::min);
    let max_t = samples
        .iter()
        .map(|s| s.max_temp.unwrap_or(s.temp).max(s.temp))
        .fold(f64::NEG_INFINITY, f64::max);
    let avg_t = samples.iter().map(|s| s.temp).sum::<f64>() / samples.len() as f64;

    ui.set_chart_min(format!("{min_t:.1}°C").into());
    ui.set_chart_avg(format!("{avg_t:.1}°C").into());
    ui.set_chart_max(format!("{max_t:.1}°C").into());

    let y_lo = (min_t - 4.0).floor().max(0.0);
    let y_hi = (max_t + 4.0).ceil().max(y_lo + 10.0);
    let y_mid = (y_lo + y_hi) / 2.0;
    ui.set_chart_y_top(format!("{y_hi:.0}°").into());
    ui.set_chart_y_mid(format!("{y_mid:.0}°").into());
    ui.set_chart_y_bot(format!("{y_lo:.0}°").into());

    let w = 500.0;
    let h = 160.0;
    let n = (samples.len() - 1).max(1) as f64;
    let span = (y_hi - y_lo).max(1.0);

    let mut line = String::new();
    let mut max_line = String::new();
    let mut has_max = false;
    for (i, s) in samples.iter().enumerate() {
        let x = (i as f64 / n) * w;
        let y = h - 6.0 - ((s.temp - y_lo) / span) * (h - 12.0);
        if i == 0 {
            line.push_str(&format!("M {:.1} {:.1}", x, y));
        } else {
            line.push_str(&format!(" L {:.1} {:.1}", x, y));
        }
        if let Some(mt) = s.max_temp {
            let my = h - 6.0 - ((mt - y_lo) / span) * (h - 12.0);
            if !has_max {
                max_line.push_str(&format!("M {:.1} {:.1}", x, my));
                has_max = true;
            } else {
                max_line.push_str(&format!(" L {:.1} {:.1}", x, my));
            }
        }
    }
    let area = format!("{line} L {w:.1} {h:.1} L 0.0 {h:.1} Z");
    ui.set_chart_line(line.into());
    ui.set_chart_area(area.into());
    ui.set_chart_max_line(if has_max { max_line } else { String::new() }.into());
    st.cur_chart_samples = samples;
}

fn spawn_disk_scan(ui_weak: slint::Weak<AppWindow>, state: Arc<Mutex<AppState>>) {
    std::thread::spawn(move || {
        let res = smart::scan_disks();
        let ts = now_ms();
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(ui) = ui_weak.upgrade() {
                ui.set_loading(false);
                match res {
                    Ok(disks) => {
                        let mut st = state.lock().unwrap();
                        for d in &disks {
                            if let Some(t) = d.temperature.filter(|&v| v > 0.0 && v <= 120.0) {
                                let key = smart::drive_key(d);
                                let entry = st.history.entry(key).or_default();
                                let should_push = entry
                                    .last()
                                    .map(|last| ts - last.ts_ms >= 15_000 || (last.temp - t).abs() >= 0.5)
                                    .unwrap_or(true);
                                if should_push {
                                    entry.push(smart::TempSample { ts_ms: ts, temp: t, max_temp: None });
                                }
                            }
                        }
                        smart::save_cached_disks(&disks);
                        smart::save_history(&st.history);
                        st.disks = disks;
                        st.tray_dirty = true;
                        sync_ui(&ui, &mut st);
                    }
                    Err(e) => {
                        ui.set_toast_text(format!("SMART scan note: {e}").into());
                    }
                }
            }
            purge_android_heap();
        });
    });
}

const SLICE_COLORS: &[(u8, u8, u8)] = &[
    (16, 185, 129),  // emerald
    (56, 189, 248),  // sky
    (168, 85, 247),  // purple
    (245, 158, 11),  // amber
    (244, 63, 94),   // rose
    (99, 102, 241),  // indigo
    (113, 113, 122), // zinc (other)
];

fn build_annular_wedge(cx: f64, cy: f64, r0: f64, r1: f64, start_deg: f64, end_deg: f64) -> String {
    let sweep = (end_deg - start_deg).clamp(0.5, 359.5);
    let s_rad = start_deg.to_radians();
    let e_rad = (start_deg + sweep).to_radians();
    let x1_out = cx + r1 * s_rad.cos();
    let y1_out = cy + r1 * s_rad.sin();
    let x2_out = cx + r1 * e_rad.cos();
    let y2_out = cy + r1 * e_rad.sin();
    let x2_in = cx + r0 * e_rad.cos();
    let y2_in = cy + r0 * e_rad.sin();
    let x1_in = cx + r0 * s_rad.cos();
    let y1_in = cy + r0 * s_rad.sin();
    let large_arc = if sweep > 180.0 { 1 } else { 0 };
    format!(
        "M {x1_out:.3} {y1_out:.3} A {r1:.3} {r1:.3} 0 {large_arc} 1 {x2_out:.3} {y2_out:.3} L {x2_in:.3} {y2_in:.3} A {r0:.3} {r0:.3} 0 {large_arc} 0 {x1_in:.3} {y1_in:.3} Z"
    )
}

fn lighten(c: (u8, u8, u8), amt: f32) -> (u8, u8, u8) {
    (
        (c.0 as f32 + (255.0 - c.0 as f32) * amt).min(255.0) as u8,
        (c.1 as f32 + (255.0 - c.1 as f32) * amt).min(255.0) as u8,
        (c.2 as f32 + (255.0 - c.2 as f32) * amt).min(255.0) as u8,
    )
}

fn build_sunburst(node: &space::SpaceNode) -> (Vec<SunburstWedge>, Vec<WedgeMeta>) {
    let mut wedges = Vec::new();
    let mut metas = Vec::new();
    let total = node.size.max(1) as f64;
    let cx = 140.0;
    let cy = 140.0;
    let gap = 1.4;

    let mut angle = -90.0;
    let mut accounted: u64 = 0;

    for (idx, child) in node.children.iter().take(10).enumerate() {
        if child.size == 0 {
            continue;
        }
        let frac = child.size as f64 / total;
        let sweep = frac * 360.0;
        if sweep < 2.2 {
            continue;
        }
        accounted += child.size;
        let a0 = angle + gap * 0.5;
        let a1 = (angle + sweep - gap * 0.5).max(a0 + 0.8);
        let base_rgb = SLICE_COLORS[idx % 6];

        wedges.push(SunburstWedge {
            path_cmd: build_annular_wedge(cx, cy, 56.0, 94.0, a0, a1).into(),
            color: themes::rgb(base_rgb),
        });
        metas.push(WedgeMeta {
            r0: 56.0,
            r1: 94.0,
            start_deg: a0,
            end_deg: a1,
            name: child.name.clone(),
            path: child.path.clone(),
            size_label: fmt_bytes(child.size),
            pct_label: format!("{:.1}%", frac * 100.0),
            is_dir: child.is_dir,
        });

        // Ring 2: top 4 subfolders inside this wedge
        if child.is_dir && !child.children.is_empty() && sweep >= 10.0 {
            let mut sub_angle = a0;
            let parent_sz = child.size.max(1) as f64;
            let span = a1 - a0;
            for (si, sub) in child.children.iter().take(4).enumerate() {
                if sub.size == 0 {
                    continue;
                }
                let s_frac = sub.size as f64 / parent_sz;
                let s_sweep = span * s_frac;
                if s_sweep < 2.0 {
                    continue;
                }
                let sa0 = sub_angle + 0.5;
                let sa1 = (sub_angle + s_sweep - 0.5).max(sa0 + 0.6);
                let sub_rgb = lighten(base_rgb, 0.16 + (si as f32) * 0.08);
                wedges.push(SunburstWedge {
                    path_cmd: build_annular_wedge(cx, cy, 98.0, 128.0, sa0, sa1).into(),
                    color: themes::rgb(sub_rgb),
                });
                metas.push(WedgeMeta {
                    r0: 98.0,
                    r1: 128.0,
                    start_deg: sa0,
                    end_deg: sa1,
                    name: sub.name.clone(),
                    path: sub.path.clone(),
                    size_label: fmt_bytes(sub.size),
                    pct_label: format!("{:.1}%", (sub.size as f64 / total) * 100.0),
                    is_dir: sub.is_dir,
                });
                sub_angle += s_sweep;
            }
        }
        angle += sweep;
    }

    if node.size > accounted && angle < 267.0 {
        let rem = node.size - accounted;
        let a0 = angle + gap * 0.5;
        let a1 = (270.0 - gap * 0.5).max(a0 + 0.8);
        wedges.push(SunburstWedge {
            path_cmd: build_annular_wedge(cx, cy, 56.0, 94.0, a0, a1).into(),
            color: themes::rgb(SLICE_COLORS[6]),
        });
        metas.push(WedgeMeta {
            r0: 56.0,
            r1: 94.0,
            start_deg: a0,
            end_deg: a1,
            name: "Other".into(),
            path: String::new(),
            size_label: fmt_bytes(rem),
            pct_label: format!("{:.1}%", (rem as f64 / total) * 100.0),
            is_dir: false,
        });
    }

    (wedges, metas)
}

fn trigger_sunburst_anim(ui: &AppWindow) {
    ui.set_sunburst_reveal(0.0);
    let ui_w = ui.as_weak();
    Timer::single_shot(Duration::from_millis(16), move || {
        if let Some(ui) = ui_w.upgrade() {
            ui.set_sunburst_reveal(1.0);
        }
    });
}

fn render_space_node(ui: &AppWindow, st: &mut AppState, node: &space::SpaceNode, note: Option<&str>) {
    ui.set_space_path(node.path.clone().into());
    let total = node.size;
    let total_f = total.max(1) as f32;
    let max_sz = node.children.first().map(|c| c.size).unwrap_or(1).max(1) as f32;

    let (wedges, metas) = build_sunburst(node);
    st.sunburst_meta = metas;
    st.sunburst_default_title = node.name.clone();
    st.sunburst_default_size = fmt_bytes(total);
    ui.set_sunburst_wedges(ModelRc::new(VecModel::from(wedges)));
    ui.set_sunburst_center_title(node.name.clone().into());
    ui.set_sunburst_center_size(fmt_bytes(total).into());
    ui.set_sunburst_center_pct("".into());

    let mut slices: Vec<SpaceSlice> = Vec::new();
    let mut used_sum: u64 = 0;
    for (idx, item) in node.children.iter().take(6).enumerate() {
        if item.size == 0 {
            continue;
        }
        let share = (item.size as f32 / total_f).max(0.01);
        used_sum += item.size;
        slices.push(SpaceSlice {
            name: item.name.clone().into(),
            size_label: fmt_bytes(item.size).into(),
            pct_label: format!("{:.1}%", (item.size as f64 / total_f as f64) * 100.0).into(),
            share,
            color: themes::rgb(SLICE_COLORS[idx % 6]),
        });
    }
    if total > used_sum && !slices.is_empty() {
        let rem = total - used_sum;
        slices.push(SpaceSlice {
            name: "Other".into(),
            size_label: fmt_bytes(rem).into(),
            pct_label: format!("{:.1}%", (rem as f64 / total_f as f64) * 100.0).into(),
            share: (rem as f32 / total_f).max(0.01),
            color: themes::rgb(SLICE_COLORS[6]),
        });
    }
    ui.set_space_slices(ModelRc::new(VecModel::from(slices)));

    let entries: Vec<SpaceEntry> = node
        .children
        .iter()
        .take(150)
        .enumerate()
        .map(|(idx, i)| SpaceEntry {
            name: i.name.clone().into(),
            path: i.path.clone().into(),
            size_label: fmt_bytes(i.size).into(),
            share_pct: (i.size as f32 / max_sz).clamp(0.01, 1.0),
            is_dir: i.is_dir,
            file_count: format!("{} items", i.file_count).into(),
            bar_color: themes::rgb(SLICE_COLORS[idx.min(6)]),
        })
        .collect();

    let summary = match note {
        Some(n) => format!("{} total · {} items · {}", fmt_bytes(total), node.children.len(), n),
        None => format!("{} total · {} items · cached", fmt_bytes(total), node.children.len()),
    };
    ui.set_space_summary(summary.into());
    ui.set_space_entries(ModelRc::new(VecModel::from(entries)));
}

fn spawn_space_scan(ui_weak: slint::Weak<AppWindow>, state: Arc<Mutex<AppState>>, mount: String) {
    // If this volume is already scanned in memory, open instantly without rescanning
    {
        let mut st = state.lock().unwrap();
        if let Some(root) = st.space_trees.get(&mount).cloned() {
            st.cur_space_mount = Some(mount.clone());
            st.cur_space_path = Some(root.path.clone());
            if let Some(ui) = ui_weak.upgrade() {
                ui.set_space_scanning(false);
                render_space_node(&ui, &mut st, &root, None);
            }
            return;
        }
        st.cur_space_mount = Some(mount.clone());
        st.cur_space_path = Some(mount.clone());
        st.sunburst_meta.clear();
    }

    if let Some(ui) = ui_weak.upgrade() {
        ui.set_space_scanning(true);
        ui.set_space_path(mount.clone().into());
        ui.set_space_summary("Scanning…".into());
        ui.set_space_entries(ModelRc::new(VecModel::from(Vec::<SpaceEntry>::new())));
        ui.set_sunburst_wedges(ModelRc::new(VecModel::from(Vec::<SunburstWedge>::new())));
        ui.set_sunburst_center_title("Scanning…".into());
        ui.set_sunburst_center_size("0 B".into());
        ui.set_sunburst_center_pct("".into());
    }
    let dir = PathBuf::from(&mount);
    let mount_prog = mount.clone();
    let ui_prog = ui_weak.clone();
    let st_prog = Arc::clone(&state);
    std::thread::spawn(move || {
        let t0 = std::time::Instant::now();
        #[allow(unused_mut)]
        let (mut root, canceled) = space::scan_tree(&dir, move |files, bytes, mut partial| {
            let ui_w = ui_prog.clone();
            let st_w = Arc::clone(&st_prog);
            let m_name = mount_prog.clone();
            partial.sort_by(|a, b| b.size.cmp(&a.size));
            let partial_sum: u64 = partial.iter().map(|c| c.size).sum();
            let partial_node = space::SpaceNode {
                name: m_name.clone(),
                path: m_name,
                size: partial_sum.max(bytes),
                is_dir: true,
                file_count: files,
                children: partial,
            };
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(ui) = ui_w.upgrade() {
                    let mut st = st_w.lock().unwrap();
                    if !partial_node.children.is_empty() {
                        render_space_node(&ui, &mut st, &partial_node, None);
                    }
                    ui.set_space_summary(
                        format!("Scanning… {} files · {}", files, fmt_bytes(bytes)).into(),
                    );
                    ui.set_sunburst_center_size(fmt_bytes(bytes).into());
                    ui.set_sunburst_center_title(format!("{files} files").into());
                }
            });
        });

        // On Android, /storage/emulated/0 only exposes user files; installed apps & system data
        // live in SELinux-protected /data/app and /data/data. Account for that gap in the Sunburst
        // so the pie chart matches the full used capacity of Internal Storage.
        #[cfg(target_os = "android")]
        if !canceled && mount == "/storage/emulated/0" {
            if let Some(vol) = space::list_volumes().into_iter().find(|v| v.mount == mount) {
                if vol.used_bytes > root.size.saturating_add(50_000_000) {
                    let protected_bytes = vol.used_bytes - root.size;
                    root.children.push(space::SpaceNode {
                        name: "Apps & System Data (Protected)".into(),
                        path: String::new(),
                        size: protected_bytes,
                        is_dir: false,
                        file_count: 0,
                        children: Vec::new(),
                    });
                    root.size = vol.used_bytes;
                    root.children.sort_by(|a, b| b.size.cmp(&a.size));
                }
            }
        }
        let ms = t0.elapsed().as_millis();
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(ui) = ui_weak.upgrade() {
                ui.set_space_scanning(false);
                let note = format!(
                    "{} ms{}",
                    ms,
                    if canceled { " (stopped)" } else { "" }
                );
                let mut st = state.lock().unwrap();
                render_space_node(&ui, &mut st, &root, Some(&note));
                st.cur_space_path = Some(root.path.clone());
                st.space_trees.insert(mount, root);
            }
            purge_android_heap();
        });
    });
}

fn sync_staged_ui(ui: &AppWindow, st: &AppState) {
    let total: u64 = st.staged.iter().map(|s| s.size).sum();
    ui.set_staged_total(fmt_bytes(total).into());
    let model: Vec<StagedItem> = st
        .staged
        .iter()
        .map(|s| StagedItem {
            name: s.name.clone().into(),
            path: s.path.clone().into(),
            size_label: fmt_bytes(s.size).into(),
            is_dir: s.is_dir,
        })
        .collect();
    ui.set_staged_items(ModelRc::new(VecModel::from(model)));
}

fn spawn_delete_job(
    ui_weak: slint::Weak<AppWindow>,
    state: Arc<Mutex<AppState>>,
    targets: Vec<StagedEntry>,
    permanent: bool,
    clear_staged_after: bool,
) {
    if targets.is_empty() {
        return;
    }
    let total_count = targets.len();
    if let Some(ui) = ui_weak.upgrade() {
        ui.set_deleting(true);
        let verb = if permanent { "Permanently deleting" } else { "Moving to Recycle Bin" };
        ui.set_delete_status(
            format!("{verb} (1/{total_count}): {} ({})…", targets[0].name, fmt_bytes(targets[0].size)).into(),
        );
    }

    std::thread::spawn(move || {
        let mut deleted_paths: Vec<String> = Vec::new();
        let mut errors: Vec<String> = Vec::new();
        let mut freed_bytes: u64 = 0;

        for (idx, item) in targets.iter().enumerate() {
            let ui_w = ui_weak.clone();
            let name = item.name.clone();
            let sz_label = fmt_bytes(item.size);
            let verb = if permanent { "Permanently deleting" } else { "Moving to Recycle Bin" };
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(ui) = ui_w.upgrade() {
                    ui.set_delete_status(
                        format!("{verb} ({}/{total_count}): {name} ({sz_label})…", idx + 1).into(),
                    );
                }
            });

            let p = PathBuf::from(&item.path);
            let res: Result<(), String> = if permanent {
                if p.is_dir() {
                    std::fs::remove_dir_all(&p).map_err(|e| e.to_string())
                } else {
                    std::fs::remove_file(&p).map_err(|e| e.to_string())
                }
            } else {
                #[cfg(not(target_os = "android"))]
                {
                    trash::delete(&p).map_err(|e| e.to_string())
                }
                #[cfg(target_os = "android")]
                {
                    Err("System Trash is not available on Android; use Permanent Delete".into())
                }
            };

            match res {
                Ok(_) => {
                    freed_bytes += item.size;
                    deleted_paths.push(item.path.clone());
                }
                Err(e) => errors.push(format!("{}: {e}", item.name)),
            }
        }

        let _ = slint::invoke_from_event_loop(move || {
            if let Some(ui) = ui_weak.upgrade() {
                ui.set_deleting(false);
                ui.set_delete_status("".into());
                let mut s = state.lock().unwrap();
                for dp in &deleted_paths {
                    for root in s.space_trees.values_mut() {
                        root.remove_by_path(dp);
                    }
                    s.staged.retain(|x| !x.path.eq_ignore_ascii_case(dp));
                }
                if clear_staged_after && errors.is_empty() {
                    s.staged.clear();
                }
                sync_staged_ui(&ui, &s);

                // Refresh current directory view from updated cached tree (0 ms)
                if let (Some(mount), Some(cur)) = (s.cur_space_mount.clone(), s.cur_space_path.clone()) {
                    if let Some(node) = s.space_trees.get(&mount).and_then(|r| r.find_by_path(&cur)).cloned() {
                        render_space_node(&ui, &mut s, &node, None);
                    }
                }

                if errors.is_empty() {
                    let verb = if permanent { "Permanently deleted" } else { "Moved to Recycle Bin" };
                    ui.set_toast_text(
                        format!(
                            "{verb} {} item{} ({} freed)",
                            deleted_paths.len(),
                            if deleted_paths.len() == 1 { "" } else { "s" },
                            fmt_bytes(freed_bytes)
                        )
                        .into(),
                    );
                } else {
                    ui.set_toast_text(format!("Delete finished with errors: {}", errors.join("; ")).into());
                }
            }
        });
    });
}

fn copy_to_clipboard(_text: &str) {
    #[cfg(windows)]
    {
        let text = _text;
        use std::io::Write;
        use std::os::windows::process::CommandExt;
        if let Ok(mut child) = std::process::Command::new("clip")
            .creation_flags(0x0800_0000)
            .stdin(std::process::Stdio::piped())
            .spawn()
        {
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(text.as_bytes());
            }
            let _ = child.wait();
        }
    }
}

pub fn run_app() -> Result<(), slint::PlatformError> {
    let ui = AppWindow::new()?;

    #[cfg(target_os = "android")]
    {
        ui.set_is_mobile(true);
        let (top, bottom, left, right) = android_storage::get_safe_insets_dp();
        ui.set_safe_top(top);
        ui.set_safe_bottom(bottom);
        ui.set_safe_left(left);
        ui.set_safe_right(right);
    }

    let cached = smart::load_cached_disks();
    let history = smart::load_history();
    let settings = themes::UserSettings::load(&smart::data_dir());
    let theme_idx = settings.theme_index();
    let is_dark = settings.is_dark;
    let refresh_secs = settings.refresh_secs;
    let tray_enabled = settings.tray_enabled;
    let hds_exists = smart::default_hds_path().is_file();
    let hds_done_marker = smart::data_dir().join("hds-imported.flag");
    let show_hds_prompt = hds_exists && !hds_done_marker.exists();

    let state = Arc::new(Mutex::new(AppState {
        disks: cached,
        history,
        cur_chart_samples: Vec::new(),
        selected: 0,
        timeframe: 3,
        settings,
        theme_idx,
        cur_space_mount: None,
        cur_space_path: None,
        space_trees: HashMap::new(),
        sunburst_meta: Vec::new(),
        sunburst_default_title: String::new(),
        sunburst_default_size: String::new(),
        staged: Vec::new(),
        pending_delete: Vec::new(),
        pending_from_staged: false,
        tray_dirty: true,
    }));

    #[cfg(target_os = "android")]
    {
        let _ = ANDROID_STATE.set(Arc::downgrade(&state));
    }

    apply_theme(&ui, theme_idx, is_dark);
    ui.set_refresh_secs(refresh_secs as i32);
    ui.set_tray_enabled(tray_enabled);
    ui.set_hds_prompt(show_hds_prompt);
    {
        let mut st = state.lock().unwrap();
        if !st.disks.is_empty() {
            sync_ui(&ui, &mut st);
        }
    }

    // Load volumes immediately for Space tab (scoped to selected disk if cached)
    {
        let st = state.lock().unwrap();
        let sel_disk = st.disks.get(st.selected);
        sync_volumes_for_selected(&ui, sel_disk);
    }

    {
        let ui_weak = ui.as_weak();
        let st = Arc::clone(&state);
        ui.on_release_space_cache(move || {
            #[cfg(target_os = "android")]
            {
                let mut s = st.lock().unwrap();
                s.space_trees.clear();
                s.space_trees.shrink_to_fit();
                s.sunburst_meta.clear();
                s.sunburst_meta.shrink_to_fit();
                s.cur_space_mount = None;
                s.cur_space_path = None;
                drop(s);
                if let Some(ui) = ui_weak.upgrade() {
                    ui.set_space_entries(ModelRc::new(VecModel::from(Vec::<SpaceEntry>::new())));
                    ui.set_space_slices(ModelRc::new(VecModel::from(Vec::<SpaceSlice>::new())));
                    ui.set_sunburst_wedges(ModelRc::new(VecModel::from(Vec::<SunburstWedge>::new())));
                    ui.set_space_path("".into());
                }
                purge_android_heap();
            }
            #[cfg(not(target_os = "android"))]
            {
                let _ = (&ui_weak, &st);
            }
        });
    }

    // Callbacks
    {
        let ui_weak = ui.as_weak();
        let st = Arc::clone(&state);
        ui.on_select_drive(move |idx| {
            if let Some(ui) = ui_weak.upgrade() {
                let mut s = st.lock().unwrap();
                s.selected = idx.max(0) as usize;
                sync_ui(&ui, &mut s);
            }
        });
    }

    {
        let ui_weak = ui.as_weak();
        let st = Arc::clone(&state);
        ui.on_set_timeframe(move |tf| {
            if let Some(ui) = ui_weak.upgrade() {
                ui.set_timeframe(tf);
                let mut s = st.lock().unwrap();
                s.timeframe = tf;
                sync_ui(&ui, &mut s);
            }
        });
    }

    {
        let ui_weak = ui.as_weak();
        let st = Arc::clone(&state);
        ui.on_cycle_theme(move || {
            if let Some(ui) = ui_weak.upgrade() {
                let mut s = st.lock().unwrap();
                s.theme_idx = (s.theme_idx + 1) % themes::TWEAKCN_THEMES.len();
                s.settings.theme_id = themes::TWEAKCN_THEMES[s.theme_idx].id.into();
                s.settings.save(&smart::data_dir());
                apply_theme(&ui, s.theme_idx, s.settings.is_dark);
            }
        });
    }

    {
        let ui_weak = ui.as_weak();
        let st = Arc::clone(&state);
        ui.on_select_theme(move |idx| {
            if let Some(ui) = ui_weak.upgrade() {
                let mut s = st.lock().unwrap();
                let i = (idx.max(0) as usize) % themes::TWEAKCN_THEMES.len();
                s.theme_idx = i;
                s.settings.theme_id = themes::TWEAKCN_THEMES[i].id.into();
                s.settings.save(&smart::data_dir());
                apply_theme(&ui, i, s.settings.is_dark);
            }
        });
    }

    {
        let ui_weak = ui.as_weak();
        let st = Arc::clone(&state);
        ui.on_filter_themes(move |q: SharedString| {
            if let Some(ui) = ui_weak.upgrade() {
                let active_idx = st.lock().unwrap().theme_idx;
                sync_theme_list(&ui, active_idx, q.as_str());
            }
        });
    }

    {
        let ui_weak = ui.as_weak();
        let st = Arc::clone(&state);
        ui.on_toggle_dark(move || {
            if let Some(ui) = ui_weak.upgrade() {
                let mut s = st.lock().unwrap();
                s.settings.is_dark = !s.settings.is_dark;
                s.settings.save(&smart::data_dir());
                apply_theme(&ui, s.theme_idx, s.settings.is_dark);
            }
        });
    }

    {
        let ui_weak = ui.as_weak();
        let st = Arc::clone(&state);
        ui.on_set_refresh_secs(move |secs| {
            let mut s = st.lock().unwrap();
            s.settings.refresh_secs = secs.max(0) as u64;
            s.settings.save(&smart::data_dir());
            if let Some(ui) = ui_weak.upgrade() {
                ui.set_refresh_secs(secs.max(0));
            }
        });
    }

    {
        let ui_weak = ui.as_weak();
        let st = Arc::clone(&state);
        ui.on_toggle_tray(move || {
            let mut s = st.lock().unwrap();
            s.settings.tray_enabled = !s.settings.tray_enabled;
            s.tray_dirty = true;
            s.settings.save(&smart::data_dir());
            if let Some(ui) = ui_weak.upgrade() {
                ui.set_tray_enabled(s.settings.tray_enabled);
            }
        });
    }

    {
        let ui_weak = ui.as_weak();
        let st = Arc::clone(&state);
        ui.on_chart_hover(move |frac: f32| {
            let s = st.lock().unwrap();
            if s.cur_chart_samples.is_empty() {
                return;
            }
            let idx = ((frac.clamp(0.0, 1.0) * (s.cur_chart_samples.len() - 1) as f32).round() as usize)
                .min(s.cur_chart_samples.len() - 1);
            let sample = &s.cur_chart_samples[idx];
            let ts_str = fmt_timestamp_ms(sample.ts_ms);
            if let Some(ui) = ui_weak.upgrade() {
                ui.set_chart_hover_time(ts_str.into());
                ui.set_chart_hover_temp(format!("{:.1}°C", sample.temp).into());
                ui.set_chart_hover_max(
                    sample
                        .max_temp
                        .map(|m| format!("{m:.1}°C"))
                        .unwrap_or_default()
                        .into(),
                );
            }
        });
    }

    {
        let ui_weak = ui.as_weak();
        let st = Arc::clone(&state);
        ui.on_run_self_test(move |kind: SharedString| {
            let (dev, dt) = {
                let s = st.lock().unwrap();
                if let Some(d) = s.disks.get(s.selected) {
                    (d.device.clone(), d.dev_type.clone())
                } else {
                    return;
                }
            };
            let k = kind.to_string();
            let ui_w = ui_weak.clone();
            std::thread::spawn(move || {
                let msg = match smart::run_self_test(&dev, &dt, &k) {
                    Ok(_) => format!("Started {k} SMART self-test on {dev}"),
                    Err(e) => format!("Self-test error: {e}"),
                };
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(ui) = ui_w.upgrade() {
                        ui.set_toast_text(msg.into());
                    }
                });
            });
        });
    }

    {
        let ui_weak = ui.as_weak();
        let st = Arc::clone(&state);
        ui.on_refresh_clicked(move || {
            if let Some(ui) = ui_weak.upgrade() {
                ui.set_loading(true);
            }
            spawn_disk_scan(ui_weak.clone(), Arc::clone(&st));
        });
    }

    {
        let ui_weak = ui.as_weak();
        let st = Arc::clone(&state);
        ui.on_import_hds(move || {
            if let Some(ui) = ui_weak.upgrade() {
                let mut s = st.lock().unwrap();
                match smart::import_hds_into_history(&mut s.history) {
                    Ok(n) => {
                        smart::save_history(&s.history);
                        let _ = std::fs::write(smart::data_dir().join("hds-imported.flag"), "1");
                        ui.set_hds_prompt(false);
                        ui.set_toast_text(format!("Imported {n} historical HDS temperature samples").into());
                        sync_ui(&ui, &mut s);
                    }
                    Err(e) => {
                        ui.set_toast_text(format!("HDS import: {e}").into());
                    }
                }
            }
        });
    }

    {
        let ui_weak = ui.as_weak();
        ui.on_dismiss_hds(move || {
            let _ = std::fs::write(smart::data_dir().join("hds-imported.flag"), "dismissed");
            if let Some(ui) = ui_weak.upgrade() {
                ui.set_hds_prompt(false);
            }
        });
    }

    {
        let ui_weak = ui.as_weak();
        let st = Arc::clone(&state);
        ui.on_scan_volume(move |mount: SharedString| {
            #[cfg(target_os = "android")]
            {
                if !android_storage::ensure_storage_permission() {
                    if let Some(ui) = ui_weak.upgrade() {
                        ui.set_toast_text(
                            "Enable 'All files access' for DinoDisk, then tap the drive again"
                                .into(),
                        );
                    }
                    return;
                }
            }
            spawn_space_scan(ui_weak.clone(), Arc::clone(&st), mount.to_string());
        });
    }

    ui.on_cancel_space_scan(move || {
        space::cancel_scan();
    });

    {
        let ui_weak = ui.as_weak();
        let st = Arc::clone(&state);
        ui.on_open_space_dir(move |p: SharedString| {
            let mut s = st.lock().unwrap();
            let target = p.to_string();
            let found = s
                .cur_space_mount
                .as_ref()
                .and_then(|m| s.space_trees.get(m))
                .and_then(|root| root.find_by_path(&target))
                .cloned();
            if let Some(node) = found {
                s.cur_space_path = Some(node.path.clone());
                if let Some(ui) = ui_weak.upgrade() {
                    render_space_node(&ui, &mut s, &node, None);
                    trigger_sunburst_anim(&ui);
                }
            }
        });
    }

    {
        let ui_weak = ui.as_weak();
        let st = Arc::clone(&state);
        ui.on_sunburst_hover(move |nx: f32, ny: f32| {
            let s = st.lock().unwrap();
            let dx = (nx as f64) * 280.0 - 140.0;
            let dy = (ny as f64) * 280.0 - 140.0;
            let r = dx.hypot(dy);
            let mut deg = dy.atan2(dx).to_degrees();
            if deg < -90.0 {
                deg += 360.0;
            }
            if let Some(ui) = ui_weak.upgrade() {
                if let Some(w) = s
                    .sunburst_meta
                    .iter()
                    .find(|w| r >= w.r0 && r <= w.r1 && deg >= w.start_deg && deg <= w.end_deg)
                {
                    ui.set_sunburst_center_title(w.name.clone().into());
                    ui.set_sunburst_center_size(w.size_label.clone().into());
                    ui.set_sunburst_center_pct(w.pct_label.clone().into());
                } else {
                    ui.set_sunburst_center_title(s.sunburst_default_title.clone().into());
                    ui.set_sunburst_center_size(s.sunburst_default_size.clone().into());
                    ui.set_sunburst_center_pct("".into());
                }
            }
        });
    }

    {
        let ui_weak = ui.as_weak();
        let st = Arc::clone(&state);
        ui.on_sunburst_click(move |nx: f32, ny: f32| {
            let mut s = st.lock().unwrap();
            let dx = (nx as f64) * 280.0 - 140.0;
            let dy = (ny as f64) * 280.0 - 140.0;
            let r = dx.hypot(dy);
            let mut deg = dy.atan2(dx).to_degrees();
            if deg < -90.0 {
                deg += 360.0;
            }
            let target_path = s
                .sunburst_meta
                .iter()
                .find(|w| w.is_dir && !w.path.is_empty() && r >= w.r0 && r <= w.r1 && deg >= w.start_deg && deg <= w.end_deg)
                .map(|w| w.path.clone());
            if let Some(tp) = target_path {
                let found = s
                    .cur_space_mount
                    .as_ref()
                    .and_then(|m| s.space_trees.get(m))
                    .and_then(|root| root.find_by_path(&tp))
                    .cloned();
                if let Some(node) = found {
                    s.cur_space_path = Some(node.path.clone());
                    if let Some(ui) = ui_weak.upgrade() {
                        render_space_node(&ui, &mut s, &node, None);
                        trigger_sunburst_anim(&ui);
                    }
                }
            }
        });
    }

    {
        let ui_weak = ui.as_weak();
        let st = Arc::clone(&state);
        ui.on_space_go_up(move || {
            let mut s = st.lock().unwrap();
            let parent_path = s
                .cur_space_path
                .as_ref()
                .and_then(|p| PathBuf::from(p).parent().map(|pp| pp.to_string_lossy().to_string()));
            if let Some(pp) = parent_path {
                let found = s
                    .cur_space_mount
                    .as_ref()
                    .and_then(|m| s.space_trees.get(m))
                    .and_then(|root| root.find_by_path(&pp))
                    .cloned();
                if let Some(node) = found {
                    s.cur_space_path = Some(node.path.clone());
                    if let Some(ui) = ui_weak.upgrade() {
                        render_space_node(&ui, &mut s, &node, None);
                        trigger_sunburst_anim(&ui);
                    }
                }
            }
        });
    }

    {
        let ui_weak = ui.as_weak();
        ui.on_copy_path(move |p: SharedString| {
            copy_to_clipboard(p.as_str());
            if let Some(ui) = ui_weak.upgrade() {
                ui.set_toast_text(format!("Copied path: {}", p.as_str()).into());
            }
        });
    }

    {
        let ui_weak = ui.as_weak();
        let st = Arc::clone(&state);
        ui.on_stage_item(move |p: SharedString| {
            let target = p.to_string();
            let mut s = st.lock().unwrap();
            if s.staged.iter().any(|x| x.path.eq_ignore_ascii_case(&target)) {
                return;
            }
            let found = s
                .cur_space_mount
                .as_ref()
                .and_then(|m| s.space_trees.get(m))
                .and_then(|root| root.find_by_path(&target))
                .cloned();
            if let Some(node) = found {
                s.staged.push(StagedEntry {
                    name: node.name,
                    path: node.path,
                    size: node.size,
                    is_dir: node.is_dir,
                });
                if let Some(ui) = ui_weak.upgrade() {
                    sync_staged_ui(&ui, &s);
                }
            }
        });
    }

    {
        let ui_weak = ui.as_weak();
        let st = Arc::clone(&state);
        ui.on_unstage_item(move |p: SharedString| {
            let target = p.to_string();
            let mut s = st.lock().unwrap();
            s.staged.retain(|x| !x.path.eq_ignore_ascii_case(&target));
            if let Some(ui) = ui_weak.upgrade() {
                sync_staged_ui(&ui, &s);
            }
        });
    }

    {
        let ui_weak = ui.as_weak();
        let st = Arc::clone(&state);
        ui.on_clear_staged(move || {
            let mut s = st.lock().unwrap();
            s.staged.clear();
            if let Some(ui) = ui_weak.upgrade() {
                sync_staged_ui(&ui, &s);
            }
        });
    }

    {
        let ui_weak = ui.as_weak();
        let st = Arc::clone(&state);
        ui.on_request_delete_single(move |p: SharedString| {
            let target = p.to_string();
            if target.trim().is_empty() {
                if let Some(ui) = ui_weak.upgrade() {
                    ui.set_toast_text(
                        "Protected Android apps & system data cannot be deleted here".into(),
                    );
                }
                return;
            }
            let mut s = st.lock().unwrap();
            let found = s
                .cur_space_mount
                .as_ref()
                .and_then(|m| s.space_trees.get(m))
                .and_then(|root| root.find_by_path(&target))
                .cloned();
            let entry = if let Some(n) = found {
                StagedEntry {
                    name: n.name,
                    path: n.path,
                    size: n.size,
                    is_dir: n.is_dir,
                }
            } else {
                let pb = PathBuf::from(&target);
                StagedEntry {
                    name: pb.file_name().map(|x| x.to_string_lossy().to_string()).unwrap_or_else(|| target.clone()),
                    path: target.clone(),
                    size: 0,
                    is_dir: pb.is_dir(),
                }
            };
            let detail = format!("{} ({})\n{}", entry.name, fmt_bytes(entry.size), entry.path);
            s.pending_delete = vec![entry];
            s.pending_from_staged = false;
            if let Some(ui) = ui_weak.upgrade() {
                ui.set_confirm_title("Delete Item?".into());
                ui.set_confirm_detail(detail.into());
                ui.set_confirm_step(0);
                ui.set_confirm_open(true);
            }
        });
    }

    {
        let ui_weak = ui.as_weak();
        let st = Arc::clone(&state);
        ui.on_request_delete_staged(move |direct_perma: bool| {
            let mut s = st.lock().unwrap();
            if s.staged.is_empty() {
                return;
            }
            let total: u64 = s.staged.iter().map(|x| x.size).sum();
            let count = s.staged.len();
            let detail = format!(
                "{count} staged item{} totaling {}",
                if count == 1 { "" } else { "s" },
                fmt_bytes(total)
            );
            s.pending_delete = s.staged.clone();
            s.pending_from_staged = true;
            if let Some(ui) = ui_weak.upgrade() {
                ui.set_confirm_title(
                    if direct_perma { "Permanent Delete Staged Items?" } else { "Delete Staged Items?" }.into(),
                );
                ui.set_confirm_detail(detail.into());
                // Even if "Perma Delete" button was clicked, still require 2 confirmations (step 0 -> step 1)!
                ui.set_confirm_step(0);
                ui.set_confirm_open(true);
            }
        });
    }

    {
        let ui_weak = ui.as_weak();
        let st = Arc::clone(&state);
        ui.on_confirm_trash(move || {
            let (targets, from_staged) = {
                let mut s = st.lock().unwrap();
                let t = std::mem::take(&mut s.pending_delete);
                (t, s.pending_from_staged)
            };
            if let Some(ui) = ui_weak.upgrade() {
                ui.set_confirm_open(false);
                ui.set_confirm_step(0);
            }
            spawn_delete_job(ui_weak.clone(), Arc::clone(&st), targets, false, from_staged);
        });
    }

    {
        let ui_weak = ui.as_weak();
        ui.on_confirm_perma_step2(move || {
            if let Some(ui) = ui_weak.upgrade() {
                ui.set_confirm_step(1);
            }
        });
    }

    {
        let ui_weak = ui.as_weak();
        let st = Arc::clone(&state);
        ui.on_confirm_perma_execute(move || {
            let (targets, from_staged) = {
                let mut s = st.lock().unwrap();
                let t = std::mem::take(&mut s.pending_delete);
                (t, s.pending_from_staged)
            };
            if let Some(ui) = ui_weak.upgrade() {
                ui.set_confirm_open(false);
                ui.set_confirm_step(0);
            }
            spawn_delete_job(ui_weak.clone(), Arc::clone(&st), targets, true, from_staged);
        });
    }

    {
        let ui_weak = ui.as_weak();
        let st = Arc::clone(&state);
        ui.on_confirm_cancel(move || {
            let mut s = st.lock().unwrap();
            s.pending_delete.clear();
            if let Some(ui) = ui_weak.upgrade() {
                ui.set_confirm_open(false);
                ui.set_confirm_step(0);
            }
        });
    }

    // Close-to-tray behavior when tray widgets are enabled (desktop only)
    #[cfg(not(target_os = "android"))]
    {
        let ui_weak = ui.as_weak();
        let st = Arc::clone(&state);
        ui.window().on_close_requested(move || {
            let tray_on = st.lock().unwrap().settings.tray_enabled;
            if tray_on {
                if let Some(ui) = ui_weak.upgrade() {
                    let _ = ui.hide();
                }
                CloseRequestResponse::KeepWindowShown
            } else {
                let _ = slint::quit_event_loop();
                CloseRequestResponse::HideWindow
            }
        });
    }

    // Kick off initial live SMART scan immediately
    spawn_disk_scan(ui.as_weak(), Arc::clone(&state));

    // UI-thread timer (200ms): keeps tray temperature icons in sync & handles tray clicks/menu (desktop only)
    #[cfg(not(target_os = "android"))]
    let tray_timer = {
        let tray_mgr = Rc::new(RefCell::new(tray::TrayManager::new()));
        let tray_timer = Timer::default();
        let ui_weak = ui.as_weak();
        let st = Arc::clone(&state);
        let tm = Rc::clone(&tray_mgr);
        tray_timer.start(TimerMode::Repeated, Duration::from_millis(200), move || {
            let mut mgr = tm.borrow_mut();
            let (dirty, enabled, disks) = {
                let mut s = st.lock().unwrap();
                let d = s.tray_dirty;
                s.tray_dirty = false;
                (d, s.settings.tray_enabled, if d { s.disks.clone() } else { Vec::new() })
            };
            if dirty {
                mgr.sync(&disks, enabled);
            }
            if let Some(act) = mgr.poll_action() {
                match act {
                    tray::TrayAction::Show => {
                        if let Some(ui) = ui_weak.upgrade() {
                            let _ = ui.show();
                        }
                    }
                    tray::TrayAction::Refresh => {
                        spawn_disk_scan(ui_weak.clone(), Arc::clone(&st));
                    }
                    tray::TrayAction::Quit => {
                        let _ = slint::quit_event_loop();
                    }
                }
            }
        });
        tray_timer
    };
    #[cfg(not(target_os = "android"))]
    let _ = &tray_timer;

    // Configurable auto-refresh background thread
    {
        let ui_weak = ui.as_weak();
        let st = Arc::clone(&state);
        std::thread::spawn(move || loop {
            let secs = st.lock().unwrap().settings.refresh_secs;
            if secs == 0 {
                std::thread::sleep(Duration::from_secs(5));
                if ui_weak.upgrade().is_none() {
                    break;
                }
                continue;
            }
            std::thread::sleep(Duration::from_secs(secs.max(5)));
            if ui_weak.upgrade().is_none() {
                break;
            }
            // On Android, only pause background polling when system Battery Saver is active
            #[cfg(target_os = "android")]
            if android_platform::APP_IN_BACKGROUND.load(std::sync::atomic::Ordering::Relaxed)
                && android_storage::is_battery_saver_on()
            {
                continue;
            }
            spawn_disk_scan(ui_weak.clone(), Arc::clone(&st));
        });
    }

    ui.show()?;
    slint::run_event_loop_until_quit()
}

#[cfg(target_os = "android")]
static ANDROID_STATE: std::sync::OnceLock<std::sync::Weak<Mutex<AppState>>> =
    std::sync::OnceLock::new();

#[cfg(target_os = "android")]
pub(crate) fn purge_android_heap() {
    unsafe {
        extern "C" {
            fn mallopt(param: libc::c_int, value: libc::c_int) -> libc::c_int;
        }
        const M_PURGE: libc::c_int = -101;
        let _ = mallopt(M_PURGE, 0);
    }
}

#[cfg(not(target_os = "android"))]
#[inline]
fn purge_android_heap() {}

#[cfg(target_os = "android")]
#[no_mangle]
pub extern "system" fn Java_com_admin_dinodisk_MainActivity_nativeOnTrimMemory(
    _env: jni::JNIEnv,
    _class: jni::objects::JObject,
) {
    if let Some(weak) = ANDROID_STATE.get() {
        if let Some(st) = weak.upgrade() {
            if let Ok(mut s) = st.lock() {
                s.space_trees.clear();
                s.space_trees.shrink_to_fit();
                s.sunburst_meta.clear();
                s.sunburst_meta.shrink_to_fit();
            }
        }
    }
    purge_android_heap();
}

#[cfg(target_os = "android")]
fn fmt_timestamp_ms(ts_ms: i64) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let secs = (ts_ms / 1000) as libc::time_t;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    let res = unsafe { libc::localtime_r(&secs, &mut tm) };
    if res.is_null() {
        return "Live".into();
    }
    let mon = MONTHS.get(tm.tm_mon as usize).copied().unwrap_or("Jan");
    let year = tm.tm_year + 1900;
    let (h12, ampm) = match tm.tm_hour {
        0 => (12, "AM"),
        1..=11 => (tm.tm_hour, "AM"),
        12 => (12, "PM"),
        h => (h - 12, "PM"),
    };
    format!(
        "{:02} {} {}, {:02}:{:02} {}",
        tm.tm_mday, mon, year, h12, tm.tm_min, ampm
    )
}

#[cfg(not(target_os = "android"))]
fn fmt_timestamp_ms(ts_ms: i64) -> String {
    DateTime::from_timestamp_millis(ts_ms)
        .map(|dt| dt.with_timezone(&Local).format("%d %b %Y, %I:%M %p").to_string())
        .unwrap_or_else(|| "Live".into())
}

#[cfg(target_os = "android")]
#[no_mangle]
fn android_main(app: android_activity::AndroidApp) {
    // Ask Android bionic/Scudo allocator to aggressively return freed native pages to the OS
    unsafe {
        extern "C" {
            fn mallopt(param: libc::c_int, value: libc::c_int) -> libc::c_int;
        }
        const M_DECAY_TIME: libc::c_int = -100;
        const M_PURGE: libc::c_int = -101;
        let _ = mallopt(M_DECAY_TIME, 1);
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_secs(3));
            let _ = mallopt(M_PURGE, 0);
        });
    }

    if let Some(p) = app.internal_data_path() {
        smart::set_android_data_dir(p);
    }
    slint::platform::set_platform(Box::new(android_platform::AndroidSoftwarePlatform::new(app)))
        .expect("Failed to initialize pure-Rust Slint Android software platform");
    let _ = run_app();
}
