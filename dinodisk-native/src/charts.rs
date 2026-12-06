use eframe::egui::{self, epaint::Vertex, Align2, Color32, CornerRadius, FontId, Mesh, Pos2, Rect, Sense, Shape, Stroke, Vec2};
use std::f32::consts::{PI, TAU};

use crate::hds::TempSample;
use crate::scanner::SpaceNode;
use crate::smart::format_bytes;
use crate::themes::{thermal_color, Palette};

pub const RING_PALETTE: &[Color32] = &[
    Color32::from_rgb(16, 185, 129),
    Color32::from_rgb(59, 130, 246),
    Color32::from_rgb(139, 92, 246),
    Color32::from_rgb(245, 158, 11),
    Color32::from_rgb(236, 72, 153),
    Color32::from_rgb(6, 182, 212),
    Color32::from_rgb(249, 115, 22),
    Color32::from_rgb(132, 204, 22),
    Color32::from_rgb(99, 102, 241),
    Color32::from_rgb(20, 184, 166),
    Color32::from_rgb(239, 68, 68),
    Color32::from_rgb(168, 85, 247),
];

fn with_alpha(c: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), alpha)
}

/// GPU-accelerated smooth area-under-curve sparkline for sidebar drive cards.
pub fn draw_sparkline(ui: &mut egui::Ui, samples: &[TempSample], current: Option<f64>, pal: Palette) {
    let desired = Vec2::new(ui.available_width(), 34.0);
    let (rect, _resp) = ui.allocate_exact_size(desired, Sense::hover());

    if samples.len() < 2 {
        ui.painter().text(
            Pos2::new(rect.left() + 2.0, rect.center().y),
            Align2::LEFT_CENTER,
            "Collecting thermal history…",
            FontId::proportional(11.0),
            pal.fg_muted,
        );
        return;
    }

    let recent = if samples.len() > 48 {
        &samples[samples.len() - 48..]
    } else {
        samples
    };

    let min_t = recent.iter().map(|s| s.temp).fold(f64::INFINITY, f64::min);
    let max_t = recent.iter().map(|s| s.temp).fold(f64::NEG_INFINITY, f64::max);
    let pad = ((max_t - min_t) * 0.2).max(1.5);
    let lo = min_t - pad;
    let hi = max_t + pad;
    let color = thermal_color(current);

    let pts: Vec<Pos2> = recent
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let fx = i as f32 / (recent.len() - 1) as f32;
            let fy = ((s.temp - lo) / (hi - lo)) as f32;
            Pos2::new(
                rect.left() + fx * (rect.width() - 4.0) + 2.0,
                rect.bottom() - 2.0 - fy * (rect.height() - 6.0),
            )
        })
        .collect();

    let painter = ui.painter_at(rect);
    draw_area_gradient(&painter, &pts, rect.bottom(), with_alpha(color, 105), with_alpha(color, 6));
    painter.add(Shape::line(pts.clone(), Stroke::new(1.8, color)));
    if let Some(&last) = pts.last() {
        painter.circle_filled(last, 3.0, color);
    }
}

/// Draws a smooth vertical gradient polygon under `pts` down to `baseline_y` using GPU vertex colors.
fn draw_area_gradient(
    painter: &egui::Painter,
    pts: &[Pos2],
    baseline_y: f32,
    top_col: Color32,
    bot_col: Color32,
) {
    if pts.len() < 2 {
        return;
    }
    let mut mesh = Mesh::default();
    for (i, &p) in pts.iter().enumerate() {
        mesh.vertices.push(Vertex {
            pos: p,
            uv: Pos2::ZERO,
            color: top_col,
        });
        mesh.vertices.push(Vertex {
            pos: Pos2::new(p.x, baseline_y),
            uv: Pos2::ZERO,
            color: bot_col,
        });
        if i > 0 {
            let base = (i as u32 - 1) * 2;
            mesh.indices.extend_from_slice(&[base, base + 1, base + 2, base + 1, base + 3, base + 2]);
        }
    }
    painter.add(Shape::mesh(mesh));
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TempRange {
    H24,
    D7,
    D30,
    All,
}

impl TempRange {
    pub fn label(self) -> &'static str {
        match self {
            TempRange::H24 => "24H",
            TempRange::D7 => "7D",
            TempRange::D30 => "30D",
            TempRange::All => "All",
        }
    }

    pub fn ms(self) -> Option<i64> {
        match self {
            TempRange::H24 => Some(24 * 3_600_000),
            TempRange::D7 => Some(7 * 86_400_000),
            TempRange::D30 => Some(30 * 86_400_000),
            TempRange::All => None,
        }
    }
}

/// Interactive GPU Area-Under-Curve Temperature History Chart with crosshair tooltip & threshold lines.
pub fn draw_temp_area_chart(
    ui: &mut egui::Ui,
    samples: &[TempSample],
    current: Option<f64>,
    range: &mut TempRange,
    height: f32,
    pal: Palette,
) {
    let filtered: Vec<&TempSample> = match range.ms() {
        Some(ms) if !samples.is_empty() => {
            let latest = samples.last().unwrap().t;
            let cutoff = latest - ms;
            let sub: Vec<&TempSample> = samples.iter().filter(|s| s.t >= cutoff).collect();
            if sub.len() >= 2 { sub } else { samples.iter().collect() }
        }
        _ => samples.iter().collect(),
    };

    // Header row: Min/Avg/Max stat pills + range selector
    ui.horizontal_wrapped(|ui| {
        if !filtered.is_empty() {
            let mut min_v = f64::INFINITY;
            let mut max_v = f64::NEG_INFINITY;
            let mut sum = 0.0;
            for s in &filtered {
                if s.temp < min_v {
                    min_v = s.temp;
                }
                let hi = s.max.map_or(s.temp, |m| m.max(s.temp));
                if hi > max_v {
                    max_v = hi;
                }
                sum += s.temp;
            }
            let avg = sum / filtered.len() as f64;
            for (lbl, val) in [
                ("Min", format!("{min_v:.1}°C")),
                ("Avg", format!("{avg:.1}°C")),
                ("Max", format!("{max_v:.1}°C")),
            ] {
                egui::Frame::new()
                    .fill(pal.muted)
                    .stroke(Stroke::new(1.0, pal.border))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(egui::Margin::symmetric(8, 3))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            ui.label(egui::RichText::new(lbl).size(11.0).color(pal.fg_muted));
                            ui.label(egui::RichText::new(val).size(11.0).strong().color(pal.fg));
                        });
                    });
            }
        }

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            for r in [TempRange::All, TempRange::D30, TempRange::D7, TempRange::H24] {
                let active = *range == r;
                let btn = egui::Button::new(
                    egui::RichText::new(r.label())
                        .size(11.0)
                        .color(if active { pal.primary_fg } else { pal.fg_muted }),
                )
                .fill(if active { pal.primary } else { pal.muted })
                .corner_radius(CornerRadius::same(6));
                if ui.add(btn).clicked() {
                    *range = r;
                }
            }
        });
    });

    ui.add_space(6.0);

    let desired = Vec2::new(ui.available_width(), height);
    let (outer, resp) = ui.allocate_exact_size(desired, Sense::hover());
    let painter = ui.painter_at(outer);

    painter.rect(
        outer,
        CornerRadius::same(pal.radius),
        pal.bg.gamma_multiply(0.65),
        Stroke::new(1.0, pal.border),
        egui::StrokeKind::Inside,
    );

    if filtered.len() < 2 {
        painter.text(
            outer.center(),
            Align2::CENTER_CENTER,
            "Collecting temperature history — readings accumulate every 15s or via Import HDS.",
            FontId::proportional(12.0),
            pal.fg_muted,
        );
        return;
    }

    let plot = Rect::from_min_max(
        Pos2::new(outer.left() + 42.0, outer.top() + 14.0),
        Pos2::new(outer.right() - 14.0, outer.bottom() - 24.0),
    );

    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    for s in &filtered {
        lo = lo.min(s.temp);
        hi = hi.max(s.temp);
        if let Some(m) = s.max {
            hi = hi.max(m);
        }
    }
    lo = (lo - 3.0).floor();
    hi = (hi + 3.0).ceil();
    if (hi - lo) < 4.0 {
        hi = lo + 4.0;
    }

    let t0 = filtered.first().unwrap().t as f64;
    let t1 = filtered.last().unwrap().t as f64;
    let t_span = (t1 - t0).max(1.0);

    let map_pt = |t: i64, val: f64| -> Pos2 {
        let fx = ((t as f64 - t0) / t_span) as f32;
        let fy = ((val - lo) / (hi - lo)) as f32;
        Pos2::new(
            plot.left() + fx * plot.width(),
            plot.bottom() - fy * plot.height(),
        )
    };

    // Horizontal grid lines + Y-axis labels
    let steps = 4;
    for i in 0..=steps {
        let frac = i as f32 / steps as f32;
        let y = plot.bottom() - frac * plot.height();
        let temp_val = lo + (frac as f64) * (hi - lo);
        painter.line_segment(
            [Pos2::new(plot.left(), y), Pos2::new(plot.right(), y)],
            Stroke::new(1.0, with_alpha(pal.border, 90)),
        );
        painter.text(
            Pos2::new(plot.left() - 6.0, y),
            Align2::RIGHT_CENTER,
            format!("{:.0}°", temp_val),
            FontId::proportional(10.5),
            pal.fg_muted,
        );
    }

    // Subtle 45°C Warm & 55°C Hot threshold lines when in range
    for (thresh, col, lbl) in [
        (45.0, Color32::from_rgb(251, 191, 36), "45°C Warm"),
        (55.0, Color32::from_rgb(248, 113, 113), "55°C Hot"),
    ] {
        if thresh > lo && thresh < hi {
            let y = map_pt(t0 as i64, thresh).y;
            painter.line_segment(
                [Pos2::new(plot.left(), y), Pos2::new(plot.right(), y)],
                Stroke::new(1.0, with_alpha(col, 110)),
            );
            painter.text(
                Pos2::new(plot.right() - 4.0, y - 3.0),
                Align2::RIGHT_BOTTOM,
                lbl,
                FontId::proportional(10.0),
                with_alpha(col, 190),
            );
        }
    }

    // Daily Max (HDS) series if present
    let max_pts: Vec<Pos2> = filtered
        .iter()
        .filter_map(|s| s.max.map(|m| map_pt(s.t, m)))
        .collect();
    if max_pts.len() >= 2 {
        let gray = Color32::from_rgb(161, 161, 170);
        draw_area_gradient(&painter, &max_pts, plot.bottom(), with_alpha(gray, 36), with_alpha(gray, 0));
        painter.add(Shape::line(max_pts, Stroke::new(1.2, with_alpha(gray, 180))));
    }

    // Primary Temperature Area-Under-Curve
    let color = thermal_color(current);
    let pts: Vec<Pos2> = filtered.iter().map(|s| map_pt(s.t, s.temp)).collect();
    draw_area_gradient(&painter, &pts, plot.bottom(), with_alpha(color, 130), with_alpha(color, 8));
    painter.add(Shape::line(pts.clone(), Stroke::new(2.3, color)));

    // Hover crosshair + tooltip
    if let Some(hover_pos) = resp.hover_pos() {
        if plot.contains(hover_pos) {
            let mut best_i = 0usize;
            let mut best_d = f32::INFINITY;
            for (i, p) in pts.iter().enumerate() {
                let d = (p.x - hover_pos.x).abs();
                if d < best_d {
                    best_d = d;
                    best_i = i;
                }
            }
            let p = pts[best_i];
            let sample = filtered[best_i];
            painter.line_segment(
                [Pos2::new(p.x, plot.top()), Pos2::new(p.x, plot.bottom())],
                Stroke::new(1.0, with_alpha(pal.fg_muted, 130)),
            );
            painter.circle_filled(p, 4.5, color);
            painter.circle_stroke(p, 4.5, Stroke::new(1.5, pal.bg));

            let tip = match sample.max {
                Some(m) => format!("{:.1}°C  (Max {:.1}°C)", sample.temp, m),
                None => format!("{:.1}°C", sample.temp),
            };
            let tip_pos = Pos2::new(
                (p.x + 10.0).min(plot.right() - 135.0),
                (p.y - 26.0).max(plot.top() + 4.0),
            );
            let tip_rect = Rect::from_min_size(tip_pos, Vec2::new(130.0, 22.0));
            painter.rect(
                tip_rect,
                CornerRadius::same(6),
                pal.card,
                Stroke::new(1.0, pal.border),
                egui::StrokeKind::Inside,
            );
            painter.text(
                tip_rect.center(),
                Align2::CENTER_CENTER,
                tip,
                FontId::proportional(11.0),
                pal.fg,
            );
        }
    }
}

/// Smooth radial arc gauge (for Thermal Gauge & NVMe Wear / Available Spare).
pub fn draw_arc_gauge(
    ui: &mut egui::Ui,
    value: Option<f64>,
    max_val: f64,
    value_text: &str,
    sub_label: &str,
    color: Color32,
    pal: Palette,
) {
    let desired = Vec2::new(ui.available_width().min(190.0), 132.0);
    let (rect, _) = ui.allocate_exact_size(desired, Sense::hover());
    let painter = ui.painter_at(rect);

    let center = Pos2::new(rect.center().x, rect.top() + rect.height() * 0.62);
    let radius = (rect.width().min(rect.height()) * 0.44).max(32.0);
    let stroke_w = 10.0;

    // 240° sweep from 150° to 390° (bottom-left to bottom-right)
    let start_ang = 150.0_f32.to_radians();
    let sweep = 240.0_f32.to_radians();

    let arc_pts = |frac: f32| -> Vec<Pos2> {
        let segs = ((frac * 48.0).ceil() as usize).max(2);
        (0..=segs)
            .map(|i| {
                let a = start_ang + sweep * frac * (i as f32 / segs as f32);
                Pos2::new(center.x + radius * a.cos(), center.y + radius * a.sin())
            })
            .collect()
    };

    painter.add(Shape::line(arc_pts(1.0), Stroke::new(stroke_w, pal.muted)));

    if let Some(v) = value {
        let frac = (v / max_val).clamp(0.02, 1.0) as f32;
        painter.add(Shape::line(arc_pts(frac), Stroke::new(stroke_w, color)));
    }

    painter.text(
        Pos2::new(center.x, center.y - 4.0),
        Align2::CENTER_CENTER,
        value_text,
        FontId::proportional(22.0),
        if value.is_some() { pal.fg } else { pal.fg_muted },
    );
    painter.text(
        Pos2::new(center.x, center.y + 20.0),
        Align2::CENTER_CENTER,
        sub_label,
        FontId::proportional(11.0),
        pal.fg_muted,
    );
}

struct SunburstSlice {
    name: String,
    path: String,
    size: u64,
    is_dir: bool,
    r0: f32,
    r1: f32,
    a0: f32,
    a1: f32,
    color: Color32,
}

fn collect_sunburst_slices(
    node: &SpaceNode,
    depth: usize,
    max_depth: usize,
    a0: f32,
    a1: f32,
    base_r: f32,
    ring_w: f32,
    color_idx: usize,
    out: &mut Vec<SunburstSlice>,
) {
    if depth >= max_depth || node.size == 0 {
        return;
    }
    let total = node.size as f32;
    let mut cur = a0;
    let span = a1 - a0;
    let r0 = base_r + (depth as f32) * ring_w;
    let r1 = r0 + ring_w - 2.0;

    for (i, child) in node.children.iter().take(if depth == 0 { 18 } else { 8 }).enumerate() {
        if child.size == 0 {
            continue;
        }
        let frac = child.size as f32 / total;
        let da = span * frac;
        if da < 0.015 {
            continue;
        }
        let c_idx = if depth == 0 { i } else { color_idx };
        let base_col = RING_PALETTE[c_idx % RING_PALETTE.len()];
        let col = if depth == 0 {
            base_col
        } else if depth == 1 {
            base_col.gamma_multiply(0.84)
        } else {
            base_col.gamma_multiply(0.68)
        };

        out.push(SunburstSlice {
            name: child.name.clone(),
            path: child.path.clone(),
            size: child.size,
            is_dir: child.is_dir,
            r0,
            r1,
            a0: cur,
            a1: cur + da,
            color: col,
        });

        if child.is_dir && !child.children.is_empty() {
            collect_sunburst_slices(
                child,
                depth + 1,
                max_depth,
                cur,
                cur + da,
                base_r,
                ring_w,
                c_idx,
                out,
            );
        }
        cur += da;
    }
}

fn draw_annular_sector(
    painter: &egui::Painter,
    center: Pos2,
    r0: f32,
    r1: f32,
    a0: f32,
    a1: f32,
    fill: Color32,
    border: Color32,
) {
    let steps = (((a1 - a0) * 28.0).ceil() as usize).clamp(3, 64);
    let mut mesh = Mesh::default();
    for i in 0..=steps {
        let a = a0 + (a1 - a0) * (i as f32 / steps as f32);
        let (sin, cos) = a.sin_cos();
        mesh.vertices.push(Vertex {
            pos: Pos2::new(center.x + r0 * cos, center.y + r0 * sin),
            uv: Pos2::ZERO,
            color: fill,
        });
        mesh.vertices.push(Vertex {
            pos: Pos2::new(center.x + r1 * cos, center.y + r1 * sin),
            uv: Pos2::ZERO,
            color: fill,
        });
        if i > 0 {
            let b = (i as u32 - 1) * 2;
            mesh.indices.extend_from_slice(&[b, b + 1, b + 2, b + 1, b + 3, b + 2]);
        }
    }
    painter.add(Shape::mesh(mesh));

    // Crisp radial separator
    let (s0, c0) = a0.sin_cos();
    painter.line_segment(
        [
            Pos2::new(center.x + r0 * c0, center.y + r0 * s0),
            Pos2::new(center.x + r1 * c0, center.y + r1 * s0),
        ],
        Stroke::new(1.2, border),
    );
}

/// Interactive SquirrelDisk-style Sunburst Chart. Returns `Some(path)` when user clicks a folder ring.
pub fn draw_sunburst(ui: &mut egui::Ui, root: &SpaceNode, pal: Palette) -> Option<String> {
    let size = Vec2::new(ui.available_width(), 410.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let painter = ui.painter_at(rect);

    let center = rect.center();
    let max_r = (rect.width().min(rect.height()) * 0.46).max(60.0);
    let base_r = max_r * 0.28;
    let ring_w = (max_r - base_r) / 3.0;

    let mut slices = Vec::new();
    collect_sunburst_slices(root, 0, 3, -PI / 2.0, -PI / 2.0 + TAU, base_r, ring_w, 0, &mut slices);

    // Hit-test hover
    let mut hovered_idx: Option<usize> = None;
    if let Some(hp) = resp.hover_pos() {
        let dx = hp.x - center.x;
        let dy = hp.y - center.y;
        let dist = (dx * dx + dy * dy).sqrt();
        let mut ang = dy.atan2(dx);
        if ang < -PI / 2.0 {
            ang += TAU;
        }
        for (i, s) in slices.iter().enumerate() {
            if dist >= s.r0 && dist <= s.r1 && ang >= s.a0 && ang <= s.a1 {
                hovered_idx = Some(i);
                break;
            }
        }
    }

    for (i, s) in slices.iter().enumerate() {
        let col = if hovered_idx == Some(i) {
            s.color.gamma_multiply(1.22)
        } else {
            s.color
        };
        draw_annular_sector(&painter, center, s.r0, s.r1, s.a0, s.a1, col, pal.card);
    }

    // Center hub readout
    painter.circle_filled(center, base_r - 2.0, pal.card);
    let (center_title, center_size) = if let Some(idx) = hovered_idx {
        let s = &slices[idx];
        (s.name.as_str(), format_bytes(s.size))
    } else {
        (root.name.as_str(), format_bytes(root.size))
    };
    let short_title = if center_title.len() > 14 {
        format!("{}…", &center_title[..13])
    } else {
        center_title.to_string()
    };
    painter.text(
        Pos2::new(center.x, center.y - 8.0),
        Align2::CENTER_CENTER,
        short_title,
        FontId::proportional(11.5),
        pal.fg,
    );
    painter.text(
        Pos2::new(center.x, center.y + 10.0),
        Align2::CENTER_CENTER,
        center_size,
        FontId::proportional(13.5),
        pal.primary,
    );

    if let Some(idx) = hovered_idx {
        let s = &slices[idx];
        let pct = if root.size > 0 {
            (s.size as f64 / root.size as f64) * 100.0
        } else {
            0.0
        };
        resp.clone().on_hover_text(format!(
            "{}\n{} ({:.1}%){}",
            s.name,
            format_bytes(s.size),
            pct,
            if s.is_dir && !s.path.is_empty() {
                "\nClick to drill down"
            } else {
                ""
            }
        ));
        if resp.clicked() && s.is_dir && !s.path.is_empty() {
            return Some(s.path.clone());
        }
    }

    None
}

/// Interactive Proportional Treemap Chart. Returns `Some(path)` when user clicks a folder tile.
pub fn draw_treemap(ui: &mut egui::Ui, root: &SpaceNode, pal: Palette) -> Option<String> {
    let size = Vec2::new(ui.available_width(), 410.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let painter = ui.painter_at(rect);

    let items: Vec<&SpaceNode> = root.children.iter().filter(|c| c.size > 0).take(24).collect();
    if items.is_empty() {
        painter.text(rect.center(), Align2::CENTER_CENTER, "Empty folder", FontId::proportional(12.0), pal.fg_muted);
        return None;
    }

    let mut tiles: Vec<(Rect, &SpaceNode, Color32)> = Vec::new();
    let mut rem = rect.shrink(2.0);
    let mut rem_total: f64 = items.iter().map(|c| c.size as f64).sum();

    for (i, item) in items.iter().enumerate() {
        if rem_total <= 0.0 || rem.width() < 4.0 || rem.height() < 4.0 {
            break;
        }
        let frac = (item.size as f64 / rem_total).clamp(0.02, 1.0) as f32;
        let horizontal = rem.width() >= rem.height();
        let tile_rect = if horizontal {
            let w = rem.width() * frac;
            let r = Rect::from_min_max(rem.min, Pos2::new(rem.left() + w, rem.bottom()));
            rem = Rect::from_min_max(Pos2::new(rem.left() + w, rem.top()), rem.max);
            r
        } else {
            let h = rem.height() * frac;
            let r = Rect::from_min_max(rem.min, Pos2::new(rem.right(), rem.top() + h));
            rem = Rect::from_min_max(Pos2::new(rem.left(), rem.top() + h), rem.max);
            r
        };
        rem_total -= item.size as f64;
        tiles.push((tile_rect.shrink(1.5), item, RING_PALETTE[i % RING_PALETTE.len()]));
    }

    let hover_pos = resp.hover_pos();
    let mut hovered_idx = None;
    for (i, (r, item, col)) in tiles.iter().enumerate() {
        let is_hov = hover_pos.map_or(false, |hp| r.contains(hp));
        if is_hov {
            hovered_idx = Some(i);
        }
        let fill = if is_hov { col.gamma_multiply(1.2) } else { *col };
        painter.rect(
            *r,
            CornerRadius::same(6),
            fill,
            Stroke::new(1.0, pal.card),
            egui::StrokeKind::Inside,
        );
        if r.width() > 64.0 && r.height() > 34.0 {
            let sub_painter = painter.with_clip_rect(r.shrink(6.0));
            sub_painter.text(
                Pos2::new(r.left() + 8.0, r.top() + 14.0),
                Align2::LEFT_CENTER,
                &item.name,
                FontId::proportional(11.5),
                Color32::WHITE,
            );
            sub_painter.text(
                Pos2::new(r.left() + 8.0, r.top() + 30.0),
                Align2::LEFT_CENTER,
                format_bytes(item.size),
                FontId::proportional(10.5),
                with_alpha(Color32::WHITE, 210),
            );
        }
    }

    if let Some(idx) = hovered_idx {
        let (_, item, _) = tiles[idx];
        let pct = if root.size > 0 {
            (item.size as f64 / root.size as f64) * 100.0
        } else {
            0.0
        };
        resp.clone().on_hover_text(format!(
            "{}\n{} ({:.1}%){}",
            item.name,
            format_bytes(item.size),
            pct,
            if item.is_dir && !item.path.is_empty() {
                "\nClick to drill down"
            } else {
                ""
            }
        ));
        if resp.clicked() && item.is_dir && !item.path.is_empty() {
            return Some(item.path.clone());
        }
    }

    None
}
