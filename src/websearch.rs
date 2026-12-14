//! Recherche d'images sur le web, comme la fenêtre « Google Images » de Playnite.
//!
//! - La recherche par défaut est `"Nom du jeu" cover` (ou `"Nom du jeu" icon`) : les guillemets
//!   imposent le nom exact, ce qui donne des résultats cohérents.
//! - Aucun format n'est imposé : toutes les images sont proposées avec leurs vraies proportions,
//!   et leur taille quand le moteur la donne.
//! - Options : moteur, page suivante (« Charger plus »), fond transparent, taille exacte.
//!
//! Moteurs : Google (par défaut, comme Playnite), Bing, DuckDuckGo, Qwant. Le moteur choisi
//! par l'utilisateur est respecté ; seule la toute première recherche à l'ouverture de la
//! fenêtre bascule sur un autre moteur si celui par défaut ne répond pas.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Engine {
    #[default]
    Google,
    Bing,
    DuckDuckGo,
    Qwant,
}

impl Engine {
    pub const ALL: [Engine; 4] = [
        Engine::Google,
        Engine::Bing,
        Engine::DuckDuckGo,
        Engine::Qwant,
    ];

    /// Adresse de la même recherche dans le navigateur (pour choisir l'image à la main).
    pub fn browser_url(self, text: &str) -> String {
        let q = encode(text);
        match self {
            Engine::Google => format!("https://www.google.com/search?q={q}&tbm=isch"),
            Engine::Bing => format!("https://www.bing.com/images/search?q={q}"),
            Engine::DuckDuckGo => format!("https://duckduckgo.com/?q={q}&iax=images&ia=images"),
            Engine::Qwant => format!("https://www.qwant.com/?q={q}&t=images"),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Engine::Google => "Google",
            Engine::Bing => "Bing",
            Engine::DuckDuckGo => "DuckDuckGo",
            Engine::Qwant => "Qwant",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebQuery {
    pub text: String,
    pub engine: Engine,
    /// Page de résultats (0 = première), pour « Charger plus ».
    pub page: u32,
    pub transparent: bool,
    /// Taille exacte souhaitée (largeur, hauteur).
    pub size: Option<(u32, u32)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebImage {
    pub url: String,
    pub thumb: String,
    /// Taille réelle de l'image, si le moteur la donne.
    pub size: Option<(u32, u32)>,
}

/// Lance la recherche. Les résultats sont filtrés par taille si une taille est demandée
/// et que le moteur ne sait pas filtrer lui-même.
pub fn search(agent: &ureq::Agent, q: &WebQuery) -> Result<Vec<WebImage>, String> {
    let mut list = match q.engine {
        Engine::Google => google(agent, q),
        Engine::Bing => bing(agent, q),
        Engine::DuckDuckGo => duckduckgo(agent, q),
        Engine::Qwant => qwant(agent, q),
    }?;
    if let Some((w, h)) = q.size {
        list.retain(|i| i.size.is_none_or(|s| s == (w, h)));
    }
    let mut seen = std::collections::HashSet::new();
    list.retain(|i| seen.insert(i.url.clone()));
    Ok(list)
}

const ACCEPT_LANGUAGE: &str = "fr-FR,fr;q=0.9,en;q=0.8";

fn get_text(agent: &ureq::Agent, url: &str, cookie: Option<&str>) -> Result<String, String> {
    let mut req = agent
        .get(url)
        .header("Accept-Language", ACCEPT_LANGUAGE)
        .header(
            "Accept",
            "text/html,application/xhtml+xml,application/json;q=0.9,*/*;q=0.8",
        );
    if let Some(c) = cookie {
        req = req.header("Cookie", c);
    }
    req.call()
        .map_err(|e| e.to_string())?
        .body_mut()
        .with_config()
        .limit(10 * 1024 * 1024)
        .read_to_string()
        .map_err(|e| e.to_string())
}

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

// ---------------------------------------------------------------- Google

fn google(agent: &ureq::Agent, q: &WebQuery) -> Result<Vec<WebImage>, String> {
    let mut tbs = Vec::new();
    if q.transparent {
        tbs.push("ic:trans".to_string());
    }
    if let Some((w, h)) = q.size {
        tbs.push(format!("isz:ex,iszw:{w},iszh:{h}"));
    }
    let mut url = format!(
        "https://www.google.com/search?q={}&tbm=isch&hl=fr&safe=active&ijn={}&start={}",
        encode(&q.text),
        q.page,
        q.page * 100
    );
    if !tbs.is_empty() {
        url.push_str(&format!("&tbs={}", encode(&tbs.join(","))));
    }
    // Cookie de consentement : évite la page « Avant d'accéder à Google » en Europe.
    let html = get_text(
        agent,
        &url,
        Some("CONSENT=YES+cb.20210720-07-p0.fr+FX+410; SOCS=CAESEwgDEgk0ODE3Nzk3MjQaAmZyIAEaBgiA_LyaBg"),
    )
    .map_err(|e| format!("Google : {e}"))?;
    let list = parse_google(&html);
    if list.is_empty() && (html.contains("enablejs") || html.contains("/sorry/")) {
        return Err(
            "Google refuse les recherches faites hors d'un navigateur (JavaScript exigé ou \
             vérification anti-robot)"
                .into(),
        );
    }
    if list.is_empty() {
        return Err(
            "Google : aucun résultat lisible (page de consentement ou format changé)".into(),
        );
    }
    Ok(list)
}

/// Remplace les échappements `=`, `&`… et `\/` des données JavaScript de Google.
fn js_unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('u') => {
                let hex: String = chars.by_ref().take(4).collect();
                match u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32) {
                    Some(ch) => out.push(ch),
                    None => {
                        out.push_str("\\u");
                        out.push_str(&hex);
                    }
                }
            }
            Some(other) => out.push(other),
            None => {}
        }
    }
    out
}

/// Les résultats de Google Images sont dans des tableaux JavaScript de la forme
/// `["https://…/image.jpg",hauteur,largeur]` ; la miniature (`encrypted-tbn…gstatic.com`)
/// précède l'image d'origine.
pub fn parse_google(html: &str) -> Vec<WebImage> {
    let mut out = Vec::new();
    let mut last_thumb: Option<String> = None;
    let mut rest = html;
    while let Some(pos) = rest.find("[\"http") {
        rest = &rest[pos + 2..];
        // Fin de la chaîne (en ignorant les guillemets échappés).
        let bytes = rest.as_bytes();
        let mut end = None;
        let mut i = 0;
        while i < bytes.len() {
            match bytes[i] {
                b'\\' => i += 2,
                b'"' => {
                    end = Some(i);
                    break;
                }
                _ => i += 1,
            }
        }
        let Some(end) = end else { break };
        let url = js_unescape(&rest[..end]);
        let tail = &rest[end + 1..];
        // Doit être suivi de `,hauteur,largeur]`.
        let Some(dims) = tail.strip_prefix(',') else {
            continue;
        };
        let Some(close) = dims.find(']') else {
            continue;
        };
        let nums: Vec<u32> = dims[..close]
            .split(',')
            .filter_map(|n| n.trim().parse().ok())
            .collect();
        if nums.len() != 2 {
            continue;
        }
        let (h, w) = (nums[0], nums[1]);
        if url.contains("gstatic.com/images?q=tbn") {
            last_thumb = Some(url);
        } else if !url.contains("google.") && !url.contains("gstatic.com") {
            out.push(WebImage {
                thumb: last_thumb.take().unwrap_or_else(|| url.clone()),
                url,
                size: Some((w, h)),
            });
        }
    }
    out
}

// ---------------------------------------------------------------- Bing

fn bing(agent: &ureq::Agent, q: &WebQuery) -> Result<Vec<WebImage>, String> {
    let mut filters = Vec::new();
    if q.transparent {
        filters.push("+filterui:photo-transparent".to_string());
    }
    if let Some((w, h)) = q.size {
        filters.push(format!("+filterui:imagesize-custom_{w}_{h}"));
    }
    let mut url = format!(
        "https://www.bing.com/images/search?q={}&first={}&count=35&form=IRFLTR",
        encode(&q.text),
        q.page * 35 + 1
    );
    if !filters.is_empty() {
        url.push_str(&format!("&qft={}", encode(&filters.join(""))));
    }
    let html = get_text(agent, &url, Some("SRCHHPGUSR=ADLT=MODERATE"))
        .map_err(|e| format!("Bing : {e}"))?;
    let list = parse_bing(&html);
    if list.is_empty() {
        return Err("Bing : aucun résultat".into());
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

/// Chaque résultat Bing porte un attribut `m="{…"murl":"…","turl":"…"…}"` (JSON échappé).
pub fn parse_bing(html: &str) -> Vec<WebImage> {
    #[derive(Deserialize)]
    struct Meta {
        murl: Option<String>,
        turl: Option<String>,
    }
    let mut out: Vec<WebImage> = Vec::new();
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
            out.push(WebImage {
                thumb: meta.turl.unwrap_or_else(|| murl.clone()),
                url: murl,
                size: None,
            });
        }
    }
    out
}

// ---------------------------------------------------------------- DuckDuckGo

fn duckduckgo(agent: &ureq::Agent, q: &WebQuery) -> Result<Vec<WebImage>, String> {
    let text = encode(&q.text);
    let posted = agent
        .post("https://duckduckgo.com/")
        .header("Accept-Language", ACCEPT_LANGUAGE)
        .content_type("application/x-www-form-urlencoded")
        .send(format!("q={text}"))
        .ok()
        .and_then(|mut r| r.body_mut().read_to_string().ok());
    let vqd = posted
        .as_deref()
        .and_then(extract_vqd)
        .or_else(|| {
            get_text(
                agent,
                &format!("https://duckduckgo.com/?q={text}&iax=images&ia=images"),
                None,
            )
            .ok()
            .as_deref()
            .and_then(extract_vqd)
        })
        .ok_or("DuckDuckGo : jeton de recherche introuvable")?;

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
    let mut filters = vec![String::new(); 5];
    if let Some((w, h)) = q.size {
        filters[0] = format!("size:{w}x{h}");
    }
    if q.transparent {
        filters[1] = "type:transparent".into();
    }
    let url = format!(
        "https://duckduckgo.com/i.js?l=fr-fr&o=json&q={text}&vqd={}&f={}&p=1&s={}",
        encode(&vqd),
        encode(&filters.join(",")),
        q.page * 100
    );
    let res: Res = agent
        .get(&url)
        .header("Referer", "https://duckduckgo.com/")
        .header("Accept", "application/json, text/javascript, */*; q=0.01")
        .call()
        .map_err(|e| format!("DuckDuckGo : {e}"))?
        .body_mut()
        .read_json()
        .map_err(|e| format!("DuckDuckGo : réponse illisible ({e})"))?;
    let list: Vec<WebImage> = res
        .results
        .into_iter()
        .filter(|i| i.image.starts_with("http"))
        .map(|i| WebImage {
            thumb: i.thumbnail.unwrap_or_else(|| i.image.clone()),
            url: i.image,
            size: i.width.zip(i.height),
        })
        .collect();
    if list.is_empty() {
        return Err("DuckDuckGo : aucun résultat".into());
    }
    Ok(list)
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

// ---------------------------------------------------------------- Qwant

fn qwant(agent: &ureq::Agent, q: &WebQuery) -> Result<Vec<WebImage>, String> {
    let url = format!(
        "https://api.qwant.com/v3/search/images?q={}&count=50&locale=fr_FR&offset={}&device=desktop&safesearch=1",
        encode(&q.text),
        q.page * 50
    );
    let text = get_text(agent, &url, None).map_err(|e| format!("Qwant : {e}"))?;
    let list = parse_qwant(&text)?;
    if list.is_empty() {
        return Err("Qwant : aucun résultat".into());
    }
    Ok(list)
}

pub fn parse_qwant(json: &str) -> Result<Vec<WebImage>, String> {
    let v: serde_json::Value =
        serde_json::from_str(json).map_err(|e| format!("Qwant : réponse illisible ({e})"))?;
    let num = |v: &serde_json::Value| -> Option<u32> {
        match v {
            serde_json::Value::Number(n) => n.as_u64().map(|n| n as u32),
            serde_json::Value::String(s) => s.parse().ok(),
            _ => None,
        }
    };
    let items = v
        .pointer("/data/result/items")
        .and_then(|i| i.as_array())
        .cloned()
        .unwrap_or_default();
    Ok(items
        .iter()
        .filter_map(|i| {
            let media = i.get("media")?.as_str()?.to_string();
            if !media.starts_with("http") {
                return None;
            }
            let thumb = i
                .get("thumbnail")
                .and_then(|t| t.as_str())
                .map(|t| {
                    if t.starts_with("//") {
                        format!("https:{t}")
                    } else {
                        t.to_string()
                    }
                })
                .unwrap_or_else(|| media.clone());
            let size = i
                .get("width")
                .and_then(num)
                .zip(i.get("height").and_then(num));
            Some(WebImage {
                url: media,
                thumb,
                size,
            })
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lecture_google() {
        let html = r#"AF_initDataCallback({data:[null,[["https://encrypted-tbn0.gstatic.com/images?q=tbn:ANd9Gc1",265,190],["https://cdn.exemple.com/deadlock-cover.jpg",1200,857],null],[["https://encrypted-tbn0.gstatic.com/images?q=tbn:ANd9Gc2",183,275],["https://img.exemple.org/a.png?x=1&y=2",720,1280]],["https://www.google.com/logo.png",10,10]]});"#;
        let r = parse_google(html);
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].url, "https://cdn.exemple.com/deadlock-cover.jpg");
        assert_eq!(r[0].size, Some((857, 1200)));
        assert_eq!(
            r[0].thumb,
            "https://encrypted-tbn0.gstatic.com/images?q=tbn:ANd9Gc1"
        );
        assert_eq!(r[1].url, "https://img.exemple.org/a.png?x=1&y=2");
        assert_eq!(r[1].size, Some((1280, 720)));
    }

    #[test]
    fn lecture_bing_qwant_ddg() {
        let html = r#"<a class="iusc" m="{&quot;murl&quot;:&quot;https://exemple.fr/c.jpg&quot;,&quot;turl&quot;:&quot;https://tse1.mm.bing.net/th?id=1&quot;}"></a>"#;
        let r = parse_bing(html);
        assert_eq!(r[0].url, "https://exemple.fr/c.jpg");
        assert_eq!(r[0].thumb, "https://tse1.mm.bing.net/th?id=1");

        let json = r#"{"status":"success","data":{"result":{"items":[{"media":"https://e.fr/a.jpg","thumbnail":"//s1.qwant.com/t/a","width":"600","height":900},{"media":"data:x"}]}}}"#;
        let r = parse_qwant(json).unwrap();
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].size, Some((600, 900)));
        assert_eq!(r[0].thumb, "https://s1.qwant.com/t/a");

        assert_eq!(extract_vqd(r#"vqd="4-123";"#).as_deref(), Some("4-123"));
    }

    #[test]
    fn encodage() {
        assert_eq!(encode("\"Deadlock\" cover"), "%22Deadlock%22%20cover");
    }
}
