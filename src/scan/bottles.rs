//! Bottles (Linux) : programmes Windows ajoutés dans les bouteilles.
//!
//! Chaque bouteille a un `bottle.yml` qui liste ses programmes (`External_Programs`). Le
//! lancement passe par `bottles-cli run -b <bouteille> -p <programme>` (dans le Flatpak si
//! Bottles est installé ainsi).

use crate::model::{Game, LaunchMethod, Source};
use std::path::{Path, PathBuf};

/// Dossiers des bouteilles, avec « vrai » pour la version Flatpak.
fn bottles_dirs() -> Vec<(PathBuf, bool)> {
    let Some(home) = dirs::home_dir() else {
        return Vec::new();
    };
    vec![
        (home.join(".local/share/bottles/bottles"), false),
        (
            home.join(".var/app/com.usebottles.bottles/data/bottles/bottles"),
            true,
        ),
    ]
}

pub fn scan() -> Vec<Game> {
    let mut games = Vec::new();
    for (dir, flatpak) in bottles_dirs() {
        games.extend(scan_in(&dir, flatpak));
    }
    games
}

fn scan_in(root: &Path, flatpak: bool) -> Vec<Game> {
    let mut games: Vec<Game> = Vec::new();
    let Ok(entries) = std::fs::read_dir(root) else {
        return games;
    };
    for entry in entries.flatten() {
        let Ok(text) = std::fs::read_to_string(entry.path().join("bottle.yml")) else {
            continue;
        };
        let Ok(yaml) = serde_yaml::from_str::<serde_yaml::Value>(&text) else {
            continue;
        };
        let bottle = yaml
            .get("Name")
            .and_then(|v| v.as_str())
            .map(str::to_string)
            .unwrap_or_else(|| entry.file_name().to_string_lossy().to_string());
        let Some(programs) = yaml.get("External_Programs").and_then(|v| v.as_mapping()) else {
            continue;
        };
        for (key, program) in programs {
            let Some(name) = program.get("name").and_then(|v| v.as_str()) else {
                continue;
            };
            let key = key.as_str().unwrap_or(name);
            let id = format!("bottles:{bottle}:{key}");
            if games.iter().any(|g| g.id == id) {
                continue;
            }
            let run = ["run", "-b", &bottle, "-p", name].map(str::to_string);
            let launch = if flatpak {
                let mut args: Vec<String> =
                    ["run", "--command=bottles-cli", "com.usebottles.bottles"]
                        .map(str::to_string)
                        .to_vec();
                args.extend(run);
                LaunchMethod::Exe {
                    path: "flatpak".into(),
                    args,
                    cwd: None,
                }
            } else {
                LaunchMethod::Exe {
                    path: "bottles-cli".into(),
                    args: run.to_vec(),
                    cwd: None,
                }
            };
            let mut g = Game::new(id, name.to_string(), Source::Bottles, launch);
            let exe = program
                .get("path")
                .and_then(|v| v.as_str())
                .map(PathBuf::from)
                .filter(|p| p.is_file());
            g.install_dir = exe.as_ref().and_then(|p| p.parent().map(Path::to_path_buf));
            g.icon_source = exe;
            games.push(g);
        }
    }
    games
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn programmes_bottles() {
        let root = std::env::temp_dir().join("playnow-bottles");
        let _ = std::fs::remove_dir_all(&root);
        let bottle = root.join("Jeux");
        std::fs::create_dir_all(&bottle).unwrap();
        std::fs::write(
            bottle.join("bottle.yml"),
            "Name: Jeux\nArch: win64\nExternal_Programs:\n  4f1c:\n    executable: Hades.exe\n    name: Hades\n    path: /nulle/part/Hades.exe\n    arguments: ''\n",
        )
        .unwrap();
        let g = scan_in(&root, true);
        assert_eq!(g.len(), 1);
        assert_eq!(g[0].name, "Hades");
        assert_eq!(g[0].id, "bottles:Jeux:4f1c");
        match &g[0].launch {
            LaunchMethod::Exe { path, args, .. } => {
                assert_eq!(path, &PathBuf::from("flatpak"));
                assert_eq!(args[3..], ["run", "-b", "Jeux", "-p", "Hades"]);
            }
            _ => panic!(),
        }
    }
}
