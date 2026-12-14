//! Détection des jeux installés, launcher par launcher.

pub mod vdf;

// Epic n'est scanné que sous Windows, mais on le compile partout pour repérer les erreurs.
#[cfg_attr(not(windows), allow(dead_code))]
mod epic;
#[cfg(windows)]
mod gog;
mod heroic;
#[cfg(not(windows))]
mod lutris;
mod steam;

use crate::model::Game;

/// Parcourt tous les launchers disponibles sur ce système.
pub fn scan_all() -> Vec<Game> {
    let mut games = Vec::new();
    games.extend(steam::scan());
    #[cfg(windows)]
    {
        games.extend(epic::scan());
        games.extend(gog::scan());
    }
    games.extend(heroic::scan());
    #[cfg(not(windows))]
    games.extend(lutris::scan());

    games.sort_by_key(|g| g.name.to_lowercase());
    games
}

/// Fusionne un nouveau scan avec la bibliothèque existante :
/// garde les jaquettes et l'historique, retire les jeux désinstallés.
pub fn merge(old: &[Game], fresh: Vec<Game>) -> Vec<Game> {
    fresh
        .into_iter()
        .map(|mut g| {
            if let Some(prev) = old.iter().find(|o| o.id == g.id) {
                g.cover = prev.cover.clone();
                g.cover_custom = prev.cover_custom;
                g.last_played = prev.last_played;
            }
            g
        })
        .collect()
}
