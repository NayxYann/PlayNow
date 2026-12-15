//! Rockstar Games Launcher (Windows).
//!
//! Chaque jeu a une entrée dans « Ajouter ou supprimer des programmes » dont la ligne de
//! désinstallation est `…\Rockstar Games\Launcher\uninstall.exe -uninstall=<titre>`. Le jeu est
//! lancé par `Launcher.exe -launchTitleInFolder "<dossier du jeu>"`, comme Playnite.

use super::uninstall::{self, Entry};
use crate::model::{Game, LaunchMethod, Source};
use std::path::Path;

fn games_from(entries: &[Entry]) -> Vec<Game> {
    let mut games = Vec::new();
    for e in entries {
        if !e.uninstall.to_lowercase().contains("rockstar games") {
            continue;
        }
        let Some(title) = uninstall::arg_value(&e.uninstall, "-uninstall=") else {
            continue;
        };
        // Le launcher lui-même et le Social Club ne sont pas des jeux.
        if title.eq_ignore_ascii_case("launcher") || title.eq_ignore_ascii_case("socialclub") {
            continue;
        }
        let Some(dir) = e.install_dir.clone() else {
            continue;
        };
        let Some(launcher) = uninstall::command_exe(&e.uninstall)
            .and_then(|u| u.parent().map(|d| d.join("Launcher.exe")))
        else {
            continue;
        };
        let id = format!("rockstar:{}", title.to_lowercase());
        if games.iter().any(|g: &Game| g.id == id) {
            continue;
        }
        let mut g = Game::new(
            id,
            e.name.clone(),
            Source::Rockstar,
            LaunchMethod::Exe {
                path: launcher.clone(),
                args: vec![
                    "-launchTitleInFolder".into(),
                    dir.to_string_lossy().to_string(),
                ],
                cwd: launcher.parent().map(Path::to_path_buf),
            },
        );
        g.icon_source = e.icon.clone().or_else(|| {
            crate::exeicon::guess_executables(&dir, &e.name)
                .into_iter()
                .next()
        });
        g.install_dir = Some(dir);
        games.push(g);
    }
    games
}

#[cfg(windows)]
pub fn scan() -> Vec<Game> {
    games_from(&uninstall::entries())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jeux_rockstar() {
        let dir = std::env::temp_dir();
        let entries = vec![
            Entry {
                key: "gta5".into(),
                name: "Grand Theft Auto V".into(),
                install_dir: Some(dir.clone()),
                uninstall: r#""C:\Program Files\Rockstar Games\Launcher\uninstall.exe" -uninstall=gta5"#.into(),
                ..Default::default()
            },
            Entry {
                key: "launcher".into(),
                name: "Rockstar Games Launcher".into(),
                install_dir: Some(dir.clone()),
                uninstall: r#""C:\Program Files\Rockstar Games\Launcher\uninstall.exe" -uninstall=Launcher"#.into(),
                ..Default::default()
            },
        ];
        let g = games_from(&entries);
        assert_eq!(g.len(), 1);
        assert_eq!(g[0].id, "rockstar:gta5");
        match &g[0].launch {
            LaunchMethod::Exe { path, args, .. } => {
                assert!(path.to_string_lossy().ends_with("Launcher.exe"));
                assert_eq!(args[0], "-launchTitleInFolder");
            }
            _ => panic!(),
        }
    }
}
