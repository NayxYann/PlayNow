//! Heroic Games Launcher (Epic + GOG, surtout sous Linux ; fonctionne aussi sous Windows).

use crate::model::{Game, LaunchMethod, Source};
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub(super) fn config_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(cfg) = dirs::config_dir() {
        roots.push(cfg.join("heroic"));
    }
    #[cfg(not(windows))]
    if let Some(home) = dirs::home_dir() {
        roots.push(home.join(".var/app/com.heroicgameslauncher.hgl/config/heroic"));
    }
    roots
}

fn read_json(path: &Path) -> Option<Value> {
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

fn make_game(app: &str, runner: &str, title: String, install: Option<PathBuf>) -> Game {
    Game {
        id: format!("heroic-{runner}:{app}"),
        name: title,
        source: Source::Heroic,
        launch: LaunchMethod::Uri(format!("heroic://launch?appName={app}&runner={runner}")),
        install_dir: install,
        steam_appid: None,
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
    }
}

/// Titres des jeux GOG, lus dans le cache de la boutique de Heroic.
fn gog_titles(root: &Path) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for file in ["store_cache/gog_library.json", "gog_store/library.json"] {
        let Some(v) = read_json(&root.join(file)) else {
            continue;
        };
        let list = v
            .get("games")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        for g in list {
            let id = g.get("app_name").and_then(Value::as_str);
            let title = g.get("title").and_then(Value::as_str);
            if let (Some(id), Some(title)) = (id, title) {
                map.insert(id.to_string(), title.to_string());
            }
        }
    }
    map
}

/// Jaquettes verticales connues de Heroic (bibliothèques Epic et GOG en cache) :
/// identifiant du jeu → adresse de l'image (`art_cover`).
fn library_art(root: &Path) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for file in [
        "store_cache/legendary_library.json",
        "store_cache/gog_library.json",
        "gog_store/library.json",
        "lib-cache/library.json",
    ] {
        let Some(v) = read_json(&root.join(file)) else {
            continue;
        };
        let list = ["library", "games"]
            .iter()
            .find_map(|k| v.get(*k).and_then(Value::as_array))
            .cloned()
            .unwrap_or_default();
        for g in list {
            let id = g.get("app_name").and_then(Value::as_str);
            let art = g
                .get("art_cover")
                .and_then(Value::as_str)
                .filter(|u| u.starts_with("http"));
            if let (Some(id), Some(art)) = (id, art) {
                map.entry(id.to_string()).or_insert_with(|| art.to_string());
            }
        }
    }
    map
}

pub fn scan() -> Vec<Game> {
    let mut games: Vec<Game> = Vec::new();

    for root in config_roots() {
        if !root.is_dir() {
            continue;
        }
        let art = library_art(&root);

        // Epic via Legendary : { "AppName": { "title": …, "install_path": …, "is_dlc": … } }
        if let Some(Value::Object(map)) =
            read_json(&root.join("legendaryConfig/legendary/installed.json"))
        {
            for (app, info) in map {
                if info.get("is_dlc").and_then(Value::as_bool).unwrap_or(false) {
                    continue;
                }
                let title = info
                    .get("title")
                    .and_then(Value::as_str)
                    .unwrap_or(&app)
                    .to_string();
                let install = info
                    .get("install_path")
                    .and_then(Value::as_str)
                    .map(PathBuf::from);
                // Icône : celle de l'exécutable du jeu (clé « executable » de Legendary).
                let exe = info.get("executable").and_then(Value::as_str);
                let mut game = make_game(&app, "legendary", title, install.clone());
                game.icon_source = install.zip(exe).map(|(d, e)| d.join(e));
                game.cover_url = art.get(&app).cloned();
                games.push(game);
            }
        }

        // GOG : { "installed": [ { "appName": …, "install_path": … } ] }
        if let Some(v) = read_json(&root.join("gog_store/installed.json")) {
            let titles = gog_titles(&root);
            let list = v
                .get("installed")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            for g in list {
                let Some(app) = g.get("appName").and_then(Value::as_str) else {
                    continue;
                };
                if g.get("is_dlc").and_then(Value::as_bool).unwrap_or(false) {
                    continue;
                }
                let install = g
                    .get("install_path")
                    .and_then(Value::as_str)
                    .map(PathBuf::from);
                let title = titles.get(app).cloned().unwrap_or_else(|| {
                    install
                        .as_ref()
                        .and_then(|p| p.file_name())
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| app.to_string())
                });
                // GOG fournit l'icône du jeu (goggame-<id>.ico).
                let mut game = make_game(app, "gog", title, install.clone());
                game.icon_source = install
                    .map(|d| d.join(format!("goggame-{app}.ico")))
                    .filter(|p| p.is_file());
                game.cover_url = art
                    .get(app)
                    .cloned()
                    .or_else(|| Some(format!("gogapi:{app}")));
                games.push(game);
            }
        }
    }

    for root in config_roots() {
        if root.is_dir() {
            games.extend(scan_more(&root));
        }
    }
    games.sort_by(|a, b| a.id.cmp(&b.id));
    games.dedup_by(|a, b| a.id == b.id);
    games
}

/// Titres et jaquettes d'une bibliothèque en cache de Heroic (`library` ou `games`).
fn cached_list(root: &Path, file: &str) -> Vec<Value> {
    read_json(&root.join(file))
        .and_then(|v| {
            ["library", "games"]
                .iter()
                .find_map(|k| v.get(*k).and_then(Value::as_array).cloned())
        })
        .unwrap_or_default()
}

/// Jeux Amazon (Nile) installés et programmes ajoutés à la main dans Heroic.
fn scan_more(root: &Path) -> Vec<Game> {
    let mut games = Vec::new();
    // Amazon : [ { "id": …, "path": … } ], titres dans le cache de la bibliothèque.
    if let Some(Value::Array(list)) = read_json(&root.join("nile_config/nile/installed.json")) {
        let library = cached_list(root, "store_cache/nile_library.json");
        for item in list {
            let Some(app) = item.get("id").and_then(Value::as_str) else {
                continue;
            };
            let info = library
                .iter()
                .find(|g| g.get("app_name").and_then(Value::as_str) == Some(app));
            let install = item.get("path").and_then(Value::as_str).map(PathBuf::from);
            let title = info
                .and_then(|g| g.get("title").and_then(Value::as_str))
                .map(str::to_string)
                .or_else(|| {
                    install
                        .as_ref()
                        .and_then(|p| p.file_name())
                        .map(|n| n.to_string_lossy().to_string())
                })
                .unwrap_or_else(|| app.to_string());
            let mut game = make_game(app, "nile", title, install);
            game.cover_url = info
                .and_then(|g| g.get("art_cover").and_then(Value::as_str))
                .filter(|u| u.starts_with("http"))
                .map(str::to_string);
            games.push(game);
        }
    }
    // Programmes ajoutés à la main dans Heroic (« sideload »).
    for g in cached_list(root, "sideload_apps/library.json") {
        if g.get("is_installed").and_then(Value::as_bool) == Some(false) {
            continue;
        }
        let (Some(app), Some(title)) = (
            g.get("app_name").and_then(Value::as_str),
            g.get("title").and_then(Value::as_str),
        ) else {
            continue;
        };
        let exe = g
            .pointer("/install/executable")
            .and_then(Value::as_str)
            .map(PathBuf::from);
        let mut game = make_game(
            app,
            "sideload",
            title.to_string(),
            exe.as_ref().and_then(|e| e.parent().map(Path::to_path_buf)),
        );
        game.icon_source = exe.filter(|e| e.is_file());
        game.cover_url = ["art_cover", "art_square"]
            .iter()
            .find_map(|k| g.get(*k).and_then(Value::as_str))
            .filter(|u| u.starts_with("http"))
            .map(str::to_string);
        games.push(game);
    }
    games
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amazon_et_programmes_ajoutes() {
        let root = std::env::temp_dir().join("playnow-heroic-more");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("nile_config/nile")).unwrap();
        std::fs::create_dir_all(root.join("store_cache")).unwrap();
        std::fs::create_dir_all(root.join("sideload_apps")).unwrap();
        std::fs::write(
            root.join("nile_config/nile/installed.json"),
            r#"[{"id":"amzn1.adg.product.x","version":"1","path":"/jeux/Fallout 3"}]"#,
        )
        .unwrap();
        std::fs::write(
            root.join("store_cache/nile_library.json"),
            r#"{"library":[{"app_name":"amzn1.adg.product.x","title":"Fallout 3: GOTY","art_cover":"https://cdn/f3.jpg"}]}"#,
        )
        .unwrap();
        std::fs::write(
            root.join("sideload_apps/library.json"),
            r#"{"games":[{"app_name":"abc","title":"Mon émulateur","runner":"sideload","is_installed":true,"install":{"executable":"/opt/emu/emu"}}]}"#,
        )
        .unwrap();
        let g = scan_more(&root);
        assert_eq!(g.len(), 2);
        assert_eq!(g[0].id, "heroic-nile:amzn1.adg.product.x");
        assert_eq!(g[0].name, "Fallout 3: GOTY");
        assert_eq!(g[1].id, "heroic-sideload:abc");
        assert!(matches!(&g[1].launch, LaunchMethod::Uri(u)
            if u == "heroic://launch?appName=abc&runner=sideload"));
    }
}
