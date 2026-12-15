//! GOG (Windows) : jeux déclarés dans le registre par GOG Galaxy / les installateurs GOG.
//! Les jeux GOG sont lancés directement, sans passer par Galaxy.

use crate::model::{Game, LaunchMethod, Source};
use std::path::PathBuf;
use winreg::RegKey;
use winreg::enums::HKEY_LOCAL_MACHINE;

pub fn scan() -> Vec<Game> {
    let mut games = Vec::new();
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);

    for base in [
        r"SOFTWARE\WOW6432Node\GOG.com\Games",
        r"SOFTWARE\GOG.com\Games",
    ] {
        let Ok(root) = hklm.open_subkey(base) else {
            continue;
        };
        for key_name in root.enum_keys().flatten() {
            let Ok(key) = root.open_subkey(&key_name) else {
                continue;
            };
            let get = |name: &str| {
                key.get_value::<String, _>(name)
                    .ok()
                    .filter(|s| !s.is_empty())
            };

            // Un DLC dépend d'un autre jeu.
            if get("dependsOn").is_some() {
                continue;
            }
            let Some(name) = get("gameName") else {
                continue;
            };
            let game_id = get("gameID").unwrap_or_else(|| key_name.clone());
            let id = format!("gog:{game_id}");
            if games.iter().any(|g: &Game| g.id == id) {
                continue;
            }
            let Some(exe) = get("exe") else { continue };
            let exe = PathBuf::from(exe);
            if !exe.exists() {
                continue;
            }
            let install_dir = get("path").map(PathBuf::from);
            let cwd = get("workingDir")
                .map(PathBuf::from)
                .or_else(|| install_dir.clone());
            let args = get("launchParam")
                .map(|p| p.split_whitespace().map(str::to_string).collect())
                .unwrap_or_default();

            // GOG fournit l'icône du jeu (goggame-<id>.ico) ; sinon celle de l'exécutable.
            let icon_source = install_dir
                .as_ref()
                .map(|d| d.join(format!("goggame-{game_id}.ico")))
                .filter(|p| p.is_file())
                .or_else(|| Some(exe.clone()));
            games.push(Game {
                id,
                name,
                source: Source::Gog,
                launch: LaunchMethod::Exe {
                    path: exe,
                    args,
                    cwd,
                },
                install_dir,
                steam_appid: None,
                cover: None,
                cover_custom: false,
                last_played: None,
                playtime_secs: 0,
                companions: Vec::new(),
                icon: None,
                icon_custom: false,
                icon_source,
                cover_source: None,
                // Jaquette verticale officielle, demandée à l'API de GOG.
                cover_url: Some(format!("gogapi:{game_id}")),
                cover_saved: None,
                installed: true,
                icon_saved: None,
            });
        }
    }
    games
}
