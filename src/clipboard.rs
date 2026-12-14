//! Surveillance du presse-papiers pour la recherche Google Images.
//!
//! Google Images ne fonctionne que dans un vrai navigateur : PlayNow ouvre la recherche dans le
//! navigateur, l'utilisateur fait clic droit sur l'image → « Copier l'image » (ou « Copier
//! l'adresse de l'image ») et PlayNow la propose aussitôt.

use std::hash::{Hash, Hasher};
use std::path::PathBuf;

/// Ce qui a été copié.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Copied {
    /// Adresse web (`https://…`) ou image intégrée (`data:image/…`).
    Url(String),
    /// Image copiée elle-même, enregistrée dans un fichier PNG.
    File(PathBuf),
}

pub struct Watcher {
    clipboard: Option<arboard::Clipboard>,
    /// Empreinte du contenu au début : ce qui était déjà copié avant n'est pas proposé.
    last: Option<u64>,
    started: bool,
}

impl Watcher {
    pub fn new() -> Self {
        Self {
            clipboard: arboard::Clipboard::new().ok(),
            last: None,
            started: false,
        }
    }

    pub fn available(&self) -> bool {
        self.clipboard.is_some()
    }

    /// Nouveau contenu utilisable depuis le dernier appel.
    pub fn poll(&mut self, save_as: &std::path::Path) -> Option<Copied> {
        let cb = self.clipboard.as_mut()?;
        let (hash, found) = if let Ok(text) = cb.get_text() {
            let text = text.trim().to_string();
            (
                fingerprint(text.as_bytes()),
                image_url(&text).map(Copied::Url),
            )
        } else if let Ok(img) = cb.get_image() {
            let hash = fingerprint(&img.bytes) ^ (img.width as u64) << 32 ^ img.height as u64;
            let found = if Some(hash) != self.last && self.started {
                save_png(&img, save_as).map(|()| Copied::File(save_as.to_path_buf()))
            } else {
                None
            };
            (hash, found)
        } else {
            (0, None)
        };
        let first = !self.started;
        self.started = true;
        if first || Some(hash) == self.last {
            self.last = Some(hash);
            return None;
        }
        self.last = Some(hash);
        found
    }
}

fn fingerprint(bytes: &[u8]) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    bytes.len().hash(&mut h);
    // Un échantillon suffit (les images copiées peuvent être grosses).
    for chunk in bytes.chunks(4096).step_by(7) {
        chunk.hash(&mut h);
    }
    h.finish()
}

/// Adresse d'image acceptée : http(s) ou `data:image/…;base64,…`.
pub fn image_url(text: &str) -> Option<String> {
    let t = text.trim().trim_matches('"');
    if t.contains(char::is_whitespace) {
        return None;
    }
    let ok = t.starts_with("https://")
        || t.starts_with("http://")
        || (t.starts_with("data:image/") && t.contains(";base64,"));
    ok.then(|| t.to_string())
}

/// Enregistre une image `data:image/…;base64,…` (les miniatures ne s'affichent pas autrement).
pub fn save_data_url(url: &str, path: &std::path::Path) -> Option<()> {
    use base64::Engine as _;
    let data = url.strip_prefix("data:image/")?.split_once(";base64,")?.1;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data.trim())
        .ok()?;
    let img = image::load_from_memory(&bytes).ok()?;
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    img.save(path).ok()
}

fn save_png(img: &arboard::ImageData, path: &std::path::Path) -> Option<()> {
    let rgba = image::RgbaImage::from_raw(
        img.width as u32,
        img.height as u32,
        img.bytes.clone().into_owned(),
    )?;
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    rgba.save(path).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adresses() {
        assert!(image_url("https://exemple.fr/a.jpg").is_some());
        assert!(image_url(" \"https://exemple.fr/a.jpg\" ").is_some());
        assert!(image_url("data:image/png;base64,AAAA").is_some());
        assert!(image_url("bonjour").is_none());
        assert!(image_url("https://a.fr/x y").is_none());
        assert!(image_url("data:text/plain;base64,AAAA").is_none());
    }
}
