//! Lutris (Linux) : interroge `lutris --list-games --installed --json`.

use crate::model::{Game, LaunchMethod, Source};
use serde::Deserialize;
use std::path::PathBuf;
use std::process::{Command, Stdio};

#[derive(Deserialize)]
struct Entry {
    id: i64,
    name: String,
    runner: Option<String>,
    directory: Option<String>,
}

fn run(program: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).to_string())
}

pub fn scan() -> Vec<Game> {
    let args = ["--list-games", "--installed", "--json"];
    let output = run("lutris", &args).or_else(|| {
        let mut flat = vec!["run", "net.lutris.Lutris"];
        flat.extend_from_slice(&args);
        run("flatpak", &flat)
    });
    let Some(text) = output else {
        return Vec::new();
    };

    // Lutris peut écrire des lignes de journal avant le JSON.
    let Some(start) = text.find('[') else {
        return Vec::new();
    };
    let Ok(entries) = serde_json::from_str::<Vec<Entry>>(&text[start..]) else {
        return Vec::new();
    };

    entries
        .into_iter()
        // Les jeux Steam ajoutés à Lutris sont déjà listés par le scanner Steam.
        .filter(|e| e.runner.as_deref() != Some("steam"))
        .map(|e| Game {
            id: format!("lutris:{}", e.id),
            name: e.name,
            source: Source::Lutris,
            launch: LaunchMethod::Uri(format!("lutris:rungameid/{}", e.id)),
            install_dir: e.directory.filter(|d| !d.is_empty()).map(PathBuf::from),
            steam_appid: None,
            cover: None,
            cover_custom: false,
            last_played: None,
            playtime_secs: 0,
            companions: Vec::new(),
        })
        .collect()
}
