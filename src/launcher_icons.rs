//! Icônes des launchers pour la page Intégrations et l'accueil.
//!
//! PlayNow n'embarque aucun logo. Les icônes viennent :
//! 1. des programmes installés (icône de l'exécutable sous Windows, trouvé aux emplacements
//!    habituels ou dans « Ajouter ou supprimer des programmes » ; thème d'icônes sous Linux) ;
//! 2. sinon, de l'icône publiée par le site officiel du launcher (mise en cache).
//!
//! À défaut, le launcher garde sa vignette de couleur.

use crate::model::Source;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Icônes trouvées, en fichiers PNG (ou image du thème d'icônes).
/// Icônes des launchers installés (rapide, sans réseau).
pub fn find_local(minecraft_dir: Option<&Path>) -> HashMap<Source, PathBuf> {
    #[cfg(windows)]
    let entries = crate::scan::uninstall_entries();
    #[cfg(not(windows))]
    let entries: Vec<()> = Vec::new();
    Source::ALL
        .into_iter()
        .filter(|s| s.available())
        .filter_map(|s| find(s, minecraft_dir, &entries).map(|p| (s, p)))
        .collect()
}

/// Complète avec les icônes des sites officiels : launchers non installés, ou dont l'icône
/// installée est trop petite pour être nette.
pub fn add_web(mut icons: HashMap<Source, PathBuf>) -> HashMap<Source, PathBuf> {
    let agent = crate::covers::make_agent();
    for source in Source::ALL.into_iter().filter(|s| s.available()) {
        let small = icons
            .get(&source)
            .and_then(|p| image::image_dimensions(p).ok())
            .is_some_and(|(w, h)| w.max(h) < SHARP);
        if (small || !icons.contains_key(&source))
            && let Some(p) = web_icon(&agent, source)
        {
            icons.insert(source, p);
        }
    }
    icons
}

/// En dessous de cette taille, une icône est floue dans sa vignette.
const SHARP: u32 = 64;
/// Taille gardée en cache.
const SIZE: u32 = 128;

/// Prépare une icône pour la page Intégrations : marges transparentes retirées, taille
/// réduite, et fond clair sous une icône sombre sur fond transparent (sinon elle disparaît
/// dans le thème sombre).
fn finish(img: &image::DynamicImage) -> image::DynamicImage {
    let rgba = img.to_rgba8();
    // Cadre des pixels visibles.
    let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
    let (mut lum, mut opaque, mut transparent) = (0.0f64, 0u64, 0u64);
    for (x, y, p) in rgba.enumerate_pixels() {
        if p[3] > 24 {
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x);
            y1 = y1.max(y);
            let l = 0.2126 * p[0] as f64 + 0.7152 * p[1] as f64 + 0.0722 * p[2] as f64;
            lum += l * p[3] as f64 / 255.0;
            opaque += 1;
        } else {
            transparent += 1;
        }
    }
    if opaque == 0 {
        return img.clone();
    }
    let cropped = image::imageops::crop_imm(&rgba, x0, y0, x1 - x0 + 1, y1 - y0 + 1).to_image();
    let mut out = image::DynamicImage::ImageRgba8(cropped);
    if out.width().max(out.height()) > SIZE {
        out = out.resize(SIZE, SIZE, image::imageops::FilterType::Lanczos3);
    }
    let dark = lum / opaque as f64 / 255.0 < 0.32;
    let see_through = transparent * 5 > opaque;
    if dark && see_through {
        out = on_plate(&out);
    } else if !see_through {
        // Icône carrée pleine (fond blanc, noir…) : coins arrondis comme une icône d'appli.
        out = round_corners(&out);
    }
    out
}

/// Arrondit les coins d'une image pleine (rayon de 22 %).
fn round_corners(img: &image::DynamicImage) -> image::DynamicImage {
    let mut rgba = img.to_rgba8();
    let (w, h) = (rgba.width() as f32, rgba.height() as f32);
    let radius = w.min(h) * 0.22;
    for (x, y, p) in rgba.enumerate_pixels_mut() {
        let fx = (x as f32 + 0.5).min(w - x as f32 - 0.5);
        let fy = (y as f32 + 0.5).min(h - y as f32 - 0.5);
        if fx < radius && fy < radius {
            let d = ((radius - fx).powi(2) + (radius - fy).powi(2)).sqrt();
            let k = (radius - d + 0.5).clamp(0.0, 1.0);
            p[3] = (p[3] as f32 * k) as u8;
        }
    }
    image::DynamicImage::ImageRgba8(rgba)
}

/// Pose l'icône sur une plaque claire aux coins arrondis.
fn on_plate(icon: &image::DynamicImage) -> image::DynamicImage {
    let side = (icon.width().max(icon.height()) as f32 * 1.3).round() as u32;
    let radius = side as f32 * 0.22;
    let mut plate = image::RgbaImage::new(side, side);
    for (x, y, p) in plate.enumerate_pixels_mut() {
        // Coins arrondis (distance au coin intérieur).
        let fx = (x as f32 + 0.5).min(side as f32 - x as f32 - 0.5);
        let fy = (y as f32 + 0.5).min(side as f32 - y as f32 - 0.5);
        let inside = if fx < radius && fy < radius {
            let d = ((radius - fx).powi(2) + (radius - fy).powi(2)).sqrt();
            (radius - d + 0.5).clamp(0.0, 1.0)
        } else {
            1.0
        };
        *p = image::Rgba([238, 239, 243, (inside * 255.0) as u8]);
    }
    let x = (side - icon.width()) / 2;
    let y = (side - icon.height()) / 2;
    image::imageops::overlay(&mut plate, &icon.to_rgba8(), x as i64, y as i64);
    image::DynamicImage::ImageRgba8(plate)
}

/// Enregistre l'icône préparée dans le cache.
fn save(source: Source, tag: &str, img: &image::DynamicImage) -> Option<PathBuf> {
    let path = cache_dir().join(format!("{source:?}-{tag}-v4.png").to_lowercase());
    let _ = std::fs::create_dir_all(cache_dir());
    finish(img).save(&path).ok()?;
    Some(path)
}

fn cache_dir() -> PathBuf {
    crate::config::data_dir().join("launchers")
}

/// Sites officiels de chaque launcher (pour son icône quand il n'est pas installé).
fn websites(source: Source) -> &'static [&'static str] {
    match source {
        Source::Steam => &["store.steampowered.com", "steamcommunity.com"],
        Source::Epic => &["store.epicgames.com", "www.epicgames.com", "epicgames.com"],
        Source::Gog => &["www.gog.com"],
        Source::Heroic => &["heroicgameslauncher.com"],
        Source::Lutris => &["lutris.net"],
        Source::Riot => &["www.riotgames.com"],
        Source::MultiMc => &["prismlauncher.org"],
        Source::BattleNet => &["battle.net", "download.battle.net", "www.blizzard.com"],
        Source::Ea => &["www.ea.com"],
        Source::Ubisoft => &["www.ubisoft.com", "store.ubisoft.com"],
        Source::Xbox => &["www.xbox.com"],
        Source::Rockstar => &["www.rockstargames.com"],
        Source::Itch => &["itch.io"],
        Source::Bottles => &["usebottles.com"],
        Source::Manual => &[],
    }
}

/// Valeur d'un attribut dans une balise HTML (`href="…"`, `sizes='…'`).
fn html_attr(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let mut from = 0;
    while let Some(i) = lower[from..].find(name) {
        let start = from + i;
        from = start + name.len();
        let before = lower[..start].chars().last().unwrap_or(' ');
        let rest = lower[from..].trim_start();
        if !(before.is_whitespace() || before == '<') || !rest.starts_with('=') {
            continue;
        }
        let value = tag[tag.len() - rest.len() + 1..].trim_start();
        let (quote, body) = match value.chars().next()? {
            q @ ('"' | '\'') => (q, &value[1..]),
            _ => (' ', value),
        };
        let end = body
            .find(|c: char| c == quote || (quote == ' ' && (c == '>' || c.is_whitespace())))
            .unwrap_or(body.len());
        return Some(body[..end].replace("&amp;", "&"));
    }
    None
}

/// Adresse absolue d'une ressource du site.
fn absolute(site: &str, href: &str) -> String {
    if href.starts_with("http://") || href.starts_with("https://") {
        href.to_string()
    } else if let Some(rest) = href.strip_prefix("//") {
        format!("https://{rest}")
    } else if href.starts_with('/') {
        format!("https://{site}{href}")
    } else {
        format!("https://{site}/{href}")
    }
}

/// Taille annoncée (`sizes="180x180"` → 180 ; inconnue → 0).
fn announced_size(sizes: &str) -> u32 {
    sizes
        .split_whitespace()
        .filter_map(|s| s.split(['x', 'X']).next()?.parse::<u32>().ok())
        .max()
        .unwrap_or(0)
}

/// Icônes déclarées par une page d'accueil (balises `<link rel="…icon…">` et manifeste
/// d'application web), de la plus grande à la plus petite.
pub fn page_icons(site: &str, html: &str) -> (Vec<(u32, String)>, Option<String>) {
    let mut icons = Vec::new();
    let mut manifest = None;
    let lower = html.to_ascii_lowercase();
    let mut from = 0;
    while let Some(i) = lower[from..].find("<link") {
        let start = from + i;
        let end = lower[start..].find('>').map_or(lower.len(), |e| start + e);
        let tag = &html[start..end];
        from = end;
        let rel = html_attr(tag, "rel")
            .unwrap_or_default()
            .to_ascii_lowercase();
        let Some(href) = html_attr(tag, "href") else {
            continue;
        };
        if rel.contains("manifest") {
            manifest = Some(absolute(site, &href));
        } else if rel.contains("icon") && !rel.contains("mask") && !href.ends_with(".svg") {
            let mut size = announced_size(&html_attr(tag, "sizes").unwrap_or_default());
            if size == 0 && rel.contains("apple-touch") {
                size = 180;
            }
            icons.push((size, absolute(site, &href)));
        }
    }
    icons.sort_by_key(|i| std::cmp::Reverse(i.0));
    (icons, manifest)
}

/// Icône publiée par le site du launcher (service d'icônes de sites de Google, 128 px),
/// gardée en cache : une seule requête par launcher.
fn web_icon(agent: &ureq::Agent, source: Source) -> Option<PathBuf> {
    let cache = cache_dir().join(format!("{source:?}-web-v4.png").to_lowercase());
    if cache.is_file() {
        return Some(cache);
    }
    let get = |url: &str, limit: u64| -> Option<Vec<u8>> {
        agent
            .get(url)
            .call()
            .ok()?
            .body_mut()
            .with_config()
            .limit(limit)
            .read_to_vec()
            .ok()
    };
    let image = |url: &str| -> Option<image::DynamicImage> {
        image::load_from_memory(&get(url, 3_000_000)?).ok()
    };
    for site in websites(source) {
        // 1. Icônes déclarées par la page d'accueil et son manifeste (comme un navigateur
        //    pour ses raccourcis), de la plus grande à la plus petite.
        let mut candidates: Vec<(u32, String)> = Vec::new();
        if let Some(html) = get(&format!("https://{site}/"), 1_500_000) {
            let (icons, manifest) = page_icons(site, &String::from_utf8_lossy(&html));
            candidates.extend(icons);
            if let Some(m) = manifest
                && let Some(bytes) = get(&m, 500_000)
                && let Ok(v) = serde_json::from_slice::<serde_json::Value>(&bytes)
            {
                for icon in v
                    .get("icons")
                    .and_then(|i| i.as_array())
                    .into_iter()
                    .flatten()
                {
                    let Some(src) = icon.get("src").and_then(|s| s.as_str()) else {
                        continue;
                    };
                    if src.ends_with(".svg") {
                        continue;
                    }
                    let size =
                        announced_size(icon.get("sizes").and_then(|s| s.as_str()).unwrap_or(""));
                    candidates.push((size, absolute(site, src)));
                }
            }
        }
        // 2. Emplacements habituels.
        candidates.push((180, format!("https://{site}/apple-touch-icon.png")));
        candidates.sort_by_key(|c| std::cmp::Reverse(c.0));
        candidates.dedup_by(|a, b| a.1 == b.1);
        for (_, url) in candidates {
            if let Some(img) = image(&url).filter(|i| i.width().min(i.height()) >= 96) {
                return save(source, "web", &img);
            }
        }
    }
    // 3. Service d'icônes de sites de Google, pour chaque site ; à défaut d'une icône nette,
    //    la plus grande trouvée (une petite icône vaut mieux que pas d'icône).
    let mut best: Option<image::DynamicImage> = None;
    for site in websites(source) {
        let Some(img) = image(&format!(
            "https://www.google.com/s2/favicons?domain={site}&sz=256"
        )) else {
            continue;
        };
        if img.width() >= SHARP {
            return save(source, "web", &img);
        }
        if img.width() >= 16 && best.as_ref().is_none_or(|b| b.width() < img.width()) {
            best = Some(img);
        }
    }
    save(source, "web", &best?)
}

#[cfg(windows)]
type Entries = Vec<crate::scan::UninstallEntry>;
#[cfg(not(windows))]
type Entries = Vec<()>;

fn find(source: Source, minecraft_dir: Option<&Path>, entries: &Entries) -> Option<PathBuf> {
    if cfg!(windows) {
        #[cfg_attr(not(windows), allow(unused_mut))]
        let mut candidates = windows_exes(source, minecraft_dir);
        #[cfg(windows)]
        candidates.extend(registry_icons(source, entries));
        #[cfg(not(windows))]
        let _ = entries;
        let cache = cache_dir().join(format!("{source:?}-local-v4.png").to_lowercase());
        let mut seen = std::collections::HashSet::new();
        // Premier fichier dont on arrive vraiment à lire l'icône (un programme sans icône
        // lisible ne doit pas empêcher d'essayer les suivants).
        for exe in candidates.into_iter().filter(|p| p.is_file()) {
            if !seen.insert(exe.clone()) {
                continue;
            }
            let fresh = |c: &Path| {
                let (Ok(a), Ok(b)) = (c.metadata(), exe.metadata()) else {
                    return false;
                };
                matches!((a.modified(), b.modified()), (Ok(x), Ok(y)) if x >= y)
            };
            if fresh(&cache) {
                return Some(cache);
            }
            let is_exe = exe
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("exe"));
            let img = if is_exe {
                crate::exeicon::extract(&exe)
            } else {
                image::open(&exe).ok()
            };
            if let Some(path) = img.and_then(|img| save(source, "local", &img)) {
                return Some(path);
            }
        }
        None
    } else {
        let path = linux_icon(linux_names(source))?;
        save(source, "local", &image::open(&path).ok()?)
    }
}

/// Noms des launchers dans « Ajouter ou supprimer des programmes ».
#[cfg(windows)]
fn registry_names(source: Source) -> &'static [&'static str] {
    match source {
        Source::Steam => &["Steam"],
        Source::Epic => &["Epic Games Launcher"],
        Source::Gog => &["GOG GALAXY", "GOG Galaxy"],
        Source::Heroic => &["Heroic"],
        Source::Riot => &["Riot Client", "Riot Vanguard"],
        Source::MultiMc => &["Prism Launcher", "MultiMC"],
        Source::BattleNet => &["Battle.net"],
        Source::Ea => &["EA app", "EA"],
        Source::Ubisoft => &["Ubisoft Connect", "Ubisoft Game Launcher", "Uplay"],
        Source::Rockstar => &["Rockstar Games Launcher"],
        Source::Itch => &["itch"],
        _ => &[],
    }
}

/// Nom affiché égal au nom cherché, ou suivi d'un numéro de version (« Heroic 2.18.1 »).
#[cfg_attr(not(windows), allow(dead_code))]
fn name_matches(display: &str, name: &str) -> bool {
    let (d, n) = (display.to_lowercase(), name.to_lowercase());
    d == n
        || d.strip_prefix(&n).is_some_and(|rest| {
            let rest = rest.trim_start();
            rest.starts_with(|c: char| c.is_ascii_digit() || c == 'v' || c == '(')
                && rest.len() < display.len()
        })
}

/// Icônes déclarées par les launchers dans le registre (icône d'affichage, ou programme
/// connu dans leur dossier d'installation).
#[cfg(windows)]
fn registry_icons(source: Source, entries: &Entries) -> Vec<PathBuf> {
    let names = registry_names(source);
    let mut out = Vec::new();
    for e in entries {
        if !names.iter().any(|n| name_matches(&e.name, n)) {
            continue;
        }
        out.extend(e.icon.clone());
        if let Some(dir) = &e.install_dir {
            for exe in [
                r"Launcher\Portal\Binaries\Win64\EpicGamesLauncher.exe",
                "GalaxyClient.exe",
                "Battle.net Launcher.exe",
                "Battle.net.exe",
                "UbisoftConnect.exe",
                "upc.exe",
                "Launcher.exe",
                r"EA Desktop\EADesktop.exe",
                "EADesktop.exe",
                "Heroic.exe",
                "prismlauncher.exe",
                "steam.exe",
                "itch.exe",
            ] {
                out.push(dir.join(exe));
            }
        }
    }
    out
}

fn env_dir(var: &str) -> Option<PathBuf> {
    std::env::var_os(var).map(PathBuf::from)
}

/// Emplacements habituels des launchers sous Windows.
fn windows_exes(source: Source, minecraft_dir: Option<&Path>) -> Vec<PathBuf> {
    let pf = env_dir("ProgramFiles").unwrap_or_else(|| r"C:\Program Files".into());
    let pf86 = env_dir("ProgramFiles(x86)").unwrap_or_else(|| r"C:\Program Files (x86)".into());
    let local = env_dir("LOCALAPPDATA").unwrap_or_default();
    match source {
        Source::Steam => crate::scan::steam_roots()
            .into_iter()
            .map(|r| r.join("steam.exe"))
            .chain([pf86.join(r"Steam\steam.exe")])
            .collect(),
        Source::Epic => vec![
            // Nouveau launcher Epic (2026), installé pour l'utilisateur.
            local.join(r"Epic Games\Launcher\EpicGamesLauncher.exe"),
            pf86.join(r"Epic Games\Launcher\Portal\Binaries\Win64\EpicGamesLauncher.exe"),
            pf86.join(r"Epic Games\Launcher\Portal\Binaries\Win32\EpicGamesLauncher.exe"),
            pf.join(r"Epic Games\Launcher\Portal\Binaries\Win64\EpicGamesLauncher.exe"),
            pf.join(r"Epic Games\Launcher\Portal\Binaries\Win32\EpicGamesLauncher.exe"),
            pf86.join(r"Epic Games\Launcher\Engine\Binaries\Win64\EpicGamesLauncher.exe"),
        ],
        Source::Gog => vec![
            pf86.join(r"GOG Galaxy\GalaxyClient.exe"),
            pf.join(r"GOG Galaxy\GalaxyClient.exe"),
        ],
        Source::Heroic => {
            let home = env_dir("USERPROFILE").unwrap_or_default();
            vec![
                local.join(r"Programs\heroic\Heroic.exe"),
                local.join(r"Programs\Heroic\Heroic.exe"),
                pf.join(r"Heroic\Heroic.exe"),
                home.join(r"scoop\apps\heroic\current\Heroic.exe"),
            ]
        }
        Source::Riot => vec![PathBuf::from(
            r"C:\Riot Games\Riot Client\RiotClientServices.exe",
        )],
        Source::MultiMc => {
            let mut v: Vec<PathBuf> = crate::scan::multimc::detect(minecraft_dir)
                .into_iter()
                .map(|i| i.program)
                .collect();
            v.push(local.join(r"Programs\PrismLauncher\prismlauncher.exe"));
            v
        }
        Source::BattleNet => vec![
            pf86.join(r"Battle.net\Battle.net Launcher.exe"),
            pf86.join(r"Battle.net\Battle.net.exe"),
        ],
        Source::Ea => vec![pf.join(r"Electronic Arts\EA Desktop\EA Desktop\EADesktop.exe")],
        Source::Ubisoft => vec![
            pf86.join(r"Ubisoft\Ubisoft Game Launcher\UbisoftConnect.exe"),
            pf86.join(r"Ubisoft\Ubisoft Game Launcher\upc.exe"),
        ],
        Source::Rockstar => vec![pf.join(r"Rockstar Games\Launcher\Launcher.exe")],
        Source::Itch => {
            let mut v = vec![local.join(r"itch\itch.exe")];
            // L'application itch s'installe dans app-<version>.
            if let Ok(entries) = std::fs::read_dir(local.join("itch")) {
                let mut apps: Vec<PathBuf> = entries
                    .flatten()
                    .map(|e| e.path())
                    .filter(|p| {
                        p.file_name()
                            .is_some_and(|n| n.to_string_lossy().starts_with("app-"))
                    })
                    .map(|p| p.join("itch.exe"))
                    .collect();
                apps.sort();
                v.extend(apps.into_iter().rev());
            }
            v
        }
        // Applications protégées (Xbox), pas de programme (ajoutés à la main), Linux.
        Source::Xbox | Source::Manual | Source::Lutris | Source::Bottles => Vec::new(),
    }
}

/// Noms d'icône des launchers dans les thèmes d'icônes Linux.
fn linux_names(source: Source) -> &'static [&'static str] {
    match source {
        Source::Steam => &["steam", "com.valvesoftware.Steam"],
        Source::Heroic => &["com.heroicgameslauncher.hgl", "heroic"],
        Source::Lutris => &["net.lutris.Lutris", "lutris"],
        Source::MultiMc => &["org.prismlauncher.PrismLauncher", "multimc", "MultiMC"],
        Source::Itch => &["io.itch.itch", "itch"],
        Source::Bottles => &["com.usebottles.bottles", "bottles"],
        _ => &[],
    }
}

/// Fichier PNG d'une icône du thème (la plus grande taille disponible, 256 au plus).
fn linux_icon(names: &[&str]) -> Option<PathBuf> {
    let home = dirs::home_dir().unwrap_or_default();
    let roots = [
        home.join(".local/share/icons/hicolor"),
        home.join(".local/share/flatpak/exports/share/icons/hicolor"),
        PathBuf::from("/var/lib/flatpak/exports/share/icons/hicolor"),
        PathBuf::from("/usr/local/share/icons/hicolor"),
        PathBuf::from("/usr/share/icons/hicolor"),
    ];
    const SIZES: [&str; 6] = ["256x256", "128x128", "96x96", "64x64", "48x48", "512x512"];
    for name in names {
        for root in &roots {
            for size in SIZES {
                let p = root.join(size).join("apps").join(format!("{name}.png"));
                if p.is_file() {
                    return Some(p);
                }
            }
        }
        let pixmap = PathBuf::from("/usr/share/pixmaps").join(format!("{name}.png"));
        if pixmap.is_file() {
            return Some(pixmap);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icone_du_theme() {
        let root = dirs::home_dir()
            .unwrap()
            .join(".local/share/icons/hicolor/128x128/apps");
        let _ = std::fs::create_dir_all(&root);
        let p = root.join("playnow-test-launcher.png");
        std::fs::write(&p, b"png").unwrap();
        assert_eq!(
            linux_icon(&["absent", "playnow-test-launcher"]),
            Some(p.clone())
        );
        let _ = std::fs::remove_file(p);
        assert_eq!(linux_icon(&["absent"]), None);
    }

    #[test]
    fn icone_sombre_sur_plaque() {
        // Icône noire sur fond transparent, avec une marge vide.
        let mut img = image::RgbaImage::new(100, 100);
        for x in 20..80 {
            for y in 20..80 {
                img.put_pixel(x, y, image::Rgba([10, 10, 10, 255]));
            }
        }
        let out = finish(&image::DynamicImage::ImageRgba8(img)).to_rgba8();
        // Marges retirées puis plaque claire autour (60 × 1,3 = 78).
        assert_eq!(out.width(), 78);
        assert!(out.get_pixel(39, 3)[0] > 200, "plaque claire");
        assert!(out.get_pixel(39, 39)[0] < 30, "icône conservée");
        // Une icône claire n'a pas de plaque.
        let clair = image::RgbaImage::from_pixel(64, 64, image::Rgba([240, 240, 240, 255]));
        assert_eq!(finish(&image::DynamicImage::ImageRgba8(clair)).width(), 64);
    }

    #[test]
    fn icones_d_une_page() {
        let html = r#"<head><link rel="icon" href="/favicon.ico" sizes="32x32">
            <link rel='apple-touch-icon' href='https://cdn.site/touch.png'>
            <link rel="icon" type="image/png" sizes="192x192" href="/img/icon-192.png?v=1&amp;x=2">
            <link rel="mask-icon" href="/m.svg"><link rel="manifest" href="manifest.json"></head>"#;
        let (icons, manifest) = page_icons("www.site.com", html);
        assert_eq!(
            icons[0],
            (192, "https://www.site.com/img/icon-192.png?v=1&x=2".into())
        );
        assert_eq!(icons[1], (180, "https://cdn.site/touch.png".into()));
        assert_eq!(icons[2], (32, "https://www.site.com/favicon.ico".into()));
        assert_eq!(icons.len(), 3);
        assert_eq!(
            manifest.as_deref(),
            Some("https://www.site.com/manifest.json")
        );
    }

    #[test]
    fn coins_arrondis_sur_icone_pleine() {
        let plein = image::RgbaImage::from_pixel(100, 100, image::Rgba([255, 255, 255, 255]));
        let out = finish(&image::DynamicImage::ImageRgba8(plein)).to_rgba8();
        assert_eq!(out.get_pixel(0, 0)[3], 0, "coin transparent");
        assert_eq!(out.get_pixel(50, 50)[3], 255);
    }

    #[test]
    fn noms_avec_version() {
        assert!(name_matches("Heroic 2.18.1", "Heroic"));
        assert!(name_matches("heroic", "Heroic"));
        assert!(name_matches("Epic Games Launcher", "Epic Games Launcher"));
        assert!(!name_matches("Heroic Quest", "Heroic"));
        assert!(!name_matches("EA SPORTS FC 25", "EA"));
    }
}
