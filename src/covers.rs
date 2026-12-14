//! Jaquettes : recherche par nom de jeu, téléchargement et cache local.
//!
//! Aucune clé ni compte n'est nécessaire. Sources, dans l'ordre :
//! 1. **Cache local de Steam** (jeux Steam) : le client Steam garde ses jaquettes sur le disque
//!    (`appcache/librarycache`), c'est exactement l'image affichée dans Steam.
//! 2. **Images officielles Steam** : l'API publique de la boutique donne l'adresse exacte des
//!    images. Les jeux récents (ex. *Far Far West*) ont des adresses avec un identifiant
//!    unique : les anciennes adresses « devinées » ne marchent plus pour eux.
//! 3. **Boutique Steam par nom** : la plupart des jeux Epic, GOG ou Lutris existent aussi sur
//!    Steam ; on récupère alors leur jaquette officielle. Pas pour les jeux qui n'y sont jamais
//!    (Riot, instances Minecraft) : on passe directement à la suite.
//! 4. **Recherche d'images sur le web**, comme Playnite : « nom du jeu cover », **sans filtre de
//!    format**, sur DuckDuckGo, puis Qwant, puis Bing (le premier moteur qui répond suffit).
//!    Les images qui ont déjà la bonne forme passent en premier ; sinon l'image est recadrée.
//! 5. **Wikipédia** en dernier recours : l'image principale de l'article du jeu.
//!
//! Tout le travail réseau se fait dans un thread dédié pour ne jamais figer l'interface.

use crate::config::{self, CoverFormat};
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender};
use std::time::Duration;

const MAX_IMAGE_BYTES: u64 = 20 * 1024 * 1024;
/// Navigateur de bureau courant : certains sites refusent les clients inconnus.
const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
                          (KHTML, like Gecko) Chrome/131.0 Safari/537.36";

#[derive(Debug, Clone)]
pub struct Candidate {
    /// Image en taille réelle : adresse web ou chemin local.
    pub url: String,
    /// Miniature affichée dans le sélecteur (adresse utilisable par egui).
    pub thumb: String,
    pub origin: &'static str,
    /// Dimensions annoncées par la source, si connues.
    pub size: Option<(u32, u32)>,
    /// Image officielle (Steam) : forme garantie.
    pub trusted: bool,
}

#[derive(Debug, Clone)]
pub struct SearchParams {
    pub query: String,
    pub steam_appid: Option<u32>,
    pub format: CoverFormat,
    pub web_search: bool,
    /// Chercher le jeu dans la boutique Steam par son nom (inutile pour Riot, Minecraft…).
    pub steam_lookup: bool,
}

pub enum CoverJob {
    /// Cherche et applique automatiquement la meilleure jaquette.
    Auto {
        game_id: String,
        params: SearchParams,
    },
    /// Cherche des propositions pour le sélecteur.
    Search {
        game_id: String,
        params: SearchParams,
    },
    /// Télécharge (ou copie) une image choisie et l'applique.
    Apply { game_id: String, source: String },
}

pub enum CoverResult {
    Applied {
        game_id: String,
        path: PathBuf,
        custom: bool,
    },
    Candidates {
        game_id: String,
        list: Vec<Candidate>,
        /// Sources qui n'ont rien donné ou ont échoué (affiché discrètement).
        notes: Vec<String>,
    },
    /// Aucune jaquette trouvée en mode automatique.
    NotFound {
        game_id: String,
    },
    Error {
        game_id: String,
        message: String,
    },
}

/// Démarre le thread de travail ; renvoie le canal où envoyer les demandes.
pub fn start_worker(results: Sender<CoverResult>, ctx: eframe::egui::Context) -> Sender<CoverJob> {
    let (tx, rx) = std::sync::mpsc::channel::<CoverJob>();
    std::thread::spawn(move || worker(rx, results, ctx));
    tx
}

fn make_agent() -> ureq::Agent {
    ureq::Agent::new_with_config(
        ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(20)))
            .user_agent(USER_AGENT)
            .build(),
    )
}

fn worker(rx: Receiver<CoverJob>, results: Sender<CoverResult>, ctx: eframe::egui::Context) {
    let agent = make_agent();
    for job in rx {
        let res = match job {
            CoverJob::Auto { game_id, params } => {
                let (list, notes) = candidates(&agent, &params, true);
                match list
                    .iter()
                    .take(12)
                    .find_map(|c| fetch(&agent, &c.url, &game_id).ok())
                {
                    Some(path) => CoverResult::Applied {
                        game_id,
                        path,
                        custom: false,
                    },
                    None => {
                        config::log(format!(
                            "jaquette introuvable pour « {} » ({} proposition(s)) {}",
                            params.query,
                            list.len(),
                            notes.join(" · ")
                        ));
                        CoverResult::NotFound { game_id }
                    }
                }
            }
            CoverJob::Search { game_id, params } => {
                let (list, notes) = candidates(&agent, &params, false);
                if list.is_empty() {
                    let mut message = "Aucune jaquette trouvée.".to_string();
                    if !notes.is_empty() {
                        message.push_str(&format!(" ({})", notes.join(" · ")));
                    }
                    CoverResult::Error { game_id, message }
                } else {
                    CoverResult::Candidates {
                        game_id,
                        list,
                        notes,
                    }
                }
            }
            CoverJob::Apply { game_id, source } => match fetch(&agent, &source, &game_id) {
                Ok(path) => CoverResult::Applied {
                    game_id,
                    path,
                    custom: true,
                },
                Err(message) => CoverResult::Error { game_id, message },
            },
        };
        let _ = results.send(res);
        ctx.request_repaint();
    }
}

// ---------------------------------------------------------------- Steam : cache local

/// Adresse `file://` qu'egui sait lire sur chaque système
/// (sous Windows, il faut la forme `file:///C:/…`).
pub fn file_uri(path: &Path) -> String {
    let s = path.to_string_lossy();
    if cfg!(windows) {
        format!("file:///{}", s.replace('\\', "/"))
    } else {
        format!("file://{s}")
    }
}

/// Nom des fichiers de jaquette de Steam selon le format.
fn steam_file_names(format: CoverFormat) -> &'static [&'static str] {
    match format {
        CoverFormat::Portrait => &["library_600x900_2x.jpg", "library_600x900.jpg"],
        CoverFormat::Paysage => &["header.jpg", "library_header.jpg"],
        CoverFormat::Carre => &[],
    }
}

/// Jaquettes déjà présentes dans le cache du client Steam.
/// Anciens clients : `librarycache/<appid>_library_600x900.jpg` ;
/// clients récents : `librarycache/<appid>/[<code>/]library_600x900.jpg`.
fn steam_local_candidates(appid: u32, format: CoverFormat) -> Vec<Candidate> {
    steam_local_candidates_in(&crate::scan::steam_roots(), appid, format)
}

fn steam_local_candidates_in(roots: &[PathBuf], appid: u32, format: CoverFormat) -> Vec<Candidate> {
    let mut out = Vec::new();
    for root in roots {
        let cache = root.join("appcache").join("librarycache");
        for name in steam_file_names(format) {
            let mut found = vec![cache.join(format!("{appid}_{name}"))];
            let dir = cache.join(appid.to_string());
            found.push(dir.join(name));
            if let Ok(entries) = std::fs::read_dir(&dir) {
                for e in entries.flatten() {
                    if e.path().is_dir() {
                        found.push(e.path().join(name));
                    }
                }
            }
            for f in found.into_iter().filter(|f| f.is_file()) {
                out.push(Candidate {
                    thumb: file_uri(&f),
                    url: f.to_string_lossy().to_string(),
                    origin: "Steam (local)",
                    size: None,
                    trusted: true,
                });
            }
        }
    }
    out
}

// ---------------------------------------------------------------- Steam : boutique

#[derive(Deserialize)]
struct GetItems {
    response: GetItemsResponse,
}

#[derive(Deserialize)]
struct GetItemsResponse {
    #[serde(default)]
    store_items: Vec<StoreItemAssets>,
}

#[derive(Deserialize)]
struct StoreItemAssets {
    assets: Option<Assets>,
}

#[derive(Deserialize)]
struct Assets {
    asset_url_format: Option<String>,
    library_capsule: Option<String>,
    library_capsule_2x: Option<String>,
    header: Option<String>,
}

/// Adresses exactes des images d'un jeu, données par l'API publique de la boutique Steam.
fn steam_asset_candidates(
    agent: &ureq::Agent,
    appid: u32,
    format: CoverFormat,
) -> Result<Vec<Candidate>, String> {
    if format == CoverFormat::Carre {
        return Ok(Vec::new());
    }
    let input = format!(
        r#"{{"ids":[{{"appid":{appid}}}],"context":{{"language":"french","country_code":"FR"}},"data_request":{{"include_assets":true}}}}"#
    );
    let url = format!(
        "https://api.steampowered.com/IStoreBrowseService/GetItems/v1/?input_json={}",
        encode(&input)
    );
    let mut resp = agent.get(&url).call().map_err(|e| format!("Steam : {e}"))?;
    let data: GetItems = resp
        .body_mut()
        .read_json()
        .map_err(|e| format!("Steam : réponse illisible ({e})"))?;
    let Some(assets) = data.response.store_items.into_iter().find_map(|i| i.assets) else {
        return Ok(Vec::new());
    };
    let Some(fmt) = assets.asset_url_format else {
        return Ok(Vec::new());
    };
    let files: Vec<String> = match format {
        CoverFormat::Portrait => [assets.library_capsule_2x, assets.library_capsule]
            .into_iter()
            .flatten()
            .collect(),
        _ => assets.header.into_iter().collect(),
    };
    Ok(files
        .into_iter()
        .map(|f| {
            let u = format!(
                "https://shared.akamai.steamstatic.com/store_item_assets/{}",
                fmt.replace("${FILENAME}", &f)
            );
            Candidate {
                thumb: u.clone(),
                url: u,
                origin: "Steam",
                size: None,
                trusted: true,
            }
        })
        .collect())
}

/// Anciennes adresses « devinées » : marchent encore pour beaucoup de jeux plus anciens.
fn steam_legacy_candidates(appid: u32, format: CoverFormat) -> Vec<Candidate> {
    let base = format!("https://cdn.cloudflare.steamstatic.com/steam/apps/{appid}");
    steam_file_names(format)
        .iter()
        .map(|f| {
            let u = format!("{base}/{f}");
            Candidate {
                thumb: u.clone(),
                url: u,
                origin: "Steam",
                size: None,
                trusted: true,
            }
        })
        .collect()
}

/// Nom simplifié pour comparer : minuscules, lettres et chiffres seulement.
pub fn simplify(name: &str) -> String {
    name.to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect()
}

#[derive(Deserialize)]
struct StoreSearch {
    #[serde(default)]
    items: Vec<StoreItem>,
}

#[derive(Deserialize)]
struct StoreItem {
    id: u32,
    name: String,
}

/// Cherche le jeu dans la boutique Steam par son nom.
/// `exact` : ne garder que les noms identiques (mode automatique, pour ne pas se tromper de jeu).
fn steam_store_lookup(agent: &ureq::Agent, name: &str, exact: bool) -> Result<Vec<u32>, String> {
    let url = format!(
        "https://store.steampowered.com/api/storesearch/?term={}&l=french&cc=FR",
        encode(name)
    );
    let mut resp = agent
        .get(&url)
        .call()
        .map_err(|e| format!("boutique Steam : {e}"))?;
    let data: StoreSearch = resp
        .body_mut()
        .read_json()
        .map_err(|e| format!("boutique Steam : {e}"))?;
    let wanted = simplify(name);
    let mut ids: Vec<u32> = data
        .items
        .iter()
        .filter(|i| simplify(&i.name) == wanted)
        .map(|i| i.id)
        .collect();
    if !exact {
        for i in data.items.iter().take(3) {
            if !ids.contains(&i.id) {
                ids.push(i.id);
            }
        }
    }
    Ok(ids)
}

/// Toutes les images Steam d'un jeu (officielles puis anciennes adresses).
fn steam_app_candidates(
    agent: &ureq::Agent,
    appid: u32,
    format: CoverFormat,
    notes: &mut Vec<String>,
) -> Vec<Candidate> {
    let mut list = steam_asset_candidates(agent, appid, format).unwrap_or_else(|e| {
        notes.push(e);
        Vec::new()
    });
    for c in steam_legacy_candidates(appid, format) {
        if !list.iter().any(|x| x.url == c.url) {
            list.push(c);
        }
    }
    list
}

// ---------------------------------------------------------------- recherche web

/// Recherche d'images DuckDuckGo (même source que Playnite).
/// Étape 1 : la page de recherche donne un jeton `vqd` ; étape 2 : `i.js` renvoie du JSON.
fn ddg_candidates(agent: &ureq::Agent, query: &str) -> Result<Vec<Candidate>, String> {
    let q = encode(query);
    // Le jeton est obtenu par un envoi de formulaire (méthode actuelle), sinon par la page.
    let read = |r: Result<ureq::http::Response<ureq::Body>, ureq::Error>| -> Option<String> {
        r.ok()?
            .body_mut()
            .with_config()
            .limit(4 * 1024 * 1024)
            .read_to_string()
            .ok()
    };
    let posted = read(
        agent
            .post("https://duckduckgo.com/")
            .header("Accept-Language", "fr-FR,fr;q=0.9,en;q=0.8")
            .content_type("application/x-www-form-urlencoded")
            .send(format!("q={q}")),
    );
    let vqd = posted.as_deref().and_then(extract_vqd).or_else(|| {
        read(
            agent
                .get(&format!(
                    "https://duckduckgo.com/?q={q}&iax=images&ia=images"
                ))
                .header("Accept-Language", "fr-FR,fr;q=0.9,en;q=0.8")
                .call(),
        )
        .as_deref()
        .and_then(extract_vqd)
    });
    let vqd = vqd.ok_or("DuckDuckGo : jeton de recherche introuvable")?;

    #[derive(Deserialize)]
    struct Res {
        #[serde(default)]
        results: Vec<Item>,
    }
    #[derive(Deserialize)]
    struct Item {
        image: String,
        thumbnail: Option<String>,
        width: Option<u32>,
        height: Option<u32>,
    }
    let url = format!(
        "https://duckduckgo.com/i.js?l=fr-fr&o=json&q={q}&vqd={}&f=,,,,,&p=1",
        encode(&vqd)
    );
    let data: Res = agent
        .get(&url)
        .header("Referer", "https://duckduckgo.com/")
        .header("Accept", "application/json, text/javascript, */*; q=0.01")
        .call()
        .map_err(|e| format!("DuckDuckGo : {e}"))?
        .body_mut()
        .read_json()
        .map_err(|e| format!("DuckDuckGo : réponse illisible ({e})"))?;
    Ok(data
        .results
        .into_iter()
        .filter(|i| i.image.starts_with("http"))
        .map(|i| Candidate {
            thumb: i.thumbnail.unwrap_or_else(|| i.image.clone()),
            url: i.image,
            origin: "Web",
            size: i.width.zip(i.height),
            trusted: false,
        })
        .collect())
}

/// Le jeton `vqd` apparaît sous la forme `vqd="4-123…"`, `vqd='…'` ou `vqd=4-123…&`.
pub fn extract_vqd(html: &str) -> Option<String> {
    let start = html.find("vqd=")? + 4;
    let rest = &html[start..];
    let (rest, end_chars): (&str, &[char]) = match rest.chars().next()? {
        '"' => (&rest[1..], &['"']),
        '\'' => (&rest[1..], &['\'']),
        _ => (rest, &['&', '"', '\'', ' ', ';', ',', ')']),
    };
    let end = rest.find(end_chars).unwrap_or(rest.len());
    let v = &rest[..end];
    (!v.is_empty() && v.len() < 200).then(|| v.to_string())
}

/// Recherche d'images Qwant (API JSON publique, avec les dimensions de chaque image).
fn qwant_candidates(agent: &ureq::Agent, query: &str) -> Result<Vec<Candidate>, String> {
    #[derive(Deserialize)]
    struct Res {
        data: Option<Data>,
    }
    #[derive(Deserialize)]
    struct Data {
        result: Option<Inner>,
    }
    #[derive(Deserialize)]
    struct Inner {
        #[serde(default)]
        items: Vec<Item>,
    }
    #[derive(Deserialize)]
    struct Item {
        media: Option<String>,
        thumbnail: Option<String>,
        width: Option<serde_json::Value>,
        height: Option<serde_json::Value>,
    }
    let num = |v: &Option<serde_json::Value>| -> Option<u32> {
        match v.as_ref()? {
            serde_json::Value::Number(n) => n.as_u64().map(|n| n as u32),
            serde_json::Value::String(s) => s.parse().ok(),
            _ => None,
        }
    };
    let url = format!(
        "https://api.qwant.com/v3/search/images?q={}&count=50&locale=fr_FR&offset=0&device=desktop&safesearch=1",
        encode(query)
    );
    let res: Res = agent
        .get(&url)
        .header("Accept-Language", "fr-FR,fr;q=0.9")
        .call()
        .map_err(|e| format!("Qwant : {e}"))?
        .body_mut()
        .read_json()
        .map_err(|e| format!("Qwant : réponse illisible ({e})"))?;
    let items = res
        .data
        .and_then(|d| d.result)
        .map(|r| r.items)
        .unwrap_or_default();
    Ok(items
        .into_iter()
        .filter_map(|i| {
            let media = i.media.filter(|m| m.starts_with("http"))?;
            let size = num(&i.width).zip(num(&i.height));
            let thumb = i
                .thumbnail
                .map(|t| {
                    if t.starts_with("//") {
                        format!("https:{t}")
                    } else {
                        t
                    }
                })
                .unwrap_or_else(|| media.clone());
            Some(Candidate {
                url: media,
                thumb,
                origin: "Web",
                size,
                trusted: false,
            })
        })
        .collect())
}

/// Image principale de l'article Wikipédia du jeu (dernier recours, toujours disponible).
fn wikipedia_candidates(agent: &ureq::Agent, query: &str) -> Result<Vec<Candidate>, String> {
    #[derive(Deserialize)]
    struct Res {
        query: Option<Query>,
    }
    #[derive(Deserialize)]
    struct Query {
        #[serde(default)]
        pages: std::collections::HashMap<String, Page>,
    }
    #[derive(Deserialize)]
    struct Page {
        index: Option<u32>,
        original: Option<Img>,
        thumbnail: Option<Img>,
    }
    #[derive(Deserialize)]
    struct Img {
        source: String,
        width: Option<u32>,
        height: Option<u32>,
    }
    let mut out = Vec::new();
    for lang in ["fr", "en"] {
        let url = format!(
            "https://{lang}.wikipedia.org/w/api.php?action=query&format=json&generator=search\
             &gsrsearch={}&gsrlimit=3&prop=pageimages&piprop=original%7Cthumbnail&pithumbsize=300",
            encode(&format!("{query} jeu vidéo"))
        );
        let Ok(mut resp) = agent.get(&url).call() else {
            continue;
        };
        let Ok(res) = resp.body_mut().read_json::<Res>() else {
            continue;
        };
        let mut pages: Vec<Page> = res
            .query
            .map(|q| q.pages.into_values().collect())
            .unwrap_or_default();
        pages.sort_by_key(|p| p.index.unwrap_or(99));
        for p in pages {
            if let Some(o) = p.original
                && !o.source.to_lowercase().ends_with(".svg")
                && !out.iter().any(|c: &Candidate| c.url == o.source)
            {
                out.push(Candidate {
                    thumb: p.thumbnail.map(|t| t.source).unwrap_or(o.source.clone()),
                    url: o.source,
                    origin: "Wikipédia",
                    size: o.width.zip(o.height),
                    trusted: false,
                });
            }
        }
    }
    if out.is_empty() {
        return Err("Wikipédia : aucun résultat".into());
    }
    Ok(out)
}

/// Recherche d'images Bing (secours si DuckDuckGo ne répond pas).
fn bing_candidates(agent: &ureq::Agent, query: &str) -> Result<Vec<Candidate>, String> {
    let url = format!(
        "https://www.bing.com/images/search?q={}&form=HDRSC2&first=1",
        encode(query)
    );
    let html = agent
        .get(&url)
        .header("Accept-Language", "fr-FR,fr;q=0.9,en;q=0.8")
        .header("Cookie", "SRCHHPGUSR=ADLT=MODERATE; BCP=AD=0&AL=0&SM=0")
        .call()
        .map_err(|e| format!("Bing : {e}"))?
        .body_mut()
        .with_config()
        .limit(8 * 1024 * 1024)
        .read_to_string()
        .map_err(|e| format!("Bing : {e}"))?;
    Ok(parse_bing(&html)
        .into_iter()
        .map(|(url, thumb)| Candidate {
            url,
            thumb,
            origin: "Web",
            size: None,
            trusted: false,
        })
        .collect())
}

fn html_unescape(s: &str) -> String {
    s.replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

/// Extrait (image, miniature) des résultats Bing : chaque résultat porte un attribut
/// `m="{…"murl":"…","turl":"…"…}"` (JSON échappé en HTML).
pub fn parse_bing(html: &str) -> Vec<(String, String)> {
    #[derive(Deserialize)]
    struct Meta {
        murl: Option<String>,
        turl: Option<String>,
    }
    let mut out: Vec<(String, String)> = Vec::new();
    let mut rest = html;
    while let Some(pos) = rest.find(" m=\"{") {
        let after = &rest[pos + 4..];
        let Some(end) = after.find('"') else { break };
        let raw = html_unescape(&after[..end]);
        rest = &after[end..];
        let Ok(meta) = serde_json::from_str::<Meta>(&raw) else {
            continue;
        };
        if let Some(murl) = meta.murl.filter(|u| u.starts_with("http")) {
            let thumb = meta.turl.unwrap_or_else(|| murl.clone());
            if !out.iter().any(|(u, _)| u == &murl) {
                out.push((murl, thumb));
            }
        }
    }
    out
}

/// Recherche web « nom du jeu cover » ; les images à la bonne forme passent devant.
fn web_candidates(
    agent: &ureq::Agent,
    query: &str,
    format: CoverFormat,
    notes: &mut Vec<String>,
) -> Vec<Candidate> {
    let q = format!("{query} cover");
    let mut list = match ddg_candidates(agent, &q) {
        Ok(l) if !l.is_empty() => l,
        Ok(_) => {
            notes.push("DuckDuckGo : aucun résultat".into());
            Vec::new()
        }
        Err(e) => {
            notes.push(e);
            Vec::new()
        }
    };
    // Moteur suivant si le précédent n'a rien donné (ou presque).
    type Engine = fn(&ureq::Agent, &str) -> Result<Vec<Candidate>, String>;
    let others: [(&str, Engine); 2] = [("Qwant", qwant_candidates), ("Bing", bing_candidates)];
    for (name, engine) in others {
        if list.len() >= 5 {
            break;
        }
        match engine(agent, &q) {
            Ok(l) if !l.is_empty() => {
                for c in l {
                    if !list.iter().any(|x| x.url == c.url) {
                        list.push(c);
                    }
                }
            }
            Ok(_) => notes.push(format!("{name} : aucun résultat")),
            Err(e) => notes.push(e),
        }
    }
    list.truncate(40);
    // Tri stable : bonne forme d'abord, sans changer l'ordre de pertinence entre elles.
    list.sort_by_key(|c| match c.size {
        Some((w, h)) if format.accepts(w, h) => 0,
        None => 1,
        Some(_) => 2,
    });
    list
}

// ---------------------------------------------------------------- assemblage

/// Toutes les propositions, dans l'ordre de préférence.
/// `auto` : mode automatique (nom identique exigé dans la boutique Steam).
fn candidates(agent: &ureq::Agent, p: &SearchParams, auto: bool) -> (Vec<Candidate>, Vec<String>) {
    let mut list: Vec<Candidate> = Vec::new();
    let mut notes = Vec::new();
    let query = p.query.trim();
    let push = |list: &mut Vec<Candidate>, more: Vec<Candidate>| {
        for c in more {
            if !list.iter().any(|x| x.url == c.url) {
                list.push(c);
            }
        }
    };

    // 1-2. Jeu Steam : cache local puis images officielles.
    if let Some(appid) = p.steam_appid {
        push(&mut list, steam_local_candidates(appid, p.format));
        push(
            &mut list,
            steam_app_candidates(agent, appid, p.format, &mut notes),
        );
    }
    // 3. Boutique Steam par nom (jeux Epic, GOG, Lutris…).
    let trusted_found = list.iter().any(|c| c.trusted);
    if p.steam_lookup
        && !query.is_empty()
        && p.format != CoverFormat::Carre
        && !(auto && trusted_found)
    {
        match steam_store_lookup(agent, query, auto) {
            Ok(ids) => {
                for id in ids.into_iter().filter(|id| Some(*id) != p.steam_appid) {
                    push(
                        &mut list,
                        steam_app_candidates(agent, id, p.format, &mut notes),
                    );
                }
            }
            Err(e) => notes.push(e),
        }
    }
    // 4. Recherche web, comme Playnite.
    if p.web_search && !query.is_empty() {
        push(
            &mut list,
            web_candidates(agent, query, p.format, &mut notes),
        );
    }
    // 5. Wikipédia, si rien d'autre n'a marché (ou en complément dans le sélecteur).
    if p.web_search && !query.is_empty() && (!auto || list.is_empty()) {
        match wikipedia_candidates(agent, query) {
            Ok(more) => push(&mut list, more),
            Err(e) => notes.push(e),
        }
    }
    if list.is_empty() {
        config::log(format!(
            "aucune jaquette pour « {query} » : {}",
            notes.join(" · ")
        ));
    }
    (list, notes)
}

// ---------------------------------------------------------------- stockage

fn safe_name(id: &str) -> String {
    id.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// Taille maximale gardée sur disque : suffisante pour un écran haute densité,
/// et légère en mémoire même avec des centaines de jeux.
const MAX_W: u32 = 400;
const MAX_H: u32 = 600;

/// Enregistre l'image (réduite si besoin) sous un nom unique.
fn store(bytes: &[u8], game_id: &str) -> Result<PathBuf, String> {
    let fmt =
        image::guess_format(bytes).map_err(|_| "ce fichier n'est pas une image".to_string())?;
    // Le décodage vérifie aussi qu'on n'a pas reçu une page d'erreur HTML.
    let img = image::load_from_memory(bytes).map_err(|e| format!("image illisible : {e}"))?;
    if img.width() < 80 || img.height() < 80 {
        return Err("image trop petite".into());
    }
    let img = if img.width() > MAX_W || img.height() > MAX_H {
        img.thumbnail(MAX_W, MAX_H)
    } else {
        img
    };

    // PNG si l'image a de la transparence, JPEG sinon.
    let (out_fmt, ext, img) = if fmt == image::ImageFormat::Png && img.color().has_alpha() {
        (
            image::ImageFormat::Png,
            "png",
            image::DynamicImage::ImageRgba8(img.to_rgba8()),
        )
    } else {
        (
            image::ImageFormat::Jpeg,
            "jpg",
            image::DynamicImage::ImageRgb8(img.to_rgb8()),
        )
    };
    let mut buf = std::io::Cursor::new(Vec::new());
    img.write_to(&mut buf, out_fmt)
        .map_err(|e| format!("conversion impossible : {e}"))?;

    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let path = config::covers_dir().join(format!("{}-{stamp}.{ext}", safe_name(game_id)));
    std::fs::write(&path, buf.into_inner()).map_err(|e| format!("écriture impossible : {e}"))?;
    Ok(path)
}

/// Récupère une image (adresse web ou fichier local) et l'enregistre.
fn fetch(agent: &ureq::Agent, source: &str, game_id: &str) -> Result<PathBuf, String> {
    let source = source.trim().trim_matches('"');
    if source.starts_with("http://") || source.starts_with("https://") {
        let mut resp = agent
            .get(source)
            .call()
            .map_err(|e| format!("téléchargement impossible : {e}"))?;
        let bytes = resp
            .body_mut()
            .with_config()
            .limit(MAX_IMAGE_BYTES)
            .read_to_vec()
            .map_err(|e| format!("téléchargement interrompu : {e}"))?;
        store(&bytes, game_id)
    } else {
        let path = match source.strip_prefix("file:///") {
            Some(p) if cfg!(windows) => p.to_string(),
            Some(p) => format!("/{p}"),
            None => source.strip_prefix("file://").unwrap_or(source).to_string(),
        };
        let bytes =
            std::fs::read(&path).map_err(|e| format!("lecture de {path} impossible : {e}"))?;
        store(&bytes, game_id)
    }
}

/// Encode un texte pour une adresse web.
fn encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Supprime une ancienne jaquette si elle est dans le cache de PlayNow.
pub fn remove_cached(path: &std::path::Path) {
    if path.starts_with(config::covers_dir()) {
        let _ = std::fs::remove_file(path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reduction_et_enregistrement() {
        let big = image::RgbImage::from_pixel(1200, 1800, image::Rgb([200, 40, 40]));
        let mut png = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(big)
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let path = store(png.get_ref(), "test:reduction").unwrap();
        let saved = image::open(&path).unwrap();
        assert_eq!((saved.width(), saved.height()), (400, 600));
        assert_eq!(path.extension().unwrap(), "jpg");
        remove_cached(&path);
        assert!(!path.exists());
        assert!(store(b"<html>erreur</html>", "test:x").is_err());
    }

    #[test]
    fn fichier_local() {
        let dir = std::env::temp_dir().join("playnow-test-local");
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("jaquette.png");
        image::RgbImage::from_pixel(300, 450, image::Rgb([1, 2, 3]))
            .save(&f)
            .unwrap();
        let agent = make_agent();
        let p = fetch(&agent, &f.to_string_lossy(), "test:local").unwrap();
        remove_cached(&p);
        let p = fetch(&agent, &file_uri(&f), "test:local").unwrap();
        remove_cached(&p);
    }

    #[test]
    fn lecture_resultats_web() {
        let html = r#"<div><a class="iusc" style="" m="{&quot;cid&quot;:&quot;x&quot;,&quot;murl&quot;:&quot;https://exemple.fr/hades-cover.jpg&quot;,&quot;turl&quot;:&quot;https://tse1.mm.bing.net/th?id=1&quot;}" href="/images/search?view=detailV2"></a>
        <a class="iusc" m="{&quot;murl&quot;:&quot;https://exemple.fr/b.png?a=1&amp;b=2&quot;,&quot;turl&quot;:&quot;https://tse2.mm.bing.net/th?id=2&quot;}"></a>
        <a class="iusc" m="{&quot;murl&quot;:&quot;https://exemple.fr/hades-cover.jpg&quot;}"></a></div>"#;
        let r = parse_bing(html);
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].0, "https://exemple.fr/hades-cover.jpg");
        assert_eq!(r[1].0, "https://exemple.fr/b.png?a=1&b=2");

        assert_eq!(
            extract_vqd(r#"<script>vqd="4-1234567890";</script>"#).as_deref(),
            Some("4-1234567890")
        );
        assert_eq!(
            extract_vqd("nrj('/d.js?q=x&vqd=4-99887766&kl=fr')").as_deref(),
            Some("4-99887766")
        );
        assert_eq!(extract_vqd("rien"), None);
    }

    #[test]
    fn cache_local_steam() {
        // Faux dossier Steam temporaire (format des clients récents et anciens).
        let root = std::env::temp_dir().join("playnow-test-steam");
        let cache = root.join("appcache/librarycache");
        std::fs::create_dir_all(cache.join("999001/abc123")).unwrap();
        std::fs::write(cache.join("999001/abc123/library_600x900.jpg"), b"x").unwrap();
        std::fs::write(cache.join("999002_library_600x900.jpg"), b"x").unwrap();
        let roots = vec![root.clone()];
        let new = steam_local_candidates_in(&roots, 999001, CoverFormat::Portrait);
        let old = steam_local_candidates_in(&roots, 999002, CoverFormat::Portrait);
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(new.len(), 1);
        assert!(new[0].url.ends_with("library_600x900.jpg"));
        assert_eq!(old.len(), 1);
    }

    #[test]
    fn noms() {
        assert_eq!(
            encode("The Witcher 3: Wild Hunt"),
            "The%20Witcher%203%3A%20Wild%20Hunt"
        );
        assert_eq!(safe_name("heroic-gog:1207"), "heroic-gog_1207");
        assert_eq!(simplify("Far Far West™"), simplify("FAR FAR WEST"));
        assert!(CoverFormat::Portrait.accepts(600, 900));
        assert!(!CoverFormat::Portrait.accepts(920, 430));
    }
}
