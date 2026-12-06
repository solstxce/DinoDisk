#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod charts;
mod hds;
mod health_ui;
mod scanner;
mod smart;
mod space_ui;
mod themes;

use eframe::egui;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("DinoDisk")
            .with_inner_size([1200.0, 780.0])
            .with_min_inner_size([880.0, 580.0]),
        ..Default::default()
    };

    eframe::run_native(
        "DinoDisk",
        options,
        Box::new(|cc| Ok(Box::new(app::DinoDiskApp::new(cc)))),
    )
}
