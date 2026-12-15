//! itch.io : jeux installés avec l'application itch.
//!
//! Chaque jeu installé dans le dossier par défaut de l'application
//! (`%APPDATA%\itch\apps` sous Windows, `~/.config/itch/apps` sous Linux) contient un reçu
//! `.itch/receipt.json.gz` avec son titre. Le jeu est lancé directement.

use crate::model::{Game, LaunchMethod, Source};
use serde::Deserialize;
use std::io::Read;
use std::path::{Path, PathBuf};

#[derive(Deserialize)]
struct Receipt {
    game: ReceiptGame,
}

#[derive(Deserialize)]
struct ReceiptGame {
    id: Option<u64>,
    title: String,
}

fn apps_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(config) = dirs::config_dir() {
        dirs.push(config.join("itch").join("apps"));
    }
    if let Some(data) = dirs::data_dir() {
        dirs.push(data.join("itch").join("apps"));
    }
    dirs.dedup();
    dirs
}

fn read_receipt(dir: &Path) -> Option<ReceiptGame> {
    let file = std::fs::File::open(dir.join(".itch").join("receipt.json.gz")).ok()?;
    let mut text = String::new();
    flate2::read::GzDecoder::new(file)
        .read_to_string(&mut text)
        .ok()?;
    serde_json::from_str::<Receipt>(&text).ok().map(|r| r.game)
}

pub fn scan() -> Vec<Game> {
    let mut games = Vec::new();
    for apps in apps_dirs() {
        games.extend(scan_in(&apps));
    }
    games
}

fn scan_in(apps: &Path) -> Vec<Game> {
    let mut games: Vec<Game> = Vec::new();
    let Ok(entries) = std::fs::read_dir(apps) else {
        return games;
    };
    for entry in entries.flatten() {
        let dir = entry.path();
        let Some(receipt) = read_receipt(&dir) else {
            continue;
        };
        let Some(exe) = super::executables::best(&dir, &receipt.title) else {
            continue;
        };
        let key = receipt
            .id
            .map(|i| i.to_string())
            .unwrap_or_else(|| entry.file_name().to_string_lossy().to_string());
        let id = format!("itch:{key}");
        if games.iter().any(|g| g.id == id) {
            continue;
        }
        let mut g = Game::new(
            id,
            receipt.title,
            Source::Itch,
            LaunchMethod::Exe {
                path: exe.clone(),
                args: Vec::new(),
                cwd: exe.parent().map(Path::to_path_buf),
            },
        );
        g.icon_source = Some(exe);
        g.install_dir = Some(dir);
        games.push(g);
    }
    games
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn jeu_itch() {
        let apps = std::env::temp_dir().join("playnow-itch-apps");
        let _ = std::fs::remove_dir_all(&apps);
        let dir = apps.join("celeste-classic");
        std::fs::create_dir_all(dir.join(".itch")).unwrap();
        let mut gz = flate2::write::GzEncoder::new(
            std::fs::File::create(dir.join(".itch").join("receipt.json.gz")).unwrap(),
            flate2::Compression::default(),
        );
        gz.write_all(br#"{"game":{"id":42,"title":"Celeste Classic","coverUrl":"x"},"files":[]}"#)
            .unwrap();
        gz.finish().unwrap();
        let exe = if cfg!(windows) {
            dir.join("Celeste.exe")
        } else {
            dir.join("celeste.x86_64")
        };
        std::fs::write(&exe, b"MZ").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let g = scan_in(&apps);
        assert_eq!(g.len(), 1);
        assert_eq!(g[0].id, "itch:42");
        assert_eq!(g[0].name, "Celeste Classic");
        assert!(matches!(&g[0].launch, LaunchMethod::Exe { path, .. } if *path == exe));
    }
}
