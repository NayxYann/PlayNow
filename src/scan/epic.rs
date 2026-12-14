//! Epic Games Launcher (Windows) : lit les manifestes *.item du launcher.

use crate::model::{Game, LaunchMethod, Source};
use serde::Deserialize;
use std::path::PathBuf;

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Manifest {
    display_name: Option<String>,
    install_location: Option<String>,
    app_name: Option<String>,
    catalog_namespace: Option<String>,
    catalog_item_id: Option<String>,
    main_game_app_name: Option<String>,
    launch_executable: Option<String>,
    #[serde(default)]
    app_categories: Vec<String>,
    #[serde(default, rename = "bIsIncompleteInstall")]
    incomplete: bool,
}

fn manifests_dir() -> PathBuf {
    let program_data = std::env::var("PROGRAMDATA").unwrap_or_else(|_| r"C:\ProgramData".into());
    PathBuf::from(program_data)
        .join("Epic")
        .join("EpicGamesLauncher")
        .join("Data")
        .join("Manifests")
}

pub fn scan() -> Vec<Game> {
    let mut games = Vec::new();
    let Ok(entries) = std::fs::read_dir(manifests_dir()) else {
        return games;
    };

    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("item") {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let Ok(m) = serde_json::from_str::<Manifest>(&text) else {
            continue;
        };
        let (Some(app), Some(name)) = (m.app_name.clone(), m.display_name.clone()) else {
            continue;
        };
        if m.incomplete {
            continue;
        }
        // On ignore les DLC et ce qui n'est pas un jeu.
        if let Some(main) = &m.main_game_app_name
            && main != &app
        {
            continue;
        }
        if !m.app_categories.is_empty() && !m.app_categories.iter().any(|c| c == "games") {
            continue;
        }

        let uri = match (&m.catalog_namespace, &m.catalog_item_id) {
            (Some(ns), Some(item)) => format!(
                "com.epicgames.launcher://apps/{ns}%3A{item}%3A{app}?action=launch&silent=true"
            ),
            _ => format!("com.epicgames.launcher://apps/{app}?action=launch&silent=true"),
        };

        // Icône officielle : celle de l'exécutable lancé par Epic.
        let icon_source = match (&m.install_location, &m.launch_executable) {
            (Some(dir), Some(exe)) => Some(PathBuf::from(dir).join(exe)),
            _ => None,
        };
        games.push(Game {
            id: format!("epic:{app}"),
            name,
            source: Source::Epic,
            launch: LaunchMethod::Uri(uri),
            install_dir: m.install_location.map(PathBuf::from),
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
        });
    }
    games
}
