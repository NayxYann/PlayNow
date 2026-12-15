//! Icônes des launchers pour la page Intégrations.
//!
//! Elles sont lues sur l'ordinateur de l'utilisateur, dans les programmes installés (icône
//! de l'exécutable sous Windows, thème d'icônes sous Linux) : PlayNow n'embarque aucun logo.
//! Un launcher absent garde sa vignette de couleur.

use crate::model::Source;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Icônes trouvées, en fichiers PNG (ou image du thème d'icônes).
pub fn find_all(minecraft_dir: Option<&Path>) -> HashMap<Source, PathBuf> {
    let mut out = HashMap::new();
    for source in Source::ALL.into_iter().filter(|s| s.available()) {
        if let Some(p) = find(source, minecraft_dir) {
            out.insert(source, p);
        }
    }
    out
}

fn find(source: Source, minecraft_dir: Option<&Path>) -> Option<PathBuf> {
    if cfg!(windows) {
        let exe = windows_exes(source, minecraft_dir)
            .into_iter()
            .find(|p| p.is_file())?;
        let cache = crate::config::data_dir()
            .join("launchers")
            .join(format!("{source:?}.png").to_lowercase());
        let fresh = |c: &Path| {
            let (Ok(a), Ok(b)) = (c.metadata(), exe.metadata()) else {
                return false;
            };
            matches!((a.modified(), b.modified()), (Ok(x), Ok(y)) if x >= y)
        };
        if !fresh(&cache) {
            let img = crate::exeicon::extract(&exe)?;
            let _ = std::fs::create_dir_all(cache.parent()?);
            img.save(&cache).ok()?;
        }
        Some(cache)
    } else {
        linux_icon(linux_names(source))
    }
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
            pf86.join(r"Epic Games\Launcher\Portal\Binaries\Win64\EpicGamesLauncher.exe"),
            pf86.join(r"Epic Games\Launcher\Portal\Binaries\Win32\EpicGamesLauncher.exe"),
            pf.join(r"Epic Games\Launcher\Portal\Binaries\Win64\EpicGamesLauncher.exe"),
        ],
        Source::Gog => vec![
            pf86.join(r"GOG Galaxy\GalaxyClient.exe"),
            pf.join(r"GOG Galaxy\GalaxyClient.exe"),
        ],
        Source::Heroic => vec![local.join(r"Programs\heroic\Heroic.exe")],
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
}
