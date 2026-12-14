//! Réglages et bibliothèque, enregistrés en JSON dans le dossier de données de l'utilisateur.
//!
//! - Windows : %APPDATA%\PlayNow
//! - Linux   : ~/.local/share/PlayNow
//!
//! Les réglages sont séparés en deux familles, comme dans Playnite :
//! - l'application elle-même (démarrage, fenêtre, apparence, jaquettes) ;
//! - `Settings::integrations` : un bloc par launcher (import, fermeture automatique…) + SteamGridDB.

use crate::model::{Game, Source};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// Format de jaquette recherché (filtre de dimensions + forme des cartes).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum CoverFormat {
    /// Boîte verticale 2:3 (600×900), comme Playnite / Steam.
    #[default]
    Portrait,
    /// Bannière horizontale (920×430 / 460×215).
    Paysage,
    /// Carré (1024×1024 / 512×512).
    Carre,
}

impl CoverFormat {
    pub const ALL: [CoverFormat; 3] = [
        CoverFormat::Portrait,
        CoverFormat::Paysage,
        CoverFormat::Carre,
    ];

    pub fn label(self) -> &'static str {
        match self {
            CoverFormat::Portrait => "Portrait (600×900)",
            CoverFormat::Paysage => "Paysage (920×430)",
            CoverFormat::Carre => "Carré (1024×1024)",
        }
    }

    /// Valeur du paramètre `dimensions` de l'API SteamGridDB.
    pub fn sgdb_dimensions(self) -> &'static str {
        match self {
            CoverFormat::Portrait => "600x900,342x482,660x930",
            CoverFormat::Paysage => "920x430,460x215",
            CoverFormat::Carre => "1024x1024,512x512",
        }
    }

    /// Hauteur / largeur d'une carte.
    pub fn aspect(self) -> f32 {
        match self {
            CoverFormat::Portrait => 1.5,
            CoverFormat::Paysage => 430.0 / 920.0,
            CoverFormat::Carre => 1.0,
        }
    }

    /// Une image convient-elle à ce format ? (tolérance large : les jaquettes du web varient)
    pub fn accepts(self, width: u32, height: u32) -> bool {
        if width == 0 || height == 0 {
            return false;
        }
        let r = height as f32 / width as f32;
        match self {
            CoverFormat::Portrait => (1.2..=1.8).contains(&r),
            CoverFormat::Paysage => (0.3..=0.75).contains(&r),
            CoverFormat::Carre => (0.85..=1.18).contains(&r),
        }
    }
}

/// Que faire de la fenêtre de PlayNow quand un jeu démarre.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum GameStartAction {
    Rien,
    #[default]
    Reduire,
    ZoneNotification,
}

impl GameStartAction {
    pub const ALL: [GameStartAction; 3] = [
        GameStartAction::Rien,
        GameStartAction::Reduire,
        GameStartAction::ZoneNotification,
    ];

    pub fn label(self) -> &'static str {
        match self {
            GameStartAction::Rien => "Ne rien faire",
            GameStartAction::Reduire => "Réduire la fenêtre",
            GameStartAction::ZoneNotification => "Cacher dans la zone de notification",
        }
    }
}

/// Thème de l'interface. Un seul pour l'instant, la structure est prête pour en ajouter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Theme {
    #[default]
    Sombre,
}

impl Theme {
    pub const ALL: [Theme; 1] = [Theme::Sombre];

    pub fn label(self) -> &'static str {
        match self {
            Theme::Sombre => "Sombre",
        }
    }
}

/// Réglages d'une intégration (un launcher).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Integration {
    /// Importer les jeux de ce launcher.
    pub enabled: bool,
    /// Fermer le launcher après la partie.
    pub close_launcher: bool,
    /// Délai avant la fermeture, en secondes (laisse le temps à la synchro cloud).
    pub close_delay_secs: u32,
    /// Ne fermer le launcher que s'il n'était pas déjà ouvert avant le lancement.
    pub only_if_started_by_us: bool,
}

impl Default for Integration {
    fn default() -> Self {
        Self {
            enabled: true,
            close_launcher: true,
            close_delay_secs: 10,
            only_if_started_by_us: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    // --- Général
    /// Lancer PlayNow à l'ouverture de la session.
    pub autostart: bool,
    /// Au démarrage automatique, rester caché dans la zone de notification.
    pub start_minimized: bool,
    /// Afficher l'icône dans la zone de notification.
    pub tray_enabled: bool,
    /// Le bouton « fermer » cache la fenêtre au lieu de quitter.
    pub close_to_tray: bool,

    // --- Lancement des jeux
    pub on_game_start: GameStartAction,
    /// Réafficher PlayNow quand la partie est finie.
    pub restore_on_game_end: bool,

    // --- Apparence
    pub theme: Theme,
    pub cover_format: CoverFormat,
    /// Largeur des cartes en points.
    pub card_width: f32,

    // --- Jaquettes
    /// Chercher automatiquement une jaquette pour les nouveaux jeux.
    pub auto_covers: bool,
    /// Autoriser la recherche d'images sur le web (« nom du jeu cover »).
    pub web_search: bool,

    // --- Intégrations
    pub integrations: BTreeMap<Source, Integration>,
    /// Clé API SteamGridDB (facultative).
    pub sgdb_key: String,
}

impl Default for Settings {
    fn default() -> Self {
        let mut integrations = BTreeMap::new();
        for s in Source::ALL {
            let mut i = Integration::default();
            // Steam sert souvent à autre chose (amis, chat) : on le laisse ouvert par défaut.
            if s == Source::Steam {
                i.close_launcher = false;
            }
            integrations.insert(s, i);
        }
        Self {
            autostart: false,
            start_minimized: true,
            tray_enabled: true,
            close_to_tray: false,
            on_game_start: GameStartAction::Reduire,
            restore_on_game_end: true,
            theme: Theme::Sombre,
            cover_format: CoverFormat::Portrait,
            card_width: 160.0,
            auto_covers: true,
            web_search: true,
            integrations,
            sgdb_key: String::new(),
        }
    }
}

impl Settings {
    pub fn integration(&self, source: Source) -> Integration {
        self.integrations.get(&source).cloned().unwrap_or_default()
    }

    pub fn integration_mut(&mut self, source: Source) -> &mut Integration {
        self.integrations.entry(source).or_default()
    }
}

pub fn data_dir() -> PathBuf {
    let base = dirs::data_dir().unwrap_or_else(|| PathBuf::from("."));
    let dir = base.join("PlayNow");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

pub fn covers_dir() -> PathBuf {
    let dir = data_dir().join("covers");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

fn read_json<T: for<'de> Deserialize<'de>>(name: &str) -> Option<T> {
    let text = std::fs::read_to_string(data_dir().join(name)).ok()?;
    serde_json::from_str(&text).ok()
}

/// Écrit d'abord dans un fichier temporaire pour ne jamais laisser un JSON à moitié écrit.
fn write_json<T: Serialize>(name: &str, value: &T) {
    let path = data_dir().join(name);
    let tmp = path.with_extension("json.tmp");
    match serde_json::to_string_pretty(value) {
        Ok(text) => {
            if std::fs::write(&tmp, text).is_ok() {
                let _ = std::fs::rename(&tmp, &path);
            }
        }
        Err(e) => eprintln!("[PlayNow] impossible d'enregistrer {name} : {e}"),
    }
}

pub fn load_settings() -> Settings {
    read_json("settings.json").unwrap_or_default()
}

pub fn save_settings(s: &Settings) {
    write_json("settings.json", s);
}

pub fn load_library() -> Vec<Game> {
    read_json("library.json").unwrap_or_default()
}

pub fn save_library(games: &[Game]) {
    write_json("library.json", &games);
}
