//! Réglages et bibliothèque, enregistrés en JSON dans le dossier de données de l'utilisateur.
//!
//! - Windows : %APPDATA%\PlayNow
//! - Linux   : ~/.local/share/PlayNow

use crate::model::{Game, Source};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// Format de jaquette recherché (filtre de dimensions SteamGridDB + forme des cartes).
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
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Clé API SteamGridDB (gratuite) pour chercher les jaquettes des jeux non-Steam.
    pub sgdb_key: String,
    pub cover_format: CoverFormat,
    /// Chercher automatiquement une jaquette pour les nouveaux jeux.
    pub auto_covers: bool,
    /// Fermer le launcher après la partie, par source.
    pub close_launcher: BTreeMap<Source, bool>,
    /// Ne fermer le launcher que si c'est PlayNow qui l'a ouvert.
    pub close_only_if_started_by_us: bool,
    /// Largeur des cartes en points.
    pub card_width: f32,
}

impl Default for Settings {
    fn default() -> Self {
        let mut close = BTreeMap::new();
        close.insert(Source::Steam, false);
        close.insert(Source::Epic, true);
        close.insert(Source::Gog, true);
        close.insert(Source::Heroic, true);
        close.insert(Source::Lutris, true);
        Self {
            sgdb_key: String::new(),
            cover_format: CoverFormat::Portrait,
            auto_covers: true,
            close_launcher: close,
            close_only_if_started_by_us: true,
            card_width: 160.0,
        }
    }
}

impl Settings {
    pub fn closes(&self, source: Source) -> bool {
        self.close_launcher.get(&source).copied().unwrap_or(false)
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
