use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use tauri::image::Image;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, Runtime};

use crate::DiskInfo;

const MAIN_TRAY_ID: &str = "main-tray";
const DRIVE_TRAY_PREFIX: &str = "drive-tray-";

static SHOW_DRIVE_TRAYS: AtomicBool = AtomicBool::new(true);
static DRIVE_TRAY_IDS: Mutex<Vec<String>> = Mutex::new(Vec::new());
static LAST_DISKS: Mutex<Vec<DiskInfo>> = Mutex::new(Vec::new());

// Crisp 5x7 pixel bitmap font for digits 0-9 and '-'
const FONT_5X7: [[u8; 7]; 11] = [
    // 0
    [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110],
    // 1
    [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
    // 2
    [0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111],
    // 3
    [0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110],
    // 4
    [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
    // 5
    [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
    // 6
    [0b01110, 0b10000, 0b11110, 0b10001, 0b10001, 0b10001, 0b01110],
    // 7
    [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
    // 8
    [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
    // 9
    [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b11100],
    // - (index 10)
    [0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000],
];

fn glyph_index(c: char) -> usize {
    match c {
        '0'..='9' => (c as u8 - b'0') as usize,
        _ => 10,
    }
}

/// Render a crisp 32x32 RGBA rounded temperature badge (Hard Disk Sentinel style)
fn render_temp_badge(temp: Option<f64>, status: &str) -> Image<'static> {
    const W: usize = 32;
    const H: usize = 32;
    let mut rgba = vec![0u8; W * H * 4];

    // Background & border colors by thermal / health state
    let (bg, border): ([u8; 4], [u8; 4]) = if status == "critical" {
        ([220, 38, 38, 255], [254, 202, 202, 255])
    } else {
        match temp {
            None => ([63, 63, 70, 255], [161, 161, 170, 255]),
            Some(t) if t >= 55.0 => ([220, 38, 38, 255], [252, 165, 165, 255]),
            Some(t) if t >= 45.0 => ([217, 119, 6, 255], [253, 230, 138, 255]),
            Some(_) => ([5, 150, 105, 255], [110, 231, 183, 255]),
        }
    };

    // Draw rounded rectangle (radius 6) with 1px crisp accent border
    let r = 6.0f32;
    for y in 0..H {
        for x in 0..W {
            let fx = x as f32 + 0.5;
            let fy = y as f32 + 0.5;
            let cx = fx.clamp(r, W as f32 - r);
            let cy = fy.clamp(r, H as f32 - r);
            let dist = ((fx - cx).powi(2) + (fy - cy).powi(2)).sqrt();
            if dist <= r {
                let idx = (y * W + x) * 4;
                let on_border = x == 0
                    || x == W - 1
                    || y == 0
                    || y == H - 1
                    || dist >= r - 1.2;
                let col = if on_border { border } else { bg };
                rgba[idx..idx + 4].copy_from_slice(&col);
            }
        }
    }

    // Format temperature text (e.g., "38", "54", "--")
    let text = match temp {
        Some(t) => format!("{}", (t.round() as i64).clamp(0, 99)),
        None => "--".to_string(),
    };
    let chars: Vec<char> = text.chars().collect();
    let scale: usize = 2; // 10x14 per digit
    let char_w = 5 * scale;
    let char_h = 7 * scale;
    let gap = 2usize;
    let total_w = chars.len() * char_w + chars.len().saturating_sub(1) * gap;
    let start_x = (W.saturating_sub(total_w)) / 2;
    let start_y = (H.saturating_sub(char_h)) / 2 + 1;

    // Draw subtle drop shadow + crisp white digits
    for (ci, ch) in chars.iter().enumerate() {
        let glyph = FONT_5X7[glyph_index(*ch)];
        let ox = start_x + ci * (char_w + gap);
        for (row, bits) in glyph.iter().enumerate() {
            for col in 0..5 {
                if (bits >> (4 - col)) & 1 == 1 {
                    for sy in 0..scale {
                        for sx in 0..scale {
                            let px = ox + col * scale + sx;
                            let py = start_y + row * scale + sy;
                            if px + 1 < W && py + 1 < H {
                                // subtle shadow
                                let sidx = ((py + 1) * W + (px + 1)) * 4;
                                rgba[sidx] = (rgba[sidx] as u16 * 5 / 10) as u8;
                                rgba[sidx + 1] = (rgba[sidx + 1] as u16 * 5 / 10) as u8;
                                rgba[sidx + 2] = (rgba[sidx + 2] as u16 * 5 / 10) as u8;
                            }
                            if px < W && py < H {
                                let idx = (py * W + px) * 4;
                                rgba[idx..idx + 4].copy_from_slice(&[255, 255, 255, 255]);
                            }
                        }
                    }
                }
            }
        }
    }

    // Small degree indicator dot in top-right when temp is known
    if temp.is_some() {
        for dy in 4..7 {
            for dx in 25..28 {
                let idx = (dy * W + dx) * 4;
                rgba[idx..idx + 4].copy_from_slice(&[255, 255, 255, 220]);
            }
        }
    }

    Image::new_owned(rgba, W as u32, H as u32)
}

fn format_capacity_short(bytes: Option<u64>) -> String {
    let Some(b) = bytes else {
        return "—".into();
    };
    let units = ["B", "KB", "MB", "GB", "TB"];
    let mut v = b as f64;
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

fn status_label(status: &str) -> &'static str {
    match status {
        "good" => "Healthy",
        "warning" => "Warning",
        "critical" => "Critical",
        _ => "Unknown",
    }
}

fn show_main_window<R: Runtime>(app: &AppHandle<R>, select_index: Option<usize>) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
        if let Some(idx) = select_index {
            let _ = window.emit("select-drive", idx);
        }
    }
}

fn build_tray_menu<R: Runtime>(
    app: &AppHandle<R>,
    disks: &[DiskInfo],
) -> tauri::Result<Menu<R>> {
    let menu = Menu::new(app)?;

    let open_item = MenuItem::with_id(app, "open", "Open DinoDisk", true, None::<&str>)?;
    let refresh_item = MenuItem::with_id(app, "refresh", "Refresh Drives Now", true, None::<&str>)?;
    menu.append(&open_item)?;
    menu.append(&refresh_item)?;

    if !disks.is_empty() {
        menu.append(&PredefinedMenuItem::separator(app)?)?;
        for (i, d) in disks.iter().enumerate() {
            let name = if !d.model.is_empty() {
                d.model.as_str()
            } else if !d.info_name.is_empty() {
                d.info_name.as_str()
            } else {
                d.device.as_str()
            };
            let temp_str = match d.temperature {
                Some(t) => format!("{}°C", t.round() as i64),
                None => "—".into(),
            };
            let label = format!("{} — {} ({})", name, temp_str, status_label(&d.status));
            let item = MenuItem::with_id(app, format!("drive-{i}"), label, true, None::<&str>)?;
            menu.append(&item)?;
        }
    }

    menu.append(&PredefinedMenuItem::separator(app)?)?;
    let show_badges = CheckMenuItem::with_id(
        app,
        "toggle-badges",
        "Show per-drive temp tray icons",
        true,
        SHOW_DRIVE_TRAYS.load(Ordering::Relaxed),
        None::<&str>,
    )?;
    menu.append(&show_badges)?;
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    let quit_item = MenuItem::with_id(app, "quit", "Quit DinoDisk", true, None::<&str>)?;
    menu.append(&quit_item)?;

    Ok(menu)
}

fn handle_menu_event<R: Runtime>(app: &AppHandle<R>, id: &str) {
    match id {
        "open" => show_main_window(app, None),
        "refresh" => {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.emit("tray-refresh", ());
            }
            let handle = app.clone();
            std::thread::spawn(move || {
                if let Ok(disks) = crate::scan_disks_inner() {
                    sync_tray(&handle, &disks);
                }
            });
        }
        "toggle-badges" => {
            let prev = SHOW_DRIVE_TRAYS.load(Ordering::Relaxed);
            SHOW_DRIVE_TRAYS.store(!prev, Ordering::Relaxed);
            let snapshot = LAST_DISKS
                .lock()
                .map(|g| g.clone())
                .unwrap_or_default();
            sync_tray(app, &snapshot);
        }
        "quit" => {
            app.exit(0);
        }
        other => {
            if let Some(rest) = other.strip_prefix("drive-") {
                if let Ok(idx) = rest.parse::<usize>() {
                    show_main_window(app, Some(idx));
                }
            }
        }
    }
}

pub fn init_tray<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<()> {
    let menu = build_tray_menu(app, &[])?;
    let mut builder = TrayIconBuilder::with_id(MAIN_TRAY_ID)
        .tooltip("DinoDisk — Drive Health & Thermal Monitor")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| {
            handle_menu_event(app, event.id().as_ref());
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main_window(tray.app_handle(), None);
            }
        });

    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }

    builder.build(app)?;
    Ok(())
}

pub fn sync_tray<R: Runtime>(app: &AppHandle<R>, disks: &[DiskInfo]) {
    if let Ok(mut guard) = LAST_DISKS.lock() {
        *guard = disks.to_vec();
    }

    // 1. Update main tray tooltip & context menu
    if let Some(main_tray) = app.tray_by_id(MAIN_TRAY_ID) {
        let tooltip = if disks.is_empty() {
            "DinoDisk — No drives detected".to_string()
        } else {
            let mut lines = vec![format!(
                "DinoDisk — {} drive{}",
                disks.len(),
                if disks.len() == 1 { "" } else { "s" }
            )];
            for d in disks.iter().take(6) {
                let name = if !d.model.is_empty() {
                    d.model.as_str()
                } else {
                    d.device.as_str()
                };
                let temp = match d.temperature {
                    Some(t) => format!("{}°C", t.round() as i64),
                    None => "—".into(),
                };
                lines.push(format!("• {} : {} ({})", name, temp, status_label(&d.status)));
            }
            lines.join("\n")
        };
        let _ = main_tray.set_tooltip(Some(tooltip));
        if let Ok(menu) = build_tray_menu(app, disks) {
            let _ = main_tray.set_menu(Some(menu));
        }
    }

    // 2. Sync per-drive live temperature badge tray icons
    let show_badges = SHOW_DRIVE_TRAYS.load(Ordering::Relaxed);
    let desired_count = if show_badges { disks.len() } else { 0 };

    let mut ids_guard = match DRIVE_TRAY_IDS.lock() {
        Ok(g) => g,
        Err(_) => return,
    };

    // Remove excess drive tray icons
    while ids_guard.len() > desired_count {
        if let Some(old_id) = ids_guard.pop() {
            let _ = app.remove_tray_by_id(&old_id);
        }
    }

    if !show_badges {
        return;
    }

    for (i, disk) in disks.iter().enumerate() {
        let tray_id = format!("{DRIVE_TRAY_PREFIX}{i}");
        let icon = render_temp_badge(disk.temperature, &disk.status);
        let name = if !disk.model.is_empty() {
            disk.model.as_str()
        } else if !disk.info_name.is_empty() {
            disk.info_name.as_str()
        } else {
            disk.device.as_str()
        };
        let temp_str = match disk.temperature {
            Some(t) => format!("{}°C", t.round() as i64),
            None => "N/A".into(),
        };
        let tooltip = format!(
            "{}\nTemp: {} · {}\n{} · {}",
            name,
            temp_str,
            status_label(&disk.status),
            disk.device,
            format_capacity_short(disk.capacity_bytes)
        );

        if let Some(existing) = app.tray_by_id(&tray_id) {
            let _ = existing.set_icon(Some(icon));
            let _ = existing.set_tooltip(Some(tooltip));
            if let Ok(menu) = build_tray_menu(app, disks) {
                let _ = existing.set_menu(Some(menu));
            }
        } else {
            let drive_index = i;
            let mut builder = TrayIconBuilder::with_id(&tray_id)
                .icon(icon)
                .tooltip(tooltip)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| {
                    handle_menu_event(app, event.id().as_ref());
                })
                .on_tray_icon_event(move |tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        show_main_window(tray.app_handle(), Some(drive_index));
                    }
                });

            if let Ok(menu) = build_tray_menu(app, disks) {
                builder = builder.menu(&menu);
            }

            if builder.build(app).is_ok() {
                ids_guard.push(tray_id);
            }
        }
    }
}
