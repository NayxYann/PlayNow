//! Steam (Windows + Linux) : lit libraryfolders.vdf puis chaque appmanifest_*.acf.

use super::vdf;
use crate::model::{Game, LaunchMethod, Source};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// Outils Steam qui ne sont pas des jeux (Proton, runtimes, redistribuables…).
const IGNORED_APPIDS: &[u32] = &[
    228980,  // Steamworks Common Redistributables
    1070560, // Steam Linux Runtime 1.0 (scout)
    1391110, // Steam Linux Runtime 2.0 (soldier)
    1628350, // Steam Linux Runtime 3.0 (sniper)
    1493710, // Proton Experimental
    2180100, // Proton Hotfix
    1826330, // Proton EasyAntiCheat Runtime
    1161040, // Proton BattlEye Runtime
    250820,  // SteamVR
    1007,    // Steamworks SDK Redist
    1245040, // Proton 5.0
    1580130, // Proton 6.3
    2348590, // Proton 8.0
    2805730, // Proton 9.0
];

fn is_tool(appid: u32, name: &str) -> bool {
    let n = name.to_lowercase();
    IGNORED_APPIDS.contains(&appid)
        || n.starts_with("proton ")
        || n.starts_with("steam linux runtime")
        || n.contains("steamworks common")
        || n.contains("steamworks sdk")
        || n.ends_with("dedicated server")
        || n.ends_with(" soundtrack")
        || n.ends_with(" - soundtrack")
        || n.ends_with(" ost")
}

/// Dossiers d'installation possibles de Steam sur ce système.
pub fn candidate_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();

    #[cfg(windows)]
    {
        use winreg::RegKey;
        use winreg::enums::HKEY_CURRENT_USER;
        if let Ok(key) = RegKey::predef(HKEY_CURRENT_USER).open_subkey(r"Software\Valve\Steam")
            && let Ok(p) = key.get_value::<String, _>("SteamPath")
        {
            roots.push(PathBuf::from(p));
        }
        roots.push(PathBuf::from(r"C:\Program Files (x86)\Steam"));
        roots.push(PathBuf::from(r"C:\Program Files\Steam"));
    }

    #[cfg(not(windows))]
    if let Some(home) = dirs::home_dir() {
        roots.push(home.join(".steam/steam"));
        roots.push(home.join(".local/share/Steam"));
        roots.push(home.join(".var/app/com.valvesoftware.Steam/.local/share/Steam"));
        roots.push(home.join("snap/steam/common/.local/share/Steam"));
    }

    roots
}

fn library_paths(root: &Path) -> Vec<PathBuf> {
    let mut libs = vec![root.to_path_buf()];
    let file = root.join("steamapps").join("libraryfolders.vdf");
    if let Ok(text) = std::fs::read_to_string(&file) {
        let v = vdf::parse(&text);
        if let Some(folders) = v.get("libraryfolders") {
            for (_, entry) in folders.entries() {
                // Format récent : { "path" "…" } ; ancien format : "1" "D:\\Jeux"
                if let Some(p) = entry.str("path") {
                    libs.push(PathBuf::from(p));
                } else if let vdf::Vdf::Str(p) = entry
                    && (p.contains('/') || p.contains('\\'))
                {
                    libs.push(PathBuf::from(p));
                }
            }
        }
    }
    libs
}

pub fn scan() -> Vec<Game> {
    let mut games = Vec::new();
    let mut seen_libs = HashSet::new();
    let mut seen_apps = HashSet::new();

    for root in candidate_roots() {
        if !root.join("steamapps").is_dir() {
            continue;
        }
        for lib in library_paths(&root) {
            let key = std::fs::canonicalize(&lib).unwrap_or(lib.clone());
            if !seen_libs.insert(key) {
                continue;
            }
            let steamapps = lib.join("steamapps");
            let Ok(entries) = std::fs::read_dir(&steamapps) else {
                continue;
            };
            for entry in entries.flatten() {
                let fname = entry.file_name().to_string_lossy().to_string();
                if !(fname.starts_with("appmanifest_") && fname.ends_with(".acf")) {
                    continue;
                }
                let Ok(text) = std::fs::read_to_string(entry.path()) else {
                    continue;
                };
                let v = vdf::parse(&text);
                let Some(app) = v.get("AppState") else {
                    continue;
                };
                let Some(appid) = app.str("appid").and_then(|s| s.parse::<u32>().ok()) else {
                    continue;
                };
                let name = app.str("name").unwrap_or("").to_string();
                if name.is_empty() || is_tool(appid, &name) || !seen_apps.insert(appid) {
                    continue;
                }
                // StateFlags & 4 = entièrement installé.
                let flags: u32 = app
                    .str("StateFlags")
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(4);
                if flags & 4 == 0 {
                    continue;
                }
                let install_dir = app
                    .str("installdir")
                    .map(|d| steamapps.join("common").join(d));

                games.push(Game {
                    id: format!("steam:{appid}"),
                    name,
                    source: Source::Steam,
                    launch: LaunchMethod::Uri(format!("steam://rungameid/{appid}")),
                    install_dir,
                    steam_appid: Some(appid),
                    cover: None,
                    cover_custom: false,
                    last_played: None,
                    playtime_secs: 0,
                    companions: Vec::new(),
                    icon: None,
                    icon_custom: false,
                    icon_source: None,
                    cover_source: None,
                    cover_url: None,
                    cover_saved: None,
                    installed: true,
                    icon_saved: None,
                });
            }
        }
    }
    games
}
