use eframe::egui::{self, Color32, CornerRadius, Margin, RichText, Stroke};
use std::collections::HashSet;
use std::sync::{mpsc, Arc, Mutex};

use crate::charts::{draw_sunburst, draw_treemap, RING_PALETTE};
use crate::health_ui::card_frame;
use crate::scanner::{
    cancel_scan, delete_paths_permanent, list_volumes, prune_paths, reveal_in_explorer, scan_path,
    trash_paths, LiveScanProgress, ScanResult, SpaceNode, VolumeInfo,
};
use crate::smart::format_bytes;
use crate::themes::Palette;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum VizMode {
    Sunburst,
    Treemap,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ListTab {
    Folder,
    Largest,
}

#[derive(Clone)]
pub struct CollectorItem {
    pub name: String,
    pub path: String,
    pub size: u64,
    pub is_dir: bool,
}

pub struct SpaceViewState {
    pub volumes: Vec<VolumeInfo>,
    pub custom_path: String,
    pub scanning: bool,
    pub scan_target: String,
    pub live_progress: Arc<Mutex<LiveScanProgress>>,
    pub rx: Option<mpsc::Receiver<Result<ScanResult, String>>>,
    pub result: Option<ScanResult>,
    pub current_path: String,
    pub viz: VizMode,
    pub list_tab: ListTab,
    pub collector: Vec<CollectorItem>,
    pub confirm_perm: bool,
    pub status_msg: Option<String>,
}

impl SpaceViewState {
    pub fn new() -> Self {
        Self {
            volumes: list_volumes(),
            custom_path: String::new(),
            scanning: false,
            scan_target: String::new(),
            live_progress: Arc::new(Mutex::new(LiveScanProgress::default())),
            rx: None,
            result: None,
            current_path: String::new(),
            viz: VizMode::Sunburst,
            list_tab: ListTab::Folder,
            collector: Vec::new(),
            confirm_perm: false,
            status_msg: None,
        }
    }

    pub fn start_scan(&mut self, target: String, ctx: egui::Context) {
        let clean = target.trim().to_string();
        if clean.is_empty() || self.scanning {
            return;
        }
        self.scanning = true;
        self.scan_target = clean.clone();
        self.status_msg = None;
        if let Ok(mut p) = self.live_progress.lock() {
            *p = LiveScanProgress {
                current_path: clean.clone(),
                ..Default::default()
            };
        }
        let prog = Arc::clone(&self.live_progress);
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        std::thread::spawn(move || {
            let res = scan_path(&clean, prog);
            let _ = tx.send(res);
            ctx.request_repaint();
        });
    }

    pub fn poll(&mut self) {
        if let Some(rx) = &self.rx {
            if let Ok(res) = rx.try_recv() {
                self.scanning = false;
                self.rx = None;
                match res {
                    Ok(r) => {
                        self.current_path = r.root.path.clone();
                        self.result = Some(r);
                        self.list_tab = ListTab::Folder;
                    }
                    Err(e) => {
                        self.status_msg = Some(e);
                    }
                }
            }
        }
    }

    fn stage(&mut self, item: CollectorItem) {
        if item.path.is_empty() {
            return;
        }
        if !self.collector.iter().any(|c| c.path == item.path) {
            self.collector.push(item);
        }
    }

    fn unstage(&mut self, path: &str) {
        self.collector.retain(|c| c.path != path);
    }

    fn apply_deleted(&mut self, deleted_paths: &[String]) {
        let set: HashSet<String> = deleted_paths.iter().cloned().collect();
        if let Some(res) = &mut self.result {
            if let Some(pruned) = prune_paths(&res.root, &set) {
                res.root = pruned;
            }
            res.largest_files.retain(|f| !set.contains(&f.path));
        }
        self.collector.retain(|c| !set.contains(&c.path));
        self.volumes = list_volumes();
    }
}

fn find_node<'a>(root: &'a SpaceNode, target: &str) -> Option<&'a SpaceNode> {
    if root.path == target {
        return Some(root);
    }
    for c in &root.children {
        if c.path == target {
            return Some(c);
        }
        if c.is_dir {
            if let Some(found) = find_node(c, target) {
                return Some(found);
            }
        }
    }
    None
}

fn build_trail<'a>(root: &'a SpaceNode, target: &str) -> Vec<&'a SpaceNode> {
    if root.path == target {
        return vec![root];
    }
    for c in &root.children {
        if c.path == target {
            return vec![root, c];
        }
        if c.is_dir {
            let sub = build_trail(c, target);
            if !sub.is_empty() {
                let mut v = vec![root];
                v.extend(sub);
                return v;
            }
        }
    }
    vec![]
}

pub fn draw_space_analyzer(ui: &mut egui::Ui, state: &mut SpaceViewState, pal: Palette) {
    state.poll();
    if state.scanning {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(120));
    }

    // Bottom Cleanup Collector Dock
    if state.result.is_some() || !state.collector.is_empty() {
        egui::TopBottomPanel::bottom("space_collector_dock")
            .frame(
                egui::Frame::new()
                    .fill(pal.card)
                    .stroke(Stroke::new(1.0, pal.border))
                    .inner_margin(Margin::symmetric(16, 10)),
            )
            .show_inside(ui, |ui| {
                if state.collector.is_empty() {
                    ui.label(
                        RichText::new("Cleanup Collector: click '+' on any folder or file to stage for safe Recycle Bin / Trash removal.")
                            .size(12.0)
                            .color(pal.fg_muted),
                    );
                } else {
                    let total_bytes: u64 = state.collector.iter().map(|c| c.size).sum();
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(format!(
                                "🗑 {} staged · {}",
                                state.collector.len(),
                                format_bytes(total_bytes)
                            ))
                            .size(12.5)
                            .strong()
                            .color(pal.primary),
                        );

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if !state.confirm_perm {
                                if ui
                                    .button(
                                        RichText::new("Permanent Delete")
                                            .size(12.0)
                                            .color(Color32::from_rgb(248, 113, 113)),
                                    )
                                    .clicked()
                                {
                                    state.confirm_perm = true;
                                }
                            } else if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("Confirm Permanent Delete")
                                            .size(12.0)
                                            .color(Color32::WHITE),
                                    )
                                    .fill(Color32::from_rgb(220, 38, 38)),
                                )
                                .clicked()
                            {
                                let paths: Vec<String> =
                                    state.collector.iter().map(|c| c.path.clone()).collect();
                                match delete_paths_permanent(&paths) {
                                    Ok(n) => {
                                        state.apply_deleted(&paths);
                                        state.confirm_perm = false;
                                        state.status_msg = Some(format!(
                                            "Permanently deleted {n} item(s) ({} freed)",
                                            format_bytes(total_bytes)
                                        ));
                                    }
                                    Err(e) => state.status_msg = Some(e),
                                }
                            }

                            let trash_btn = egui::Button::new(
                                RichText::new("Move to Trash")
                                    .size(12.0)
                                    .strong()
                                    .color(pal.primary_fg),
                            )
                            .fill(pal.primary);
                            if ui.add(trash_btn).clicked() {
                                let paths: Vec<String> =
                                    state.collector.iter().map(|c| c.path.clone()).collect();
                                match trash_paths(&paths) {
                                    Ok(n) => {
                                        state.apply_deleted(&paths);
                                        state.confirm_perm = false;
                                        state.status_msg = Some(format!(
                                            "Moved {n} item(s) to Recycle Bin / Trash ({} freed)",
                                            format_bytes(total_bytes)
                                        ));
                                    }
                                    Err(e) => state.status_msg = Some(e),
                                }
                            }

                            if ui.button("Clear").clicked() {
                                state.collector.clear();
                                state.confirm_perm = false;
                            }
                        });
                    });
                }
            });
    }

    egui::CentralPanel::default()
        .frame(egui::Frame::new().fill(pal.bg).inner_margin(Margin::same(18)))
        .show_inside(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                // Header + custom path scan input
                ui.horizontal_wrapped(|ui| {
                    ui.vertical(|ui| {
                        ui.label(RichText::new("Disk Space Analyzer").size(18.0).strong());
                        ui.label(
                            RichText::new("Parallel Rust filesystem scanner with interactive Sunburst & Treemap charts.")
                                .size(12.0)
                                .color(pal.fg_muted),
                        );
                    });

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if state.result.is_some() && ui.button("← All Drives").clicked() {
                            state.result = None;
                            state.current_path.clear();
                        }
                        if ui
                            .add_enabled(!state.scanning && !state.custom_path.trim().is_empty(), egui::Button::new("Scan"))
                            .clicked()
                        {
                            let p = state.custom_path.clone();
                            state.start_scan(p, ui.ctx().clone());
                        }
                        ui.add(
                            egui::TextEdit::singleline(&mut state.custom_path)
                                .desired_width(220.0)
                                .hint_text("Custom folder (e.g. C:\\Users)"),
                        );
                    });
                });

                ui.add_space(12.0);

                // Live scan progress banner
                if state.scanning {
                    card_frame(pal).show(ui, |ui| {
                        let p = state.live_progress.lock().map(|g| g.clone()).unwrap_or_default();
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.vertical(|ui| {
                                ui.label(
                                    RichText::new(format!("Scanning {}…", state.scan_target))
                                        .size(13.5)
                                        .strong(),
                                );
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&p.current_path)
                                            .monospace()
                                            .size(11.0)
                                            .color(pal.fg_muted),
                                    )
                                    .truncate(),
                                );
                            });
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.button("Cancel").clicked() {
                                    cancel_scan();
                                }
                                ui.label(
                                    RichText::new(format!(
                                        "{} files · {} folders · {}",
                                        p.files,
                                        p.dirs,
                                        format_bytes(p.bytes)
                                    ))
                                    .size(12.0)
                                    .strong(),
                                );
                            });
                        });
                    });
                    ui.add_space(10.0);
                }

                if let Some(msg) = state.status_msg.clone() {
                    card_frame(pal).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&msg).size(12.0));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.button("✕").clicked() {
                                    state.status_msg = None;
                                }
                            });
                        });
                    });
                    ui.add_space(10.0);
                }

                // Mounted Volume Cards
                if state.result.is_none() && !state.scanning {
                    let vols = state.volumes.clone();
                    let cols_count = (ui.available_width() / 320.0).floor().clamp(1.0, 3.0) as usize;
                    for row in vols.chunks(cols_count) {
                        ui.columns(cols_count, |cols| {
                            for (i, v) in row.iter().enumerate() {
                                let pct = if v.total_bytes > 0 {
                                    (v.used_bytes as f32 / v.total_bytes as f32).clamp(0.0, 1.0)
                                } else {
                                    0.0
                                };
                                card_frame(pal).show(&mut cols[i], |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new(format!("{} ({})", v.name, v.mount_point))
                                                .size(14.0)
                                                .strong(),
                                        );
                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            ui.label(
                                                RichText::new(format!("{:.0}%", pct * 100.0))
                                                    .size(12.0)
                                                    .strong()
                                                    .color(pal.primary),
                                            );
                                        });
                                    });
                                    ui.label(
                                        RichText::new(format!(
                                            "{}{}",
                                            if v.file_system.is_empty() { "Local Disk" } else { &v.file_system },
                                            if v.is_removable { " · Removable" } else { "" }
                                        ))
                                        .size(11.0)
                                        .color(pal.fg_muted),
                                    );
                                    ui.add_space(8.0);
                                    ui.add(egui::ProgressBar::new(pct).desired_height(7.0));
                                    ui.add_space(4.0);
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new(format!("{} used", format_bytes(v.used_bytes)))
                                                .size(11.0)
                                                .color(pal.fg_muted),
                                        );
                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            ui.label(
                                                RichText::new(format!(
                                                    "{} free of {}",
                                                    format_bytes(v.available_bytes),
                                                    format_bytes(v.total_bytes)
                                                ))
                                                .size(11.0)
                                                .color(pal.fg_muted),
                                            );
                                        });
                                    });
                                    ui.add_space(10.0);
                                    ui.horizontal(|ui| {
                                        let scan_btn = egui::Button::new(
                                            RichText::new("Analyze Space")
                                                .size(12.0)
                                                .strong()
                                                .color(pal.primary_fg),
                                        )
                                        .fill(pal.primary);
                                        if ui.add(scan_btn).clicked() {
                                            state.start_scan(v.mount_point.clone(), ui.ctx().clone());
                                        }
                                        if ui.button("Open").clicked() {
                                            reveal_in_explorer(&v.mount_point);
                                        }
                                    });
                                });
                            }
                        });
                        ui.add_space(10.0);
                    }
                    return;
                }

                // Scan Results: Breadcrumbs + Sunburst/Treemap + Ranked List
                let Some(res_clone) = state.result.clone() else {
                    return;
                };
                let active = find_node(&res_clone.root, &state.current_path)
                    .unwrap_or(&res_clone.root)
                    .clone();
                let trail_paths: Vec<(String, String)> = build_trail(&res_clone.root, &active.path)
                    .into_iter()
                    .map(|n| (n.name.clone(), n.path.clone()))
                    .collect();

                // Breadcrumbs bar
                card_frame(pal).show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        for (i, (name, path)) in trail_paths.iter().enumerate() {
                            if i > 0 {
                                ui.label(RichText::new("›").color(pal.fg_muted));
                            }
                            if ui.button(RichText::new(name).size(12.0)).clicked() {
                                state.current_path = path.clone();
                            }
                        }
                        ui.label(
                            RichText::new(format!(
                                "({} · {} files · {:.1}s)",
                                format_bytes(active.size),
                                active.file_count,
                                res_clone.elapsed_ms as f64 / 1000.0
                            ))
                            .size(11.0)
                            .color(pal.fg_muted),
                        );

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("Rescan").clicked() {
                                state.start_scan(res_clone.root.path.clone(), ui.ctx().clone());
                            }
                            for (mode, lbl) in [(VizMode::Treemap, "Treemap"), (VizMode::Sunburst, "Sunburst")] {
                                let act = state.viz == mode;
                                let b = egui::Button::new(
                                    RichText::new(lbl)
                                        .size(11.5)
                                        .color(if act { pal.primary_fg } else { pal.fg_muted }),
                                )
                                .fill(if act { pal.primary } else { pal.muted });
                                if ui.add(b).clicked() {
                                    state.viz = mode;
                                }
                            }
                            if !active.path.is_empty() {
                                if ui.button("Open").on_hover_text("Reveal in Explorer").clicked() {
                                    reveal_in_explorer(&active.path);
                                }
                                if ui.button("Copy Path").clicked() {
                                    ui.ctx().copy_text(active.path.clone());
                                    state.status_msg = Some(format!("Copied path: {}", active.path));
                                }
                            }
                        });
                    });
                });

                ui.add_space(12.0);

                // Split: Interactive Chart (left) + Ranked Explorer (right)
                ui.columns(2, |cols| {
                    card_frame(pal).show(&mut cols[0], |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(if state.viz == VizMode::Sunburst {
                                    "Radial Sunburst"
                                } else {
                                    "Proportional Treemap"
                                })
                                .size(13.5)
                                .strong(),
                            );
                            if trail_paths.len() > 1 {
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if ui.button("↑ Up").clicked() {
                                        state.current_path =
                                            trail_paths[trail_paths.len() - 2].1.clone();
                                    }
                                });
                            }
                        });
                        ui.add_space(6.0);
                        let clicked_path = match state.viz {
                            VizMode::Sunburst => draw_sunburst(ui, &active, pal),
                            VizMode::Treemap => draw_treemap(ui, &active, pal),
                        };
                        if let Some(p) = clicked_path {
                            state.current_path = p;
                        }
                    });

                    card_frame(pal).show(&mut cols[1], |ui| {
                        ui.horizontal(|ui| {
                            for (t, lbl) in [
                                (ListTab::Folder, format!("Current Folder ({})", active.children.len())),
                                (ListTab::Largest, format!("Largest Files ({})", res_clone.largest_files.len())),
                            ] {
                                let act = state.list_tab == t;
                                let b = egui::Button::new(
                                    RichText::new(lbl)
                                        .size(11.5)
                                        .color(if act { pal.primary_fg } else { pal.fg_muted }),
                                )
                                .fill(if act { pal.primary } else { pal.muted });
                                if ui.add(b).clicked() {
                                    state.list_tab = t;
                                }
                            }
                        });
                        ui.add_space(8.0);

                        egui::ScrollArea::vertical()
                            .max_height(392.0)
                            .auto_shrink([false, false])
                            .show(ui, |ui| match state.list_tab {
                                ListTab::Folder => {
                                    for (idx, item) in active.children.iter().enumerate() {
                                        let pct = if active.size > 0 {
                                            (item.size as f64 / active.size as f64) * 100.0
                                        } else {
                                            0.0
                                        };
                                        let col = RING_PALETTE[idx % RING_PALETTE.len()];
                                        let staged = state.collector.iter().any(|c| c.path == item.path);

                                        ui.horizontal(|ui| {
                                            ui.label(RichText::new("●").color(col));
                                            let prefix = if item.is_dir { "📁" } else { "📄" };
                                            let name_btn = ui.add(
                                                egui::Button::new(
                                                    RichText::new(format!("{prefix} {}", item.name)).size(12.0),
                                                )
                                                .frame(false),
                                            );
                                            if name_btn.clicked() && item.is_dir && !item.path.is_empty() {
                                                state.current_path = item.path.clone();
                                            }

                                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                if !item.path.is_empty() {
                                                    if ui.small_button("🗑").on_hover_text("Move to Trash").clicked() {
                                                        match trash_paths(&[item.path.clone()]) {
                                                            Ok(_) => {
                                                                state.apply_deleted(&[item.path.clone()]);
                                                                state.status_msg = Some(format!("Moved \"{}\" to Trash", item.name));
                                                            }
                                                            Err(e) => state.status_msg = Some(e),
                                                        }
                                                    }
                                                    if ui
                                                        .small_button(if staged { "✓" } else { "+" })
                                                        .on_hover_text("Stage in Cleanup Collector")
                                                        .clicked()
                                                    {
                                                        if staged {
                                                            state.unstage(&item.path);
                                                        } else {
                                                            state.stage(CollectorItem {
                                                                name: item.name.clone(),
                                                                path: item.path.clone(),
                                                                size: item.size,
                                                                is_dir: item.is_dir,
                                                            });
                                                        }
                                                    }
                                                    if ui.small_button("📂").on_hover_text("Reveal in Explorer").clicked() {
                                                        reveal_in_explorer(&item.path);
                                                    }
                                                    if ui.small_button("📋").on_hover_text("Copy Path").clicked() {
                                                        ui.ctx().copy_text(item.path.clone());
                                                        state.status_msg = Some(format!("Copied: {}", item.path));
                                                    }
                                                }
                                                ui.label(
                                                    RichText::new(format!("{:.1}%", pct))
                                                        .size(10.5)
                                                        .color(pal.fg_muted),
                                                );
                                                ui.label(
                                                    RichText::new(format_bytes(item.size))
                                                        .size(11.5)
                                                        .strong(),
                                                );
                                            });
                                        });
                                        ui.separator();
                                    }
                                }
                                ListTab::Largest => {
                                    for f in &res_clone.largest_files {
                                        let staged = state.collector.iter().any(|c| c.path == f.path);
                                        ui.horizontal(|ui| {
                                            ui.vertical(|ui| {
                                                ui.set_max_width((ui.available_width() - 150.0).max(100.0));
                                                ui.add(egui::Label::new(RichText::new(&f.name).size(12.0).strong()).truncate());
                                                ui.add(egui::Label::new(RichText::new(&f.path).monospace().size(10.0).color(pal.fg_muted)).truncate());
                                            });
                                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                if ui
                                                    .small_button(if staged { "✓" } else { "+" })
                                                    .on_hover_text("Stage in Cleanup Collector")
                                                    .clicked()
                                                {
                                                    if staged {
                                                        state.unstage(&f.path);
                                                    } else {
                                                        state.stage(CollectorItem {
                                                            name: f.name.clone(),
                                                            path: f.path.clone(),
                                                            size: f.size,
                                                            is_dir: false,
                                                        });
                                                    }
                                                }
                                                if ui.small_button("📂").on_hover_text("Reveal in Explorer").clicked() {
                                                    reveal_in_explorer(&f.path);
                                                }
                                                if ui.small_button("📋").on_hover_text("Copy Path").clicked() {
                                                    ui.ctx().copy_text(f.path.clone());
                                                    state.status_msg = Some(format!("Copied: {}", f.path));
                                                }
                                                ui.label(RichText::new(format_bytes(f.size)).size(11.5).strong());
                                            });
                                        });
                                        ui.separator();
                                    }
                                }
                            });
                    });
                });
            });
        });
}
