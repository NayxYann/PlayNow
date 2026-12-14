//! Jaquettes : recherche par nom de jeu + format, téléchargement et cache local.
//!
//! Sources, dans l'ordre (aucune clé n'est nécessaire pour les trois premières) :
//! 1. **Steam (identifiant connu)** : image officielle d'un jeu Steam.
//! 2. **Boutique Steam (par nom)** : on cherche le nom du jeu dans la boutique Steam ; la plupart
//!    des jeux Epic / GOG / Lutris y existent aussi, et on récupère leur jaquette officielle.
//! 3. **Recherche web** : recherche d'images « nom du jeu cover », filtrée par forme (portrait,
//!    paysage, carré) ; la première image au bon format est retenue, comme dans Playnite.
//! 4. **SteamGridDB** (facultatif, avec une clé gratuite) : jaquettes faites par la communauté.
//!
//! Tout le travail réseau se fait dans un thread dédié pour ne jamais figer l'interface.

use crate::config::{self, CoverFormat};
use serde::Deserialize;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender};
use std::time::Duration;

const SGDB_API: &str = "https://www.steamgriddb.com/api/v2";
const MAX_IMAGE_BYTES: u64 = 20 * 1024 * 1024;
/// Navigateur de bureau courant : certains sites refusent les clients inconnus.
const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
                          (KHTML, like Gecko) Chrome/131.0 Safari/537.36";

#[derive(Debug, Clone)]
pub struct Candidate {
    /// Image en taille réelle.
    pub url: String,
    /// Miniature affichée dans le sélecteur.
    pub thumb: String,
    pub origin: &'static str,
    /// Image officielle (Steam) : son format est garanti, pas besoin de le vérifier.
    pub trusted: bool,
}

#[derive(Debug, Clone)]
pub struct SearchParams {
    pub query: String,
    pub steam_appid: Option<u32>,
    pub format: CoverFormat,
    pub sgdb_key: String,
    pub web_search: bool,
}

pub enum CoverJob {
    /// Cherche et applique automatiquement la première jaquette trouvée.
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
                let (list, _) = candidates(&agent, &params, true);
                let found = list.into_iter().find_map(|c| {
                    let check = if c.trusted { None } else { Some(params.format) };
                    download(&agent, &c.url, &game_id, check).ok()
                });
                match found {
                    Some(path) => CoverResult::Applied {
                        game_id,
                        path,
                        custom: false,
                    },
                    None => CoverResult::NotFound { game_id },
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
            CoverJob::Apply { game_id, source } => {
                let r = if source.starts_with("http://") || source.starts_with("https://") {
                    download(&agent, &source, &game_id, None)
                } else {
                    copy_local(&source, &game_id)
                };
                match r {
                    Ok(path) => CoverResult::Applied {
                        game_id,
                        path,
                        custom: true,
                    },
                    Err(message) => CoverResult::Error { game_id, message },
                }
            }
        };
        let _ = results.send(res);
        ctx.request_repaint();
    }
}

// ---------------------------------------------------------------- Steam

fn steam_candidates(appid: u32, format: CoverFormat) -> Vec<Candidate> {
    // Deux CDN : si l'un n'a pas l'image, l'autre l'a souvent.
    let shared = format!("https://shared.steamstatic.com/store_item_assets/steam/apps/{appid}");
    let cloudflare = format!("https://cdn.cloudflare.steamstatic.com/steam/apps/{appid}");
    let urls: Vec<String> = match format {
        CoverFormat::Portrait => vec![
            format!("{shared}/library_600x900_2x.jpg"),
            format!("{cloudflare}/library_600x900.jpg"),
        ],
        CoverFormat::Paysage => vec![format!("{shared}/header.jpg")],
        CoverFormat::Carre => vec![],
    };
    urls.into_iter()
        .map(|u| Candidate {
            thumb: u.clone(),
            url: u,
            origin: "Steam",
            trusted: true,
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

// ---------------------------------------------------------------- recherche web

/// Filtre de forme du moteur d'images.
fn aspect_filter(format: CoverFormat) -> &'static str {
    match format {
        CoverFormat::Portrait => "filterui:aspect-tall",
        CoverFormat::Paysage => "filterui:aspect-wide",
        CoverFormat::Carre => "filterui:aspect-square",
    }
}

/// Recherche d'images « <nom du jeu> cover » (Bing Images), filtrée par forme.
fn web_candidates(
    agent: &ureq::Agent,
    query: &str,
    format: CoverFormat,
) -> Result<Vec<Candidate>, String> {
    let q = format!("{query} cover");
    let url = format!(
        "https://www.bing.com/images/search?q={}&qft=+{}&form=IRFLTR&first=1",
        encode(&q),
        aspect_filter(format)
    );
    let mut resp = agent
        .get(&url)
        .header("Accept-Language", "fr-FR,fr;q=0.9,en;q=0.8")
        .call()
        .map_err(|e| format!("recherche web : {e}"))?;
    let html = resp
        .body_mut()
        .with_config()
        .limit(8 * 1024 * 1024)
        .read_to_string()
        .map_err(|e| format!("recherche web : {e}"))?;
    let list: Vec<Candidate> = parse_bing(&html)
        .into_iter()
        .take(30)
        .map(|(url, thumb)| Candidate {
            url,
            thumb,
            origin: "Web",
            trusted: false,
        })
        .collect();
    if list.is_empty() {
        return Err("recherche web : aucun résultat".into());
    }
    Ok(list)
}

fn html_unescape(s: &str) -> String {
    s.replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

/// Extrait (image, miniature) des résultats : chaque résultat porte un attribut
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

// ---------------------------------------------------------------- SteamGridDB

#[derive(Deserialize)]
struct SgdbResponse<T> {
    success: bool,
    #[serde(default = "Vec::new")]
    data: Vec<T>,
}

#[derive(Deserialize)]
struct SgdbGame {
    id: u64,
}

#[derive(Deserialize)]
struct SgdbGrid {
    url: String,
    thumb: String,
}

fn sgdb_get<T: for<'de> Deserialize<'de>>(
    agent: &ureq::Agent,
    key: &str,
    path: &str,
) -> Result<Vec<T>, String> {
    let url = format!("{SGDB_API}{path}");
    let mut resp = agent
        .get(&url)
        .header("Authorization", &format!("Bearer {key}"))
        .call()
        .map_err(|e| match e {
            ureq::Error::StatusCode(401) => "clé SteamGridDB invalide".to_string(),
            ureq::Error::StatusCode(404) => "SteamGridDB : aucun résultat".to_string(),
            other => format!("SteamGridDB : {other}"),
        })?;
    let body: SgdbResponse<T> = resp
        .body_mut()
        .read_json()
        .map_err(|e| format!("SteamGridDB : réponse illisible ({e})"))?;
    if !body.success {
        return Err("SteamGridDB a refusé la requête".into());
    }
    Ok(body.data)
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

fn sgdb_candidates(agent: &ureq::Agent, p: &SearchParams) -> Result<Vec<Candidate>, String> {
    let dims = p.format.sgdb_dimensions();
    let endpoint = |kind: &str, id: String| {
        format!("/grids/{kind}/{id}?dimensions={dims}&types=static&nsfw=false&humor=false")
    };

    let mut grids: Vec<SgdbGrid> = Vec::new();
    if let Some(appid) = p.steam_appid {
        grids =
            sgdb_get(agent, &p.sgdb_key, &endpoint("steam", appid.to_string())).unwrap_or_default();
    }
    if grids.is_empty() {
        let games: Vec<SgdbGame> = sgdb_get(
            agent,
            &p.sgdb_key,
            &format!("/search/autocomplete/{}", encode(&p.query)),
        )?;
        for g in games.iter().take(3) {
            grids = sgdb_get(agent, &p.sgdb_key, &endpoint("game", g.id.to_string()))
                .unwrap_or_default();
            if !grids.is_empty() {
                break;
            }
        }
    }
    Ok(grids
        .into_iter()
        .take(30)
        .map(|g| Candidate {
            url: g.url,
            thumb: g.thumb,
            origin: "SteamGridDB",
            trusted: true,
        })
        .collect())
}

// ---------------------------------------------------------------- assemblage

/// Toutes les propositions, dans l'ordre de préférence.
/// `auto` : mode automatique (correspondance de nom stricte, on s'arrête dès qu'on a du sûr).
fn candidates(agent: &ureq::Agent, p: &SearchParams, auto: bool) -> (Vec<Candidate>, Vec<String>) {
    let mut list: Vec<Candidate> = Vec::new();
    let mut notes = Vec::new();
    let query = p.query.trim();

    // 1. Jeu Steam : image officielle.
    if let Some(appid) = p.steam_appid {
        list.extend(steam_candidates(appid, p.format));
    }
    // 2. Boutique Steam par nom (jeux Epic, GOG, Lutris…).
    if !query.is_empty() && p.format != CoverFormat::Carre && (p.steam_appid.is_none() || !auto) {
        match steam_store_lookup(agent, query, auto) {
            Ok(ids) => {
                for id in ids {
                    if Some(id) != p.steam_appid {
                        list.extend(steam_candidates(id, p.format));
                    }
                }
            }
            Err(e) => notes.push(e),
        }
    }
    // 3. SteamGridDB, si une clé est configurée.
    if !p.sgdb_key.trim().is_empty() && !query.is_empty() && !(auto && !list.is_empty()) {
        match sgdb_candidates(agent, p) {
            Ok(more) => list.extend(more),
            Err(e) => notes.push(e),
        }
    }
    // 4. Recherche web « nom du jeu cover ».
    if p.web_search && !query.is_empty() && !(auto && !list.is_empty()) {
        match web_candidates(agent, query, p.format) {
            Ok(more) => list.extend(more),
            Err(e) => notes.push(e),
        }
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
/// `check` : refuse l'image si elle n'a pas la forme demandée.
fn store(bytes: &[u8], game_id: &str, check: Option<CoverFormat>) -> Result<PathBuf, String> {
    let fmt =
        image::guess_format(bytes).map_err(|_| "ce fichier n'est pas une image".to_string())?;
    // Le décodage vérifie aussi qu'on n'a pas reçu une page d'erreur HTML.
    let img = image::load_from_memory(bytes).map_err(|e| format!("image illisible : {e}"))?;
    if let Some(format) = check
        && !format.accepts(img.width(), img.height())
    {
        return Err("format d'image différent de celui demandé".into());
    }
    if img.width() < 100 || img.height() < 100 {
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

fn download(
    agent: &ureq::Agent,
    url: &str,
    game_id: &str,
    check: Option<CoverFormat>,
) -> Result<PathBuf, String> {
    let mut resp = agent
        .get(url)
        .call()
        .map_err(|e| format!("téléchargement impossible : {e}"))?;
    let bytes = resp
        .body_mut()
        .with_config()
        .limit(MAX_IMAGE_BYTES)
        .read_to_vec()
        .map_err(|e| format!("téléchargement interrompu : {e}"))?;
    store(&bytes, game_id, check)
}

fn copy_local(path: &str, game_id: &str) -> Result<PathBuf, String> {
    let path = path.trim().trim_matches('"');
    let path = path.strip_prefix("file:///").unwrap_or(path);
    let path = path.strip_prefix("file://").unwrap_or(path);
    let bytes = std::fs::read(path).map_err(|e| format!("lecture de {path} impossible : {e}"))?;
    store(&bytes, game_id, None)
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
        let path = store(png.get_ref(), "test:reduction", Some(CoverFormat::Portrait)).unwrap();
        let saved = image::open(&path).unwrap();
        assert_eq!((saved.width(), saved.height()), (400, 600));
        assert_eq!(path.extension().unwrap(), "jpg");
        remove_cached(&path);
        assert!(!path.exists());
        // Mauvaise forme refusée en mode automatique.
        assert!(store(png.get_ref(), "test:x", Some(CoverFormat::Paysage)).is_err());
        assert!(store(b"<html>erreur</html>", "test:x", None).is_err());
    }

    #[test]
    fn lecture_resultats_web() {
        let html = r#"<div><a class="iusc" style="" m="{&quot;cid&quot;:&quot;x&quot;,&quot;murl&quot;:&quot;https://exemple.fr/hades-cover.jpg&quot;,&quot;turl&quot;:&quot;https://tse1.mm.bing.net/th?id=1&quot;}" href="/images/search?view=detailV2"></a>
        <a class="iusc" m="{&quot;murl&quot;:&quot;https://exemple.fr/b.png?a=1&amp;b=2&quot;,&quot;turl&quot;:&quot;https://tse2.mm.bing.net/th?id=2&quot;}"></a>
        <a class="iusc" m="{&quot;murl&quot;:&quot;https://exemple.fr/hades-cover.jpg&quot;}"></a></div>"#;
        let r = parse_bing(html);
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].0, "https://exemple.fr/hades-cover.jpg");
        assert_eq!(r[0].1, "https://tse1.mm.bing.net/th?id=1");
        assert_eq!(r[1].0, "https://exemple.fr/b.png?a=1&b=2");
    }

    #[test]
    fn noms() {
        assert_eq!(
            encode("The Witcher 3: Wild Hunt"),
            "The%20Witcher%203%3A%20Wild%20Hunt"
        );
        assert_eq!(safe_name("heroic-gog:1207"), "heroic-gog_1207");
        assert_eq!(simplify("Baldur's Gate 3™"), simplify("BALDURS GATE 3"));
        assert!(CoverFormat::Portrait.accepts(600, 900));
        assert!(!CoverFormat::Portrait.accepts(920, 430));
    }
}
