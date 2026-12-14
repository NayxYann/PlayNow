//! Jaquettes et icônes : sources officielles, recherche web, téléchargement et cache local.
//!
//! **Jaquette** : sources officielles d'abord (jaquette locale du launcher, cache du client
//! Steam, images officielles Steam, boutique Steam au nom identique), puis en automatique
//! une recherche web `"Nom du jeu" cover` dont on garde la première image au bon format.
//!
//! **Icône** : l'icône officielle du jeu (fichier .ico/.png du launcher, icône contenue dans
//! l'exécutable du jeu, icône Steam). La recherche web d'icônes se fait à la main.
//!
//! Les images sont gardées entières (jamais déformées), seulement réduites si elles sont
//! très grandes. Tout le réseau tourne dans un thread dédié.

use crate::config::{self, CoverFormat};
use crate::websearch::{self, Engine, WebImage, WebQuery};
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender};
use std::time::Duration;

const MAX_IMAGE_BYTES: u64 = 25 * 1024 * 1024;
/// Navigateur de bureau courant : certains sites refusent les clients inconnus.
pub const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
                          (KHTML, like Gecko) Chrome/131.0 Safari/537.36";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MediaKind {
    Cover,
    Icon,
}

impl MediaKind {
    pub fn label(self) -> &'static str {
        match self {
            MediaKind::Cover => "Jaquette",
            MediaKind::Icon => "Icône",
        }
    }

    /// Mot ajouté à la recherche web, comme dans Playnite.
    pub fn search_word(self) -> &'static str {
        match self {
            MediaKind::Cover => "cover",
            MediaKind::Icon => "icon",
        }
    }

    /// Taille maximale gardée sur disque (l'image est réduite, jamais déformée).
    fn max_size(self) -> (u32, u32) {
        match self {
            MediaKind::Cover => (600, 900),
            MediaKind::Icon => (256, 256),
        }
    }
}

/// Recherche web par défaut : `"Nom du jeu" cover`.
pub fn default_query(name: &str, kind: MediaKind) -> String {
    format!("\"{}\" {}", name.trim(), kind.search_word())
}

/// Une image proposée (source officielle ou résultat web).
#[derive(Debug, Clone)]
pub struct Candidate {
    /// Image en taille réelle : adresse web ou chemin local.
    pub url: String,
    /// Miniature (adresse utilisable par egui).
    pub thumb: String,
    pub origin: String,
    /// Taille réelle de l'image, si connue.
    pub size: Option<(u32, u32)>,
}

impl Candidate {
    fn local(path: &Path, origin: &str, size: Option<(u32, u32)>) -> Self {
        Self {
            url: path.to_string_lossy().to_string(),
            thumb: file_uri(path),
            origin: origin.to_string(),
            size,
        }
    }

    fn web(img: WebImage, engine: Engine) -> Self {
        Self {
            url: img.url,
            thumb: img.thumb,
            origin: engine.label().to_string(),
            size: img.size,
        }
    }
}

/// Ce qu'on sait d'un jeu pour lui trouver des images.
#[derive(Debug, Clone)]
pub struct GameInfo {
    pub name: String,
    pub steam_appid: Option<u32>,
    pub format: CoverFormat,
    /// Chercher le jeu dans la boutique Steam par son nom (inutile pour Riot, Minecraft…).
    pub steam_lookup: bool,
    pub web_search: bool,
    pub install_dir: Option<PathBuf>,
    /// Icône fournie par le launcher (.ico, .png) ou exécutable du jeu.
    pub icon_source: Option<PathBuf>,
    /// Jaquette fournie par le launcher (ex. Lutris).
    pub cover_source: Option<PathBuf>,
}

pub enum CoverJob {
    /// Cherche et applique automatiquement la meilleure image officielle (ou web pour une
    /// jaquette, si la recherche web est autorisée).
    Auto {
        game_id: String,
        kind: MediaKind,
        info: GameInfo,
    },
    /// Images officielles, pour la fenêtre de recherche.
    Official {
        game_id: String,
        kind: MediaKind,
        info: GameInfo,
    },
    /// Une page de résultats web.
    Web {
        game_id: String,
        kind: MediaKind,
        query: WebQuery,
    },
    /// Télécharge (ou copie) une image choisie et l'applique.
    Apply {
        game_id: String,
        kind: MediaKind,
        source: String,
    },
}

pub enum CoverResult {
    Applied {
        game_id: String,
        kind: MediaKind,
        path: PathBuf,
        custom: bool,
    },
    Official {
        game_id: String,
        kind: MediaKind,
        list: Vec<Candidate>,
    },
    Web {
        game_id: String,
        kind: MediaKind,
        query: WebQuery,
        result: Result<Vec<Candidate>, String>,
    },
    NotFound {
        game_id: String,
        kind: MediaKind,
    },
    Error {
        game_id: String,
        kind: MediaKind,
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
            CoverJob::Auto {
                game_id,
                kind,
                info,
            } => match auto(&agent, &game_id, kind, &info) {
                Some(path) => CoverResult::Applied {
                    game_id,
                    kind,
                    path,
                    custom: false,
                },
                None => CoverResult::NotFound { game_id, kind },
            },
            CoverJob::Official {
                game_id,
                kind,
                info,
            } => {
                let list = match kind {
                    MediaKind::Cover => official_covers(&agent, &info, false),
                    MediaKind::Icon => official_icons(&agent, &info, &game_id),
                };
                CoverResult::Official {
                    game_id,
                    kind,
                    list,
                }
            }
            CoverJob::Web {
                game_id,
                kind,
                query,
            } => {
                let result = websearch::search(&agent, &query).map(|l| {
                    l.into_iter()
                        .map(|i| Candidate::web(i, query.engine))
                        .collect()
                });
                if let Err(e) = &result {
                    config::log(format!("recherche « {} » : {e}", query.text));
                }
                CoverResult::Web {
                    game_id,
                    kind,
                    query,
                    result,
                }
            }
            CoverJob::Apply {
                game_id,
                kind,
                source,
            } => match fetch(&agent, &source, &game_id, kind, None) {
                Ok(path) => CoverResult::Applied {
                    game_id,
                    kind,
                    path,
                    custom: true,
                },
                Err(message) => CoverResult::Error {
                    game_id,
                    kind,
                    message,
                },
            },
        };
        let _ = results.send(res);
        ctx.request_repaint();
    }
}

/// Recherche automatique : sources officielles, puis (jaquette seulement) le web.
fn auto(agent: &ureq::Agent, game_id: &str, kind: MediaKind, info: &GameInfo) -> Option<PathBuf> {
    match kind {
        MediaKind::Icon => {
            let list = official_icons(agent, info, game_id);
            list.iter()
                .find_map(|c| fetch(agent, &c.url, game_id, kind, None).ok())
        }
        MediaKind::Cover => {
            let official = official_covers(agent, info, true);
            if let Some(p) = official
                .iter()
                .find_map(|c| fetch(agent, &c.url, game_id, kind, None).ok())
            {
                return Some(p);
            }
            if !info.web_search {
                return None;
            }
            // Comme Playnite : `"Nom du jeu" cover`, première image au bon format.
            for engine in Engine::AUTOMATIC {
                let q = WebQuery {
                    text: default_query(&info.name, kind),
                    engine,
                    page: 0,
                    transparent: false,
                    size: None,
                };
                let Ok(list) = websearch::search(agent, &q) else {
                    continue;
                };
                // Images de taille connue et au bon format d'abord, puis les autres
                // (vérifiées après téléchargement).
                let mut ordered: Vec<&WebImage> = list
                    .iter()
                    .filter(|i| i.size.is_some_and(|(w, h)| info.format.accepts(w, h)))
                    .collect();
                ordered.extend(list.iter().filter(|i| i.size.is_none()));
                if let Some(p) = ordered
                    .iter()
                    .take(8)
                    .find_map(|i| fetch(agent, &i.url, game_id, kind, Some(info.format)).ok())
                {
                    return Some(p);
                }
            }
            config::log(format!(
                "aucune jaquette automatique pour « {} »",
                info.name
            ));
            None
        }
    }
}

// ---------------------------------------------------------------- sources officielles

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

fn image_size(path: &Path) -> Option<(u32, u32)> {
    image::image_dimensions(path).ok()
}

fn official_covers(agent: &ureq::Agent, info: &GameInfo, auto: bool) -> Vec<Candidate> {
    let mut list: Vec<Candidate> = Vec::new();
    let mut push = |c: Candidate| {
        if !list.iter().any(|x| x.url == c.url) {
            list.push(c);
        }
    };
    if let Some(p) = info.cover_source.as_ref().filter(|p| p.is_file()) {
        push(Candidate::local(p, "Launcher", image_size(p)));
    }
    if let Some(appid) = info.steam_appid {
        for c in steam_local_covers(&crate::scan::steam_roots(), appid, info.format) {
            push(c);
        }
        for c in steam_online_covers(agent, appid, info.format) {
            push(c);
        }
    }
    let have_official = info.steam_appid.is_some() || info.cover_source.is_some();
    // Boutique Steam : uniquement un jeu au nom identique (jamais de jeu « approchant »).
    if info.steam_lookup
        && info.format != CoverFormat::Carre
        && !(auto && have_official)
        && let Ok(ids) = steam_store_lookup(agent, &info.name)
    {
        for id in ids.into_iter().filter(|id| Some(*id) != info.steam_appid) {
            for c in steam_online_covers(agent, id, info.format) {
                push(c);
            }
        }
    }
    list
}

fn official_icons(agent: &ureq::Agent, info: &GameInfo, game_id: &str) -> Vec<Candidate> {
    let mut list: Vec<Candidate> = Vec::new();
    // Fichiers candidats : icône du launcher, puis exécutables probables du jeu.
    let mut sources: Vec<PathBuf> = info.icon_source.iter().cloned().collect();
    if let Some(dir) = info.install_dir.as_ref().filter(|d| d.is_dir()) {
        sources.extend(crate::exeicon::guess_executables(dir, &info.name));
    }
    for src in sources.iter().filter(|p| p.is_file()) {
        let is_exe = src
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("exe"));
        if is_exe {
            // L'icône est extraite dans un fichier temporaire pour pouvoir l'afficher.
            if let Some(img) = crate::exeicon::extract(src) {
                let tmp = config::covers_dir().join(format!(
                    "apercu-{}-{}.png",
                    safe_name(game_id),
                    list.len()
                ));
                if img.save(&tmp).is_ok() {
                    list.push(Candidate::local(
                        &tmp,
                        "Exécutable du jeu",
                        Some((img.width(), img.height())),
                    ));
                }
            }
        } else if image::image_dimensions(src).is_ok() {
            list.push(Candidate::local(src, "Launcher", image_size(src)));
        }
    }
    if let Some(appid) = info.steam_appid {
        list.extend(steam_local_icons(&crate::scan::steam_roots(), appid));
        list.extend(steam_online_icon(agent, appid));
    }
    list
}

// ---------------------------------------------------------------- Steam

/// Noms des fichiers de jaquette de Steam selon le format.
fn steam_file_names(format: CoverFormat) -> &'static [&'static str] {
    match format {
        CoverFormat::Portrait => &["library_600x900_2x.jpg", "library_600x900.jpg"],
        CoverFormat::Paysage => &["header.jpg", "library_header.jpg"],
        CoverFormat::Carre => &[],
    }
}

/// Fichiers du cache d'images du client Steam pour un jeu.
/// Anciens clients : `librarycache/<appid>_…` ; récents : `librarycache/<appid>/[<code>/]…`.
fn steam_cache_files(roots: &[PathBuf], appid: u32) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for root in roots {
        let cache = root.join("appcache").join("librarycache");
        if let Ok(entries) = std::fs::read_dir(&cache) {
            for e in entries.flatten() {
                if e.file_name()
                    .to_string_lossy()
                    .starts_with(&format!("{appid}_"))
                {
                    files.push(e.path());
                }
            }
        }
        let mut dirs = vec![cache.join(appid.to_string())];
        while let Some(d) = dirs.pop() {
            let Ok(entries) = std::fs::read_dir(&d) else {
                continue;
            };
            for e in entries.flatten() {
                if e.path().is_dir() {
                    dirs.push(e.path());
                } else {
                    files.push(e.path());
                }
            }
        }
    }
    files
}

fn steam_local_covers(roots: &[PathBuf], appid: u32, format: CoverFormat) -> Vec<Candidate> {
    let files = steam_cache_files(roots, appid);
    let mut out = Vec::new();
    for name in steam_file_names(format) {
        for f in &files {
            let fname = f.file_name().unwrap_or_default().to_string_lossy();
            if fname == *name || fname == format!("{appid}_{name}") {
                out.push(Candidate::local(f, "Steam", image_size(f)));
            }
        }
    }
    out
}

/// Icône du jeu dans le cache Steam : `<appid>_icon.jpg`, ou l'image carrée nommée par
/// son empreinte dans le dossier du jeu (clients récents).
fn steam_local_icons(roots: &[PathBuf], appid: u32) -> Vec<Candidate> {
    steam_cache_files(roots, appid)
        .into_iter()
        .filter(|f| {
            let name = f
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_lowercase();
            let known = ["library", "header", "logo", "hero", "capsule"];
            name.ends_with(".jpg") && !known.iter().any(|k| name.contains(k))
        })
        .filter_map(|f| {
            let size = image_size(&f)?;
            (size.0 == size.1).then(|| Candidate::local(&f, "Steam", Some(size)))
        })
        .collect()
}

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
    community_icon: Option<String>,
}

/// Images officielles d'un jeu, données par l'API publique de la boutique Steam.
fn steam_assets(agent: &ureq::Agent, appid: u32) -> Option<Assets> {
    let input = format!(
        r#"{{"ids":[{{"appid":{appid}}}],"context":{{"language":"french","country_code":"FR"}},"data_request":{{"include_assets":true}}}}"#
    );
    let url = format!(
        "https://api.steampowered.com/IStoreBrowseService/GetItems/v1/?input_json={}",
        websearch::encode(&input)
    );
    let data: GetItems = agent.get(&url).call().ok()?.body_mut().read_json().ok()?;
    data.response.store_items.into_iter().find_map(|i| i.assets)
}

fn steam_online_covers(agent: &ureq::Agent, appid: u32, format: CoverFormat) -> Vec<Candidate> {
    let mut out = Vec::new();
    let web = |u: String, size| Candidate {
        thumb: u.clone(),
        url: u,
        origin: "Steam".into(),
        size,
    };
    if let Some(a) = steam_assets(agent, appid)
        && let Some(fmt) = a.asset_url_format
    {
        let files: Vec<(String, (u32, u32))> = match format {
            CoverFormat::Portrait => [
                a.library_capsule_2x.map(|f| (f, (600, 900))),
                a.library_capsule.map(|f| (f, (300, 450))),
            ]
            .into_iter()
            .flatten()
            .collect(),
            CoverFormat::Paysage => a.header.map(|f| (f, (460, 215))).into_iter().collect(),
            CoverFormat::Carre => Vec::new(),
        };
        for (f, size) in files {
            out.push(web(
                format!(
                    "https://shared.akamai.steamstatic.com/store_item_assets/{}",
                    fmt.replace("${FILENAME}", &f)
                ),
                Some(size),
            ));
        }
    }
    // Anciennes adresses : marchent encore pour beaucoup de jeux plus anciens.
    for f in steam_file_names(format) {
        let u = format!("https://cdn.cloudflare.steamstatic.com/steam/apps/{appid}/{f}");
        if !out.iter().any(|c| c.url == u) {
            out.push(web(u, None));
        }
    }
    out
}

fn steam_online_icon(agent: &ureq::Agent, appid: u32) -> Vec<Candidate> {
    steam_assets(agent, appid)
        .and_then(|a| a.community_icon)
        .map(|hash| {
            let u = format!(
                "https://cdn.cloudflare.steamstatic.com/steamcommunity/public/images/apps/{appid}/{hash}.jpg"
            );
            Candidate {
                thumb: u.clone(),
                url: u,
                origin: "Steam".into(),
                size: None,
            }
        })
        .into_iter()
        .collect()
}

/// Nom simplifié pour comparer : minuscules, lettres et chiffres seulement.
pub fn simplify(name: &str) -> String {
    name.to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect()
}

/// Jeux de la boutique Steam dont le nom est identique (aux majuscules et à la ponctuation près).
fn steam_store_lookup(agent: &ureq::Agent, name: &str) -> Result<Vec<u32>, String> {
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
    let url = format!(
        "https://store.steampowered.com/api/storesearch/?term={}&l=french&cc=FR",
        websearch::encode(name)
    );
    let data: StoreSearch = agent
        .get(&url)
        .call()
        .map_err(|e| format!("boutique Steam : {e}"))?
        .body_mut()
        .read_json()
        .map_err(|e| format!("boutique Steam : {e}"))?;
    let wanted = simplify(name);
    Ok(data
        .items
        .iter()
        .filter(|i| simplify(&i.name) == wanted)
        .map(|i| i.id)
        .collect())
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

/// Enregistre l'image entière (réduite si elle est très grande) sous un nom unique.
/// `check` : refuse l'image si elle n'a pas la forme demandée (mode automatique).
fn store(
    img: image::DynamicImage,
    has_alpha: bool,
    game_id: &str,
    kind: MediaKind,
    check: Option<CoverFormat>,
) -> Result<PathBuf, String> {
    if let Some(format) = check
        && !format.accepts(img.width(), img.height())
    {
        return Err("format d'image différent de celui demandé".into());
    }
    let min = if kind == MediaKind::Icon { 16 } else { 80 };
    if img.width() < min || img.height() < min {
        return Err("image trop petite".into());
    }
    let (mw, mh) = kind.max_size();
    let img = if img.width() > mw || img.height() > mh {
        img.thumbnail(mw, mh)
    } else {
        img
    };
    // PNG si l'image a de la transparence (icônes, logos), JPEG sinon.
    let (fmt, ext, img) = if has_alpha {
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
    img.write_to(&mut buf, fmt)
        .map_err(|e| format!("conversion impossible : {e}"))?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let prefix = match kind {
        MediaKind::Cover => "",
        MediaKind::Icon => "icone-",
    };
    let path = config::covers_dir().join(format!("{prefix}{}-{stamp}.{ext}", safe_name(game_id)));
    std::fs::write(&path, buf.into_inner()).map_err(|e| format!("écriture impossible : {e}"))?;
    Ok(path)
}

fn decode(bytes: &[u8]) -> Result<(image::DynamicImage, bool), String> {
    let fmt =
        image::guess_format(bytes).map_err(|_| "ce fichier n'est pas une image".to_string())?;
    // Le décodage vérifie aussi qu'on n'a pas reçu une page d'erreur HTML.
    let img = image::load_from_memory(bytes).map_err(|e| format!("image illisible : {e}"))?;
    let alpha = img.color().has_alpha()
        && matches!(
            fmt,
            image::ImageFormat::Png | image::ImageFormat::Ico | image::ImageFormat::WebP
        );
    Ok((img, alpha))
}

/// Récupère une image (adresse web, fichier image, ou exécutable pour une icône) et l'enregistre.
fn fetch(
    agent: &ureq::Agent,
    source: &str,
    game_id: &str,
    kind: MediaKind,
    check: Option<CoverFormat>,
) -> Result<PathBuf, String> {
    let source = source.trim().trim_matches('"');
    // Image intégrée (« Copier l'adresse de l'image » sur une miniature Google).
    if let Some(rest) = source.strip_prefix("data:image/") {
        use base64::Engine as _;
        let data = rest
            .split_once(";base64,")
            .map(|(_, d)| d)
            .ok_or("image intégrée illisible")?;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(data.trim())
            .map_err(|_| "image intégrée illisible".to_string())?;
        let (img, alpha) = decode(&bytes)?;
        return store(img, alpha, game_id, kind, check);
    }
    if source.starts_with("http://") || source.starts_with("https://") {
        let bytes = agent
            .get(source)
            .call()
            .map_err(|e| format!("téléchargement impossible : {e}"))?
            .body_mut()
            .with_config()
            .limit(MAX_IMAGE_BYTES)
            .read_to_vec()
            .map_err(|e| format!("téléchargement interrompu : {e}"))?;
        let (img, alpha) = decode(&bytes)?;
        return store(img, alpha, game_id, kind, check);
    }
    let path = match source.strip_prefix("file:///") {
        Some(p) if cfg!(windows) => p.to_string(),
        Some(p) => format!("/{p}"),
        None => source.strip_prefix("file://").unwrap_or(source).to_string(),
    };
    let path = PathBuf::from(path);
    if path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
    {
        let img = crate::exeicon::extract(&path).ok_or("aucune icône dans ce programme")?;
        return store(img, true, game_id, kind, check);
    }
    let bytes = std::fs::read(&path)
        .map_err(|e| format!("lecture de {} impossible : {e}", path.display()))?;
    let (img, alpha) = decode(&bytes)?;
    store(img, alpha, game_id, kind, check)
}

/// Supprime une ancienne image si elle est dans le cache de PlayNow.
pub fn remove_cached(path: &std::path::Path) {
    if path.starts_with(config::covers_dir()) {
        let _ = std::fs::remove_file(path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn jpg(w: u32, h: u32) -> Vec<u8> {
        let mut out = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(w, h, image::Rgb([9, 9, 9])))
            .write_to(&mut out, image::ImageFormat::Jpeg)
            .unwrap();
        out.into_inner()
    }

    fn png(w: u32, h: u32) -> Vec<u8> {
        let mut out = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(w, h, image::Rgb([9, 9, 9])))
            .write_to(&mut out, image::ImageFormat::Png)
            .unwrap();
        out.into_inner()
    }

    #[test]
    fn images_jamais_deformees() {
        // Une image paysage reste paysage : réduite, pas étirée au format portrait.
        let (img, a) = decode(&png(1920, 1080)).unwrap();
        let p = store(img, a, "test:paysage", MediaKind::Cover, None).unwrap();
        let saved = image::open(&p).unwrap();
        remove_cached(&p);
        assert_eq!((saved.width(), saved.height()), (600, 338));

        // Mode automatique : la mauvaise forme est refusée.
        let (img, a) = decode(&png(1920, 1080)).unwrap();
        assert!(store(img, a, "t", MediaKind::Cover, Some(CoverFormat::Portrait)).is_err());

        // Icônes : 256 px au plus.
        let (img, a) = decode(&png(512, 512)).unwrap();
        let p = store(img, a, "test:icone", MediaKind::Icon, None).unwrap();
        assert_eq!(image::image_dimensions(&p).unwrap(), (256, 256));
        assert!(
            p.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("icone-")
        );
        remove_cached(&p);

        assert!(decode(b"<html>erreur</html>").is_err());
    }

    #[test]
    fn cache_local_steam() {
        let root = std::env::temp_dir().join("playnow-test-steam-cache");
        let _ = std::fs::remove_dir_all(&root);
        let cache = root.join("appcache/librarycache");
        std::fs::create_dir_all(cache.join("999001/abc")).unwrap();
        std::fs::write(cache.join("999001/abc/library_600x900.jpg"), jpg(60, 90)).unwrap();
        std::fs::write(cache.join("999001/5f2e9c.jpg"), jpg(32, 32)).unwrap();
        std::fs::write(cache.join("999002_icon.jpg"), jpg(32, 32)).unwrap();
        let roots = vec![root.clone()];
        let covers = steam_local_covers(&roots, 999001, CoverFormat::Portrait);
        let icons_new = steam_local_icons(&roots, 999001);
        let icons_old = steam_local_icons(&roots, 999002);
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(covers.len(), 1);
        assert_eq!(icons_new.len(), 1);
        assert_eq!(icons_old.len(), 1);
    }

    #[test]
    fn requete_par_defaut() {
        assert_eq!(
            default_query("Deadlock", MediaKind::Cover),
            "\"Deadlock\" cover"
        );
        assert_eq!(
            default_query("League of Legends", MediaKind::Icon),
            "\"League of Legends\" icon"
        );
        assert_eq!(simplify("Far Far West™"), simplify("FAR FAR WEST"));
    }
}
