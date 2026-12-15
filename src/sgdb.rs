//! SteamGridDB : images de jeux faites par la communauté (jaquettes, icônes), pour tous les
//! jeux, y compris hors Steam. Facultatif : il faut une clé d'API personnelle et gratuite
//! (compte SteamGridDB, connexion avec Steam), à coller dans Paramètres → Apparence.

use crate::config::CoverFormat;
use crate::covers::MediaKind;
use serde::Deserialize;

const BASE: &str = "https://www.steamgriddb.com/api/v2";
/// Page où l'on crée sa clé (elle demande de se connecter avec Steam si besoin).
pub const KEY_PAGE: &str = "https://www.steamgriddb.com/profile/preferences/api";

#[derive(Debug, Clone, Deserialize)]
pub struct Image {
    pub url: String,
    pub thumb: String,
    #[serde(default)]
    pub width: u32,
    #[serde(default)]
    pub height: u32,
}

#[derive(Deserialize)]
struct Reply<T> {
    success: bool,
    data: Option<T>,
    #[serde(default)]
    errors: Vec<String>,
}

#[derive(Deserialize)]
struct GameRef {
    id: u64,
    name: String,
}

fn get<T: for<'de> Deserialize<'de>>(
    agent: &ureq::Agent,
    key: &str,
    path: &str,
) -> Result<T, String> {
    let mut resp = agent
        .get(&format!("{BASE}{path}"))
        .header("Authorization", &format!("Bearer {}", key.trim()))
        .call()
        .map_err(|e| match e {
            ureq::Error::StatusCode(401) => "clé SteamGridDB refusée".to_string(),
            e => format!("SteamGridDB : {e}"),
        })?;
    let reply: Reply<T> = resp
        .body_mut()
        .read_json()
        .map_err(|e| format!("SteamGridDB : réponse illisible ({e})"))?;
    match reply.data {
        Some(d) if reply.success => Ok(d),
        _ if reply.errors.is_empty() => Err("SteamGridDB : aucun résultat".into()),
        _ => Err(format!("SteamGridDB : {}", reply.errors.join(", "))),
    }
}

/// Vérifie que la clé est acceptée.
pub fn check_key(agent: &ureq::Agent, key: &str) -> Result<(), String> {
    if key.trim().is_empty() {
        return Err("aucune clé".into());
    }
    get::<Vec<GameRef>>(agent, key, "/search/autocomplete/portal").map(|_| ())
}

/// Identifiant SteamGridDB du jeu : par son numéro Steam s'il en a un, sinon par son nom
/// (nom identique de préférence, sinon le premier résultat).
pub fn find_game(
    agent: &ureq::Agent,
    key: &str,
    name: &str,
    steam_appid: Option<u32>,
) -> Result<u64, String> {
    if let Some(appid) = steam_appid
        && let Ok(g) = get::<GameRef>(agent, key, &format!("/games/steam/{appid}"))
    {
        return Ok(g.id);
    }
    let list: Vec<GameRef> = get(
        agent,
        key,
        &format!("/search/autocomplete/{}", crate::covers::encode(name)),
    )?;
    let wanted = crate::covers::simplify(name);
    list.iter()
        .find(|g| crate::covers::simplify(&g.name) == wanted)
        .or_else(|| list.first())
        .map(|g| g.id)
        .ok_or_else(|| format!("« {name} » introuvable sur SteamGridDB"))
}

/// Images d'un jeu : jaquettes au format choisi, ou icônes.
pub fn images(
    agent: &ureq::Agent,
    key: &str,
    game: u64,
    kind: MediaKind,
    format: CoverFormat,
) -> Result<Vec<Image>, String> {
    let path = match kind {
        MediaKind::Icon => format!("/icons/game/{game}?types=static&nsfw=false&humor=false"),
        MediaKind::Cover => {
            let dims = match format {
                CoverFormat::Portrait => "600x900,342x482,660x930",
                CoverFormat::Paysage => "920x430,460x215",
                CoverFormat::Carre => "512x512,1024x1024",
            };
            format!("/grids/game/{game}?dimensions={dims}&types=static&nsfw=false&humor=false")
        }
    };
    get(agent, key, &path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lecture_reponse() {
        let r: Reply<Vec<Image>> = serde_json::from_str(
            r#"{"success":true,"data":[{"id":1,"url":"https://cdn2.steamgriddb.com/grid/a.png","thumb":"https://cdn2.steamgriddb.com/thumb/a.jpg","width":600,"height":900,"style":"alternate"}]}"#,
        )
        .unwrap();
        let d = r.data.unwrap();
        assert_eq!(d[0].width, 600);
        assert!(d[0].thumb.contains("thumb"));
        let e: Reply<Vec<Image>> =
            serde_json::from_str(r#"{"success":false,"errors":["Game not found"]}"#).unwrap();
        assert!(!e.success && e.data.is_none());
    }
}
