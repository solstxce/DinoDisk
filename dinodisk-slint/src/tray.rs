use crate::smart::DiskInfo;
use tray_icon::menu::{Menu, MenuEvent, MenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

const FONT_6X9: [[u8; 9]; 11] = [
    [0b011110, 0b110011, 0b110011, 0b110011, 0b110011, 0b110011, 0b110011, 0b110011, 0b011110],
    [0b001100, 0b011100, 0b111100, 0b001100, 0b001100, 0b001100, 0b001100, 0b001100, 0b111111],
    [0b011110, 0b110011, 0b000011, 0b000110, 0b001100, 0b011000, 0b110000, 0b110000, 0b111111],
    [0b011110, 0b110011, 0b000011, 0b001110, 0b001110, 0b000011, 0b000011, 0b110011, 0b011110],
    [0b000110, 0b001110, 0b011110, 0b110110, 0b110110, 0b111111, 0b000110, 0b000110, 0b000110],
    [0b111111, 0b110000, 0b110000, 0b111110, 0b000011, 0b000011, 0b000011, 0b110011, 0b011110],
    [0b011110, 0b110011, 0b110000, 0b111110, 0b110011, 0b110011, 0b110011, 0b110011, 0b011110],
    [0b111111, 0b110011, 0b000011, 0b000110, 0b001100, 0b001100, 0b011000, 0b011000, 0b011000],
    [0b011110, 0b110011, 0b110011, 0b011110, 0b011110, 0b110011, 0b110011, 0b110011, 0b011110],
    [0b011110, 0b110011, 0b110011, 0b110011, 0b011111, 0b000011, 0b000011, 0b110011, 0b011110],
    [0b000000, 0b000000, 0b000000, 0b000000, 0b111111, 0b111111, 0b000000, 0b000000, 0b000000],
];

fn glyph_index(c: char) -> usize {
    match c {
        '0'..='9' => (c as u8 - b'0') as usize,
        _ => 10,
    }
}

fn render_temp_icon(temp: Option<f64>, status: &str) -> Result<Icon, tray_icon::BadIcon> {
    const W: usize = 32;
    const H: usize = 32;
    let mut rgba = vec![0u8; W * H * 4];

    let bg: [u8; 4] = if status == "critical" {
        [185, 28, 28, 255]
    } else {
        match temp {
            None => [55, 65, 81, 255],
            Some(t) if t >= 55.0 => [185, 28, 28, 255],
            Some(t) if t >= 45.0 => [180, 83, 9, 255],
            Some(_) => [4, 120, 87, 255],
        }
    };

    let r = 4.0f32;
    for y in 0..H {
        for x in 0..W {
            let fx = x as f32 + 0.5;
            let fy = y as f32 + 0.5;
            let cx = fx.clamp(r, W as f32 - r);
            let cy = fy.clamp(r, H as f32 - r);
            if ((fx - cx).powi(2) + (fy - cy).powi(2)).sqrt() <= r {
                let idx = (y * W + x) * 4;
                rgba[idx..idx + 4].copy_from_slice(&bg);
            }
        }
    }

    let text = match temp {
        Some(t) => format!("{}", (t.round() as i64).clamp(0, 99)),
        None => "--".to_string(),
    };
    let chars: Vec<char> = text.chars().collect();
    let scale = 2usize;
    let char_w = 6 * scale;
    let char_h = 9 * scale;
    let gap = 2usize;
    let total_w = chars.len() * char_w + chars.len().saturating_sub(1) * gap;
    let start_x = W.saturating_sub(total_w) / 2;
    let start_y = H.saturating_sub(char_h) / 2;

    for (ci, ch) in chars.iter().enumerate() {
        let glyph = FONT_6X9[glyph_index(*ch)];
        let ox = start_x + ci * (char_w + gap);
        for (row, bits) in glyph.iter().enumerate() {
            for col in 0..6 {
                if (bits >> (5 - col)) & 1 == 1 {
                    for sy in 0..scale {
                        for sx in 0..scale {
                            let px = ox + col * scale + sx;
                            let py = start_y + row * scale + sy;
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

    Icon::from_rgba(rgba, W as u32, H as u32)
}

pub enum TrayAction {
    Show,
    Refresh,
    Quit,
}

pub struct TrayManager {
    icons: Vec<TrayIcon>,
    id_show: String,
    id_refresh: String,
    id_quit: String,
}

impl TrayManager {
    pub fn new() -> Self {
        Self {
            icons: Vec::new(),
            id_show: "show".into(),
            id_refresh: "refresh".into(),
            id_quit: "quit".into(),
        }
    }

    fn build_menu(&mut self) -> Menu {
        let menu = Menu::new();
        let show = MenuItem::new("Open DinoDisk", true, None);
        let refresh = MenuItem::new("Refresh Drives", true, None);
        let quit = MenuItem::new("Quit DinoDisk", true, None);
        self.id_show = show.id().0.clone();
        self.id_refresh = refresh.id().0.clone();
        self.id_quit = quit.id().0.clone();
        let _ = menu.append(&show);
        let _ = menu.append(&refresh);
        let _ = menu.append(&quit);
        menu
    }

    pub fn sync(&mut self, disks: &[DiskInfo], enabled: bool) {
        if !enabled {
            self.icons.clear();
            return;
        }

        // Rebuild if drive count changed
        if self.icons.len() != disks.len() {
            self.icons.clear();
            for d in disks {
                let menu = self.build_menu();
                let tooltip = format!(
                    "{}\nTemp: {} · Status: {}",
                    if d.model.is_empty() { &d.device } else { &d.model },
                    d.temperature.map(|t| format!("{t:.0}°C")).unwrap_or_else(|| "—".into()),
                    d.status
                );
                if let Ok(icon) = render_temp_icon(d.temperature, &d.status) {
                    if let Ok(t) = TrayIconBuilder::new()
                        .with_menu(Box::new(menu))
                        .with_tooltip(tooltip)
                        .with_icon(icon)
                        .build()
                    {
                        self.icons.push(t);
                    }
                }
            }
            return;
        }

        // Update existing tray icons in-place (no flicker!)
        for (tray, d) in self.icons.iter().zip(disks.iter()) {
            let tooltip = format!(
                "{}\nTemp: {} · Status: {}",
                if d.model.is_empty() { &d.device } else { &d.model },
                d.temperature.map(|t| format!("{t:.0}°C")).unwrap_or_else(|| "—".into()),
                d.status
            );
            let _ = tray.set_tooltip(Some(tooltip));
            if let Ok(icon) = render_temp_icon(d.temperature, &d.status) {
                let _ = tray.set_icon(Some(icon));
            }
        }
    }

    pub fn poll_action(&self) -> Option<TrayAction> {
        while let Ok(ev) = MenuEvent::receiver().try_recv() {
            if ev.id.0 == self.id_show {
                return Some(TrayAction::Show);
            } else if ev.id.0 == self.id_refresh {
                return Some(TrayAction::Refresh);
            } else if ev.id.0 == self.id_quit {
                return Some(TrayAction::Quit);
            }
        }
        while let Ok(ev) = TrayIconEvent::receiver().try_recv() {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = ev
            {
                return Some(TrayAction::Show);
            }
        }
        None
    }
}
