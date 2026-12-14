//! « Coller » une image : l'image elle-même (clic droit → « Copier l'image » dans un
//! navigateur, capture d'écran…), un lien d'image ou le chemin d'un fichier.

use std::path::Path;

/// Ce que contient le presse-papiers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pasted {
    /// Image copiée, enregistrée dans un fichier PNG : son chemin.
    Image(String),
    /// Lien d'image, image intégrée (`data:image/…`) ou chemin de fichier.
    Source(String),
}

/// Lit le presse-papiers. `save_as` : où enregistrer une image copiée.
pub fn read(save_as: &Path) -> Result<Pasted, String> {
    let mut cb =
        arboard::Clipboard::new().map_err(|_| "presse-papiers inaccessible".to_string())?;
    if let Ok(img) = cb.get_image() {
        let rgba =
            image::RgbaImage::from_raw(img.width as u32, img.height as u32, img.bytes.into_owned())
                .ok_or("image copiée illisible")?;
        if let Some(dir) = save_as.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        rgba.save(save_as)
            .map_err(|e| format!("image copiée non enregistrée : {e}"))?;
        return Ok(Pasted::Image(save_as.to_string_lossy().into_owned()));
    }
    let text = cb.get_text().unwrap_or_default();
    source(&text)
        .map(Pasted::Source)
        .ok_or_else(|| "le presse-papiers ne contient ni image ni lien d'image".to_string())
}

/// Lien ou chemin utilisable : http(s), `data:image/…;base64,…`, `file://…` ou fichier
/// existant.
pub fn source(text: &str) -> Option<String> {
    let t = text.trim().trim_matches('"').trim();
    if t.is_empty() || t.contains('\n') {
        return None;
    }
    let web =
        (t.starts_with("https://") || t.starts_with("http://")) && !t.contains(char::is_whitespace);
    let data = t.starts_with("data:image/") && t.contains(";base64,");
    let file = t.starts_with("file://") || Path::new(t).is_file();
    (web || data || file).then(|| t.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sources() {
        assert!(source("https://exemple.fr/a.jpg").is_some());
        assert!(source(" \"https://exemple.fr/a.jpg\" ").is_some());
        assert!(source("data:image/png;base64,AAAA").is_some());
        assert!(source("file:///C:/jeux/a.png").is_some());
        assert!(source("bonjour").is_none());
        assert!(source("https://a.fr/x y").is_none());
        assert!(source("data:text/plain;base64,AAAA").is_none());
    }
}
