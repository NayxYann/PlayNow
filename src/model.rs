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
    MultiMc,
    BattleNet,
    Ea,
    Ubisoft,
    Xbox,
    Rockstar,
    Itch,
    Bottles,
    /// Jeux ajoutés à la main (n'importe quel programme).
    Manual,
}

impl Source {
    /// Ordre par défaut (l'utilisateur peut le changer dans l'onglet Intégrations).
    pub const ALL: [Source; 15] = [
        Source::Steam,
        Source::Epic,
        Source::Gog,
        Source::BattleNet,
        Source::Ea,
        Source::Ubisoft,
        Source::Xbox,
        Source::Riot,
        Source::Rockstar,
        Source::Itch,
        Source::Heroic,
        Source::Lutris,
        Source::Bottles,
        Source::MultiMc,
        Source::Manual,
    ];

    /// Intégrations capables de lister aussi les jeux possédés mais pas installés.
    pub fn supports_owned(self) -> bool {
        matches!(
            self,
            Source::Steam
                | Source::Epic
                | Source::Gog
                | Source::Riot
                | Source::Itch
                | Source::Heroic
                | Source::Lutris
        )
    }

    /// Launchers gérés sur ce système d'exploitation.
    pub fn available(self) -> bool {
        match self {
            Source::Steam | Source::Heroic | Source::MultiMc | Source::Itch | Source::Manual => {
                true
            }
            Source::Epic
            | Source::Gog
            | Source::Riot
            | Source::BattleNet
            | Source::Ea
            | Source::Ubisoft
            | Source::Xbox
            | Source::Rockstar => cfg!(windows),
            Source::Lutris | Source::Bottles => cfg!(target_os = "linux"),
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
            Source::BattleNet => {
                "Jeux Blizzard et Activision installés avec Battle.net (Overwatch, Diablo, World of Warcraft, Call of Duty…)."
            }
            Source::Ea => "Jeux installés avec l'EA app (ex-Origin).",
            Source::Ubisoft => "Jeux installés avec Ubisoft Connect.",
            Source::Xbox => {
                "Jeux PC Xbox et Game Pass installés depuis l'application Xbox ou le Microsoft Store."
            }
            Source::Rockstar => "Jeux installés avec le Rockstar Games Launcher.",
            Source::Itch => {
                "Jeux installés avec l'application itch (dossier d'installation par défaut)."
            }
            Source::Bottles => "Programmes Windows ajoutés dans tes bouteilles Bottles.",
            Source::Manual => {
                "Les jeux et programmes que tu ajoutes toi-même : n'importe quel exécutable, script ou émulateur."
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
            Source::BattleNet => "Battle.net",
            Source::Ea => "EA app",
            Source::Ubisoft => "Ubisoft Connect",
            Source::Xbox => "Xbox",
            Source::Rockstar => "Rockstar Games",
            Source::Itch => "itch.io",
            Source::Bottles => "Bottles",
            Source::Manual => "Ajoutés à la main",
        }
    }

    /// Lettres de la vignette de l'intégration (pas de logos de marque).
    pub fn monogram(self) -> &'static str {
        match self {
            Source::Steam => "S",
            Source::Epic => "E",
            Source::Gog => "G",
            Source::Heroic => "H",
            Source::Lutris => "L",
            Source::Riot => "Ri",
            Source::MultiMc => "MC",
            Source::BattleNet => "B",
            Source::Ea => "EA",
            Source::Ubisoft => "U",
            Source::Xbox => "X",
            Source::Rockstar => "R",
            Source::Itch => "io",
            Source::Bottles => "Bo",
            Source::Manual => "+",
        }
    }

    pub fn color(self) -> egui::Color32 {
        let rgb = egui::Color32::from_rgb;
        match self {
            Source::Steam => rgb(102, 192, 244),
            Source::Epic => rgb(200, 200, 200),
            Source::Gog => rgb(180, 120, 240),
            Source::Heroic => rgb(255, 170, 60),
            Source::Lutris => rgb(255, 120, 80),
            Source::Riot => rgb(235, 60, 70),
            Source::MultiMc => rgb(110, 190, 80),
            Source::BattleNet => rgb(20, 160, 255),
            Source::Ea => rgb(255, 80, 90),
            Source::Ubisoft => rgb(60, 130, 255),
            Source::Xbox => rgb(60, 180, 60),
            Source::Rockstar => rgb(250, 175, 25),
            Source::Itch => rgb(250, 92, 92),
            Source::Bottles => rgb(110, 160, 235),
            Source::Manual => rgb(150, 155, 170),
        }
    }

    /// Noms des processus du launcher (comparaison insensible à la casse).
    /// Utilisé pour savoir s'il tournait déjà et pour le fermer après la partie.
    /// `dossier/nom.exe` : ne compte que si le chemin du programme contient ce dossier
    /// (pour les noms trop courants, comme `Launcher.exe`).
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
            Source::BattleNet => &["Battle.net.exe"],
            Source::Ea => &["EADesktop.exe"],
            Source::Ubisoft => &["UbisoftConnect.exe", "upc.exe", "UplayWebCore.exe"],
            Source::Rockstar => &[
                "rockstar games/launcher.exe",
                "RockstarService.exe",
                "SocialClubHelper.exe",
            ],
            // Lancés directement ou par le système : pas de launcher à fermer.
            Source::Xbox | Source::Itch | Source::Bottles | Source::Manual => &[],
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
    /// Jaquette officielle en ligne, donnée par le launcher : adresse d'image (Epic, Heroic),
    /// `gogapi:<id>` (GOG) ou `msstore:<id>` (Xbox / Microsoft Store).
    #[serde(default)]
    pub cover_url: Option<String>,
    /// Jaquette d'avant SteamGridDB (option « toutes les jaquettes depuis SteamGridDB ») :
    /// remise en place quand l'option est désactivée.
    #[serde(default)]
    pub cover_saved: Option<SavedCover>,
    /// Faux pour un jeu possédé mais pas installé (jeux « possédés » des intégrations) :
    /// `launch` ouvre alors le launcher pour l'installer.
    #[serde(default = "yes")]
    pub installed: bool,
    /// Icône d'avant SteamGridDB (option « toutes les icônes depuis SteamGridDB »).
    #[serde(default)]
    pub icon_saved: Option<SavedCover>,
}

/// Jaquette mise de côté : son fichier et si elle avait été choisie à la main.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedCover {
    pub path: Option<PathBuf>,
    pub custom: bool,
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
    /// Nouveau jeu détecté, sans jaquette ni historique.
    pub fn new(id: String, name: String, source: Source, launch: LaunchMethod) -> Self {
        Game {
            id,
            name,
            source,
            launch,
            install_dir: None,
            steam_appid: None,
            cover: None,
            cover_custom: false,
            last_played: None,
            playtime_secs: 0,
            companions: Vec::new(),
            icon: None,
            icon_custom: false,
            icon_source: None,
            cover_source: None,
            cover_url: None,
            cover_saved: None,
            installed: true,
            icon_saved: None,
        }
    }

    /// Texte de recherche des jaquettes : le nom du jeu, ou « Minecraft » pour une instance.
    pub fn cover_query(&self) -> String {
        match self.source {
            Source::MultiMc => "Minecraft".into(),
            _ => self.name.clone(),
        }
    }
}

/// Millisecondes depuis 1970 (identifiants uniques des jeux ajoutés à la main).
pub fn now_unix_millis() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

pub fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}
