//! Battle.net (Windows) : jeux Blizzard et Activision.
//!
//! Battle.net inscrit chaque jeu dans « Ajouter ou supprimer des programmes », avec une ligne
//! de désinstallation `Blizzard Uninstaller.exe … --uid=<identifiant>`. Le lancement passe par
//! `Battle.net.exe --exec="launch <code>"`, comme Playnite ; le code produit dépend du jeu.

use super::uninstall::{self, Entry};
use crate::model::{Game, LaunchMethod, Source};
use std::path::{Path, PathBuf};

/// Identifiant d'installation (`--uid=`) → code produit pour `--exec="launch <code>"`.
fn product_code(uid: &str) -> Option<&'static str> {
    Some(match uid {
        "prometheus" => "Pro",
        "wow" => "WoW",
        "wow_classic" | "wow_classic_era" => "WoWC",
        "diablo3" => "D3",
        "fenris" => "Fen",
        "osi" => "OSI",
        "anbs" => "ANBS",
        "hs_beta" => "WTCG",
        "heroes" => "Hero",
        "s2" => "S2",
        "s1" => "S1",
        "w3" => "W3",
        "viper" => "VIPR",
        "odin" => "ODIN",
        "zeus" => "ZEUS",
        "fore" => "FORE",
        "auks" => "AUKS",
        "wlby" => "WLBY",
        "lazarus" => "LAZR",
        "rtro" => "RTRO",
        _ => return None,
    })
}

#[cfg_attr(not(windows), allow(dead_code))]
/// Battle.net.exe (entrée « Battle.net » du registre, sinon dossier par défaut).
fn client(entries: &[Entry]) -> Option<PathBuf> {
    let from_registry = entries
        .iter()
        .find(|e| e.name == "Battle.net")
        .and_then(|e| e.install_dir.clone())
        .map(|d| d.join("Battle.net.exe"));
    let default = std::env::var("ProgramFiles(x86)")
        .map(|p| PathBuf::from(p).join("Battle.net").join("Battle.net.exe"))
        .ok();
    [from_registry, default]
        .into_iter()
        .flatten()
        .find(|p| p.is_file())
}

/// Jeu Battle.net : son identifiant d'installation. L'application Battle.net elle-même
/// s'inscrit de la même façon (`--uid=battle.net`) : ce n'est pas un jeu.
fn uid(e: &Entry) -> Option<String> {
    let u = e.uninstall.to_lowercase();
    if !u.contains("blizzard uninstaller") && !u.contains("battle.net") {
        return None;
    }
    if e.name.eq_ignore_ascii_case("Battle.net") {
        return None;
    }
    let uid = uninstall::arg_value(&e.uninstall, "--uid=")?;
    let lower = uid.to_lowercase();
    if lower == "battle.net" || lower == "bna" || lower.starts_with("battle.net") {
        return None;
    }
    Some(uid)
}

#[cfg(windows)]
pub fn scan() -> Vec<Game> {
    let entries = uninstall::entries();
    games_from(&entries, client(&entries).as_deref())
}

fn games_from(entries: &[Entry], client: Option<&Path>) -> Vec<Game> {
    let mut games = Vec::new();
    for e in entries {
        let Some(uid) = uid(e) else { continue };
        let Some(dir) = e.install_dir.clone() else {
            continue;
        };
        let id = format!("battlenet:{uid}");
        if games.iter().any(|g: &Game| g.id == id) {
            continue;
        }
        let launch = match (product_code(&uid), client) {
            (Some(code), Some(client)) => LaunchMethod::Exe {
                path: client.to_path_buf(),
                args: vec![format!("--exec=launch {code}")],
                cwd: client.parent().map(Path::to_path_buf),
            },
            (Some(code), None) => LaunchMethod::Uri(format!("battlenet://{code}")),
            // Code inconnu : le programme du jeu (souvent « <Jeu> Launcher.exe »), qui passe
            // lui-même par Battle.net.
            (None, _) => {
                let Some(exe) = game_exe(&dir, &e.name) else {
                    continue;
                };
                LaunchMethod::Exe {
                    path: exe,
                    args: Vec::new(),
                    cwd: Some(dir.clone()),
                }
            }
        };
        let mut g = Game::new(id, e.name.clone(), Source::BattleNet, launch);
        g.icon_source = e.icon.clone().or_else(|| game_exe(&dir, &e.name));
        g.install_dir = Some(dir);
        games.push(g);
    }
    games
}

fn game_exe(dir: &Path, name: &str) -> Option<PathBuf> {
    let launcher = dir.join(format!("{name} Launcher.exe"));
    if launcher.is_file() {
        return Some(launcher);
    }
    crate::exeicon::guess_executables(dir, name)
        .into_iter()
        .next()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jeux_battlenet() {
        let dir = std::env::temp_dir().join("playnow-bnet-ow");
        std::fs::create_dir_all(&dir).unwrap();
        let entries = vec![
            Entry {
                key: "Overwatch".into(),
                name: "Overwatch".into(),
                install_dir: Some(dir.clone()),
                uninstall: r#""C:\ProgramData\Battle.net\Agent\Blizzard Uninstaller.exe" --lang=frFR --uid=prometheus --displayname="Overwatch""#.into(),
                ..Default::default()
            },
            Entry {
                key: "Autre".into(),
                name: "Autre programme".into(),
                install_dir: Some(dir.clone()),
                uninstall: r"C:\x\unins000.exe".into(),
                ..Default::default()
            },
        ];
        let client = PathBuf::from(r"C:\Program Files (x86)\Battle.net\Battle.net.exe");
        let g = games_from(&entries, Some(&client));
        assert_eq!(g.len(), 1);
        assert_eq!(g[0].id, "battlenet:prometheus");
        match &g[0].launch {
            LaunchMethod::Exe { args, .. } => assert_eq!(args, &["--exec=launch Pro"]),
            _ => panic!("lancement attendu par Battle.net.exe"),
        }
        let g = games_from(&entries, None);
        assert!(matches!(&g[0].launch, LaunchMethod::Uri(u) if u == "battlenet://Pro"));
    }

    #[test]
    fn l_application_battlenet_n_est_pas_un_jeu() {
        let dir = std::env::temp_dir().join("playnow-bnet-app");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("Battle.net Launcher.exe"), b"MZ").unwrap();
        let entries = vec![Entry {
            key: "Battle.net".into(),
            name: "Battle.net".into(),
            install_dir: Some(dir),
            uninstall: r#""C:\ProgramData\Battle.net\Agent\Blizzard Uninstaller.exe" --lang=frFR --uid=battle.net --displayname="Battle.net""#.into(),
            ..Default::default()
        }];
        assert!(games_from(&entries, None).is_empty());
    }
}
