//! Détection des jeux installés, launcher par launcher.

pub mod vdf;

// Les intégrations Windows sont compilées partout pour leurs tests (lecture des fichiers).
#[cfg_attr(not(windows), allow(dead_code))]
mod battlenet;
#[cfg_attr(windows, allow(dead_code))]
mod bottles;
#[cfg_attr(not(windows), allow(dead_code))]
mod ea;
mod executables;
mod itch;
#[cfg_attr(not(windows), allow(dead_code))]
mod rockstar;
#[cfg_attr(not(windows), allow(dead_code))]
mod ubisoft;
#[cfg_attr(not(windows), allow(dead_code))]
mod uninstall;
#[cfg_attr(not(windows), allow(dead_code))]
mod xbox;

// Epic n'est scanné que sous Windows, mais on le compile partout pour repérer les erreurs.
#[cfg_attr(not(windows), allow(dead_code))]
mod epic;
#[cfg(windows)]
mod gog;
mod heroic;
pub mod multimc;
// Riot n'existe que sous Windows ; compilé partout pour ses tests.
#[cfg(not(windows))]
mod lutris;
#[cfg_attr(not(windows), allow(dead_code))]
mod riot;
mod steam;

use crate::model::{Game, Source};
use std::path::PathBuf;

/// Dossiers Steam existants (bibliothèque locale des jaquettes, registre…).
pub fn steam_roots() -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = Vec::new();
    for r in steam::candidate_roots() {
        let key = std::fs::canonicalize(&r).unwrap_or(r.clone());
        if r.is_dir()
            && !roots
                .iter()
                .any(|x| std::fs::canonicalize(x).unwrap_or(x.clone()) == key)
        {
            roots.push(r);
        }
    }
    roots
}

/// Parcourt les launchers activés et disponibles sur ce système.
/// `minecraft_dir` : dossier de MultiMC / Prism indiqué par l'utilisateur (facultatif).
pub fn scan_all(enabled: impl Fn(Source) -> bool, minecraft_dir: Option<PathBuf>) -> Vec<Game> {
    let mut games = Vec::new();
    if enabled(Source::Steam) {
        games.extend(steam::scan());
    }
    #[cfg(windows)]
    {
        if enabled(Source::Epic) {
            games.extend(epic::scan());
        }
        if enabled(Source::Gog) {
            games.extend(gog::scan());
        }
        if enabled(Source::Riot) {
            games.extend(riot::scan());
        }
        if enabled(Source::BattleNet) {
            games.extend(battlenet::scan());
        }
        if enabled(Source::Ea) {
            games.extend(ea::scan());
        }
        if enabled(Source::Ubisoft) {
            games.extend(ubisoft::scan());
        }
        if enabled(Source::Xbox) {
            games.extend(xbox::scan());
        }
        if enabled(Source::Rockstar) {
            games.extend(rockstar::scan());
        }
    }
    if enabled(Source::Itch) {
        games.extend(itch::scan());
    }
    if enabled(Source::Heroic) {
        games.extend(heroic::scan());
    }
    #[cfg(not(windows))]
    if enabled(Source::Lutris) {
        games.extend(lutris::scan());
    }
    #[cfg(not(windows))]
    if enabled(Source::Bottles) {
        games.extend(bottles::scan());
    }
    if enabled(Source::MultiMc) {
        games.extend(multimc::scan(minecraft_dir.as_deref()));
    }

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
                g.playtime_secs = prev.playtime_secs;
                g.companions = prev.companions.clone();
                g.icon = prev.icon.clone();
                g.icon_custom = prev.icon_custom;
            }
            g
        })
        .collect()
}
