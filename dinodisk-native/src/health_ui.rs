use eframe::egui::{self, Color32, CornerRadius, Margin, RichText, Stroke};

use crate::charts::{draw_arc_gauge, draw_sparkline, draw_temp_area_chart, TempRange};
use crate::hds::{TempHistory, TempSample};
use crate::smart::{
    format_capacity, format_hours, format_nvme_units, restart_as_admin, run_self_test, DiskInfo,
};
use crate::themes::{status_color, thermal_color, Palette};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DetailTab {
    Overview,
    Temperature,
    Attributes,
    Nvme,
    Tests,
}

pub struct HealthViewState {
    pub selected: usize,
    pub tab: DetailTab,
    pub temp_range: TempRange,
    pub test_output: Option<String>,
    pub test_busy: bool,
}

impl Default for HealthViewState {
    fn default() -> Self {
        Self {
            selected: 0,
            tab: DetailTab::Overview,
            temp_range: TempRange::All,
            test_output: None,
            test_busy: false,
        }
    }
}

pub fn card_frame(pal: Palette) -> egui::Frame {
    egui::Frame::new()
        .fill(pal.card)
        .stroke(Stroke::new(1.0, pal.border))
        .corner_radius(CornerRadius::same(pal.radius))
        .inner_margin(Margin::same(14))
}

pub fn draw_sidebar(
    ui: &mut egui::Ui,
    disks: &[DiskInfo],
    history: &TempHistory,
    state: &mut HealthViewState,
    loading: bool,
    error: Option<&str>,
    pal: Palette,
) {
    // Sidebar header
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("DRIVES")
                .size(11.0)
                .strong()
                .color(pal.fg_muted),
        );
        egui::Frame::new()
            .fill(pal.muted)
            .corner_radius(CornerRadius::same(5))
            .inner_margin(Margin::symmetric(6, 1))
            .show(ui, |ui| {
                ui.label(RichText::new(disks.len().to_string()).size(10.5).strong());
            });

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let crit = disks.iter().filter(|d| d.status == "critical").count();
            let warn = disks.iter().filter(|d| d.status == "warning").count();
            let good = disks.iter().filter(|d| d.status == "good").count();
            if crit > 0 {
                ui.label(RichText::new(format!("● {crit}")).size(11.0).color(status_color("critical")));
            }
            if warn > 0 {
                ui.label(RichText::new(format!("● {warn}")).size(11.0).color(status_color("warning")));
            }
            if good > 0 {
                ui.label(RichText::new(format!("● {good}")).size(11.0).color(status_color("good")));
            }
        });
    });

    ui.separator();

    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        if loading && disks.is_empty() {
            ui.add_space(16.0);
            ui.label(RichText::new("Scanning connected drives…").color(pal.fg_muted));
            return;
        }

        for (i, disk) in disks.iter().enumerate() {
            let selected = state.selected == i;
            let samples: &[TempSample] = history
                .get(&disk.history_key())
                .map(|v| v.as_slice())
                .unwrap_or(&[]);

            let frame = egui::Frame::new()
                .fill(if selected { pal.card } else { pal.card.gamma_multiply(0.65) })
                .stroke(Stroke::new(
                    if selected { 1.5 } else { 1.0 },
                    if selected { pal.primary } else { pal.border },
                ))
                .corner_radius(CornerRadius::same(pal.radius))
                .inner_margin(Margin::same(11));

            let resp = frame
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());

                    // Top row: Name + Temperature pill
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.set_max_width((ui.available_width() - 56.0).max(80.0));
                            ui.add(
                                egui::Label::new(
                                    RichText::new(disk.display_name()).size(13.0).strong(),
                                )
                                .truncate(),
                            );
                            ui.add(
                                egui::Label::new(
                                    RichText::new(format!(
                                        "{} · {} · {}",
                                        disk.drive_type_label(),
                                        format_capacity(disk.capacity_bytes),
                                        disk.device
                                    ))
                                    .size(11.0)
                                    .color(pal.fg_muted),
                                )
                                .truncate(),
                            );
                        });

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                            let tc = thermal_color(disk.temperature);
                            let t_str = match disk.temperature {
                                Some(t) => format!("{}°C", t.round() as i64),
                                None => "—".into(),
                            };
                            egui::Frame::new()
                                .fill(tc.gamma_multiply(0.18))
                                .stroke(Stroke::new(1.0, tc.gamma_multiply(0.5)))
                                .corner_radius(CornerRadius::same(6))
                                .inner_margin(Margin::symmetric(7, 2))
                                .show(ui, |ui| {
                                    ui.label(RichText::new(t_str).size(11.5).strong().color(tc));
                                });
                        });
                    });

                    ui.add_space(4.0);
                    draw_sparkline(ui, samples, disk.temperature, pal);
                    ui.add_space(3.0);

                    // Footer row: Status + Power-on hours
                    ui.horizontal(|ui| {
                        let sc = status_color(&disk.status);
                        let lbl = match disk.status.as_str() {
                            "good" => "Healthy",
                            "warning" => "Warning",
                            "critical" => "Critical",
                            _ => "Unknown",
                        };
                        ui.label(RichText::new(format!("● {lbl}")).size(11.0).color(sc));
                        if let Some(nvme) = &disk.nvme {
                            if let Some(wear) = nvme.percentage_used {
                                ui.label(
                                    RichText::new(format!("· {}% wear", wear.round() as i64))
                                        .size(10.5)
                                        .color(pal.fg_muted),
                                );
                            }
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                RichText::new(format_hours(disk.power_on_hours))
                                    .size(11.0)
                                    .color(pal.fg_muted),
                            );
                        });
                    });
                })
                .response
                .interact(egui::Sense::click());

            if resp.clicked() {
                state.selected = i;
                state.test_output = None;
            }
            ui.add_space(8.0);
        }

        if let Some(err) = error {
            egui::Frame::new()
                .fill(Color32::from_rgba_unmultiplied(239, 68, 68, 25))
                .stroke(Stroke::new(1.0, Color32::from_rgb(239, 68, 68)))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::same(10))
                .show(ui, |ui| {
                    ui.label(RichText::new(err).size(11.5).color(Color32::from_rgb(248, 113, 113)));
                });
        }
    });
}

fn spec_row(ui: &mut egui::Ui, label: &str, value: &str, pal: Palette, highlight: Option<Color32>) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).size(12.5).color(pal.fg_muted));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.add(
                egui::Label::new(
                    RichText::new(value)
                        .size(12.5)
                        .strong()
                        .color(highlight.unwrap_or(pal.fg)),
                )
                .truncate(),
            );
        });
    });
    ui.add_space(2.0);
}

fn kpi_card(ui: &mut egui::Ui, label: &str, value: &str, sub: &str, accent: Color32, pal: Palette) {
    card_frame(pal).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(RichText::new(label).size(11.5).color(pal.fg_muted));
        ui.add_space(4.0);
        ui.label(RichText::new(value).size(22.0).strong().color(accent));
        ui.add_space(2.0);
        ui.add(egui::Label::new(RichText::new(sub).size(11.0).color(pal.fg_muted)).truncate());
    });
}

pub fn draw_detail(
    ui: &mut egui::Ui,
    disk: &DiskInfo,
    samples: &[TempSample],
    state: &mut HealthViewState,
    pal: Palette,
) {
    // Auto-reset unsupported tabs when switching drives
    if state.tab == DetailTab::Attributes && disk.attributes.is_empty() {
        state.tab = DetailTab::Overview;
    }
    if state.tab == DetailTab::Nvme && disk.nvme.is_none() {
        state.tab = DetailTab::Overview;
    }

    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        // Header banner
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(RichText::new(disk.display_name()).size(19.0).strong());
                let mut meta = Vec::new();
                if !disk.family.is_empty() {
                    meta.push(disk.family.clone());
                }
                meta.push(disk.device.clone());
                meta.push(disk.drive_type_label().to_string());
                if !disk.serial.is_empty() {
                    meta.push(format!("S/N {}", disk.serial));
                }
                ui.label(RichText::new(meta.join(" · ")).size(12.0).color(pal.fg_muted));
            });

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let sc = status_color(&disk.status);
                let lbl = match disk.status.as_str() {
                    "good" => "Healthy",
                    "warning" => "Warning",
                    "critical" => "Critical",
                    _ => "Unknown",
                };
                egui::Frame::new()
                    .fill(sc.gamma_multiply(0.18))
                    .stroke(Stroke::new(1.0, sc.gamma_multiply(0.5)))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::symmetric(10, 4))
                    .show(ui, |ui| {
                        ui.label(RichText::new(format!("● {lbl}")).size(12.0).strong().color(sc));
                    });

                if disk.attributes.is_empty() && disk.nvme.is_none() && disk.temperature.is_none() {
                    let btn = egui::Button::new(
                        RichText::new("Run as Admin")
                            .size(12.0)
                            .color(Color32::from_rgb(251, 191, 36)),
                    )
                    .fill(Color32::from_rgba_unmultiplied(251, 191, 36, 25))
                    .stroke(Stroke::new(1.0, Color32::from_rgba_unmultiplied(251, 191, 36, 110)));
                    if ui
                        .add(btn)
                        .on_hover_text("Windows requires Administrator privileges to read SATA SMART attributes")
                        .clicked()
                    {
                        let _ = restart_as_admin();
                    }
                }
            });
        });

        ui.add_space(10.0);

        // Tabs bar
        ui.horizontal(|ui| {
            let tabs = [
                (DetailTab::Overview, "Overview", true),
                (DetailTab::Temperature, "Temperature", true),
                (DetailTab::Attributes, "Attributes", !disk.attributes.is_empty()),
                (DetailTab::Nvme, "NVMe Health", disk.nvme.is_some()),
                (DetailTab::Tests, "Self-tests", true),
            ];
            for (t, label, enabled) in tabs {
                let active = state.tab == t;
                let btn = egui::Button::new(
                    RichText::new(label)
                        .size(12.5)
                        .color(if active { pal.primary_fg } else { pal.fg_muted }),
                )
                .fill(if active { pal.primary } else { pal.muted })
                .corner_radius(CornerRadius::same(7));
                if ui.add_enabled(enabled, btn).clicked() {
                    state.tab = t;
                }
            }
        });

        ui.add_space(12.0);

        match state.tab {
            DetailTab::Overview => {
                // 4 KPI Cards Row
                ui.columns(4, |cols| {
                    let temp_val = match disk.temperature {
                        Some(t) => format!("{}°C", t.round() as i64),
                        None => "—".into(),
                    };
                    let temp_sub = match disk.temperature {
                        None => "Sensor unavailable",
                        Some(t) if t >= 55.0 => "Hot — check airflow",
                        Some(t) if t >= 45.0 => "Warm operating temp",
                        Some(_) => "Optimal thermal range",
                    };
                    kpi_card(&mut cols[0], "Temperature", &temp_val, temp_sub, thermal_color(disk.temperature), pal);

                    let smart_val = match disk.smart_passed {
                        Some(true) => "PASSED",
                        Some(false) => "FAILED",
                        None => "Unknown",
                    };
                    let smart_sub = if let Some(wear) = disk.nvme.as_ref().and_then(|n| n.percentage_used) {
                        format!("{}% drive wear used", wear.round() as i64)
                    } else {
                        format!("{} SMART attributes", disk.attributes.len())
                    };
                    kpi_card(&mut cols[1], "SMART Health", smart_val, &smart_sub, status_color(&disk.status), pal);

                    let cap_sub = if disk.is_ssd {
                        format!("{} · Solid state", disk.drive_type_label())
                    } else if let Some(rpm) = disk.rotation_rate {
                        format!("{rpm} RPM HDD")
                    } else {
                        "Spinning HDD".into()
                    };
                    kpi_card(&mut cols[2], "Capacity", &format_capacity(disk.capacity_bytes), &cap_sub, pal.fg, pal);

                    let cyc_sub = match disk.power_cycles {
                        Some(c) => format!("{c} power cycles"),
                        None => "Cycle count unavailable".into(),
                    };
                    kpi_card(&mut cols[3], "Power-On Time", &format_hours(disk.power_on_hours), &cyc_sub, pal.fg, pal);
                });

                ui.add_space(12.0);

                // Charts Row: Temperature Area Chart (left) + Thermal Gauge (right)
                let avail_w = ui.available_width();
                ui.horizontal_top(|ui| {
                    let gauge_w = 230.0_f32.min(avail_w * 0.34);
                    let chart_w = (avail_w - gauge_w - 12.0).max(260.0);

                    ui.allocate_ui_with_layout(
                        egui::vec2(chart_w, 256.0),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            card_frame(pal).show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new("Temperature Trend").size(13.5).strong());
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        ui.label(
                                            RichText::new(format!("{} samples", samples.len()))
                                                .size(11.0)
                                                .color(pal.fg_muted),
                                        );
                                    });
                                });
                                ui.add_space(6.0);
                                draw_temp_area_chart(
                                    ui,
                                    samples,
                                    disk.temperature,
                                    &mut state.temp_range,
                                    186.0,
                                    pal,
                                );
                            });
                        },
                    );

                    ui.add_space(8.0);

                    ui.allocate_ui_with_layout(
                        egui::vec2(gauge_w, 256.0),
                        egui::Layout::top_down(egui::Align::Center),
                        |ui| {
                            card_frame(pal).show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.label(RichText::new("Thermal Gauge").size(13.5).strong());
                                ui.add_space(12.0);
                                let val_str = match disk.temperature {
                                    Some(t) => format!("{}°C", t.round() as i64),
                                    None => "—".into(),
                                };
                                let sub = match disk.temperature {
                                    None => "No sensor",
                                    Some(t) if t >= 55.0 => "Hot",
                                    Some(t) if t >= 45.0 => "Warm",
                                    Some(_) => "Optimal",
                                };
                                draw_arc_gauge(
                                    ui,
                                    disk.temperature,
                                    80.0,
                                    &val_str,
                                    sub,
                                    thermal_color(disk.temperature),
                                    pal,
                                );
                                ui.add_space(12.0);
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new("<45°C").size(10.5).color(Color32::from_rgb(52, 211, 153)));
                                    ui.label(RichText::new("·").color(pal.fg_muted));
                                    ui.label(RichText::new("45–54°C").size(10.5).color(Color32::from_rgb(251, 191, 36)));
                                    ui.label(RichText::new("·").color(pal.fg_muted));
                                    ui.label(RichText::new("≥55°C").size(10.5).color(Color32::from_rgb(248, 113, 113)));
                                });
                            });
                        },
                    );
                });

                ui.add_space(12.0);

                // Specs + Health side by side
                ui.columns(2, |cols| {
                    card_frame(pal).show(&mut cols[0], |ui| {
                        ui.label(RichText::new("Drive Specifications").size(13.5).strong());
                        ui.add_space(6.0);
                        spec_row(ui, "Serial Number", if disk.serial.is_empty() { "—" } else { &disk.serial }, pal, None);
                        spec_row(ui, "Firmware", if disk.firmware.is_empty() { "—" } else { &disk.firmware }, pal, None);
                        spec_row(ui, "Protocol", if disk.protocol.is_empty() { &disk.dev_type } else { &disk.protocol }, pal, None);
                        spec_row(ui, "Device Path", &disk.device, pal, None);
                    });

                    card_frame(pal).show(&mut cols[1], |ui| {
                        if let Some(nvme) = &disk.nvme {
                            ui.label(RichText::new("NVMe Telemetry").size(13.5).strong());
                            ui.add_space(6.0);
                            spec_row(
                                ui,
                                "Wear Used",
                                &nvme.percentage_used.map_or("—".into(), |v| format!("{}%", v.round() as i64)),
                                pal,
                                None,
                            );
                            spec_row(
                                ui,
                                "Available Spare",
                                &nvme.available_spare.map_or("—".into(), |v| format!("{}%", v.round() as i64)),
                                pal,
                                None,
                            );
                            spec_row(ui, "Data Written", &format_nvme_units(nvme.data_units_written), pal, None);
                            spec_row(ui, "Data Read", &format_nvme_units(nvme.data_units_read), pal, None);
                        } else {
                            ui.label(RichText::new("Mechanical & Sector Health").size(13.5).strong());
                            ui.add_space(6.0);
                            let realloc = disk.key_attribute(5);
                            let pending = disk.key_attribute(197);
                            let uncorr = disk.key_attribute(198);
                            let crc = disk.key_attribute(199);
                            spec_row(
                                ui,
                                "Reallocated sectors",
                                &realloc.map_or("—".into(), |v| v.to_string()),
                                pal,
                                realloc.filter(|&v| v > 0).map(|_| Color32::from_rgb(248, 113, 113)),
                            );
                            spec_row(
                                ui,
                                "Pending sectors",
                                &pending.map_or("—".into(), |v| v.to_string()),
                                pal,
                                pending.filter(|&v| v > 0).map(|_| Color32::from_rgb(251, 191, 36)),
                            );
                            spec_row(
                                ui,
                                "Offline uncorrectable",
                                &uncorr.map_or("—".into(), |v| v.to_string()),
                                pal,
                                uncorr.filter(|&v| v > 0).map(|_| Color32::from_rgb(248, 113, 113)),
                            );
                            spec_row(
                                ui,
                                "UDMA CRC errors",
                                &crc.map_or("—".into(), |v| v.to_string()),
                                pal,
                                None,
                            );
                        }
                    });
                });
            }

            DetailTab::Temperature => {
                card_frame(pal).show(ui, |ui| {
                    ui.label(RichText::new("Temperature History").size(14.0).strong());
                    ui.label(
                        RichText::new("Interactive GPU area-under-curve timeline from live refreshes and imported HDS logs.")
                            .size(11.5)
                            .color(pal.fg_muted),
                    );
                    ui.add_space(8.0);
                    draw_temp_area_chart(
                        ui,
                        samples,
                        disk.temperature,
                        &mut state.temp_range,
                        360.0,
                        pal,
                    );
                });
            }

            DetailTab::Attributes => {
                card_frame(pal).show(ui, |ui| {
                    egui::Grid::new("smart_attrs_grid")
                        .num_columns(7)
                        .striped(true)
                        .spacing([14.0, 6.0])
                        .show(ui, |ui| {
                            for h in ["ID", "Attribute", "Value", "Worst", "Thresh", "Raw", "Raw String"] {
                                ui.label(RichText::new(h).size(11.5).strong().color(pal.fg_muted));
                            }
                            ui.end_row();
                            for a in &disk.attributes {
                                let failing = !a.when_failed.is_empty() && a.when_failed != "-";
                                let col = if failing {
                                    Color32::from_rgb(248, 113, 113)
                                } else {
                                    pal.fg
                                };
                                ui.label(RichText::new(a.id.to_string()).monospace().size(11.5).color(pal.fg_muted));
                                ui.label(RichText::new(&a.name).size(12.0).color(col));
                                ui.label(RichText::new(a.value.map_or("—".into(), |v| v.to_string())).monospace().size(11.5));
                                ui.label(RichText::new(a.worst.map_or("—".into(), |v| v.to_string())).monospace().size(11.5));
                                ui.label(RichText::new(a.thresh.map_or("—".into(), |v| v.to_string())).monospace().size(11.5));
                                ui.label(RichText::new(a.raw_value.map_or("—".into(), |v| v.to_string())).monospace().size(11.5));
                                ui.label(RichText::new(&a.raw_string).monospace().size(11.5).color(pal.fg_muted));
                                ui.end_row();
                            }
                        });
                });
            }

            DetailTab::Nvme => {
                if let Some(nvme) = &disk.nvme {
                    ui.columns(3, |cols| {
                        card_frame(pal).show(&mut cols[0], |ui| {
                            ui.vertical_centered(|ui| {
                                ui.label(RichText::new("Temperature").size(12.0).color(pal.fg_muted));
                                let txt = nvme.temperature.map_or("—".into(), |t| format!("{}°C", t.round() as i64));
                                draw_arc_gauge(ui, nvme.temperature, 80.0, &txt, "Thermal", thermal_color(nvme.temperature), pal);
                            });
                        });
                        card_frame(pal).show(&mut cols[1], |ui| {
                            ui.vertical_centered(|ui| {
                                ui.label(RichText::new("Drive Wear").size(12.0).color(pal.fg_muted));
                                let txt = nvme.percentage_used.map_or("—".into(), |v| format!("{}%", v.round() as i64));
                                let col = match nvme.percentage_used {
                                    Some(v) if v >= 80.0 => Color32::from_rgb(248, 113, 113),
                                    Some(v) if v >= 50.0 => Color32::from_rgb(251, 191, 36),
                                    _ => Color32::from_rgb(52, 211, 153),
                                };
                                draw_arc_gauge(ui, nvme.percentage_used, 100.0, &txt, "Wear Used", col, pal);
                            });
                        });
                        card_frame(pal).show(&mut cols[2], |ui| {
                            ui.vertical_centered(|ui| {
                                ui.label(RichText::new("Spare Capacity").size(12.0).color(pal.fg_muted));
                                let txt = nvme.available_spare.map_or("—".into(), |v| format!("{}%", v.round() as i64));
                                let col = match nvme.available_spare {
                                    Some(v) if v <= 15.0 => Color32::from_rgb(248, 113, 113),
                                    Some(v) if v <= 35.0 => Color32::from_rgb(251, 191, 36),
                                    _ => Color32::from_rgb(52, 211, 153),
                                };
                                draw_arc_gauge(ui, nvme.available_spare, 100.0, &txt, "Available Spare", col, pal);
                            });
                        });
                    });
                }
            }

            DetailTab::Tests => {
                card_frame(pal).show(ui, |ui| {
                    ui.label(RichText::new("Hardware Self-Tests").size(14.0).strong());
                    ui.label(
                        RichText::new("Non-destructive tests executed directly on the drive controller.")
                            .size(12.0)
                            .color(pal.fg_muted),
                    );
                    ui.add_space(10.0);
                    ui.horizontal_wrapped(|ui| {
                        for (kind, label) in [
                            ("short", "Short Test"),
                            ("long", "Extended Test"),
                            ("conveyance", "Conveyance Test"),
                            ("abort", "Abort Test"),
                        ] {
                            if ui.add_enabled(!state.test_busy, egui::Button::new(label)).clicked() {
                                state.test_busy = true;
                                state.test_output = match run_self_test(&disk.device, &disk.dev_type, kind) {
                                    Ok(s) => Some(s),
                                    Err(e) => Some(e),
                                };
                                state.test_busy = false;
                            }
                        }
                    });
                    if let Some(msg) = &state.test_output {
                        ui.add_space(10.0);
                        egui::Frame::new()
                            .fill(pal.bg)
                            .stroke(Stroke::new(1.0, pal.border))
                            .corner_radius(CornerRadius::same(6))
                            .inner_margin(Margin::same(10))
                            .show(ui, |ui| {
                                ui.label(RichText::new(msg).monospace().size(11.5));
                            });
                    }
                });
            }
        }
    });
}
