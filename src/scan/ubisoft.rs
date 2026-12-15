//! Ubisoft Connect (Windows).
//!
//! Les jeux installés sont listés dans
//! `HKLM\SOFTWARE\WOW6432Node\Ubisoft\Launcher\Installs\<id>` (valeur `InstallDir`) ; leur nom
//! est dans l'entrée « Uplay Install <id> » d'« Ajouter ou supprimer des programmes ». Le
//! lancement passe par `uplay://launch/<id>/0`.

use crate::model::{Game, LaunchMethod, Source};
use std::path::PathBuf;

/// Nom d'un jeu d'après son dossier (secours, si le registre n'a pas de nom).
fn name_from_dir(dir: &std::path::Path) -> String {
    dir.file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "Jeu Ubisoft".into())
}

pub fn game(id: &str, dir: PathBuf, name: Option<String>, icon: Option<PathBuf>) -> Game {
    let name = name.unwrap_or_else(|| name_from_dir(&dir));
    let mut g = Game::new(
        format!("ubisoft:{id}"),
        name.clone(),
        Source::Ubisoft,
        LaunchMethod::Uri(format!("uplay://launch/{id}/0")),
    );
    g.icon_source = icon.or_else(|| {
        crate::exeicon::guess_executables(&dir, &name)
            .into_iter()
            .next()
    });
    g.install_dir = Some(dir);
    g
}

#[cfg(windows)]
pub fn scan() -> Vec<Game> {
    use winreg::RegKey;
    use winreg::enums::HKEY_LOCAL_MACHINE;
    let entries = super::uninstall::entries();
    let mut games = Vec::new();
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    for base in [
        r"SOFTWARE\WOW6432Node\Ubisoft\Launcher\Installs",
        r"SOFTWARE\Ubisoft\Launcher\Installs",
    ] {
        let Ok(root) = hklm.open_subkey(base) else {
            continue;
        };
        for id in root.enum_keys().flatten() {
            let Ok(key) = root.open_subkey(&id) else {
                continue;
            };
            let Some(dir) = key
                .get_value::<String, _>("InstallDir")
                .ok()
                .map(|d| PathBuf::from(d.trim()))
                .filter(|d| d.is_dir())
            else {
                continue;
            };
            if games.iter().any(|g: &Game| g.id == format!("ubisoft:{id}")) {
                continue;
            }
            let entry = entries
                .iter()
                .find(|e| e.key.eq_ignore_ascii_case(&format!("Uplay Install {id}")));
            games.push(game(
                &id,
                dir,
                entry.map(|e| e.name.clone()),
                entry.and_then(|e| e.icon.clone()),
            ));
        }
    }
    games
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jeu_ubisoft() {
        let dir = std::env::temp_dir().join("Far Cry 6");
        let g = game("5266", dir.clone(), None, None);
        assert_eq!(g.name, "Far Cry 6");
        assert!(matches!(&g.launch, LaunchMethod::Uri(u) if u == "uplay://launch/5266/0"));
        let g = game("5266", dir, Some("Far Cry® 6".into()), None);
        assert_eq!(g.name, "Far Cry® 6");
    }
}
