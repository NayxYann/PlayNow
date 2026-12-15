//! EA app (Windows), ex-Origin.
//!
//! Chaque jeu installé par l'EA app a un fichier `__Installer\installerdata.xml` dans son
//! dossier, qui donne l'exécutable à lancer. Le jeu est lancé directement : il passe lui-même
//! par l'EA app pour la connexion.

use crate::model::{Game, LaunchMethod, Source};
use std::path::{Path, PathBuf};

/// Contenu de la première balise `<nom>…</nom>`.
fn tag<'a>(xml: &'a str, name: &str) -> Option<&'a str> {
    let open = format!("<{name}");
    let mut from = 0;
    while let Some(i) = xml[from..].find(&open) {
        let start = from + i + open.len();
        // `<contentID>` mais pas `<contentIDs>`.
        let next = xml[start..].chars().next()?;
        if next == '>' || next.is_whitespace() {
            let body = &xml[start + xml[start..].find('>')? + 1..];
            let end = body.find(&format!("</{name}>"))?;
            return Some(body[..end].trim());
        }
        from = start;
    }
    None
}

/// Exécutable du jeu d'après installerdata.xml : `[HKEY…\Install Dir]jeu.exe` → dossier/jeu.exe.
fn launcher_exe(xml: &str, dir: &Path) -> Option<PathBuf> {
    let mut rest = xml;
    while let Some(pos) = rest.find("<filePath>") {
        let body = &rest[pos + "<filePath>".len()..];
        let end = body.find("</filePath>")?;
        let raw = body[..end].trim();
        rest = &body[end..];
        let relative = match raw.rfind(']') {
            Some(i) => &raw[i + 1..],
            None => raw,
        };
        let relative = relative.trim().trim_start_matches(['\\', '/']);
        if relative.to_lowercase().ends_with(".exe") {
            let exe = dir.join(relative.replace('\\', std::path::MAIN_SEPARATOR_STR));
            return Some(exe);
        }
    }
    None
}

/// Jeu EA installé dans ce dossier (nom proposé par le registre).
pub fn game_in(dir: &Path, name: &str) -> Option<Game> {
    let xml = std::fs::read_to_string(dir.join("__Installer").join("installerdata.xml")).ok()?;
    let exe = launcher_exe(&xml, dir).filter(|p| p.is_file())?;
    let content_id = tag(&xml, "contentID")
        .map(str::to_string)
        .unwrap_or_else(|| name.to_lowercase().replace(' ', "-"));
    let title = tag(&xml, "gameTitle")
        .or_else(|| tag(&xml, "title"))
        .map(str::to_string)
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| name.to_string());
    let mut g = Game::new(
        format!("ea:{content_id}"),
        title,
        Source::Ea,
        LaunchMethod::Exe {
            path: exe.clone(),
            args: Vec::new(),
            cwd: exe.parent().map(Path::to_path_buf),
        },
    );
    g.icon_source = Some(exe);
    g.install_dir = Some(dir.to_path_buf());
    Some(g)
}

#[cfg(windows)]
pub fn scan() -> Vec<Game> {
    let mut games: Vec<Game> = Vec::new();
    for e in super::uninstall::entries() {
        let Some(dir) = e.install_dir.as_deref() else {
            continue;
        };
        if let Some(g) = game_in(dir, &e.name)
            && !games.iter().any(|x| x.id == g.id)
        {
            games.push(g);
        }
    }
    games
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jeu_ea() {
        let dir = std::env::temp_dir().join("playnow-ea-apex");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("__Installer")).unwrap();
        std::fs::write(dir.join("r5apex.exe"), b"MZ").unwrap();
        std::fs::write(
            dir.join("__Installer").join("installerdata.xml"),
            r#"<DiPManifest version="4.0"><runtime><launcher uid="x">
            <filePath>[HKEY_LOCAL_MACHINE\SOFTWARE\Respawn\Apex\Install Dir]r5apex.exe</filePath>
            </launcher></runtime><contentIDs><contentID>1234567</contentID></contentIDs>
            <gameTitles><gameTitle locale="en_US">Apex Legends</gameTitle></gameTitles></DiPManifest>"#,
        )
        .unwrap();
        let g = game_in(&dir, "Apex Legends™").expect("jeu EA");
        assert_eq!(g.id, "ea:1234567");
        assert_eq!(g.name, "Apex Legends");
        assert!(
            matches!(&g.launch, LaunchMethod::Exe { path, .. } if path.ends_with("r5apex.exe"))
        );
        assert!(game_in(&std::env::temp_dir(), "rien").is_none());
    }
}
