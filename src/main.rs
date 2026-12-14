// Pas de console noire au lancement sous Windows (en version release).
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod autostart;
mod config;
mod covers;
mod icon;
mod model;
mod runner;
mod scan;
mod textures;
mod theme;
mod tray;

use eframe::egui;
use std::sync::Arc;

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().collect();

    // `playnow --scan` : affiche les jeux détectés dans le terminal (diagnostic).
    if args.iter().any(|a| a == "--scan") {
        for g in scan::scan_all(|_| true) {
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

    // Lancé à l'ouverture de session : on reste caché si c'est réglé ainsi.
    let settings = config::load_settings();
    let start_hidden = args.iter().any(|a| a == autostart::AUTOSTART_ARG)
        && settings.start_minimized
        && settings.tray_enabled;

    let size = 64;
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("PlayNow")
            .with_app_id("playnow")
            .with_inner_size([1240.0, 780.0])
            .with_min_inner_size([760.0, 480.0])
            .with_visible(!start_hidden)
            .with_icon(Arc::new(egui::IconData {
                rgba: icon::rgba(size),
                width: size,
                height: size,
            })),
        ..Default::default()
    };
    eframe::run_native(
        "PlayNow",
        options,
        Box::new(move |cc| Ok(Box::new(app::PlayNowApp::new(cc, start_hidden)))),
    )
}
