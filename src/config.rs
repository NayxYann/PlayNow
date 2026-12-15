//! Réglages et bibliothèque, enregistrés en JSON dans le dossier de données de l'utilisateur.
//!
//! - Windows : %APPDATA%\PlayNow
//! - Linux   : ~/.local/share/PlayNow
//!
//! Les réglages sont séparés en deux familles, comme dans Playnite :
//! - l'application elle-même (démarrage, fenêtre, apparence, jaquettes) ;
//! - `Settings::integrations` : un bloc par launcher (import, fermeture automatique…).

use crate::model::{Game, Source};
use crate::theme::{ThemeColor, ThemeMode};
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

/// Affichage de la bibliothèque (boutons en haut, comme dans l'explorateur de fichiers).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ViewMode {
    /// Grandes jaquettes.
    #[default]
    Grille,
    /// Petites jaquettes, plus de jeux à l'écran.
    GrilleCompacte,
    /// Liste détaillée (source, temps de jeu, dernière partie).
    Liste,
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
    /// Dossier du launcher choisi par l'utilisateur (MultiMC / Prism), vide = détection automatique.
    pub launcher_dir: String,
    /// Afficher aussi les jeux possédés mais pas installés (intégrations qui le permettent).
    pub show_owned: bool,
}

impl Default for Integration {
    fn default() -> Self {
        Self {
            enabled: true,
            close_launcher: true,
            close_delay_secs: 20,
            only_if_started_by_us: false,
            launcher_dir: String::new(),
            show_owned: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Version du format des réglages (pour les migrations).
    pub version: u32,

    /// Page d'accueil du premier démarrage passée. Vrai pour des réglages déjà existants
    /// (mise à jour d'une ancienne version) : l'accueil n'apparaît qu'aux nouveaux.
    #[serde(default = "yes")]
    pub setup_done: bool,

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
    pub theme_mode: ThemeMode,
    pub theme_color: ThemeColor,
    /// Couleur du thème « Personnalisé » (RVB).
    pub custom_color: [u8; 3],
    pub view_mode: ViewMode,
    pub cover_format: CoverFormat,
    /// Largeur des cartes en points.
    pub card_width: f32,

    // --- Jaquettes
    /// Chercher automatiquement une jaquette pour les nouveaux jeux.
    pub auto_covers: bool,

    // --- Intégrations
    pub integrations: BTreeMap<Source, Integration>,
    /// Ordre des intégrations (onglet Intégrations, glisser-déposer) : c'est aussi l'ordre des
    /// sources dans la bibliothèque. Les sources absentes viennent ensuite, dans l'ordre par
    /// défaut.
    #[serde(deserialize_with = "lenient_sources")]
    pub source_order: Vec<Source>,
    /// Clé d'API SteamGridDB (facultative) : jaquettes et icônes de la communauté.
    pub sgdb_key: String,
    /// Remplacer toutes les jaquettes par la plus populaire de SteamGridDB.
    pub sgdb_all_covers: bool,
    /// Remplacer aussi toutes les icônes par celles de SteamGridDB (les plus populaires).
    pub sgdb_all_icons: bool,
    /// Intégrations exclues de SteamGridDB (jamais de jaquette SteamGridDB pour leurs jeux).
    #[serde(deserialize_with = "lenient_sources")]
    pub sgdb_excluded: Vec<Source>,
    /// Porofessor avec les jeux Riot (Intégrations → Riot Games).
    pub porofessor: PorofessorSettings,
    /// Jeux masqués de la bibliothèque (identifiants), à réafficher depuis « Masqués »
    /// ou Paramètres → Jeux.
    pub hidden_games: Vec<String>,
    /// Clé de l'API Web de Steam (jeux Steam possédés).
    pub steam_api_key: String,
    /// Clé d'API itch.io (jeux itch.io possédés, si l'application itch n'est pas installée).
    pub itch_api_key: String,
    /// Afficher les jeux non installés dans la bibliothèque (filtre « Installés / Tous »).
    pub show_uninstalled: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PorofessorSettings {
    pub enabled: bool,
    /// Emplacement choisi par l'utilisateur (exécutable, raccourci ou dossier) ; vide = automatique.
    pub path: String,
    /// Produits Riot avec lesquels le lancer (ex. « league_of_legends »).
    pub products: Vec<String>,
    /// Le fermer à la fin de la partie (version autonome seulement).
    pub close_on_exit: bool,
}

impl Default for PorofessorSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            path: String::new(),
            products: vec!["league_of_legends".into(), "tft".into()],
            close_on_exit: true,
        }
    }
}

/// Version actuelle du format des réglages.
const SETTINGS_VERSION: u32 = 6;

impl Default for Settings {
    fn default() -> Self {
        let integrations = Source::ALL
            .into_iter()
            .map(|s| (s, Integration::default()))
            .collect();
        Self {
            version: SETTINGS_VERSION,
            setup_done: false,
            autostart: false,
            start_minimized: true,
            tray_enabled: true,
            close_to_tray: true,
            on_game_start: GameStartAction::Reduire,
            restore_on_game_end: true,
            theme_mode: ThemeMode::Systeme,
            theme_color: ThemeColor::Violet,
            custom_color: [138, 99, 255],
            view_mode: ViewMode::Grille,
            cover_format: CoverFormat::Portrait,
            card_width: 160.0,
            auto_covers: true,
            integrations,
            source_order: Vec::new(),
            sgdb_key: String::new(),
            sgdb_all_covers: false,
            sgdb_all_icons: false,
            sgdb_excluded: Vec::new(),
            hidden_games: Vec::new(),
            steam_api_key: String::new(),
            itch_api_key: String::new(),
            show_uninstalled: true,
            porofessor: PorofessorSettings::default(),
        }
    }
}

fn yes() -> bool {
    true
}

/// Une source inconnue (intégration retirée depuis) est ignorée au lieu d'empêcher la lecture
/// des réglages.
fn lenient_sources<'de, D>(d: D) -> Result<Vec<Source>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let v = Vec::<serde_json::Value>::deserialize(d).unwrap_or_default();
    Ok(v.into_iter()
        .filter_map(|x| serde_json::from_value(x).ok())
        .collect())
}

impl Settings {
    pub fn custom_color32(&self) -> eframe::egui::Color32 {
        let [r, g, b] = self.custom_color;
        eframe::egui::Color32::from_rgb(r, g, b)
    }

    /// Toutes les sources, dans l'ordre choisi par l'utilisateur.
    pub fn sources(&self) -> Vec<Source> {
        let mut out: Vec<Source> = Vec::new();
        for s in self.source_order.iter().chain(Source::ALL.iter()) {
            if !out.contains(s) {
                out.push(*s);
            }
        }
        out
    }

    /// Déplace la source n° `from` (dans `sources()`) à la place n° `to` (avant l'élément qui
    /// s'y trouve ; `to` peut valoir la longueur, pour la mettre à la fin).
    pub fn move_source(&mut self, from: usize, to: usize) {
        let mut order = self.sources();
        if from >= order.len() || to > order.len() || to == from || to == from + 1 {
            return;
        }
        let item = order.remove(from);
        let to = if to > from { to - 1 } else { to };
        order.insert(to, item);
        self.source_order = order;
    }

    /// SteamGridDB peut-il fournir des jaquettes aux jeux de cette intégration ?
    pub fn sgdb_for(&self, source: Source) -> bool {
        !self.sgdb_key.trim().is_empty() && !self.sgdb_excluded.contains(&source)
    }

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

pub fn log_path() -> PathBuf {
    data_dir().join("playnow.log")
}

/// Ajoute une ligne au journal (playnow.log), utile pour comprendre un lancement raté.
/// Le fichier est remis à zéro quand il dépasse 1 Mo.
pub fn log(line: impl AsRef<str>) {
    use std::io::Write;
    let path = log_path();
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > 1_000_000) {
        let _ = std::fs::remove_file(&path);
    }
    let secs = crate::model::now_unix();
    let (h, m, sec) = ((secs / 3600) % 24, (secs / 60) % 60, secs % 60);
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        let _ = writeln!(f, "[{h:02}:{m:02}:{sec:02} UTC] {}", line.as_ref());
    }
}

pub fn covers_dir() -> PathBuf {
    let dir = data_dir().join("covers");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

fn read_json<T: for<'de> Deserialize<'de>>(name: &str) -> Option<T> {
    let path = data_dir().join(name);
    let text = std::fs::read_to_string(&path).ok()?;
    match serde_json::from_str(&text) {
        Ok(v) => Some(v),
        Err(e) => {
            // Fichier abîmé : on le met de côté avant qu'il soit remplacé, pour ne pas perdre
            // définitivement les réglages ou l'historique de jeu.
            let backup = path.with_extension(format!("abime-{}.json", crate::model::now_unix()));
            let _ = std::fs::copy(&path, &backup);
            log(format!(
                "{name} illisible ({e}) : copie gardée dans {}",
                backup.display()
            ));
            None
        }
    }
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
    let mut s: Settings = read_json("settings.json").unwrap_or_default();
    migrate(&mut s);
    s
}

/// Met à jour des réglages enregistrés par une version précédente.
fn migrate(s: &mut Settings) {
    if s.version < 2 {
        // v0.2 : Steam n'était pas fermé par défaut, et aucun launcher déjà ouvert ne l'était.
        // Résultat : la fermeture automatique ne se déclenchait presque jamais.
        for integ in s.integrations.values_mut() {
            integ.close_launcher = true;
            integ.only_if_started_by_us = false;
        }
    }
    if s.version < 3 {
        // v0.4 : délai par défaut passé de 10 à 20 s, thème gris par défaut.
        for integ in s.integrations.values_mut() {
            if integ.close_delay_secs == 10 {
                integ.close_delay_secs = 20;
            }
        }
        if s.theme_color == ThemeColor::Bleu {
            s.theme_color = ThemeColor::Gris;
        }
    }
    if s.version < 4 {
        // v0.6 : Porofessor fonctionne aussi avec Teamfight Tactics.
        let p = &mut s.porofessor.products;
        if p.iter().any(|x| x == "league_of_legends") && !p.iter().any(|x| x == "tft") {
            p.push("tft".into());
        }
    }
    if s.version < 5 {
        // v1.3.1 : la croix réduit dans la zone de notification par défaut.
        s.close_to_tray = true;
    }
    if s.version < 6 {
        // v1.3.4 : le violet du logo remplace le gris comme thème par défaut.
        if s.theme_color == ThemeColor::Gris {
            s.theme_color = ThemeColor::Violet;
        }
    }
    s.version = SETTINGS_VERSION;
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

#[cfg(test)]
mod tests_ordre {
    use super::*;

    #[test]
    fn accueil_seulement_au_premier_demarrage() {
        assert!(!Settings::default().setup_done);
        let ancien: Settings = serde_json::from_str(r#"{"autostart":true}"#).unwrap();
        assert!(ancien.setup_done);
    }

    #[test]
    fn ordre_des_sources() {
        let mut s = Settings::default();
        assert_eq!(s.sources(), Source::ALL.to_vec());
        let last = Source::ALL.len();
        s.move_source(0, last);
        assert_eq!(s.sources()[last - 1], Source::ALL[0]);
        assert_eq!(s.sources()[0], Source::ALL[1]);
        s.move_source(last - 1, 0);
        assert_eq!(s.sources(), Source::ALL.to_vec());
        s.move_source(2, 0);
        assert_eq!(s.sources()[0], Source::ALL[2]);
        assert_eq!(s.sources().len(), last);

        let json = r#"{"source_order":["Inconnu","Riot"]}"#;
        let s: Settings = serde_json::from_str(json).expect("réglages lisibles");
        assert_eq!(s.sources()[0], Source::Riot);
        assert_eq!(s.sources().len(), last);
    }
}
