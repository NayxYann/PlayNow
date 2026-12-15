//! Riot Games (Windows) : League of Legends, VALORANT, Legends of Runeterra…
//!
//! Le client Riot déclare chaque jeu installé dans
//! `%PROGRAMDATA%\Riot Games\Metadata\<produit>.<branche>\<produit>.<branche>.product_settings.yaml`
//! (clé `product_install_full_path`). Le lancement passe par `RiotClientServices.exe
//! --launch-product=<produit> --launch-patchline=<branche>`, comme les raccourcis officiels.

use crate::model::{Game, LaunchMethod, Source};
use std::path::{Path, PathBuf};

pub(super) fn riot_data_dir() -> PathBuf {
    let program_data = std::env::var("PROGRAMDATA").unwrap_or_else(|_| r"C:\ProgramData".into());
    PathBuf::from(program_data).join("Riot Games")
}

/// Nom affiché d'un produit Riot.
fn product_name(product: &str) -> String {
    match product {
        "league_of_legends" => "League of Legends".into(),
        "valorant" => "VALORANT".into(),
        "bacon" => "Legends of Runeterra".into(),
        "lion" => "2XKO".into(),
        "tft" | "teamfight_tactics" => "Teamfight Tactics".into(),
        other => other
            .split('_')
            .map(|w| {
                let mut c = w.chars();
                c.next()
                    .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
                    .unwrap_or_default()
            })
            .collect::<Vec<_>>()
            .join(" "),
    }
}

/// Valeur d'une clé simple d'un fichier YAML (`cle: "valeur"`), sans dépendance YAML.
fn yaml_value(text: &str, key: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let rest = line.trim().strip_prefix(key)?.strip_prefix(':')?;
        let v = rest.trim().trim_matches('"').trim_matches('\'').to_string();
        (!v.is_empty()).then_some(v)
    })
}

/// Chemin de RiotClientServices.exe (RiotClientInstalls.json, sinon emplacement par défaut).
pub(super) fn client_services(data: &Path) -> PathBuf {
    if let Ok(text) = std::fs::read_to_string(data.join("RiotClientInstalls.json"))
        && let Ok(v) = serde_json::from_str::<serde_json::Value>(&text)
    {
        for key in ["rc_default", "rc_live", "rc_beta"] {
            if let Some(p) = v.get(key).and_then(|x| x.as_str()) {
                let p = PathBuf::from(p);
                if p.is_file() {
                    return p;
                }
            }
        }
    }
    PathBuf::from(r"C:\Riot Games\Riot Client\RiotClientServices.exe")
}

pub fn scan() -> Vec<Game> {
    scan_in(&riot_data_dir())
}

fn scan_in(data: &Path) -> Vec<Game> {
    let mut games = Vec::new();
    let client = client_services(data);
    let Ok(entries) = std::fs::read_dir(data.join("Metadata")) else {
        return games;
    };
    for entry in entries.flatten() {
        let folder = entry.file_name().to_string_lossy().to_string();
        let Some((product, patchline)) = folder.split_once('.') else {
            continue;
        };
        // Le client Riot lui-même n'est pas un jeu.
        if product == "riot_client" {
            continue;
        }
        let settings = entry.path().join(format!("{folder}.product_settings.yaml"));
        let Ok(text) = std::fs::read_to_string(&settings) else {
            continue;
        };
        let Some(install) = yaml_value(&text, "product_install_full_path").map(PathBuf::from)
        else {
            continue;
        };
        if !install.is_dir() {
            continue;
        }
        let mut name = product_name(product);
        if patchline != "live" {
            name = format!("{name} ({patchline})");
        }
        // Le client Riot garde l'icône de chaque jeu dans son dossier de métadonnées.
        let icon_source = std::fs::read_dir(entry.path()).ok().and_then(|files| {
            files
                .flatten()
                .map(|f| f.path())
                .find(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("ico")))
        });
        games.push(Game {
            id: format!("riot:{folder}"),
            name,
            source: Source::Riot,
            launch: LaunchMethod::Exe {
                path: client.clone(),
                args: vec![
                    format!("--launch-product={product}"),
                    format!("--launch-patchline={patchline}"),
                ],
                cwd: None,
            },
            install_dir: Some(install),
            steam_appid: None,
            cover: None,
            cover_custom: false,
            last_played: None,
            playtime_secs: 0,
            companions: Vec::new(),
            icon: None,
            icon_custom: false,
            icon_source,
            cover_source: None,
            cover_url: None,
            cover_saved: None,
            installed: true,
            icon_saved: None,
        });
    }
    games
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lecture_des_jeux_riot() {
        let root = std::env::temp_dir().join("playnow-test-riot");
        let lol = root.join("Metadata/league_of_legends.live");
        let rc = root.join("Metadata/riot_client");
        let install = root.join("League of Legends");
        std::fs::create_dir_all(&lol).unwrap();
        std::fs::create_dir_all(&rc).unwrap();
        std::fs::create_dir_all(&install).unwrap();
        std::fs::write(
            lol.join("league_of_legends.live.product_settings.yaml"),
            format!(
                "product_install_full_path: \"{}\"\nproduct_install_root: \"C:/Riot Games\"\n",
                install.display()
            ),
        )
        .unwrap();
        let games = scan_in(&root);
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].name, "League of Legends");
        assert_eq!(games[0].id, "riot:league_of_legends.live");
        match &games[0].launch {
            LaunchMethod::Exe { args, .. } => {
                assert_eq!(args[0], "--launch-product=league_of_legends");
                assert_eq!(args[1], "--launch-patchline=live");
            }
            _ => panic!("lancement inattendu"),
        }
        assert_eq!(product_name("new_game"), "New Game");
        assert_eq!(product_name("tft"), "Teamfight Tactics");
    }
}
