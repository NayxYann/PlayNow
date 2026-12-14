// Pas de console noire au lancement sous Windows (en version release).
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod autostart;
mod clipboard;
mod config;
mod covers;
mod exeicon;
mod fonts;
mod icon;
#[allow(dead_code)] // toutes les icônes ne servent pas forcément
mod icons;
mod instance;
mod model;
mod porofessor;
mod runner;
mod scan;
mod textures;
mod theme;
mod tray;

use eframe::egui;
use std::sync::Arc;

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().collect();

    // `playnow --export-icon <fichier.png|.ico>` : enregistre l'icône de l'application
    // (utilisé pour l'AppImage Linux et pour assets/playnow.ico, icône Windows).
    if let Some(i) = args.iter().position(|a| a == "--export-icon") {
        let path = args.get(i + 1).map(String::as_str).unwrap_or("playnow.png");
        let render = |size: u32| {
            icon::rgba(
                size,
                egui::Color32::from_rgb(59, 130, 246),
                egui::Color32::WHITE,
            )
        };
        let ok = if path.to_ascii_lowercase().ends_with(".ico") {
            // Fichier .ico Windows : plusieurs tailles, pour rester net partout (barre des
            // tâches, explorateur, raccourcis).
            use image::codecs::ico::{IcoEncoder, IcoFrame};
            let frames: Vec<IcoFrame> = [16u32, 24, 32, 48, 64, 128, 256]
                .iter()
                .filter_map(|&s| {
                    IcoFrame::as_png(&render(s), s, s, image::ExtendedColorType::Rgba8).ok()
                })
                .collect();
            std::fs::File::create(path)
                .ok()
                .and_then(|f| IcoEncoder::new(f).encode_images(&frames).ok())
                .is_some()
        } else {
            image::RgbaImage::from_raw(256, 256, render(256))
                .map(|img| img.save(path).is_ok())
                .unwrap_or(false)
        };
        if ok {
            println!("icône enregistrée : {path}");
        } else {
            eprintln!("impossible d'enregistrer l'icône dans {path}");
        }
        return Ok(());
    }

    // `playnow --scan` : affiche les jeux détectés dans le terminal (diagnostic).
    if args.iter().any(|a| a == "--scan") {
        let settings = config::load_settings();
        let mc = settings.integration(model::Source::MultiMc).launcher_dir;
        let mc = (!mc.trim().is_empty()).then(|| std::path::PathBuf::from(mc.trim()));
        for g in scan::scan_all(|_| true, mc) {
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

    // Une seule instance : une deuxième ouverture montre la fenêtre déjà ouverte et s'arrête.
    let autostarted = args.iter().any(|a| a == autostart::AUTOSTART_ARG);
    let listener = match instance::acquire(!autostarted) {
        Some(instance::Instance::AlreadyRunning) => return Ok(()),
        Some(instance::Instance::First(l)) => Some(l),
        None => None,
    };

    // Lancé à l'ouverture de session : on reste caché si c'est réglé ainsi.
    let settings = config::load_settings();
    let start_hidden = autostarted && settings.start_minimized && settings.tray_enabled;

    // Icône de la fenêtre aux couleurs du thème (le mode « Système » est supposé sombre
    // ici ; l'icône est recolorée dès que la fenêtre connaît le vrai thème).
    let dark = settings.theme_mode != theme::ThemeMode::Clair;
    let pal = theme::palette(settings.theme_color, dark, settings.custom_color32());
    let (accent, on_accent) = (pal.accent, pal.on_accent);
    let size = 64;
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("PlayNow")
            .with_app_id("playnow")
            .with_inner_size([1240.0, 780.0])
            .with_min_inner_size([760.0, 480.0])
            .with_visible(!start_hidden)
            .with_icon(Arc::new(egui::IconData {
                rgba: icon::rgba(size, accent, on_accent),
                width: size,
                height: size,
            })),
        ..Default::default()
    };
    eframe::run_native(
        "PlayNow",
        options,
        Box::new(move |cc| Ok(Box::new(app::PlayNowApp::new(cc, start_hidden, listener)))),
    )
}
