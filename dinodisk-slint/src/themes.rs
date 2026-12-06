use serde::{Deserialize, Serialize};
use slint::Color;
use std::fs;
use std::path::Path;

pub use crate::tweakcn_presets::TWEAKCN_THEMES;

#[derive(Clone, Copy)]
pub struct ThemeDef {
    pub id: &'static str,
    pub name: &'static str,
    pub font_sans: &'static str,
    pub swatches: [(u8, u8, u8); 3],
    pub dark: Palette,
    pub light: Palette,
}

#[derive(Clone, Copy)]
pub struct Palette {
    pub bg: (u8, u8, u8),
    pub topbar: (u8, u8, u8),
    pub sidebar: (u8, u8, u8),
    pub card: (u8, u8, u8),
    pub card_hover: (u8, u8, u8),
    pub card_selected: (u8, u8, u8),
    pub recessed: (u8, u8, u8),
    pub border: (u8, u8, u8),
    pub border_strong: (u8, u8, u8),
    pub text: (u8, u8, u8),
    pub text_muted: (u8, u8, u8),
    pub text_dim: (u8, u8, u8),
    pub primary: (u8, u8, u8),
    pub primary_fg: (u8, u8, u8),
    pub accent: (u8, u8, u8),
    pub good: (u8, u8, u8),
    pub warn: (u8, u8, u8),
    pub crit: (u8, u8, u8),
    pub radius_card: f32,
    pub radius_sm: f32,
    pub border_w: f32,
    pub shadow_x: f32,
    pub shadow_y: f32,
    pub shadow_blur: f32,
    pub shadow_rgba: (u8, u8, u8, u8),
}

#[derive(Serialize, Deserialize, Clone)]
pub struct UserSettings {
    pub theme_id: String,
    pub is_dark: bool,
    pub refresh_secs: u64,
    pub tray_enabled: bool,
}

impl Default for UserSettings {
    fn default() -> Self {
        Self {
            theme_id: "graphite".into(),
            is_dark: true,
            refresh_secs: 15,
            tray_enabled: true,
        }
    }
}

impl UserSettings {
    pub fn load(dir: &Path) -> Self {
        let p = dir.join("slint-settings.json");
        fs::read_to_string(p)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, dir: &Path) {
        let p = dir.join("slint-settings.json");
        if let Ok(s) = serde_json::to_string_pretty(self) {
            let _ = fs::write(p, s);
        }
    }

    pub fn theme_index(&self) -> usize {
        TWEAKCN_THEMES
            .iter()
            .position(|t| t.id == self.theme_id)
            .unwrap_or(0)
    }
}

pub fn rgb(c: (u8, u8, u8)) -> Color {
    Color::from_rgb_u8(c.0, c.1, c.2)
}

pub fn rgba(c: (u8, u8, u8), a: u8) -> Color {
    Color::from_argb_u8(a, c.0, c.1, c.2)
}
