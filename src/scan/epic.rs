//! Epic Games Launcher (Windows) : lit les manifestes *.item du launcher, et en secours
//! la liste `LauncherInstalled.dat` (jeux dont le manifeste manque ou est illisible).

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
    app_categories: Option<Vec<String>>,
    #[serde(default, rename = "bIsIncompleteInstall")]
    incomplete: bool,
}

fn epic_data() -> PathBuf {
    let program_data = std::env::var("PROGRAMDATA").unwrap_or_else(|_| r"C:\ProgramData".into());
    PathBuf::from(program_data).join("Epic")
}

/// Texte JSON sans l'éventuelle marque d'ordre des octets (BOM) du début, que le lecteur JSON
/// refuse.
fn json_text(path: &std::path::Path) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    Some(text.trim_start_matches('\u{feff}').to_string())
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Installed {
    #[serde(default)]
    installation_list: Vec<InstalledItem>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct InstalledItem {
    install_location: Option<String>,
    app_name: Option<String>,
    namespace_id: Option<String>,
    item_id: Option<String>,
}

/// Jaquettes verticales du catalogue en cache du launcher (`catcache.bin` : JSON en base64) :
/// identifiant catalogue → adresse de l'image.
fn catalog_art(path: &std::path::Path) -> std::collections::HashMap<String, String> {
    use base64::Engine as _;
    let mut map = std::collections::HashMap::new();
    let Ok(raw) = std::fs::read(path) else {
        return map;
    };
    let raw: Vec<u8> = raw
        .into_iter()
        .filter(|b| !b.is_ascii_whitespace())
        .collect();
    let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(&raw) else {
        return map;
    };
    let Ok(items) = serde_json::from_slice::<Vec<serde_json::Value>>(&bytes) else {
        return map;
    };
    for item in items {
        let Some(id) = item.get("id").and_then(|v| v.as_str()) else {
            continue;
        };
        let images = item
            .get("keyImages")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        let url = ["DieselGameBoxTall", "OfferImageTall", "Thumbnail"]
            .iter()
            .find_map(|kind| {
                images.iter().find_map(|img| {
                    (img.get("type").and_then(|t| t.as_str()) == Some(kind))
                        .then(|| img.get("url").and_then(|u| u.as_str()))
                        .flatten()
                })
            });
        if let Some(url) = url {
            map.insert(id.to_string(), url.to_string());
        }
    }
    map
}

pub fn scan() -> Vec<Game> {
    let data = epic_data().join("EpicGamesLauncher").join("Data");
    let mut games = scan_manifests(&data.join("Manifests"));
    // Jaquettes officielles d'Epic (catalogue en cache du launcher).
    let art = catalog_art(&data.join("Catalog").join("catcache.bin"));
    for g in &mut games {
        if let Some(item) = g.cover_url.take() {
            g.cover_url = art.get(&item).cloned();
        }
    }
    let data = epic_data();
    let from_manifests = games.len();
    // Secours : jeux listés par le launcher mais sans manifeste lisible.
    if let Some(text) = json_text(
        &data
            .join("UnrealEngineLauncher")
            .join("LauncherInstalled.dat"),
    ) && let Ok(list) = serde_json::from_str::<Installed>(&text)
    {
        for item in list.installation_list {
            let (Some(app), Some(dir)) = (item.app_name, item.install_location) else {
                continue;
            };
            let dir = PathBuf::from(dir);
            // Moteurs Unreal et autres outils : pas des jeux.
            if app.starts_with("UE_")
                || !dir.is_dir()
                || games.iter().any(|g| g.id == format!("epic:{app}"))
            {
                continue;
            }
            let name = dir
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| app.clone());
            let uri = match (&item.namespace_id, &item.item_id) {
                (Some(ns), Some(it)) => format!(
                    "com.epicgames.launcher://apps/{ns}%3A{it}%3A{app}?action=launch&silent=true"
                ),
                _ => format!("com.epicgames.launcher://apps/{app}?action=launch&silent=true"),
            };
            let mut g = Game::new(
                format!("epic:{app}"),
                name.clone(),
                Source::Epic,
                LaunchMethod::Uri(uri),
            );
            g.icon_source = crate::exeicon::guess_executables(&dir, &name)
                .into_iter()
                .next();
            g.cover_url = item.item_id.as_ref().and_then(|i| art.get(i).cloned());
            g.install_dir = Some(dir);
            games.push(g);
        }
    }
    crate::config::log(format!(
        "Epic : {} jeu(x) par les manifestes, {} en tout",
        from_manifests,
        games.len()
    ));
    games
}

fn scan_manifests(dir: &std::path::Path) -> Vec<Game> {
    let mut games: Vec<Game> = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        crate::config::log(format!(
            "Epic : dossier des manifestes introuvable ({})",
            dir.display()
        ));
        return games;
    };

    for entry in entries.flatten() {
        let path = entry.path();
        if !path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("item"))
        {
            continue;
        }
        let Some(text) = json_text(&path) else {
            continue;
        };
        let m = match serde_json::from_str::<Manifest>(&text) {
            Ok(m) => m,
            Err(e) => {
                crate::config::log(format!(
                    "Epic : manifeste illisible {} ({e})",
                    path.display()
                ));
                continue;
            }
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
        let categories = m.app_categories.clone().unwrap_or_default();
        if !categories.is_empty() && !categories.iter().any(|c| c.eq_ignore_ascii_case("games")) {
            continue;
        }
        if games.iter().any(|g| g.id == format!("epic:{app}")) {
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
            // Identifiant catalogue : remplacé par l'adresse de la jaquette dans `scan`.
            cover_url: m.catalog_item_id.clone(),
            cover_saved: None,
            installed: true,
        });
    }
    games
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifestes_epic() {
        let dir = std::env::temp_dir().join("playnow-epic-manifests");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // Avec BOM, catégories nulles : doit être lu.
        std::fs::write(
            dir.join("A.item"),
            "\u{feff}{\"DisplayName\":\"Hades\",\"AppName\":\"Min\",\"MainGameAppName\":\"Min\",\
             \"InstallLocation\":\"C:\\\\Jeux\\\\Hades\",\"CatalogNamespace\":\"ns\",\
             \"CatalogItemId\":\"it\",\"AppCategories\":null,\"LaunchExecutable\":\"Hades.exe\"}",
        )
        .unwrap();
        // DLC : ignoré.
        std::fs::write(
            dir.join("B.ITEM"),
            r#"{"DisplayName":"DLC","AppName":"Dlc","MainGameAppName":"Min","AppCategories":["addons"]}"#,
        )
        .unwrap();
        let g = scan_manifests(&dir);
        assert_eq!(g.len(), 1);
        assert_eq!(g[0].name, "Hades");
        assert!(matches!(&g[0].launch, LaunchMethod::Uri(u) if u.contains("ns%3Ait%3AMin")));
    }

    #[test]
    fn catalogue_epic() {
        use base64::Engine as _;
        let json = r#"[{"id":"it","namespace":"ns","title":"Hades","keyImages":[
            {"type":"DieselGameBox","url":"https://cdn/large.jpg"},
            {"type":"DieselGameBoxTall","url":"https://cdn/tall.jpg"}]}]"#;
        let path = std::env::temp_dir().join("playnow-catcache.bin");
        std::fs::write(
            &path,
            base64::engine::general_purpose::STANDARD.encode(json),
        )
        .unwrap();
        let art = catalog_art(&path);
        assert_eq!(
            art.get("it").map(String::as_str),
            Some("https://cdn/tall.jpg")
        );
    }
}
