use eframe::egui::{self, CornerRadius, Margin, RichText, Stroke};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use crate::hds::{
    has_hds_database, import_hds_into, load_history, record_temps, TempHistory, TempSample,
};
use crate::health_ui::{draw_detail, draw_sidebar, HealthViewState};
use crate::smart::{scan_disks, smartctl_version, DiskInfo};
use crate::space_ui::{draw_space_analyzer, SpaceViewState};
use crate::themes::{active_palette, apply_egui_theme, THEMES};

#[derive(Clone, Copy, PartialEq, Eq)]
enum AppMode {
    Health,
    Space,
}

pub struct DinoDiskApp {
    mode: AppMode,
    theme_id: String,
    dark_mode: bool,
    auto_refresh: bool,
    sidebar_visible: bool,
    settings_open: bool,
    is_fullscreen: bool,

    disks: Vec<DiskInfo>,
    disk_loading: bool,
    disk_error: Option<String>,
    disk_rx: Option<mpsc::Receiver<Result<Vec<DiskInfo>, String>>>,
    last_scan: Instant,
    smartctl_ver: Option<String>,

    history: TempHistory,
    show_hds_prompt: bool,
    hds_prompt_handled: bool,
    import_note: Option<String>,

    health_state: HealthViewState,
    space_state: SpaceViewState,
}

impl DinoDiskApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let mut theme_id = "supabase".to_string();
        let mut dark_mode = true;
        let mut hds_prompt_handled = false;

        if let Some(storage) = cc.storage {
            if let Some(t) = storage.get_string("theme_id") {
                theme_id = t;
            }
            if let Some(dm) = storage.get_string("dark_mode") {
                dark_mode = dm != "false";
            }
            if let Some(h) = storage.get_string("hds_prompt_handled") {
                hds_prompt_handled = h == "true";
            }
        }

        let pal = active_palette(&theme_id, dark_mode);
        apply_egui_theme(&cc.egui_ctx, pal, dark_mode);

        let show_hds_prompt = !hds_prompt_handled && has_hds_database();

        let mut app = Self {
            mode: AppMode::Health,
            theme_id,
            dark_mode,
            auto_refresh: true,
            sidebar_visible: true,
            settings_open: false,
            is_fullscreen: false,
            disks: Vec::new(),
            disk_loading: false,
            disk_error: None,
            disk_rx: None,
            last_scan: Instant::now() - Duration::from_secs(60),
            smartctl_ver: None,
            history: load_history(),
            show_hds_prompt,
            hds_prompt_handled,
            import_note: None,
            health_state: HealthViewState::default(),
            space_state: SpaceViewState::new(),
        };

        app.trigger_disk_scan(cc.egui_ctx.clone());
        app
    }

    fn trigger_disk_scan(&mut self, ctx: egui::Context) {
        if self.disk_loading {
            return;
        }
        self.disk_loading = true;
        self.last_scan = Instant::now();
        let (tx, rx) = mpsc::channel();
        self.disk_rx = Some(rx);
        std::thread::spawn(move || {
            let res = scan_disks();
            let _ = tx.send(res);
            ctx.request_repaint();
        });
    }

    fn poll_disk_scan(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.disk_rx {
            if let Ok(res) = rx.try_recv() {
                self.disk_loading = false;
                self.disk_rx = None;
                match res {
                    Ok(disks) => {
                        self.disk_error = None;
                        record_temps(&mut self.history, &disks);
                        if self.health_state.selected >= disks.len() && !disks.is_empty() {
                            self.health_state.selected = disks.len() - 1;
                        }
                        self.disks = disks;
                        if self.smartctl_ver.is_none() {
                            self.smartctl_ver = smartctl_version();
                        }
                    }
                    Err(e) => {
                        self.disk_error = Some(e);
                    }
                }
            }
        }

        if self.auto_refresh && !self.disk_loading && self.last_scan.elapsed() >= Duration::from_secs(15) {
            self.trigger_disk_scan(ctx.clone());
        }
    }

    fn run_hds_import(&mut self) {
        match import_hds_into(&mut self.history) {
            Ok(n) => {
                self.import_note = Some(if n > 0 {
                    format!("Imported {n} days of HDS history")
                } else {
                    "No new HDS history found".into()
                });
                self.show_hds_prompt = false;
                self.hds_prompt_handled = true;
            }
            Err(e) => {
                self.import_note = Some(e);
            }
        }
    }
}

impl eframe::App for DinoDiskApp {
    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        storage.set_string("theme_id", self.theme_id.clone());
        storage.set_string("dark_mode", self.dark_mode.to_string());
        storage.set_string("hds_prompt_handled", self.hds_prompt_handled.to_string());
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_disk_scan(ctx);
        ctx.request_repaint_after(Duration::from_secs(2));

        // F11 fullscreen toggle
        if ctx.input(|i| i.key_pressed(egui::Key::F11)) {
            self.is_fullscreen = !self.is_fullscreen;
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.is_fullscreen));
        }

        let pal = active_palette(&self.theme_id, self.dark_mode);
        apply_egui_theme(ctx, pal, self.dark_mode);

        // Top Navigation Bar
        egui::TopBottomPanel::top("top_bar")
            .exact_height(48.0)
            .frame(
                egui::Frame::new()
                    .fill(pal.sidebar)
                    .stroke(Stroke::new(1.0, pal.border))
                    .inner_margin(Margin::symmetric(14, 8)),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    if self.mode == AppMode::Health {
                        if ui
                            .button(if self.sidebar_visible { "◧" } else { "☰" })
                            .on_hover_text("Toggle drives sidebar")
                            .clicked()
                        {
                            self.sidebar_visible = !self.sidebar_visible;
                        }
                    }

                    ui.label(RichText::new("DinoDisk").size(16.0).strong().color(pal.fg));
                    ui.label(
                        RichText::new("Native Rust")
                            .size(10.5)
                            .color(pal.primary),
                    );

                    ui.add_space(10.0);

                    // Health | Space mode switcher
                    for (m, lbl) in [(AppMode::Health, "Health"), (AppMode::Space, "Space")] {
                        let active = self.mode == m;
                        let btn = egui::Button::new(
                            RichText::new(lbl)
                                .size(12.5)
                                .strong()
                                .color(if active { pal.primary_fg } else { pal.fg_muted }),
                        )
                        .fill(if active { pal.primary } else { pal.muted })
                        .corner_radius(CornerRadius::same(7));
                        if ui.add(btn).clicked() {
                            self.mode = m;
                        }
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("⚙ Settings").clicked() {
                            self.settings_open = !self.settings_open;
                        }
                        if ui
                            .button(if self.is_fullscreen { "🗗" } else { "⛶" })
                            .on_hover_text("Fullscreen (F11)")
                            .clicked()
                        {
                            self.is_fullscreen = !self.is_fullscreen;
                            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.is_fullscreen));
                        }
                        if ui
                            .add_enabled(!self.disk_loading, egui::Button::new("↻ Refresh"))
                            .clicked()
                        {
                            self.trigger_disk_scan(ctx.clone());
                        }
                        if ui
                            .button(if self.dark_mode { "☀" } else { "🌙" })
                            .on_hover_text("Toggle Light / Dark mode")
                            .clicked()
                        {
                            self.dark_mode = !self.dark_mode;
                        }

                        // Quick Theme selector combo
                        let current_name = THEMES
                            .iter()
                            .find(|t| t.id == self.theme_id)
                            .map(|t| t.name)
                            .unwrap_or("Theme");
                        egui::ComboBox::from_id_salt("theme_picker")
                            .selected_text(RichText::new(current_name).size(12.0))
                            .width(128.0)
                            .show_ui(ui, |ui| {
                                for t in THEMES {
                                    ui.selectable_value(&mut self.theme_id, t.id.to_string(), t.name);
                                }
                            });
                    });
                });
            });

        // One-time HDS auto-import banner
        if self.show_hds_prompt {
            egui::TopBottomPanel::top("hds_prompt_bar")
                .frame(
                    egui::Frame::new()
                        .fill(pal.primary.gamma_multiply(0.16))
                        .stroke(Stroke::new(1.0, pal.primary.gamma_multiply(0.45)))
                        .inner_margin(Margin::symmetric(14, 6)),
                )
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Hard Disk Sentinel history detected (HDSentinel.sta). Import historical drive temperatures?")
                                .size(12.0),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("Not Now").clicked() {
                                self.show_hds_prompt = false;
                                self.hds_prompt_handled = true;
                            }
                            let imp_btn = egui::Button::new(
                                RichText::new("Import Now").size(12.0).color(pal.primary_fg),
                            )
                            .fill(pal.primary);
                            if ui.add(imp_btn).clicked() {
                                self.run_hds_import();
                            }
                        });
                    });
                });
        }

        // Bottom Status Footer
        egui::TopBottomPanel::bottom("footer_bar")
            .exact_height(26.0)
            .frame(
                egui::Frame::new()
                    .fill(pal.sidebar)
                    .stroke(Stroke::new(1.0, pal.border))
                    .inner_margin(Margin::symmetric(14, 4)),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.label(
                        RichText::new(format!(
                            "{} drive{} · {}",
                            self.disks.len(),
                            if self.disks.len() == 1 { "" } else { "s" },
                            self.smartctl_ver.as_deref().unwrap_or("smartctl")
                        ))
                        .size(11.0)
                        .color(pal.fg_muted),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new("Pure Native Rust (egui) · Press F11 for fullscreen")
                                .size(11.0)
                                .color(pal.fg_muted),
                        );
                    });
                });
            });

        // Main Mode Content
        match self.mode {
            AppMode::Health => {
                if self.sidebar_visible {
                    egui::SidePanel::left("drives_sidebar")
                        .resizable(true)
                        .default_width(310.0)
                        .width_range(240.0..=460.0)
                        .frame(
                            egui::Frame::new()
                                .fill(pal.sidebar)
                                .stroke(Stroke::new(1.0, pal.border))
                                .inner_margin(Margin::same(12)),
                        )
                        .show(ctx, |ui| {
                            draw_sidebar(
                                ui,
                                &self.disks,
                                &self.history,
                                &mut self.health_state,
                                self.disk_loading,
                                self.disk_error.as_deref(),
                                pal,
                            );
                        });
                }

                egui::CentralPanel::default()
                    .frame(egui::Frame::new().fill(pal.bg).inner_margin(Margin::same(18)))
                    .show(ctx, |ui| {
                        if let Some(disk) = self.disks.get(self.health_state.selected).cloned() {
                            let samples: &[TempSample] = self
                                .history
                                .get(&disk.history_key())
                                .map(|v| v.as_slice())
                                .unwrap_or(&[]);
                            draw_detail(ui, &disk, samples, &mut self.health_state, pal);
                        } else if !self.disk_loading {
                            ui.centered_and_justified(|ui| {
                                ui.label(
                                    RichText::new(
                                        self.disk_error
                                            .as_deref()
                                            .unwrap_or("No drives detected — click Refresh."),
                                    )
                                    .color(pal.fg_muted),
                                );
                            });
                        }
                    });
            }
            AppMode::Space => {
                egui::CentralPanel::default()
                    .frame(egui::Frame::new().fill(pal.bg))
                    .show(ctx, |ui| {
                        draw_space_analyzer(ui, &mut self.space_state, pal);
                    });
            }
        }

        // Settings Modal Window
        if self.settings_open {
            let mut open = self.settings_open;
            egui::Window::new("Settings")
                .open(&mut open)
                .resizable(false)
                .collapsible(false)
                .default_width(380.0)
                .show(ctx, |ui| {
                    ui.heading("Monitoring");
                    ui.checkbox(&mut self.auto_refresh, "Auto-refresh drive sensors every 15s");
                    ui.add_space(10.0);

                    ui.heading("Appearance");
                    ui.horizontal(|ui| {
                        ui.label("Mode:");
                        ui.selectable_value(&mut self.dark_mode, true, "Dark");
                        ui.selectable_value(&mut self.dark_mode, false, "Light");
                    });
                    ui.add_space(10.0);

                    ui.heading("Hard Disk Sentinel Import");
                    ui.label(
                        RichText::new("Import daily temperature history from HDSentinel.sta.")
                            .size(12.0)
                            .color(pal.fg_muted),
                    );
                    ui.add_space(4.0);
                    if ui.button("Import HDS History").clicked() {
                        self.run_hds_import();
                    }
                    if let Some(note) = &self.import_note {
                        ui.add_space(4.0);
                        ui.label(RichText::new(note).size(11.5).color(pal.primary));
                    }
                });
            self.settings_open = open;
        }
    }
}
