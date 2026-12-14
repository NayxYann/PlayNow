//! Recherche d'images sur le web, comme la fenêtre « Google Images » de Playnite.
//!
//! - La recherche par défaut est `"Nom du jeu" cover` (ou `"Nom du jeu" icon`) : les guillemets
//!   imposent le nom exact, ce qui donne des résultats cohérents.
//! - Aucun format n'est imposé : toutes les images sont proposées avec leurs vraies proportions,
//!   et leur taille quand le moteur la donne.
//! - Options : moteur, page suivante (« Charger plus »), fond transparent, taille exacte.
//!
//! Moteurs : Bing (par défaut), lu directement par PlayNow, et Google Images, qui n'est
//! utilisable que dans un navigateur (JavaScript et protection anti-robot) : il s'ouvre dans le
//! navigateur et PlayNow récupère l'image copiée (voir l'interface).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Engine {
    Google,
    #[default]
    Bing,
}

impl Engine {
    pub const ALL: [Engine; 2] = [Engine::Google, Engine::Bing];

    /// Moteurs que PlayNow sait interroger lui-même (recherche automatique, bascule).
    pub const AUTOMATIC: [Engine; 1] = [Engine::Bing];

    /// Google s'utilise dans le navigateur de l'utilisateur.
    pub fn in_browser(self) -> bool {
        self == Engine::Google
    }

    /// Adresse de la même recherche dans le navigateur (pour choisir l'image à la main).
    pub fn browser_url(self, text: &str) -> String {
        let q = encode(text);
        match self {
            Engine::Google => format!("https://www.google.com/search?q={q}&tbm=isch"),
            Engine::Bing => format!("https://www.bing.com/images/search?q={q}"),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Engine::Google => "Google",
            Engine::Bing => "Bing",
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

/// Google Images exige un vrai navigateur : PlayNow ouvre la recherche dans le navigateur de
/// l'utilisateur au lieu de lire la page.
fn google(_agent: &ureq::Agent, _q: &WebQuery) -> Result<Vec<WebImage>, String> {
    Err("Google Images s'utilise dans le navigateur".into())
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
    let text = encode(&q.text);
    let first = q.page * 35 + 1;
    let qft = if filters.is_empty() {
        String::new()
    } else {
        format!("&qft={}", encode(&filters.join("")))
    };
    // 1. La page « async » ne contient que la grille de résultats (celle que Bing charge au
    //    défilement), sans les images à la mode ni les suggestions.
    // 2. Si elle revient vide (ça arrive pour certaines recherches), la page complète, dont
    //    on ne lit que les résultats (liens « iusc »).
    let pages = [
        format!(
            "https://www.bing.com/images/async?q={text}&first={first}&count=35&async=1&mmasync=1&setlang=fr{qft}"
        ),
        format!(
            "https://www.bing.com/images/search?q={text}&first={first}&count=35&form=HDRSC2&setlang=fr{qft}"
        ),
    ];
    // Bing renvoie parfois une grille sans rapport avec la recherche (calendriers, images à
    // la mode…). On le détecte (aucune adresse d'image ne contient un mot de la recherche) et
    // on redemande ; on garde la meilleure réponse.
    let words = query_words(&q.text);
    let mut best: Option<(f32, Vec<WebImage>)> = None;
    let mut last_err = None;
    'essais: for _ in 0..2 {
        for url in &pages {
            match get_text(agent, url, Some("SRCHHPGUSR=ADLT=MODERATE")) {
                Ok(html) => {
                    let list = parse_bing(&html);
                    let score = relevance(&list, &words);
                    if best.as_ref().is_none_or(|(b, _)| score > *b) {
                        best = Some((score, list));
                    }
                    if score >= 0.3 {
                        break 'essais;
                    }
                }
                Err(e) => last_err = Some(format!("Bing : {e}")),
            }
        }
    }
    match best {
        Some((_, list)) if !list.is_empty() => Ok(list),
        _ => Err(last_err.unwrap_or_else(|| "Bing : aucun résultat".into())),
    }
}

/// Mots significatifs d'une recherche (sans guillemets ni « cover », « icon »…).
pub fn query_words(text: &str) -> Vec<String> {
    const IGNORED: [&str; 8] = ["cover", "icon", "game", "jeu", "logo", "the", "and", "les"];
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() >= 3 && !IGNORED.contains(w))
        .map(str::to_string)
        .collect()
}

/// Part des résultats dont l'adresse contient un mot de la recherche (1.0 si la recherche
/// n'a pas de mot exploitable).
pub fn relevance(list: &[WebImage], words: &[String]) -> f32 {
    if list.is_empty() {
        return 0.0;
    }
    if words.is_empty() {
        return 1.0;
    }
    let joined = words.concat();
    let hits = list
        .iter()
        .filter(|i| {
            let url = i.url.to_lowercase();
            url.contains(&joined) || words.iter().any(|w| url.contains(w.as_str()))
        })
        .count();
    hits as f32 / list.len() as f32
}

fn html_unescape(s: &str) -> String {
    s.replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

/// Chaque résultat Bing est un lien `class="iusc"` qui porte un attribut
/// `m="{…"murl":"…","turl":"…"…}"` (JSON échappé) ; la taille suit dans `<span class="nowrap">`
/// (« 1920 x 1080 · jpeg »).
pub fn parse_bing(html: &str) -> Vec<WebImage> {
    #[derive(Deserialize)]
    struct Meta {
        murl: Option<String>,
        turl: Option<String>,
    }
    let mut out: Vec<WebImage> = Vec::new();
    let mut rest = html;
    while let Some(pos) = rest.find("class=\"iusc\"") {
        let tag_end = rest[pos..].find('>').map_or(rest.len(), |i| pos + i);
        // L'attribut m peut être avant ou après la classe dans la balise.
        let tag_start = rest[..pos].rfind('<').unwrap_or(0);
        let tag = &rest[tag_start..tag_end];
        rest = &rest[tag_end..];
        let Some(m) = tag.find(" m=\"") else {
            continue;
        };
        let after = &tag[m + 4..];
        let Some(end) = after.find('"') else {
            continue;
        };
        let Ok(meta) = serde_json::from_str::<Meta>(&html_unescape(&after[..end])) else {
            continue;
        };
        let Some(murl) = meta.murl.filter(|u| u.starts_with("http")) else {
            continue;
        };
        if out.iter().any(|x| x.url == murl) {
            continue;
        }
        // Taille : dans la suite du résultat, avant le résultat suivant.
        let next = rest.find("class=\"iusc\"").unwrap_or(rest.len());
        let size = bing_size(&rest[..next]);
        out.push(WebImage {
            thumb: meta.turl.unwrap_or_else(|| murl.clone()),
            url: murl,
            size,
        });
    }
    out
}

/// « 1920 x 1080 » (ou « 1920 × 1080 ») dans le bloc d'un résultat.
fn bing_size(block: &str) -> Option<(u32, u32)> {
    let span = block.find("class=\"nowrap\"")?;
    let text = &block[span..];
    let text = &text[text.find('>')? + 1..];
    // « 1920 &#215; 1080 · jpeg » : le signe × est une entité HTML dont le code (215)
    // ne doit pas être pris pour une dimension.
    let text = html_unescape(&text[..text.find('<')?])
        .replace("&#215;", "x")
        .replace("&times;", "x");
    let mut nums = text
        .split(|c: char| !c.is_ascii_digit())
        .filter(|n| !n.is_empty())
        .map(|n| n.parse::<u32>().ok());
    let w = nums.next()??;
    let h = nums.next()??;
    (w > 0 && h > 0).then_some((w, h))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lecture_bing() {
        let html = r#"<ul class="dgControl_list"><li><div class="iuscp"><a class="iusc" style="" m="{&quot;murl&quot;:&quot;https://exemple.fr/lol.jpg&quot;,&quot;turl&quot;:&quot;https://tse1.mm.bing.net/th?id=1&quot;}" href="/images/x"><img/></a><div class="img_info"><span class="nowrap">1920 &#215; 1080 · jpeg</span></div></div></li><li><a m="{&quot;murl&quot;:&quot;https://exemple.fr/b.png&quot;}" class="iusc"></a></li></ul><a class="autre" m="{&quot;murl&quot;:&quot;https://pub.fr/x.jpg&quot;}"></a>"#;
        let r = parse_bing(html);
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].url, "https://exemple.fr/lol.jpg");
        assert_eq!(r[0].thumb, "https://tse1.mm.bing.net/th?id=1");
        assert_eq!(r[0].size, Some((1920, 1080)));
        assert_eq!(r[1].url, "https://exemple.fr/b.png");
        assert_eq!(r[1].size, None);
    }

    /// Recherche réelle sur Bing (réseau nécessaire) :
    /// `cargo test -- --ignored bing_en_direct --nocapture`
    #[test]
    #[ignore]
    fn bing_en_direct() {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(std::time::Duration::from_secs(20)))
            .user_agent(crate::covers::USER_AGENT)
            .build()
            .into();
        let queries = [
            "league of legends",
            "\"League of Legends\" cover",
            "\"League of Legends\" icon",
            "\"Hades\" icon",
            "\"Baldur's Gate 3\" cover",
        ];
        for round in 0..3 {
            for text in queries {
                let q = WebQuery {
                    text: text.into(),
                    engine: Engine::Bing,
                    page: 0,
                    transparent: false,
                    size: None,
                };
                std::thread::sleep(std::time::Duration::from_secs(2));
                let list = match search(&agent, &q) {
                    Ok(l) => l,
                    Err(e) => {
                        let url = format!(
                            "https://www.bing.com/images/async?q={}&first=1&count=35&async=1&mmasync=1&setlang=fr",
                            encode(text)
                        );
                        let html = get_text(&agent, &url, Some("SRCHHPGUSR=ADLT=MODERATE"))
                            .unwrap_or_else(|e| format!("ERREUR {e}"));
                        let start: String = html.chars().take(600).collect();
                        println!(
                            "[{round}] {text} : {e} — page de {} octets, iusc={}, m=={}\n{start}",
                            html.len(),
                            html.matches("iusc").count(),
                            html.matches(" m=\"").count()
                        );
                        panic!("Bing vide");
                    }
                };
                let score = relevance(&list, &query_words(text));
                println!(
                    "[{round}] {text} : {} images, pertinence {score:.2}",
                    list.len()
                );
                for i in list.iter().take(4) {
                    println!("   {:?} {}", i.size, i.url);
                }
                assert!(score >= 0.3, "résultats sans rapport pour {text}");
            }
        }
    }

    #[test]
    fn pertinence() {
        let w = query_words("\"League of Legends\" cover");
        assert_eq!(w, ["league", "legends"]);
        let img = |u: &str| WebImage {
            url: u.into(),
            thumb: u.into(),
            size: None,
        };
        let bons = [
            img("https://a.fr/league-of-legends.jpg"),
            img("https://b.fr/x.jpg"),
        ];
        assert_eq!(relevance(&bons, &w), 0.5);
        let calendriers = [img("https://c.fr/calendrier-2027.jpg")];
        assert_eq!(relevance(&calendriers, &w), 0.0);
        assert_eq!(query_words("\"Baldur's Gate 3\" icon"), ["baldur", "gate"]);
    }

    #[test]
    fn encodage() {
        assert_eq!(encode("\"Deadlock\" cover"), "%22Deadlock%22%20cover");
    }
}
