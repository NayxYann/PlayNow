// Pas de console noire au lancement sous Windows (en version release).
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod config;
mod covers;
mod model;
mod runner;
mod scan;

use eframe::egui;

fn main() -> eframe::Result {
    // `playnow --scan` : affiche les jeux détectés dans le terminal (diagnostic).
    if std::env::args().any(|a| a == "--scan") {
        for g in scan::scan_all() {
            println!(
                "[{:<10}] {:<45} {}",
                g.source.label(),
                g.name,
                g.install_dir
                    .map(|d| d.display().to_string())
                    .unwrap_or_default()
            );
        }
        return Ok(());
    }

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("PlayNow")
            .with_app_id("playnow")
            .with_inner_size([1240.0, 780.0])
            .with_min_inner_size([680.0, 440.0]),
        ..Default::default()
    };
    eframe::run_native(
        "PlayNow",
        options,
        Box::new(|cc| Ok(Box::new(app::PlayNowApp::new(cc)))),
    )
}
