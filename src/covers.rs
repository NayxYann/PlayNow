//! Jaquettes et icônes : attribution automatique et images choisies par l'utilisateur.
//!
//! **Automatique** (sources officielles uniquement) :
//! - jaquette : fichier du launcher, cache du client Steam, images officielles Steam,
//!   boutique Steam au nom identique ;
//! - icône : fichier .ico/.png du launcher, icône contenue dans l'exécutable du jeu, icône
//!   Steam.
//!
//! **À la main** : un fichier local, une image collée ou un lien d'image.
//!
//! Les images sont gardées entières (jamais déformées), seulement réduites si elles sont
//! très grandes. Le travail tourne dans un thread dédié.

use crate::config::{self, CoverFormat};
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

    /// Mot ajouté à la recherche Google Images (`"Nom du jeu" cover`).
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

/// Google Images dans le navigateur, avec la recherche `"Nom du jeu" cover` (ou `icon`).
pub fn google_images_url(name: &str, kind: MediaKind) -> String {
    let query = format!("\"{}\" {}", name.trim(), kind.search_word());
    format!(
        "https://www.google.com/search?tbm=isch&q={}",
        encode(&query)
    )
}

/// Une image officielle trouvée pour un jeu.
#[derive(Debug, Clone)]
pub struct Candidate {
    /// Image en taille réelle : adresse web ou chemin local.
    pub url: String,
    /// D'où vient l'image (pour le journal).
    pub origin: String,
    /// Taille réelle de l'image, si connue.
    pub size: Option<(u32, u32)>,
}

impl Candidate {
    fn local(path: &Path, origin: &str, size: Option<(u32, u32)>) -> Self {
        Self {
            url: path.to_string_lossy().to_string(),
            origin: origin.to_string(),
            size,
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
    pub install_dir: Option<PathBuf>,
    /// Icône fournie par le launcher (.ico, .png) ou exécutable du jeu.
    pub icon_source: Option<PathBuf>,
    /// Jaquette fournie par le launcher (ex. Lutris).
    pub cover_source: Option<PathBuf>,
    /// Jaquette officielle en ligne (Epic, Heroic, `gogapi:`, `msstore:`).
    pub cover_url: Option<String>,
    /// Couleur de l'intégration (fond de la jaquette composée, en dernier recours).
    pub color: [u8; 3],
    /// Clé SteamGridDB de l'utilisateur (images de la communauté), s'il en a une et que
    /// l'intégration du jeu y a droit.
    pub sgdb_key: Option<String>,
    /// Jaquette SteamGridDB uniquement (remplacement de toutes les jaquettes).
    pub sgdb_only: bool,
}

pub enum CoverJob {
    /// Cherche et applique automatiquement la meilleure image officielle.
    Auto {
        game_id: String,
        kind: MediaKind,
        info: GameInfo,
    },
    /// Applique une image choisie : fichier local, lien web ou image intégrée (`data:`).
    Apply {
        game_id: String,
        kind: MediaKind,
        source: String,
    },
    /// Liste les images SteamGridDB du jeu (choix à la main).
    Gallery {
        game_id: String,
        kind: MediaKind,
        info: GameInfo,
    },
}

pub enum CoverResult {
    Applied {
        game_id: String,
        kind: MediaKind,
        path: PathBuf,
        custom: bool,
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
    Gallery {
        game_id: String,
        kind: MediaKind,
        images: Result<Vec<crate::sgdb::Image>, String>,
    },
}

/// Démarre le thread de travail ; renvoie le canal où envoyer les demandes.
pub fn start_worker(results: Sender<CoverResult>, ctx: eframe::egui::Context) -> Sender<CoverJob> {
    let (tx, rx) = std::sync::mpsc::channel::<CoverJob>();
    std::thread::spawn(move || worker(rx, results, ctx));
    tx
}

pub fn make_agent() -> ureq::Agent {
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
        let (game_id, kind) = match &job {
            CoverJob::Auto { game_id, kind, .. }
            | CoverJob::Apply { game_id, kind, .. }
            | CoverJob::Gallery { game_id, kind, .. } => (game_id.clone(), *kind),
        };
        // Une image qui fait planter le décodage ne doit pas arrêter toutes les recherches
        // (sinon les autres jaquettes resteraient « en recherche » pour toujours).
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| process(&agent, job)))
            .unwrap_or_else(|_| {
                crate::config::log(format!("jaquette de {game_id} : erreur interne"));
                CoverResult::Error {
                    game_id,
                    kind,
                    message: "erreur interne pendant la recherche d'image".into(),
                }
            });
        let _ = results.send(res);
        ctx.request_repaint();
    }
}

fn process(agent: &ureq::Agent, job: CoverJob) -> CoverResult {
    {
        match job {
            CoverJob::Auto {
                game_id,
                kind,
                info,
            } => match auto(agent, &game_id, kind, &info) {
                Some(path) => CoverResult::Applied {
                    game_id,
                    kind,
                    path,
                    custom: false,
                },
                None => CoverResult::NotFound { game_id, kind },
            },
            CoverJob::Apply {
                game_id,
                kind,
                source,
            } => match fetch(agent, &source, &game_id, kind, None) {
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
            CoverJob::Gallery {
                game_id,
                kind,
                info,
            } => {
                let key = info.sgdb_key.clone().unwrap_or_default();
                let images = crate::sgdb::find_game(agent, &key, &info.name, info.steam_appid)
                    .and_then(|g| crate::sgdb::images(agent, &key, g, kind, info.format));
                CoverResult::Gallery {
                    game_id,
                    kind,
                    images,
                }
            }
        }
    }
}

/// Attribution automatique : la meilleure image officielle disponible.
fn auto(agent: &ureq::Agent, game_id: &str, kind: MediaKind, info: &GameInfo) -> Option<PathBuf> {
    match kind {
        MediaKind::Icon => {
            let list = official_icons(agent, info, game_id);
            list.iter()
                .find_map(|c| apply_official(agent, c, game_id, kind, &info.name))
                .or_else(|| from_sgdb(agent, game_id, kind, info))
        }
        MediaKind::Cover if info.sgdb_only => from_sgdb(agent, game_id, kind, info),
        MediaKind::Cover => {
            let official = official_covers(agent, info);
            if let Some(p) = official
                .iter()
                .find_map(|c| apply_official(agent, c, game_id, kind, &info.name))
            {
                return Some(p);
            }
            if let Some(p) = from_sgdb(agent, game_id, kind, info) {
                return Some(p);
            }
            // Aucune jaquette officielle : une jaquette composée avec l'icône du jeu, pour
            // que la carte ne reste pas vide.
            // (Pas pour un jeu qui a une jaquette officielle en ligne : sans réseau, on
            // réessaiera plutôt au prochain démarrage.)
            let has_online = info.steam_appid.is_some() || info.cover_url.is_some();
            if !has_online && let Some(p) = composed_cover(agent, game_id, info) {
                config::log(format!(
                    "Jaquette de « {} » : composée avec l'icône du jeu",
                    info.name
                ));
                return Some(p);
            }
            config::log(format!(
                "aucune jaquette automatique pour « {} »",
                info.name
            ));
            None
        }
    }
}

fn apply_official(
    agent: &ureq::Agent,
    c: &Candidate,
    game_id: &str,
    kind: MediaKind,
    name: &str,
) -> Option<PathBuf> {
    let path = fetch(agent, &c.url, game_id, kind, None).ok()?;
    config::log(format!(
        "{} de « {name} » : {}{}",
        kind.label(),
        c.origin,
        c.size
            .map(|(w, h)| format!(" ({w}×{h})"))
            .unwrap_or_default()
    ));
    Some(path)
}

// ---------------------------------------------------------------- sources officielles

/// Encode un texte pour une adresse web.
pub fn encode(s: &str) -> String {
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

fn image_size(path: &Path) -> Option<(u32, u32)> {
    image::image_dimensions(path).ok()
}

fn official_covers(agent: &ureq::Agent, info: &GameInfo) -> Vec<Candidate> {
    let mut list: Vec<Candidate> = Vec::new();
    let mut push = |c: Candidate| {
        if !list.iter().any(|x| x.url == c.url) {
            list.push(c);
        }
    };
    if let Some(p) = info.cover_source.as_ref().filter(|p| p.is_file()) {
        push(Candidate::local(p, "Launcher", image_size(p)));
    }
    // Jaquette officielle donnée par le launcher (verticale : format Portrait seulement).
    let mut launcher_cover = false;
    if info.format == CoverFormat::Portrait
        && let Some(url) = &info.cover_url
    {
        let resolved = if let Some(id) = url.strip_prefix("gogapi:") {
            gog_cover(agent, id)
        } else if let Some(id) = url.strip_prefix("msstore:") {
            msstore_cover(agent, id)
        } else {
            Some(url.clone())
        };
        if let Some(u) = resolved {
            launcher_cover = true;
            push(Candidate {
                url: u,
                origin: "Launcher (en ligne)".into(),
                size: None,
            });
        }
    }
    if let Some(appid) = info.steam_appid {
        for c in steam_local_covers(&crate::scan::steam_roots(), appid, info.format) {
            push(c);
        }
        for c in steam_online_covers(agent, appid, info.format) {
            push(c);
        }
    }
    let have_official = info.steam_appid.is_some() || info.cover_source.is_some() || launcher_cover;
    // Boutique Steam : uniquement un jeu au nom identique (jamais de jeu « approchant »).
    if info.steam_lookup
        && info.format != CoverFormat::Carre
        && !have_official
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

// ---------------------------------------------------------------- autres boutiques

/// Jaquette verticale d'un jeu GOG (API publique de GOG).
fn gog_cover(agent: &ureq::Agent, id: &str) -> Option<String> {
    let url = format!("https://api.gog.com/v2/games/{}?locale=fr-FR", encode(id));
    let v: serde_json::Value = agent.get(&url).call().ok()?.body_mut().read_json().ok()?;
    let href = v
        .pointer("/_links/boxArtImage/href")
        .and_then(|h| h.as_str())?;
    Some(href.to_string())
}

/// Affiche verticale d'un jeu de la boutique Microsoft (catalogue public de la boutique).
fn msstore_cover(agent: &ureq::Agent, id: &str) -> Option<String> {
    let url = format!(
        "https://displaycatalog.mp.microsoft.com/v7.0/products?bigIds={}&market=FR&languages=fr-fr",
        encode(id)
    );
    let v: serde_json::Value = agent.get(&url).call().ok()?.body_mut().read_json().ok()?;
    let images = v
        .pointer("/Products/0/LocalizedProperties/0/Images")?
        .as_array()?;
    let uri = ["Poster", "BoxArt"].iter().find_map(|purpose| {
        images.iter().find_map(|img| {
            (img.get("ImagePurpose").and_then(|p| p.as_str()) == Some(purpose))
                .then(|| img.get("Uri").and_then(|u| u.as_str()))
                .flatten()
        })
    })?;
    Some(if uri.starts_with("//") {
        format!("https:{uri}")
    } else {
        uri.to_string()
    })
}

/// Première image SteamGridDB du jeu (si l'utilisateur a une clé).
fn from_sgdb(
    agent: &ureq::Agent,
    game_id: &str,
    kind: MediaKind,
    info: &GameInfo,
) -> Option<PathBuf> {
    let key = info.sgdb_key.as_deref().filter(|k| !k.trim().is_empty())?;
    let result = crate::sgdb::find_game(agent, key, &info.name, info.steam_appid)
        .and_then(|g| crate::sgdb::images(agent, key, g, kind, info.format));
    match result {
        Ok(list) => list.iter().find_map(|img| {
            let p = fetch(agent, &img.url, game_id, kind, None).ok()?;
            config::log(format!(
                "{} de « {} » : SteamGridDB ({}×{})",
                kind.label(),
                info.name,
                img.width,
                img.height
            ));
            Some(p)
        }),
        Err(e) => {
            config::log(format!("{} de « {} » : {e}", kind.label(), info.name));
            None
        }
    }
}

/// Préfixe des jaquettes composées : remplacées dès qu'une vraie jaquette est trouvable.
pub const COMPOSED_PREFIX: &str = "compose-";

/// Jaquette composée : fond dégradé de la couleur de l'intégration, icône du jeu au centre.
fn composed_cover(agent: &ureq::Agent, game_id: &str, info: &GameInfo) -> Option<PathBuf> {
    let icon = official_icons(agent, info, game_id)
        .into_iter()
        .filter(|c| !c.url.starts_with("http"))
        .find_map(|c| image::open(&c.url).ok())?;
    let img = compose(&icon, info.color, info.format);
    let path = store(img, false, game_id, MediaKind::Cover, None).ok()?;
    let name = format!("{COMPOSED_PREFIX}{}", path.file_name()?.to_string_lossy());
    let renamed = path.with_file_name(name);
    std::fs::rename(&path, &renamed).ok()?;
    Some(renamed)
}

/// Jaquette composée par PlayNow (et non une vraie jaquette) ?
pub fn is_composed(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|n| n.to_string_lossy().starts_with(COMPOSED_PREFIX))
}

fn compose(icon: &image::DynamicImage, color: [u8; 3], format: CoverFormat) -> image::DynamicImage {
    let (w, h) = match format {
        CoverFormat::Portrait => (600u32, 900u32),
        CoverFormat::Paysage => (920, 430),
        CoverFormat::Carre => (600, 600),
    };
    let base = [18.0f32, 18.0, 22.0];
    let mut canvas = image::RgbaImage::new(w, h);
    let (cx, cy) = (w as f32 / 2.0, h as f32 * 0.45);
    let reach = (w.max(h) as f32) * 0.75;
    for (x, y, px) in canvas.enumerate_pixels_mut() {
        // Dégradé vertical + halo autour de l'icône.
        let t = y as f32 / h as f32;
        let d = (((x as f32 - cx).powi(2) + (y as f32 - cy).powi(2)).sqrt() / reach).min(1.0);
        let k = (0.42 * (1.0 - t) + 0.28 * (1.0 - d)).clamp(0.0, 0.62);
        let mix = |i: usize| (base[i] + (color[i] as f32 - base[i]) * k).round() as u8;
        *px = image::Rgba([mix(0), mix(1), mix(2), 255]);
    }
    // Pas plus de deux fois la taille d'origine : une petite icône resterait floue.
    let size = ((w.min(h) as f32 * 0.45) as u32).min(icon.width().max(icon.height()) * 2);
    let icon = icon.resize(size, size, image::imageops::FilterType::Lanczos3);
    let x = (w - icon.width()) / 2;
    let y = ((h as f32 * 0.45) as u32).saturating_sub(icon.height() / 2);
    image::imageops::overlay(&mut canvas, &icon.to_rgba8(), x as i64, y as i64);
    image::DynamicImage::ImageRgba8(canvas)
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
        encode(&input)
    );
    let data: GetItems = agent.get(&url).call().ok()?.body_mut().read_json().ok()?;
    data.response.store_items.into_iter().find_map(|i| i.assets)
}

fn steam_online_covers(agent: &ureq::Agent, appid: u32, format: CoverFormat) -> Vec<Candidate> {
    let mut out = Vec::new();
    let web = |u: String, size| Candidate {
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
        encode(name)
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

    #[test]
    fn jaquette_composee() {
        let icon = image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
            64,
            64,
            image::Rgba([255, 255, 255, 255]),
        ));
        let img = compose(&icon, [235, 60, 70], CoverFormat::Portrait);
        assert_eq!((img.width(), img.height()), (600, 900));
        // Icône blanche au centre, fond coloré foncé en bas.
        let rgba = img.to_rgba8();
        assert_eq!(rgba.get_pixel(300, 405)[0], 255);
        assert!(rgba.get_pixel(10, 890)[0] < 120);
        if let Ok(p) = std::env::var("PLAYNOW_SAVE_COMPOSE") {
            let _ = img.save(p);
        }
    }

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
    fn lien_google_images() {
        assert_eq!(
            google_images_url("League of Legends", MediaKind::Cover),
            "https://www.google.com/search?tbm=isch&q=%22League%20of%20Legends%22%20cover"
        );
    }

    #[test]
    fn noms_simplifies() {
        assert_eq!(simplify("Far Far West™"), simplify("FAR FAR WEST"));
    }
}
