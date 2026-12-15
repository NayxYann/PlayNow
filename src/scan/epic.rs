//! Epic Games Launcher (Windows) : lit les manifestes *.item du launcher, et en secours
//! la liste `LauncherInstalled.dat` (jeux dont le manifeste manque ou est illisible).

use crate::model::{Game, LaunchMethod, Source};
use serde::Deserialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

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
    // Nouveau launcher Epic (2026) : ses propres fichiers, dans les données locales.
    let mut from_v2 = 0;
    if let Some(root) = v2_root() {
        for g in scan_v2(&root) {
            if !games.iter().any(|x| x.id == g.id) {
                games.push(g);
                from_v2 += 1;
            }
        }
    }
    crate::config::log(format!(
        "Epic : {} jeu(x) par les manifestes, {} par le nouveau launcher, {} en tout",
        from_manifests,
        from_v2,
        games.len()
    ));
    games
}

// ---------------------------------------------------------------- nouveau launcher Epic

/// Dossier de données du nouveau launcher Epic (`%LOCALAPPDATA%\com.epicgames.eglv2`).
pub fn v2_root() -> Option<PathBuf> {
    dirs::data_local_dir()
        .map(|d| d.join("com.epicgames.eglv2"))
        .filter(|d| d.is_dir())
}

/// Jeu de la bibliothèque du nouveau launcher.
pub struct V2Item {
    pub namespace: String,
    pub item_id: String,
    pub app_name: String,
    pub title: String,
}

/// Bibliothèque du compte connecté (`cache/prod/account/<compte>/library-cache.json`).
pub fn v2_library(root: &Path) -> Vec<V2Item> {
    let mut items = Vec::new();
    let Ok(accounts) = std::fs::read_dir(root.join("cache").join("prod").join("account")) else {
        return items;
    };
    for account in accounts.flatten() {
        let Some(text) = json_text(&account.path().join("library-cache.json")) else {
            continue;
        };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else {
            continue;
        };
        for i in v
            .get("items")
            .and_then(|x| x.as_array())
            .into_iter()
            .flatten()
        {
            if i.get("owned").and_then(|x| x.as_bool()) == Some(false)
                || i.get("recordType").and_then(|x| x.as_str()) != Some("APPLICATION")
            {
                continue;
            }
            let get = |k: &str| {
                i.pointer(&format!("/appId/{k}"))
                    .and_then(|x| x.as_str())
                    .map(str::to_string)
            };
            let (Some(namespace), Some(item_id), Some(app_name)) =
                (get("namespaceId"), get("itemId"), get("appName"))
            else {
                continue;
            };
            let title = i
                .get("title")
                .and_then(|x| x.as_str())
                .unwrap_or(&app_name)
                .to_string();
            if !items.iter().any(|x: &V2Item| x.app_name == app_name) {
                items.push(V2Item {
                    namespace,
                    item_id,
                    app_name,
                    title,
                });
            }
        }
    }
    items
}

/// Catalogue en cache : identifiant → (titre, jaquette verticale, est un jeu).
pub fn v2_catalog(root: &Path) -> HashMap<String, (String, Option<String>, bool)> {
    let mut map = HashMap::new();
    let Some(text) = json_text(&root.join("cache").join("prod").join("catalog-cache.json")) else {
        return map;
    };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else {
        return map;
    };
    let Some(items) = v.get("items").and_then(|x| x.as_object()) else {
        return map;
    };
    for (id, entry) in items {
        let item = entry.get("item").unwrap_or(entry);
        let title = item
            .get("title")
            .and_then(|x| x.as_str())
            .unwrap_or_default()
            .to_string();
        let images = item
            .get("keyImages")
            .and_then(|x| x.as_array())
            .cloned()
            .unwrap_or_default();
        let cover = ["DieselGameBoxTall", "OfferImageTall"]
            .iter()
            .find_map(|kind| {
                images.iter().find_map(|img| {
                    (img.get("type").and_then(|t| t.as_str()) == Some(kind))
                        .then(|| img.get("url").and_then(|u| u.as_str()).map(str::to_string))
                        .flatten()
                })
            });
        let paths: Vec<&str> = item
            .get("categories")
            .and_then(|x| x.as_array())
            .map(|c| {
                c.iter()
                    .filter_map(|x| x.get("path").and_then(|p| p.as_str()))
                    .collect()
            })
            .unwrap_or_default();
        let is_dlc = item.get("mainGameItem").is_some_and(|m| !m.is_null());
        let is_game = !is_dlc
            && (paths.is_empty()
                || (paths.contains(&"games") && !paths.iter().any(|p| p.starts_with("addons"))));
        map.insert(id.clone(), (title, cover, is_game));
    }
    map
}

/// Jeux installés par le nouveau launcher (`installations.jsonl` : une ligne par changement,
/// la dernière ligne d'une installation fait foi).
pub fn scan_v2(root: &Path) -> Vec<Game> {
    let Some(text) = json_text(&root.join("installations.jsonl")) else {
        return Vec::new();
    };
    let library = v2_library(root);
    let catalog = v2_catalog(root);
    let mut last: Vec<(String, serde_json::Value)> = Vec::new();
    for line in text.lines() {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(line.trim()) else {
            continue;
        };
        let Some(id) = v.get("installationId").and_then(|x| x.as_str()) else {
            continue;
        };
        match last.iter_mut().find(|(k, _)| k == id) {
            Some(slot) => slot.1 = v,
            None => last.push((id.to_string(), v)),
        }
    }
    let mut games = Vec::new();
    for (_, v) in last {
        let str_of = |k: &str| v.get(k).and_then(|x| x.as_str()).map(str::to_string);
        let flag = |k: &str| v.get(k).and_then(|x| x.as_bool()).unwrap_or(false);
        if !flag("complete") || flag("removed") || flag("uninstalled") || flag("deleted") {
            continue;
        }
        let (Some(dir), Some(ns), Some(item), Some(app)) = (
            str_of("dir").map(PathBuf::from),
            str_of("namespace"),
            str_of("itemId"),
            str_of("artifactId"),
        ) else {
            continue;
        };
        if !dir.is_dir() {
            continue;
        }
        let info = catalog.get(&item);
        if info.is_some_and(|i| !i.2) {
            continue;
        }
        let title = library
            .iter()
            .find(|l| l.item_id == item)
            .map(|l| l.title.clone())
            .or_else(|| info.map(|i| i.0.clone()).filter(|t| !t.is_empty()))
            .or_else(|| dir.file_name().map(|n| n.to_string_lossy().to_string()))
            .unwrap_or_else(|| app.clone());
        let mut g = Game::new(
            format!("epic:{app}"),
            title,
            Source::Epic,
            LaunchMethod::Uri(format!(
                "com.epicgames.launcher://apps/{ns}%3A{item}%3A{app}?action=launch&silent=true"
            )),
        );
        g.icon_source = str_of("launchExecutable")
            .map(|e| dir.join(e))
            .filter(|p| p.is_file());
        g.cover_url = info.and_then(|i| i.1.clone());
        g.install_dir = Some(dir);
        games.push(g);
    }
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
            icon_saved: None,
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

#[cfg(test)]
mod tests_v2 {
    use super::*;

    /// Fichiers au format du nouveau launcher Epic (relevés sur un vrai PC, raccourcis).
    #[test]
    fn nouveau_launcher_epic() {
        let root = std::env::temp_dir().join("playnow-eglv2");
        let _ = std::fs::remove_dir_all(&root);
        let game_dir = root.join("Jeux").join("RollerCoasterTycoon3");
        std::fs::create_dir_all(&game_dir).unwrap();
        std::fs::write(game_dir.join("RCT3.exe"), b"MZ").unwrap();
        let account = root.join("cache/prod/account/0fa6c82f");
        std::fs::create_dir_all(&account).unwrap();
        let dir = game_dir.to_string_lossy().replace('\\', "\\\\");
        std::fs::write(
            root.join("installations.jsonl"),
            format!(
                "{{\"version\":1,\"writtenAt\":\"2026-12-15T18:57:40Z\",\"entries\":0}}\n\
                 {{\"installationId\":\"9BF1\",\"complete\":false,\"dir\":\"{dir}\",\"namespace\":\"f01b\",\"itemId\":\"df38\",\"artifactId\":\"281a\",\"launchExecutable\":\"RCT3.exe\"}}\n\
                 {{\"installationId\":\"9BF1\",\"complete\":true,\"dir\":\"{dir}\",\"namespace\":\"f01b\",\"itemId\":\"df38\",\"artifactId\":\"281a\",\"version\":\"3.2.5.13\",\"launchExecutable\":\"RCT3.exe\"}}\n"
            ),
        )
        .unwrap();
        std::fs::write(
            account.join("library-cache.json"),
            r#"{"items":[
                {"relationshipId":"f01b:df38:281a","appId":{"namespaceId":"f01b","itemId":"df38","appName":"281a"},"recordType":"APPLICATION","title":"RollerCoaster Tycoon® 3: Complete Edition","owned":true},
                {"relationshipId":"jaguar:3257:Jaguar","appId":{"namespaceId":"jaguar","itemId":"3257","appName":"Jaguar"},"recordType":"APPLICATION","title":"Subnautica","owned":true}],
                "schemaVersion":3}"#,
        )
        .unwrap();
        std::fs::write(
            root.join("cache/prod/catalog-cache.json"),
            r#"{"items":{"3257":{"item":{"id":"3257","namespace":"jaguar","title":"Subnautica",
                "keyImages":[{"type":"DieselGameBoxTall","url":"https://cdn1.epicgames.com/item/jaguar/SN_EpicPortrait"}],
                "categories":[{"path":"games"},{"path":"applications"}],"mainGameItem":null}}},
                "schemaVersion":1,"locale":"fr"}"#,
        )
        .unwrap();

        let installed = scan_v2(&root);
        assert_eq!(installed.len(), 1);
        assert_eq!(installed[0].id, "epic:281a");
        assert_eq!(
            installed[0].name,
            "RollerCoaster Tycoon® 3: Complete Edition"
        );
        assert!(matches!(&installed[0].launch, LaunchMethod::Uri(u)
            if u == "com.epicgames.launcher://apps/f01b%3Adf38%3A281a?action=launch&silent=true"));
        assert!(
            installed[0]
                .icon_source
                .as_ref()
                .is_some_and(|p| p.ends_with("RCT3.exe"))
        );

        let library = v2_library(&root);
        assert_eq!(library.len(), 2);
        let catalog = v2_catalog(&root);
        assert_eq!(
            catalog.get("3257").and_then(|c| c.1.as_deref()),
            Some("https://cdn1.epicgames.com/item/jaguar/SN_EpicPortrait")
        );
    }

    /// Lecture des vrais fichiers d'un PC : `PLAYNOW_EGLV2=<dossier> cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn vrais_fichiers_eglv2() {
        let Ok(root) = std::env::var("PLAYNOW_EGLV2") else {
            return;
        };
        let root = PathBuf::from(root);
        let library = v2_library(&root);
        let catalog = v2_catalog(&root);
        for i in &library {
            let c = catalog.get(&i.item_id);
            println!(
                "{} | {} | jeu={:?} | jaquette={}",
                i.title,
                i.app_name,
                c.map(|c| c.2),
                c.and_then(|c| c.1.as_ref()).is_some()
            );
        }
        assert!(!library.is_empty());
    }
}
