//! Jaquettes : recherche par nom de jeu + format, téléchargement et cache local.
//!
//! Ordre de recherche :
//! 1. Jeux Steam : image officielle du CDN Steam (aucune clé nécessaire).
//! 2. SteamGridDB : recherche « nom du jeu », filtrée par dimensions (portrait, paysage, carré).
//!    La première image trouvée devient la jaquette par défaut.
//!
//! Tout le travail réseau se fait dans un thread dédié pour ne jamais figer l'interface.

use crate::config::{self, CoverFormat};
use serde::Deserialize;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender};

const SGDB_API: &str = "https://www.steamgriddb.com/api/v2";
const MAX_IMAGE_BYTES: u64 = 20 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct Candidate {
    /// Image en taille réelle.
    pub url: String,
    /// Miniature affichée dans le sélecteur.
    pub thumb: String,
    pub origin: &'static str,
}

#[derive(Debug, Clone)]
pub struct SearchParams {
    pub query: String,
    pub steam_appid: Option<u32>,
    pub format: CoverFormat,
    pub sgdb_key: String,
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
    },
    /// Aucune jaquette trouvée en mode automatique (silencieux).
    NotFound,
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

fn worker(rx: Receiver<CoverJob>, results: Sender<CoverResult>, ctx: eframe::egui::Context) {
    let agent = ureq::agent();
    for job in rx {
        let res = match job {
            CoverJob::Auto { game_id, params } => {
                let found = candidates(&agent, &params).ok().and_then(|list| {
                    list.into_iter()
                        .find_map(|c| download(&agent, &c.url, &game_id).ok())
                });
                match found {
                    Some(path) => CoverResult::Applied {
                        game_id,
                        path,
                        custom: false,
                    },
                    None => CoverResult::NotFound,
                }
            }
            CoverJob::Search { game_id, params } => match candidates(&agent, &params) {
                Ok(list) => CoverResult::Candidates { game_id, list },
                Err(message) => CoverResult::Error { game_id, message },
            },
            CoverJob::Apply { game_id, source } => {
                let r = if source.starts_with("http://") || source.starts_with("https://") {
                    download(&agent, &source, &game_id)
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

// ---------------------------------------------------------------- recherche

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
        })
        .collect()
}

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
            ureq::Error::StatusCode(404) => "aucun résultat".to_string(),
            other => format!("SteamGridDB : {other}"),
        })?;
    let body: SgdbResponse<T> = resp
        .body_mut()
        .read_json()
        .map_err(|e| format!("réponse SteamGridDB illisible : {e}"))?;
    if !body.success {
        return Err("SteamGridDB a refusé la requête".into());
    }
    Ok(body.data)
}

/// Encode un texte pour un segment d'URL.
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

    // Jeu Steam : on peut viser directement par identifiant Steam.
    let mut grids: Vec<SgdbGrid> = Vec::new();
    if let Some(appid) = p.steam_appid {
        grids =
            sgdb_get(agent, &p.sgdb_key, &endpoint("steam", appid.to_string())).unwrap_or_default();
    }
    if grids.is_empty() {
        // Indexation par nom : « nom du jeu » → premier jeu correspondant → ses jaquettes.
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
        .take(40)
        .map(|g| Candidate {
            url: g.url,
            thumb: g.thumb,
            origin: "SteamGridDB",
        })
        .collect())
}

fn candidates(agent: &ureq::Agent, p: &SearchParams) -> Result<Vec<Candidate>, String> {
    let mut list = Vec::new();
    if let Some(appid) = p.steam_appid {
        list.extend(steam_candidates(appid, p.format));
    }
    let mut error = None;
    if !p.sgdb_key.trim().is_empty() && !p.query.trim().is_empty() {
        match sgdb_candidates(agent, p) {
            Ok(more) => list.extend(more),
            Err(e) => error = Some(e),
        }
    }
    if list.is_empty() {
        return Err(error.unwrap_or_else(|| {
            "aucune jaquette trouvée. Ajoute une clé SteamGridDB dans les réglages pour \
             chercher les jeux non-Steam."
                .into()
        }));
    }
    Ok(list)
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

/// Enregistre l'image (réduite si besoin) sous un nom unique :
/// l'interface garde les images en cache par chemin, un nouveau nom force le rafraîchissement.
fn store(bytes: &[u8], game_id: &str) -> Result<PathBuf, String> {
    let fmt =
        image::guess_format(bytes).map_err(|_| "ce fichier n'est pas une image".to_string())?;
    // Le décodage vérifie aussi qu'on n'a pas reçu une page d'erreur HTML.
    let img = image::load_from_memory(bytes).map_err(|e| format!("image illisible : {e}"))?;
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

fn download(agent: &ureq::Agent, url: &str, game_id: &str) -> Result<PathBuf, String> {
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
    store(&bytes, game_id)
}

fn copy_local(path: &str, game_id: &str) -> Result<PathBuf, String> {
    let path = path.trim().trim_matches('"');
    let path = path.strip_prefix("file://").unwrap_or(path);
    let bytes = std::fs::read(path).map_err(|e| format!("lecture de {path} impossible : {e}"))?;
    store(&bytes, game_id)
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
    fn encodage() {
        assert_eq!(
            encode("The Witcher 3: Wild Hunt"),
            "The%20Witcher%203%3A%20Wild%20Hunt"
        );
        assert_eq!(safe_name("heroic-gog:1207"), "heroic-gog_1207");
    }
}
