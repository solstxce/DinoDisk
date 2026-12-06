use eframe::egui::{self, Color32, CornerRadius, Stroke};

#[derive(Clone, Copy)]
pub struct Palette {
    pub bg: Color32,
    pub sidebar: Color32,
    pub card: Color32,
    pub muted: Color32,
    pub border: Color32,
    pub fg: Color32,
    pub fg_muted: Color32,
    pub primary: Color32,
    pub primary_fg: Color32,
    pub radius: u8,
}

#[derive(Clone, Copy)]
pub struct ThemeDef {
    pub id: &'static str,
    pub name: &'static str,
    pub dark: Palette,
    pub light: Palette,
}

const fn hex(c: u32) -> Color32 {
    Color32::from_rgb(((c >> 16) & 0xFF) as u8, ((c >> 8) & 0xFF) as u8, (c & 0xFF) as u8)
}

pub const THEMES: &[ThemeDef] = &[
    ThemeDef {
        id: "supabase",
        name: "Supabase",
        dark: Palette {
            bg: hex(0x0f1214),
            sidebar: hex(0x13171a),
            card: hex(0x191f24),
            muted: hex(0x222a30),
            border: hex(0x2a353d),
            fg: hex(0xf1f5f9),
            fg_muted: hex(0x94a3b8),
            primary: hex(0x3ecf8e),
            primary_fg: hex(0x091a12),
            radius: 10,
        },
        light: Palette {
            bg: hex(0xf8faf9),
            sidebar: hex(0xf1f5f3),
            card: hex(0xffffff),
            muted: hex(0xeaf0ed),
            border: hex(0xd5e0da),
            fg: hex(0x111827),
            fg_muted: hex(0x64748b),
            primary: hex(0x10b981),
            primary_fg: hex(0xffffff),
            radius: 10,
        },
    },
    ThemeDef {
        id: "modern-minimal",
        name: "Modern Minimal",
        dark: Palette {
            bg: hex(0x141416),
            sidebar: hex(0x18181b),
            card: hex(0x1f1f23),
            muted: hex(0x27272a),
            border: hex(0x323238),
            fg: hex(0xfafafa),
            fg_muted: hex(0xa1a1aa),
            primary: hex(0x3b82f6),
            primary_fg: hex(0xffffff),
            radius: 8,
        },
        light: Palette {
            bg: hex(0xfafafa),
            sidebar: hex(0xf4f4f5),
            card: hex(0xffffff),
            muted: hex(0xededf0),
            border: hex(0xe4e4e7),
            fg: hex(0x18181b),
            fg_muted: hex(0x71717a),
            primary: hex(0x2563eb),
            primary_fg: hex(0xffffff),
            radius: 8,
        },
    },
    ThemeDef {
        id: "claude",
        name: "Claude",
        dark: Palette {
            bg: hex(0x211f1c),
            sidebar: hex(0x262420),
            card: hex(0x2d2a25),
            muted: hex(0x36322c),
            border: hex(0x454038),
            fg: hex(0xf5f2eb),
            fg_muted: hex(0xb5aea2),
            primary: hex(0xd97757),
            primary_fg: hex(0x1a1310),
            radius: 10,
        },
        light: Palette {
            bg: hex(0xfaf8f4),
            sidebar: hex(0xf3efe6),
            card: hex(0xffffff),
            muted: hex(0xeee8dc),
            border: hex(0xe0d8c8),
            fg: hex(0x262420),
            fg_muted: hex(0x736c61),
            primary: hex(0xc96442),
            primary_fg: hex(0xffffff),
            radius: 10,
        },
    },
    ThemeDef {
        id: "catppuccin",
        name: "Catppuccin",
        dark: Palette {
            bg: hex(0x1e1e2e),
            sidebar: hex(0x181825),
            card: hex(0x252538),
            muted: hex(0x313244),
            border: hex(0x45475a),
            fg: hex(0xcdd6f4),
            fg_muted: hex(0xa6adc8),
            primary: hex(0xcba6f7),
            primary_fg: hex(0x1e1e2e),
            radius: 12,
        },
        light: Palette {
            bg: hex(0xeff1f5),
            sidebar: hex(0xe6e9ef),
            card: hex(0xfafbfd),
            muted: hex(0xdce0e8),
            border: hex(0xccd0da),
            fg: hex(0x4c4f69),
            fg_muted: hex(0x6c6f85),
            primary: hex(0x8839ef),
            primary_fg: hex(0xffffff),
            radius: 12,
        },
    },
    ThemeDef {
        id: "amethyst-haze",
        name: "Amethyst Haze",
        dark: Palette {
            bg: hex(0x16131f),
            sidebar: hex(0x1b1726),
            card: hex(0x231e30),
            muted: hex(0x2c263d),
            border: hex(0x3c3452),
            fg: hex(0xf3effa),
            fg_muted: hex(0xa89ec2),
            primary: hex(0xa78bfa),
            primary_fg: hex(0x151024),
            radius: 10,
        },
        light: Palette {
            bg: hex(0xf9f7fd),
            sidebar: hex(0xf2eefb),
            card: hex(0xffffff),
            muted: hex(0xebe4f8),
            border: hex(0xdad0f0),
            fg: hex(0x231b35),
            fg_muted: hex(0x6b5f85),
            primary: hex(0x7c3aed),
            primary_fg: hex(0xffffff),
            radius: 10,
        },
    },
    ThemeDef {
        id: "cyberpunk",
        name: "Cyberpunk",
        dark: Palette {
            bg: hex(0x0d0b1a),
            sidebar: hex(0x120f24),
            card: hex(0x1a1533),
            muted: hex(0x241d45),
            border: hex(0x3c2c6b),
            fg: hex(0xf5f3ff),
            fg_muted: hex(0xa59bc9),
            primary: hex(0xff2a85),
            primary_fg: hex(0xffffff),
            radius: 6,
        },
        light: Palette {
            bg: hex(0xfcf7fb),
            sidebar: hex(0xf5eaf4),
            card: hex(0xffffff),
            muted: hex(0xf0e0ef),
            border: hex(0xe0c8df),
            fg: hex(0x1e1633),
            fg_muted: hex(0x6b5b85),
            primary: hex(0xe11d74),
            primary_fg: hex(0xffffff),
            radius: 6,
        },
    },
    ThemeDef {
        id: "vercel",
        name: "Vercel",
        dark: Palette {
            bg: hex(0x000000),
            sidebar: hex(0x0a0a0a),
            card: hex(0x111111),
            muted: hex(0x1a1a1a),
            border: hex(0x262626),
            fg: hex(0xffffff),
            fg_muted: hex(0x888888),
            primary: hex(0xffffff),
            primary_fg: hex(0x000000),
            radius: 8,
        },
        light: Palette {
            bg: hex(0xffffff),
            sidebar: hex(0xfafafa),
            card: hex(0xffffff),
            muted: hex(0xf2f2f2),
            border: hex(0xe5e5e5),
            fg: hex(0x000000),
            fg_muted: hex(0x666666),
            primary: hex(0x000000),
            primary_fg: hex(0xffffff),
            radius: 8,
        },
    },
    ThemeDef {
        id: "twitter",
        name: "Twitter / X",
        dark: Palette {
            bg: hex(0x000000),
            sidebar: hex(0x0d1014),
            card: hex(0x16181c),
            muted: hex(0x202327),
            border: hex(0x2f3336),
            fg: hex(0xe7e9ea),
            fg_muted: hex(0x71767b),
            primary: hex(0x1d9bf0),
            primary_fg: hex(0xffffff),
            radius: 12,
        },
        light: Palette {
            bg: hex(0xffffff),
            sidebar: hex(0xf7f9f9),
            card: hex(0xffffff),
            muted: hex(0xeff3f4),
            border: hex(0xdce3e6),
            fg: hex(0x0f1419),
            fg_muted: hex(0x536471),
            primary: hex(0x1d9bf0),
            primary_fg: hex(0xffffff),
            radius: 12,
        },
    },
    ThemeDef {
        id: "ocean-breeze",
        name: "Ocean Breeze",
        dark: Palette {
            bg: hex(0x0c171e),
            sidebar: hex(0x101e27),
            card: hex(0x162733),
            muted: hex(0x1d3342),
            border: hex(0x294456),
            fg: hex(0xeef8fc),
            fg_muted: hex(0x8fb0c4),
            primary: hex(0x06b6d4),
            primary_fg: hex(0x071a21),
            radius: 10,
        },
        light: Palette {
            bg: hex(0xf4fafc),
            sidebar: hex(0xeaf5f8),
            card: hex(0xffffff),
            muted: hex(0xdfeff4),
            border: hex(0xc5e1ea),
            fg: hex(0x0f2530),
            fg_muted: hex(0x537382),
            primary: hex(0x0891b2),
            primary_fg: hex(0xffffff),
            radius: 10,
        },
    },
    ThemeDef {
        id: "doom-64",
        name: "Doom 64",
        dark: Palette {
            bg: hex(0x141212),
            sidebar: hex(0x1a1717),
            card: hex(0x221e1e),
            muted: hex(0x2c2626),
            border: hex(0x453838),
            fg: hex(0xf2e8e8),
            fg_muted: hex(0xa89696),
            primary: hex(0xdc2626),
            primary_fg: hex(0xffffff),
            radius: 2,
        },
        light: Palette {
            bg: hex(0xf6f3f2),
            sidebar: hex(0xede7e5),
            card: hex(0xfcfafa),
            muted: hex(0xe5ddd9),
            border: hex(0xd1c5c0),
            fg: hex(0x211a1a),
            fg_muted: hex(0x6e5d5d),
            primary: hex(0xb91c1c),
            primary_fg: hex(0xffffff),
            radius: 2,
        },
    },
    ThemeDef {
        id: "neo-brutalism",
        name: "Neo Brutalism",
        dark: Palette {
            bg: hex(0x121212),
            sidebar: hex(0x181818),
            card: hex(0x1f1f1f),
            muted: hex(0x2a2a2a),
            border: hex(0x525252),
            fg: hex(0xffffff),
            fg_muted: hex(0xb0b0b0),
            primary: hex(0xfacc15),
            primary_fg: hex(0x121212),
            radius: 0,
        },
        light: Palette {
            bg: hex(0xfffef5),
            sidebar: hex(0xf7f4e4),
            card: hex(0xffffff),
            muted: hex(0xf0ecd8),
            border: hex(0x181818),
            fg: hex(0x0a0a0a),
            fg_muted: hex(0x525252),
            primary: hex(0xef4444),
            primary_fg: hex(0xffffff),
            radius: 0,
        },
    },
    ThemeDef {
        id: "solar-dusk",
        name: "Solar Dusk",
        dark: Palette {
            bg: hex(0x1c1510),
            sidebar: hex(0x221a14),
            card: hex(0x2b2018),
            muted: hex(0x36281e),
            border: hex(0x4d392b),
            fg: hex(0xfaf0e6),
            fg_muted: hex(0xbfa693),
            primary: hex(0xf97316),
            primary_fg: hex(0x1a0e05),
            radius: 10,
        },
        light: Palette {
            bg: hex(0xfefaf6),
            sidebar: hex(0xf8f0e6),
            card: hex(0xffffff),
            muted: hex(0xf2e6d8),
            border: hex(0xe3d1be),
            fg: hex(0x291c12),
            fg_muted: hex(0x785f4b),
            primary: hex(0xea580c),
            primary_fg: hex(0xffffff),
            radius: 10,
        },
    },
];

pub fn active_palette(theme_id: &str, dark_mode: bool) -> Palette {
    let def = THEMES.iter().find(|t| t.id == theme_id).unwrap_or(&THEMES[0]);
    if dark_mode { def.dark } else { def.light }
}

pub fn apply_egui_theme(ctx: &egui::Context, pal: Palette, dark_mode: bool) {
    let mut visuals = if dark_mode {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };

    let cr = CornerRadius::same(pal.radius);
    visuals.window_fill = pal.bg;
    visuals.panel_fill = pal.bg;
    visuals.faint_bg_color = pal.card;
    visuals.extreme_bg_color = pal.muted;
    visuals.override_text_color = Some(pal.fg);
    visuals.window_stroke = Stroke::new(1.0, pal.border);
    visuals.window_corner_radius = cr;
    visuals.menu_corner_radius = cr;

    visuals.widgets.noninteractive.bg_fill = pal.card;
    visuals.widgets.noninteractive.weak_bg_fill = pal.card;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, pal.border);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, pal.fg);
    visuals.widgets.noninteractive.corner_radius = cr;

    visuals.widgets.inactive.bg_fill = pal.muted;
    visuals.widgets.inactive.weak_bg_fill = pal.muted;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, pal.border);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, pal.fg);
    visuals.widgets.inactive.corner_radius = cr;

    visuals.widgets.hovered.bg_fill = pal.card;
    visuals.widgets.hovered.weak_bg_fill = pal.card;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, pal.primary);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, pal.fg);
    visuals.widgets.hovered.corner_radius = cr;

    visuals.widgets.active.bg_fill = pal.primary;
    visuals.widgets.active.weak_bg_fill = pal.primary;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, pal.primary);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, pal.primary_fg);
    visuals.widgets.active.corner_radius = cr;

    visuals.selection.bg_fill = pal.primary.gamma_multiply(0.28);
    visuals.selection.stroke = Stroke::new(1.0, pal.primary);

    ctx.set_visuals(visuals);
}

pub fn thermal_color(temp: Option<f64>) -> Color32 {
    match temp {
        None => Color32::from_rgb(113, 113, 122),
        Some(t) if t >= 55.0 => Color32::from_rgb(248, 113, 113),
        Some(t) if t >= 45.0 => Color32::from_rgb(251, 191, 36),
        Some(_) => Color32::from_rgb(52, 211, 153),
    }
}

pub fn status_color(status: &str) -> Color32 {
    match status {
        "good" => Color32::from_rgb(52, 211, 153),
        "warning" => Color32::from_rgb(251, 191, 36),
        "critical" => Color32::from_rgb(248, 113, 113),
        _ => Color32::from_rgb(148, 163, 184),
    }
}
