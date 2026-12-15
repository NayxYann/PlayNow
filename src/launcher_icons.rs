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

/// Complète avec les icônes des sites officiels pour les launchers non installés.
pub fn add_web(mut icons: HashMap<Source, PathBuf>) -> HashMap<Source, PathBuf> {
    let agent = crate::covers::make_agent();
    for source in Source::ALL.into_iter().filter(|s| s.available()) {
        if !icons.contains_key(&source)
            && let Some(p) = web_icon(&agent, source)
        {
            icons.insert(source, p);
        }
    }
    icons
}

fn cache_dir() -> PathBuf {
    crate::config::data_dir().join("launchers")
}

/// Site officiel de chaque launcher (pour son icône quand il n'est pas installé).
fn website(source: Source) -> Option<&'static str> {
    Some(match source {
        Source::Steam => "store.steampowered.com",
        Source::Epic => "store.epicgames.com",
        Source::Gog => "www.gog.com",
        Source::Heroic => "heroicgameslauncher.com",
        Source::Lutris => "lutris.net",
        Source::Riot => "www.riotgames.com",
        Source::MultiMc => "prismlauncher.org",
        Source::BattleNet => "battle.net",
        Source::Ea => "www.ea.com",
        Source::Ubisoft => "www.ubisoft.com",
        Source::Xbox => "www.xbox.com",
        Source::Rockstar => "www.rockstargames.com",
        Source::Itch => "itch.io",
        Source::Bottles => "usebottles.com",
        Source::Manual => return None,
    })
}

/// Icône publiée par le site du launcher (service d'icônes de sites de Google, 128 px),
/// gardée en cache : une seule requête par launcher.
fn web_icon(agent: &ureq::Agent, source: Source) -> Option<PathBuf> {
    let site = website(source)?;
    let cache = cache_dir().join(format!("{source:?}-web.png").to_lowercase());
    if cache.is_file() {
        return Some(cache);
    }
    let url = format!("https://www.google.com/s2/favicons?domain={site}&sz=128");
    let bytes = agent
        .get(&url)
        .call()
        .ok()?
        .body_mut()
        .with_config()
        .limit(2_000_000)
        .read_to_vec()
        .ok()?;
    let img = image::load_from_memory(&bytes).ok()?;
    // Une icône minuscule (16 px) serait floue : on garde la vignette.
    if img.width() < 48 {
        return None;
    }
    let _ = std::fs::create_dir_all(cache_dir());
    img.save(&cache).ok()?;
    Some(cache)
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
        let exe = candidates.into_iter().find(|p| p.is_file())?;
        let cache = cache_dir().join(format!("{source:?}.png").to_lowercase());
        let fresh = |c: &Path| {
            let (Ok(a), Ok(b)) = (c.metadata(), exe.metadata()) else {
                return false;
            };
            matches!((a.modified(), b.modified()), (Ok(x), Ok(y)) if x >= y)
        };
        if !fresh(&cache) {
            let is_exe = exe
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("exe"));
            let img = if is_exe {
                crate::exeicon::extract(&exe)?
            } else {
                image::open(&exe).ok()?
            };
            let _ = std::fs::create_dir_all(cache.parent()?);
            img.save(&cache).ok()?;
        }
        Some(cache)
    } else {
        linux_icon(linux_names(source))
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

/// Icônes déclarées par les launchers dans le registre (icône d'affichage, ou programme
/// connu dans leur dossier d'installation).
#[cfg(windows)]
fn registry_icons(source: Source, entries: &Entries) -> Vec<PathBuf> {
    let names = registry_names(source);
    let mut out = Vec::new();
    for e in entries {
        if !names.iter().any(|n| e.name.eq_ignore_ascii_case(n)) {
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
