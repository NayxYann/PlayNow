//! Jeux possédés mais pas installés (option « Afficher aussi les jeux non installés » des
//! intégrations).
//!
//! Uniquement par des voies officielles ou locales, sans se connecter à la place d'un
//! launcher :
//! - Steam : API Web de Steam, avec la clé de l'utilisateur et le compte connecté à Steam ;
//! - itch.io : base locale de l'application itch, ou API d'itch.io avec la clé de l'utilisateur ;
//! - GOG : base locale de GOG Galaxy (compte connecté dans Galaxy) ;
//! - Epic : catalogue en cache du launcher Epic (compte connecté dans le launcher) ;
//! - Heroic : bibliothèques Epic, GOG et Amazon gardées en cache par Heroic ;
//! - Lutris : bibliothèque de Lutris (jeux liés au compte lutris.net) ;
//! - Riot : jeux Riot (gratuits), quand le client Riot est installé.

use crate::model::{Game, LaunchMethod, Source};
use serde_json::Value;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// Ce qu'il faut chercher : intégrations concernées et clés d'API.
#[derive(Clone, Default)]
pub struct OwnedOptions {
    pub sources: Vec<Source>,
    pub steam_key: String,
    pub itch_key: String,
}

/// Nom simplifié (minuscules, lettres et chiffres) pour repérer un même jeu sous deux sources.
fn simplify(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn owned_game(id: String, name: String, source: Source, launch: LaunchMethod) -> Game {
    let mut g = Game::new(id, name, source, launch);
    g.installed = false;
    g
}

/// Jeux possédés des intégrations demandées, sans ceux déjà installés (même identifiant,
/// même jeu Steam ou même nom).
pub fn scan(opts: &OwnedOptions, installed: &[Game]) -> Vec<Game> {
    let mut found = Vec::new();
    for &source in &opts.sources {
        let games = match source {
            Source::Steam => steam(&opts.steam_key),
            Source::Itch => itch(&opts.itch_key),
            Source::Gog => gog(),
            Source::Epic => epic(),
            Source::Heroic => heroic(),
            Source::Lutris => lutris(),
            Source::Riot => riot(),
            _ => Vec::new(),
        };
        crate::config::log(format!(
            "Jeux possédés {} : {} trouvé(s)",
            source.label(),
            games.len()
        ));
        found.extend(games);
    }
    dedup(found, installed)
}

fn dedup(found: Vec<Game>, installed: &[Game]) -> Vec<Game> {
    let ids: HashSet<&str> = installed.iter().map(|g| g.id.as_str()).collect();
    let names: HashSet<String> = installed.iter().map(|g| simplify(&g.name)).collect();
    let apps: HashSet<u32> = installed.iter().filter_map(|g| g.steam_appid).collect();
    let mut seen = HashSet::new();
    found
        .into_iter()
        .filter(|g| {
            let key = simplify(&g.name);
            !key.is_empty()
                && !ids.contains(g.id.as_str())
                && !names.contains(&key)
                && g.steam_appid.is_none_or(|a| !apps.contains(&a))
                && seen.insert(key)
        })
        .map(|mut g| {
            g.installed = false;
            g
        })
        .collect()
}

/// Copie d'une base SQLite (et de son journal) ouverte à part : le launcher peut garder
/// l'original ouvert et verrouillé.
fn open_copy(path: &Path) -> Option<rusqlite::Connection> {
    if !path.is_file() {
        return None;
    }
    let name = path.file_name()?.to_string_lossy().to_string();
    let tmp = std::env::temp_dir().join(format!("playnow-{name}"));
    std::fs::copy(path, &tmp).ok()?;
    for ext in ["-wal", "-shm"] {
        let src = PathBuf::from(format!("{}{ext}", path.display()));
        let dst = PathBuf::from(format!("{}{ext}", tmp.display()));
        if src.is_file() {
            let _ = std::fs::copy(&src, &dst);
        } else {
            let _ = std::fs::remove_file(&dst);
        }
    }
    match rusqlite::Connection::open(&tmp) {
        Ok(c) => Some(c),
        Err(e) => {
            crate::config::log(format!("Base {} illisible ({e})", path.display()));
            None
        }
    }
}

// ---------------------------------------------------------------- Steam

/// Compte Steam connecté sur cet ordinateur (SteamID64 du dernier utilisé).
fn steam_user() -> Option<String> {
    let mut first = None;
    for root in super::steam_roots() {
        let Ok(text) = std::fs::read_to_string(root.join("config").join("loginusers.vdf")) else {
            continue;
        };
        let v = super::vdf::parse(&text);
        let Some(users) = v
            .entries()
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("users"))
            .map(|(_, u)| u)
        else {
            continue;
        };
        for (id, user) in users.entries() {
            if !id.chars().all(|c| c.is_ascii_digit()) {
                continue;
            }
            let recent = user.entries().iter().any(|(k, v)| {
                k.eq_ignore_ascii_case("MostRecent")
                    && matches!(v, super::vdf::Vdf::Str(s) if s == "1")
            });
            if recent {
                return Some(id.clone());
            }
            first.get_or_insert_with(|| id.clone());
        }
    }
    first
}

fn steam(key: &str) -> Vec<Game> {
    let key = key.trim();
    if key.is_empty() {
        crate::config::log("Jeux possédés Steam : pas de clé d'API Steam");
        return Vec::new();
    }
    let Some(user) = steam_user() else {
        crate::config::log("Jeux possédés Steam : aucun compte Steam connecté sur cet ordinateur");
        return Vec::new();
    };
    let url = format!(
        "https://api.steampowered.com/IPlayerService/GetOwnedGames/v1/\
         ?key={key}&steamid={user}&include_appinfo=1&include_played_free_games=1&format=json"
    );
    let agent = crate::covers::make_agent();
    match agent.get(&url).call() {
        Ok(mut resp) => match resp.body_mut().read_json::<Value>() {
            Ok(v) => steam_games(&v),
            Err(e) => {
                crate::config::log(format!("Jeux possédés Steam : réponse illisible ({e})"));
                Vec::new()
            }
        },
        Err(e) => {
            crate::config::log(format!("Jeux possédés Steam : échec de la requête ({e})"));
            Vec::new()
        }
    }
}

fn steam_games(v: &Value) -> Vec<Game> {
    let list = v
        .pointer("/response/games")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    list.iter()
        .filter_map(|g| {
            let appid = g.get("appid")?.as_u64()? as u32;
            let name = g.get("name")?.as_str()?.trim().to_string();
            if name.is_empty() {
                return None;
            }
            let mut game = owned_game(
                format!("steam:{appid}"),
                name,
                Source::Steam,
                LaunchMethod::Uri(format!("steam://install/{appid}")),
            );
            game.steam_appid = Some(appid);
            Some(game)
        })
        .collect()
}

// ---------------------------------------------------------------- itch.io

fn itch_dir() -> Option<PathBuf> {
    [dirs::config_dir(), dirs::data_dir()]
        .into_iter()
        .flatten()
        .map(|d| d.join("itch"))
        .find(|d| d.join("db").join("butler.db").is_file())
}

fn itch(key: &str) -> Vec<Game> {
    let app = itch_dir();
    let mut games = app
        .as_ref()
        .map(|d| itch_local(&d.join("db").join("butler.db"), true))
        .unwrap_or_default();
    if games.is_empty() && !key.trim().is_empty() {
        games = itch_api(key.trim(), app.is_some());
    }
    games
}

fn itch_game(id: i64, title: String, url: Option<String>, with_app: bool) -> Game {
    // Avec l'application itch : sa page du jeu (bouton Installer) ; sinon la page web.
    let uri = if with_app {
        format!("itch://games/{id}")
    } else {
        url.filter(|u| u.starts_with("https://"))
            .unwrap_or_else(|| "https://itch.io/my-purchases".into())
    };
    owned_game(
        format!("itch:{id}"),
        title,
        Source::Itch,
        LaunchMethod::Uri(uri),
    )
}

/// Jeux du compte connecté à l'application itch (base `butler.db`).
fn itch_local(db: &Path, with_app: bool) -> Vec<Game> {
    let Some(conn) = open_copy(db) else {
        return Vec::new();
    };
    let sql = "SELECT g.id, g.title, g.url, g.classification \
               FROM download_keys k JOIN games g ON g.id = k.game_id";
    let rows = conn.prepare(sql).and_then(|mut st| {
        st.query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, Option<String>>(1)?,
                r.get::<_, Option<String>>(2)?,
                r.get::<_, Option<String>>(3)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()
    });
    match rows {
        Ok(rows) => rows
            .into_iter()
            .filter(|r| r.3.as_deref().is_none_or(|c| c == "game"))
            .filter_map(|(id, title, url, _)| Some(itch_game(id, title?, url, with_app)))
            .collect(),
        Err(e) => {
            crate::config::log(format!("Jeux possédés itch.io : base illisible ({e})"));
            Vec::new()
        }
    }
}

/// Jeux achetés ou réclamés sur itch.io (API officielle, clé de l'utilisateur).
fn itch_api(key: &str, with_app: bool) -> Vec<Game> {
    let agent = crate::covers::make_agent();
    let mut games = Vec::new();
    // Une minute au plus : la recherche des jeux ne doit pas rester bloquée.
    let begin = std::time::Instant::now();
    for page in 1..=100 {
        if begin.elapsed() > std::time::Duration::from_secs(60) {
            crate::config::log("Jeux possédés itch.io : trop long, liste incomplète");
            break;
        }
        let url = format!("https://itch.io/api/1/{key}/my-owned-keys?page={page}");
        let v: Value = match agent.get(&url).call() {
            Ok(mut r) => match r.body_mut().read_json() {
                Ok(v) => v,
                Err(_) => break,
            },
            Err(e) => {
                crate::config::log(format!("Jeux possédés itch.io : échec de la requête ({e})"));
                break;
            }
        };
        let list = itch_page(&v, with_app);
        if list.is_empty() {
            break;
        }
        games.extend(list);
    }
    games
}

fn itch_page(v: &Value, with_app: bool) -> Vec<Game> {
    v.get("owned_keys")
        .and_then(Value::as_array)
        .map(|keys| {
            keys.iter()
                .filter_map(|k| {
                    let g = k.get("game")?;
                    let class = g.get("classification").and_then(Value::as_str);
                    if class.is_some_and(|c| c != "game") {
                        return None;
                    }
                    Some(itch_game(
                        g.get("id")?.as_i64()?,
                        g.get("title")?.as_str()?.to_string(),
                        g.get("url").and_then(Value::as_str).map(str::to_string),
                        with_app,
                    ))
                })
                .collect()
        })
        .unwrap_or_default()
}

// ---------------------------------------------------------------- GOG Galaxy

fn gog() -> Vec<Game> {
    let program_data = std::env::var("PROGRAMDATA").unwrap_or_else(|_| r"C:\ProgramData".into());
    let db = PathBuf::from(program_data)
        .join("GOG.com")
        .join("Galaxy")
        .join("storage")
        .join("galaxy-2.0.db");
    if !db.is_file() {
        crate::config::log("Jeux possédés GOG : GOG Galaxy n'est pas installé");
        return Vec::new();
    }
    gog_local(&db)
}

/// Jeux GOG du compte connecté à GOG Galaxy (base `galaxy-2.0.db`).
fn gog_local(db: &Path) -> Vec<Game> {
    let Some(conn) = open_copy(db) else {
        return Vec::new();
    };
    let query = |sql: &str| -> rusqlite::Result<Vec<(String, Option<String>)>> {
        let mut st = conn.prepare(sql)?;
        st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect()
    };
    let owned = match query(
        "SELECT DISTINCT releaseKey, NULL FROM LibraryReleases WHERE releaseKey LIKE 'gog_%'",
    ) {
        Ok(rows) => rows,
        Err(e) => {
            crate::config::log(format!("Jeux possédés GOG : base illisible ({e})"));
            return Vec::new();
        }
    };
    // Titres : « title » (renommé dans Galaxy) avant « originalTitle ».
    let mut titles = std::collections::HashMap::new();
    for kind in ["originalTitle", "title"] {
        let sql = format!(
            "SELECT gp.releaseKey, gp.value FROM GamePieces gp \
             JOIN GamePieceTypes t ON t.id = gp.gamePieceTypeId \
             WHERE t.type = '{kind}' AND gp.releaseKey LIKE 'gog_%'"
        );
        for (key, value) in query(&sql).unwrap_or_default() {
            let title = value
                .and_then(|v| serde_json::from_str::<Value>(&v).ok())
                .and_then(|v| v.get("title").and_then(Value::as_str).map(str::to_string))
                .filter(|t| !t.is_empty());
            if let Some(t) = title {
                titles.insert(key, t);
            }
        }
    }
    // Extensions (DLC), si Galaxy le précise.
    let dlc: HashSet<String> = query(
        "SELECT releaseKey, NULL FROM ReleaseProperties WHERE isDlc = 1 AND releaseKey LIKE 'gog_%'",
    )
    .unwrap_or_default()
    .into_iter()
    .map(|r| r.0)
    .collect();

    owned
        .into_iter()
        .filter(|(key, _)| !dlc.contains(key))
        .filter_map(|(key, _)| {
            let id = key.strip_prefix("gog_")?.to_string();
            let title = titles.get(&key)?.clone();
            let mut g = owned_game(
                format!("gog:{id}"),
                title,
                Source::Gog,
                LaunchMethod::Uri(format!("goggalaxy://openGameView/{key}")),
            );
            g.cover_url = Some(format!("gogapi:{id}"));
            Some(g)
        })
        .collect()
}

// ---------------------------------------------------------------- Epic

fn epic() -> Vec<Game> {
    let program_data = std::env::var("PROGRAMDATA").unwrap_or_else(|_| r"C:\ProgramData".into());
    let file = PathBuf::from(program_data)
        .join("Epic")
        .join("EpicGamesLauncher")
        .join("Data")
        .join("Catalog")
        .join("catcache.bin");
    let mut games = std::fs::read(&file)
        .map(|raw| epic_catalog(&raw))
        .unwrap_or_default();
    // Nouveau launcher Epic (2026) : bibliothèque du compte en cache.
    let v2 = super::epic::v2_root();
    if let Some(root) = &v2 {
        for g in epic_v2(root) {
            if !games.iter().any(|x| x.id == g.id) {
                games.push(g);
            }
        }
    }
    if !file.is_file() && v2.is_none() {
        crate::config::log("Jeux possédés Epic : launcher Epic introuvable");
    }
    games
}

/// Bibliothèque du compte connecté au nouveau launcher Epic.
fn epic_v2(root: &Path) -> Vec<Game> {
    let catalog = super::epic::v2_catalog(root);
    super::epic::v2_library(root)
        .into_iter()
        .filter(|i| i.namespace != "ue")
        .filter(|i| catalog.get(&i.item_id).is_none_or(|c| c.2))
        .map(|i| {
            let mut g = owned_game(
                format!("epic:{}", i.app_name),
                i.title,
                Source::Epic,
                LaunchMethod::Uri(format!(
                    "com.epicgames.launcher://apps/{}%3A{}%3A{}?action=install",
                    i.namespace, i.item_id, i.app_name
                )),
            );
            g.cover_url = catalog.get(&i.item_id).and_then(|c| c.1.clone());
            g
        })
        .collect()
}

/// Jeux du catalogue en cache du launcher Epic (JSON en base64).
fn epic_catalog(raw: &[u8]) -> Vec<Game> {
    use base64::Engine as _;
    let raw: Vec<u8> = raw
        .iter()
        .copied()
        .filter(|b| !b.is_ascii_whitespace())
        .collect();
    let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(&raw) else {
        return Vec::new();
    };
    let Ok(items) = serde_json::from_slice::<Vec<Value>>(&bytes) else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            // Extensions : rattachées à un jeu principal.
            if item.get("mainGameItem").is_some_and(|m| !m.is_null()) {
                return None;
            }
            let paths: Vec<&str> = item
                .get("categories")
                .and_then(Value::as_array)
                .map(|c| {
                    c.iter()
                        .filter_map(|x| x.get("path").and_then(Value::as_str))
                        .collect()
                })
                .unwrap_or_default();
            if !paths.contains(&"games") || paths.iter().any(|p| p.starts_with("addons")) {
                return None;
            }
            let ns = item.get("namespace")?.as_str()?;
            if ns == "ue" {
                return None;
            }
            let id = item.get("id")?.as_str()?;
            let title = item.get("title")?.as_str()?.to_string();
            let app = item
                .get("releaseInfo")?
                .as_array()?
                .iter()
                .find_map(|r| r.get("appId").and_then(Value::as_str))?;
            let cover = item
                .get("keyImages")
                .and_then(Value::as_array)
                .and_then(|images| {
                    ["DieselGameBoxTall", "OfferImageTall"]
                        .iter()
                        .find_map(|kind| {
                            images.iter().find_map(|img| {
                                (img.get("type").and_then(Value::as_str) == Some(kind))
                                    .then(|| img.get("url").and_then(Value::as_str))
                                    .flatten()
                            })
                        })
                })
                .map(str::to_string);
            let mut g = owned_game(
                format!("epic:{app}"),
                title,
                Source::Epic,
                LaunchMethod::Uri(format!(
                    "com.epicgames.launcher://apps/{ns}%3A{id}%3A{app}?action=install"
                )),
            );
            g.cover_url = cover;
            Some(g)
        })
        .collect()
}

// ---------------------------------------------------------------- Heroic

fn heroic() -> Vec<Game> {
    let mut games = Vec::new();
    for root in super::heroic::config_roots() {
        games.extend(heroic_in(&root));
    }
    games
}

/// Bibliothèques gardées en cache par Heroic : Epic (Legendary), GOG et Amazon (Nile).
fn heroic_in(root: &Path) -> Vec<Game> {
    let mut games = Vec::new();
    for (file, runner) in [
        ("store_cache/legendary_library.json", "legendary"),
        ("store_cache/gog_library.json", "gog"),
        ("gog_store/library.json", "gog"),
        ("store_cache/nile_library.json", "nile"),
    ] {
        let Ok(text) = std::fs::read_to_string(root.join(file)) else {
            continue;
        };
        let Ok(v) = serde_json::from_str::<Value>(&text) else {
            continue;
        };
        let list = ["library", "games"]
            .iter()
            .find_map(|k| v.get(*k).and_then(Value::as_array))
            .cloned()
            .unwrap_or_default();
        for g in list {
            let flag = |k: &str| g.get(k).and_then(Value::as_bool).unwrap_or(false);
            let dlc = flag("is_dlc")
                || g.pointer("/install/is_dlc")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
            if dlc || flag("is_installed") {
                continue;
            }
            let (Some(app), Some(title)) = (
                g.get("app_name").and_then(Value::as_str),
                g.get("title").and_then(Value::as_str),
            ) else {
                continue;
            };
            let mut game = owned_game(
                format!("heroic-{runner}:{app}"),
                title.to_string(),
                Source::Heroic,
                LaunchMethod::Uri(format!("heroic://launch?appName={app}&runner={runner}")),
            );
            game.cover_url = ["art_cover", "art_square"]
                .iter()
                .find_map(|k| g.get(*k).and_then(Value::as_str))
                .filter(|u| u.starts_with("http"))
                .map(str::to_string);
            games.push(game);
        }
    }
    games
}

// ---------------------------------------------------------------- Lutris

fn lutris() -> Vec<Game> {
    #[cfg(not(windows))]
    {
        super::lutris::all_games()
            .into_iter()
            .filter(|e| e.runner.as_deref() != Some("steam") && !e.slug.is_empty())
            .map(|e| {
                owned_game(
                    format!("lutris:{}", e.id),
                    e.name,
                    Source::Lutris,
                    LaunchMethod::Uri(format!("lutris:{}", e.slug)),
                )
            })
            .collect()
    }
    #[cfg(windows)]
    Vec::new()
}

// ---------------------------------------------------------------- Riot

fn riot() -> Vec<Game> {
    let client = super::riot::client_services(&super::riot::riot_data_dir());
    if !client.is_file() {
        crate::config::log("Jeux possédés Riot : client Riot introuvable");
        return Vec::new();
    }
    riot_games(&client)
}

fn riot_games(client: &Path) -> Vec<Game> {
    [
        ("league_of_legends", "League of Legends"),
        ("valorant", "VALORANT"),
        ("bacon", "Legends of Runeterra"),
        ("lion", "2XKO"),
    ]
    .into_iter()
    .map(|(product, name)| {
        owned_game(
            format!("riot:{product}.live"),
            name.to_string(),
            Source::Riot,
            LaunchMethod::Exe {
                path: client.to_path_buf(),
                args: vec![
                    format!("--launch-product={product}"),
                    "--launch-patchline=live".into(),
                ],
                cwd: None,
            },
        )
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steam_reponse() {
        let v: Value = serde_json::from_str(
            r#"{"response":{"game_count":2,"games":[
                {"appid":570,"name":"Dota 2","playtime_forever":10},
                {"appid":10,"name":"Counter-Strike"}]}}"#,
        )
        .unwrap();
        let g = steam_games(&v);
        assert_eq!(g.len(), 2);
        assert_eq!(g[0].id, "steam:570");
        assert_eq!(g[0].steam_appid, Some(570));
        assert!(!g[0].installed);
        assert!(matches!(&g[1].launch, LaunchMethod::Uri(u) if u == "steam://install/10"));
    }

    #[test]
    fn sans_doublon_avec_les_jeux_installes() {
        let mut dota = Game::new(
            "steam:570".into(),
            "Dota 2".into(),
            Source::Steam,
            LaunchMethod::Uri("x".into()),
        );
        dota.steam_appid = Some(570);
        let witcher = Game::new(
            "epic:witcher".into(),
            "The Witcher 3: Wild Hunt".into(),
            Source::Epic,
            LaunchMethod::Uri("x".into()),
        );
        let found = vec![
            owned_game(
                "steam:570".into(),
                "Dota 2".into(),
                Source::Steam,
                LaunchMethod::Uri("y".into()),
            ),
            owned_game(
                "gog:1".into(),
                "The Witcher 3 - Wild Hunt".into(),
                Source::Gog,
                LaunchMethod::Uri("y".into()),
            ),
            owned_game(
                "gog:2".into(),
                "Celeste".into(),
                Source::Gog,
                LaunchMethod::Uri("y".into()),
            ),
            owned_game(
                "heroic-gog:2".into(),
                "Celeste".into(),
                Source::Heroic,
                LaunchMethod::Uri("y".into()),
            ),
        ];
        let out = dedup(found, &[dota, witcher]);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].id, "gog:2");
    }

    #[test]
    fn itch_api_page() {
        let v: Value = serde_json::from_str(
            r#"{"owned_keys":[
                {"id":1,"game_id":42,"game":{"id":42,"title":"Celeste Classic","classification":"game","url":"https://maddymakesgames.itch.io/celeste-classic"}},
                {"id":2,"game_id":43,"game":{"id":43,"title":"Pack","classification":"assets"}}],"page":1}"#,
        )
        .unwrap();
        let g = itch_page(&v, false);
        assert_eq!(g.len(), 1);
        assert_eq!(g[0].id, "itch:42");
        assert!(
            matches!(&g[0].launch, LaunchMethod::Uri(u) if u == "https://maddymakesgames.itch.io/celeste-classic")
        );
        assert!(
            matches!(&itch_page(&v, true)[0].launch, LaunchMethod::Uri(u) if u == "itch://games/42")
        );
    }

    #[test]
    fn itch_base_locale() {
        let db = std::env::temp_dir().join("playnow-test-butler.db");
        let _ = std::fs::remove_file(&db);
        let c = rusqlite::Connection::open(&db).unwrap();
        c.execute_batch(
            "CREATE TABLE games (id INTEGER PRIMARY KEY, url TEXT, title TEXT, classification TEXT);
             CREATE TABLE download_keys (id INTEGER PRIMARY KEY, game_id INTEGER, owner_id INTEGER);
             INSERT INTO games VALUES (42, 'https://a.itch.io/x', 'Celeste Classic', 'game');
             INSERT INTO games VALUES (43, 'https://a.itch.io/y', 'Outil', 'tool');
             INSERT INTO games VALUES (44, 'https://a.itch.io/z', 'Pas acheté', 'game');
             INSERT INTO download_keys VALUES (1, 42, 7);
             INSERT INTO download_keys VALUES (2, 43, 7);",
        )
        .unwrap();
        drop(c);
        let g = itch_local(&db, true);
        assert_eq!(g.len(), 1);
        assert_eq!(g[0].name, "Celeste Classic");
    }

    #[test]
    fn gog_galaxy() {
        let db = std::env::temp_dir().join("playnow-test-galaxy-2.0.db");
        let _ = std::fs::remove_file(&db);
        let c = rusqlite::Connection::open(&db).unwrap();
        c.execute_batch(
            r#"CREATE TABLE LibraryReleases (id INTEGER PRIMARY KEY, releaseKey TEXT, userId INTEGER);
               CREATE TABLE GamePieceTypes (id INTEGER PRIMARY KEY, type TEXT);
               CREATE TABLE GamePieces (id INTEGER PRIMARY KEY, releaseKey TEXT, gamePieceTypeId INTEGER, userId INTEGER, value TEXT);
               CREATE TABLE ReleaseProperties (releaseKey TEXT, isDlc INTEGER, isVisibleInLibrary INTEGER);
               INSERT INTO LibraryReleases VALUES (1, 'gog_1207658924', 1);
               INSERT INTO LibraryReleases VALUES (2, 'gog_99', 1);
               INSERT INTO LibraryReleases VALUES (3, 'steam_570', 1);
               INSERT INTO GamePieceTypes VALUES (1, 'originalTitle');
               INSERT INTO GamePieceTypes VALUES (2, 'title');
               INSERT INTO GamePieces VALUES (1, 'gog_1207658924', 1, 1, '{"title":"Unreal Tournament GOTY"}');
               INSERT INTO GamePieces VALUES (2, 'gog_1207658924', 2, 1, '{"title":"UT 99"}');
               INSERT INTO GamePieces VALUES (3, 'gog_99', 1, 1, '{"title":"Un DLC"}');
               INSERT INTO GamePieces VALUES (4, 'steam_570', 1, 1, '{"title":"Dota 2"}');
               INSERT INTO ReleaseProperties VALUES ('gog_99', 1, 1);"#,
        )
        .unwrap();
        drop(c);
        let g = gog_local(&db);
        assert_eq!(g.len(), 1);
        assert_eq!(g[0].id, "gog:1207658924");
        assert_eq!(g[0].name, "UT 99");
        assert_eq!(g[0].cover_url.as_deref(), Some("gogapi:1207658924"));
    }

    #[test]
    fn catalogue_epic() {
        use base64::Engine as _;
        let json = r#"[
            {"id":"it1","namespace":"ns1","title":"Hades","categories":[{"path":"games"},{"path":"applications"}],
             "releaseInfo":[{"appId":"Min","platform":["Windows"]}],
             "keyImages":[{"type":"DieselGameBoxTall","url":"https://cdn/hades.jpg"}]},
            {"id":"it2","namespace":"ns1","title":"Hades DLC","categories":[{"path":"addons"}],
             "releaseInfo":[{"appId":"MinDlc"}],"mainGameItem":{"id":"it1"}},
            {"id":"it3","namespace":"ue","title":"Unreal Engine","categories":[{"path":"games"}],
             "releaseInfo":[{"appId":"UE_5"}]}]"#;
        let raw = base64::engine::general_purpose::STANDARD.encode(json);
        let g = epic_catalog(raw.as_bytes());
        assert_eq!(g.len(), 1);
        assert_eq!(g[0].id, "epic:Min");
        assert_eq!(g[0].cover_url.as_deref(), Some("https://cdn/hades.jpg"));
        assert!(matches!(&g[0].launch, LaunchMethod::Uri(u)
            if u == "com.epicgames.launcher://apps/ns1%3Ait1%3AMin?action=install"));
    }

    #[test]
    fn bibliotheque_heroic() {
        let root = std::env::temp_dir().join("playnow-test-heroic-owned");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("store_cache")).unwrap();
        std::fs::write(
            root.join("store_cache/legendary_library.json"),
            r#"{"library":[
                {"app_name":"Fortnite","title":"Fortnite","is_installed":true},
                {"app_name":"Sugar","title":"Rocket League","is_installed":false,"art_cover":"https://cdn/rl.jpg"},
                {"app_name":"Dlc","title":"Un DLC","is_installed":false,"install":{"is_dlc":true}}]}"#,
        )
        .unwrap();
        std::fs::write(
            root.join("store_cache/gog_library.json"),
            r#"{"games":[{"app_name":"1207658924","title":"UT 99","is_installed":false}]}"#,
        )
        .unwrap();
        let g = heroic_in(&root);
        let ids: Vec<&str> = g.iter().map(|x| x.id.as_str()).collect();
        assert_eq!(ids, ["heroic-legendary:Sugar", "heroic-gog:1207658924"]);
        assert_eq!(g[0].cover_url.as_deref(), Some("https://cdn/rl.jpg"));
    }

    #[test]
    fn jeux_riot() {
        let g = riot_games(Path::new(
            r"C:\Riot Games\Riot Client\RiotClientServices.exe",
        ));
        assert_eq!(g[0].id, "riot:league_of_legends.live");
        assert!(g.iter().all(|x| !x.installed));
    }
}
