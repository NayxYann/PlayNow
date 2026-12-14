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
    Riot,
    /// Instances Minecraft de MultiMC ou de Prism Launcher.
    MultiMc,
}

impl Source {
    pub const ALL: [Source; 7] = [
        Source::Steam,
        Source::Epic,
        Source::Gog,
        Source::Riot,
        Source::Heroic,
        Source::Lutris,
        Source::MultiMc,
    ];

    /// Launchers gérés sur ce système d'exploitation.
    pub fn available(self) -> bool {
        match self {
            Source::Steam | Source::Heroic => true,
            Source::Epic | Source::Gog | Source::Riot => cfg!(windows),
            Source::MultiMc => true,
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
            Source::Riot => {
                "Jeux Riot installés (League of Legends, VALORANT, Legends of Runeterra…)."
            }
            Source::MultiMc => {
                "Instances Minecraft de MultiMC ou de Prism Launcher : chaque instance devient un jeu."
            }
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Source::Steam => "Steam",
            Source::Epic => "Epic Games",
            Source::Gog => "GOG",
            Source::Heroic => "Heroic",
            Source::Lutris => "Lutris",
            Source::Riot => "Riot Games",
            Source::MultiMc => "Minecraft",
        }
    }

    pub fn color(self) -> egui::Color32 {
        match self {
            Source::Steam => egui::Color32::from_rgb(102, 192, 244),
            Source::Epic => egui::Color32::from_rgb(220, 220, 220),
            Source::Gog => egui::Color32::from_rgb(180, 120, 240),
            Source::Heroic => egui::Color32::from_rgb(255, 170, 60),
            Source::Lutris => egui::Color32::from_rgb(255, 120, 80),
            Source::Riot => egui::Color32::from_rgb(235, 60, 70),
            Source::MultiMc => egui::Color32::from_rgb(110, 190, 80),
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
            Source::Riot => &[
                "RiotClientServices.exe",
                "Riot Client.exe",
                "RiotClientUx.exe",
                "RiotClientUxRender.exe",
                "RiotClientCrashHandler.exe",
            ],
            Source::MultiMc => &[
                "MultiMC.exe",
                "MultiMC",
                "prismlauncher.exe",
                "prismlauncher",
            ],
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
    /// Programmes à lancer en même temps que le jeu (ex. Porofessor avec League of Legends).
    #[serde(default)]
    pub companions: Vec<Companion>,
    /// Icône (chemin local), affichée en liste et dans le coin de la jaquette.
    #[serde(default)]
    pub icon: Option<PathBuf>,
    /// Vrai si l'utilisateur a choisi l'icône lui-même (on ne l'écrase jamais).
    #[serde(default)]
    pub icon_custom: bool,
    /// Icône officielle fournie par le launcher : fichier .ico/.png ou exécutable du jeu.
    #[serde(default)]
    pub icon_source: Option<PathBuf>,
    /// Jaquette officielle fournie par le launcher (ex. Lutris).
    #[serde(default)]
    pub cover_source: Option<PathBuf>,
}

/// Programme associé à un jeu : lancé avec lui, éventuellement fermé à la fin de la partie.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Companion {
    pub path: PathBuf,
    /// Arguments facultatifs.
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default = "yes")]
    pub close_on_exit: bool,
}

fn yes() -> bool {
    true
}

impl Game {
    /// Texte de recherche des jaquettes : le nom du jeu, ou « Minecraft » pour une instance.
    pub fn cover_query(&self) -> String {
        match self.source {
            Source::MultiMc => "Minecraft".into(),
            _ => self.name.clone(),
        }
    }
}

pub fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}
