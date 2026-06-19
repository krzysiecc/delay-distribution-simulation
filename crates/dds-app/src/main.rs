//! DDS desktop application (egui/eframe) — entry point.

mod app;
mod camera;
mod charts;
mod delay_editor;
mod graph;

use app::DdsApp;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1100.0, 720.0]),
        ..Default::default()
    };
    eframe::run_native(
        "DDS — Delay Distribution Simulation",
        options,
        Box::new(|_cc| Ok(Box::new(DdsApp::default()))),
    )
}
