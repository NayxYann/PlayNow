//! Données de base : un jeu, sa source (launcher) et la façon de le démarrer.

use eframe::egui;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Launcher d'origine d'un jeu. Sert aussi au rangement dans la barre latérale.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Source {
    Steam,
    Epic,
    Gog,
    Heroic,
    Lutris,
}

impl Source {
    pub const ALL: [Source; 5] = [
        Source::Steam,
        Source::Epic,
        Source::Gog,
        Source::Heroic,
        Source::Lutris,
    ];

    /// Launchers gérés sur ce système d'exploitation.
    pub fn available(self) -> bool {
        match self {
            Source::Steam | Source::Heroic => true,
            Source::Epic | Source::Gog => cfg!(windows),
            Source::Lutris => cfg!(target_os = "linux"),
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Source::Steam => "Jeux installés dans toutes les bibliothèques Steam.",
            Source::Epic => "Jeux installés avec l'Epic Games Launcher.",
            Source::Gog => "Jeux GOG installés (lancés directement, sans GOG Galaxy).",
            Source::Heroic => "Jeux Epic et GOG installés avec Heroic Games Launcher.",
            Source::Lutris => "Jeux installés avec Lutris (hors jeux Steam, déjà importés).",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Source::Steam => "Steam",
            Source::Epic => "Epic Games",
            Source::Gog => "GOG",
            Source::Heroic => "Heroic",
            Source::Lutris => "Lutris",
        }
    }

    pub fn color(self) -> egui::Color32 {
        match self {
            Source::Steam => egui::Color32::from_rgb(102, 192, 244),
            Source::Epic => egui::Color32::from_rgb(220, 220, 220),
            Source::Gog => egui::Color32::from_rgb(180, 120, 240),
            Source::Heroic => egui::Color32::from_rgb(255, 170, 60),
            Source::Lutris => egui::Color32::from_rgb(255, 120, 80),
        }
    }

    /// Noms des processus du launcher (comparaison insensible à la casse).
    /// Utilisé pour savoir s'il tournait déjà et pour le fermer après la partie.
    pub fn launcher_processes(self) -> &'static [&'static str] {
        match self {
            Source::Steam => &["steam.exe", "steam"],
            Source::Epic => &["EpicGamesLauncher.exe", "EpicWebHelper.exe"],
            Source::Gog => &["GalaxyClient.exe", "GalaxyClientService.exe"],
            Source::Heroic => &["heroic", "heroic.exe"],
            Source::Lutris => &["lutris"],
        }
    }
}

/// Façon de démarrer un jeu.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum LaunchMethod {
    /// Lien de protocole ouvert par le système (steam://, com.epicgames.launcher://, heroic://…).
    Uri(String),
    /// Exécutable lancé directement (jeux GOG sans Galaxy).
    Exe {
        path: PathBuf,
        args: Vec<String>,
        cwd: Option<PathBuf>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Game {
    /// Identifiant stable : "source:id" (ex. "steam:570").
    pub id: String,
    pub name: String,
    pub source: Source,
    pub launch: LaunchMethod,
    /// Dossier d'installation, utilisé pour repérer le processus du jeu.
    pub install_dir: Option<PathBuf>,
    /// Identifiant Steam, quand il existe (sert à trouver la jaquette officielle).
    #[serde(default)]
    pub steam_appid: Option<u32>,
    /// Chemin local de la jaquette.
    #[serde(default)]
    pub cover: Option<PathBuf>,
    /// Vrai si l'utilisateur a choisi la jaquette lui-même (on ne l'écrase jamais).
    #[serde(default)]
    pub cover_custom: bool,
    /// Horodatage Unix de la dernière partie.
    #[serde(default)]
    pub last_played: Option<u64>,
    /// Temps de jeu total mesuré par PlayNow, en secondes.
    #[serde(default)]
    pub playtime_secs: u64,
}

pub fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}
