//! Interface PlayNow (egui).
//!
//! Trois vues :
//! - **Bibliothèque** : barre latérale des sources, grille de jaquettes, bandeau « partie en cours » ;
//! - **Paramètres** : l'application (général, lancement des jeux, apparence, jaquettes, à propos) ;
//! - **Intégrations** : un écran par launcher.

use crate::autostart;
use crate::config::{self, CoverFormat, GameStartAction, Settings, ViewMode};
use crate::covers::{self, Candidate, CoverJob, CoverResult, GameInfo, MediaKind};
use crate::fonts;
use crate::icons;
use crate::model::{Game, Source, now_unix};
use crate::runner::{self, Control, KeepReason, Outcome, RunEvent, RunOptions};
use crate::scan;
use crate::textures::CoverTextures;
use crate::theme::{self, ThemeColor, ThemeMode, p};
use crate::tray::{RecentGame, Tray, TrayCommand};
use crate::websearch::{Engine, WebQuery};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, RichText, Sense, Stroke, StrokeKind,
    TextureHandle, Vec2, ViewportCommand, epaint::RectShape, text::LayoutJob, text::TextWrapping,
    vec2,
};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

// ------------------------------------------------------------------ états

#[derive(Clone, Copy, PartialEq, Eq)]
enum Filter {
    All,
    Recent,
    Source(Source),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Sort {
    Name,
    LastPlayed,
    Playtime,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SettingsPage {
    General,
    Games,
    Appearance,
    Covers,
    About,
}

impl SettingsPage {
    const ALL: [SettingsPage; 5] = [
        SettingsPage::General,
        SettingsPage::Games,
        SettingsPage::Appearance,
        SettingsPage::Covers,
        SettingsPage::About,
    ];
    fn icon(self) -> &'static str {
        match self {
            SettingsPage::General => icons::SLIDERS,
            SettingsPage::Games => icons::ROCKET,
            SettingsPage::Appearance => icons::PALETTE,
            SettingsPage::Covers => icons::IMAGE,
            SettingsPage::About => icons::INFO,
        }
    }

    fn label(self) -> &'static str {
        match self {
            SettingsPage::General => "Général",
            SettingsPage::Games => "Lancement des jeux",
            SettingsPage::Appearance => "Apparence",
            SettingsPage::Covers => "Jaquettes",
            SettingsPage::About => "À propos",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum View {
    Library,
    Settings(SettingsPage),
    /// `None` : vue d'ensemble de toutes les intégrations.
    Integrations(Option<Source>),
}

/// Étape d'une partie, telle qu'affichée.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// Le launcher démarre le jeu ; le processus n'est pas encore repéré.
    Waiting,
    /// Le jeu tourne.
    Playing,
    /// Le jeu est fermé ; on décide du sort du launcher.
    Ended,
    /// Compte à rebours avant fermeture du launcher.
    Closing,
}

struct Session {
    name: String,
    source: Source,
    phase: Phase,
    /// Début de l'étape en cours.
    since: Instant,
    /// Temps de jeu de la partie (connu à la fin).
    played: Option<u64>,
    /// Fin du compte à rebours de fermeture.
    close_at: Option<Instant>,
    control: Arc<Control>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum NoticeKind {
    Info,
    Success,
    Error,
}

struct Notice {
    text: String,
    kind: NoticeKind,
}

enum Action {
    Launch(String),
    StopTracking(String),
    KeepLauncher(String),
    CloseLauncherNow(String),
    OpenMedia(String),
    OpenCompanions(String),
    OpenFolder(String),
}

/// Fenêtre « Jaquette et icône » d'un jeu (comme l'onglet Média de Playnite).
#[derive(Clone, Copy)]
enum MediaAction {
    File,
    Link,
    LinkOk,
    Remove,
    Web,
    Auto,
}

struct MediaEditor {
    game_id: String,
    /// Champ « lien » ouvert pour ce type d'image.
    link_for: Option<MediaKind>,
    link_text: String,
}

/// Fenêtre de recherche d'images (comme « Google Images » dans Playnite).
struct ImageSearch {
    game_id: String,
    game_name: String,
    kind: MediaKind,
    engine: Engine,
    text: String,
    transparent: bool,
    width: String,
    height: String,
    /// Dernière recherche envoyée (les résultats d'une ancienne recherche sont ignorés).
    query: Option<WebQuery>,
    official: Vec<Candidate>,
    official_loading: bool,
    results: Vec<Candidate>,
    loading: bool,
    message: Option<String>,
    /// Moteurs déjà essayés pour la recherche d'ouverture.
    tried: Vec<Engine>,
    /// Bascule automatique vers un autre moteur : seulement pour la première recherche faite
    /// à l'ouverture. Dès que l'utilisateur choisit un moteur ou relance, on s'y tient.
    auto_fallback: bool,
    selected: Option<String>,
    /// Google (dans le navigateur) : images copiées par l'utilisateur.
    copied: Vec<Candidate>,
    /// Google : adresse collée à la main.
    paste: String,
}

impl ImageSearch {
    fn size(&self) -> Option<(u32, u32)> {
        self.width
            .trim()
            .parse()
            .ok()
            .zip(self.height.trim().parse().ok())
    }

    fn web_query(&self, page: u32) -> WebQuery {
        WebQuery {
            text: self.text.trim().to_string(),
            engine: self.engine,
            page,
            transparent: self.transparent,
            size: self.size(),
        }
    }
}

pub struct PlayNowApp {
    games: Vec<Game>,
    settings: Settings,
    /// Derniers réglages enregistrés (pour réagir aux changements).
    saved_settings: Settings,
    view: View,
    filter: Filter,
    sort: Sort,
    search: String,

    scan_rx: Option<Receiver<Vec<Game>>>,
    run_tx: Sender<RunEvent>,
    run_rx: Receiver<RunEvent>,
    sessions: HashMap<String, Session>,

    cover_tx: Sender<CoverJob>,
    cover_rx: Receiver<CoverResult>,
    auto_tried: HashSet<String>,
    auto_pending: HashSet<String>,
    textures: RefCell<CoverTextures>,

    tray: Option<Tray>,
    tray_tx: Sender<TrayCommand>,
    tray_rx: Receiver<TrayCommand>,
    window_hidden: bool,
    window_minimized: bool,
    /// Thème appliqué (couleur, sombre ?), pour suivre le thème du système.
    applied_theme: Option<(ThemeColor, bool, Color32)>,
    /// La fenêtre a été cachée/réduite par PlayNow au lancement d'un jeu.
    hidden_for_game: bool,
    quitting: bool,

    media: Option<MediaEditor>,
    img_search: Option<ImageSearch>,
    /// Presse-papiers surveillé pendant une recherche Google (dans le navigateur).
    clip: Option<crate::clipboard::Watcher>,
    /// Logo de la barre du haut : la vraie icône de l'application, à la couleur du thème.
    logo: Option<(Color32, egui::TextureHandle)>,
    clip_count: u32,
    clip_next: f64,
    /// Fichiers choisis dans le sélecteur du système (thread séparé).
    file_tx: Sender<(String, MediaKind, std::path::PathBuf)>,
    file_rx: Receiver<(String, MediaKind, std::path::PathBuf)>,
    /// Jeux relancés pendant leur compte à rebours : relancés dès la fin de la session.
    pending_relaunch: HashSet<String>,
    /// Jeu dont on modifie les programmes associés.
    companions_for: Option<String>,
    companion_input: String,
    notice: Option<Notice>,
    ctx: egui::Context,
}

impl PlayNowApp {
    pub fn new(cc: &eframe::CreationContext<'_>, start_hidden: bool) -> Self {
        egui_extras::install_image_loaders(&cc.egui_ctx);
        let settings = config::load_settings();
        fonts::install(&cc.egui_ctx);
        let dark = theme::resolve_dark(&cc.egui_ctx, settings.theme_mode);
        theme::apply(
            &cc.egui_ctx,
            settings.theme_color,
            dark,
            settings.custom_color32(),
        );

        let (run_tx, run_rx) = channel();
        let (cover_res_tx, cover_rx) = channel();
        let cover_tx = covers::start_worker(cover_res_tx, cc.egui_ctx.clone());
        let (tray_tx, tray_rx) = channel();
        let (file_tx, file_rx) = channel();

        let mut app = Self {
            games: config::load_library(),
            saved_settings: settings.clone(),
            settings,
            view: View::Library,
            filter: Filter::All,
            sort: Sort::Name,
            search: String::new(),
            scan_rx: None,
            run_tx,
            run_rx,
            sessions: HashMap::new(),
            cover_tx,
            cover_rx,
            auto_tried: HashSet::new(),
            auto_pending: HashSet::new(),
            textures: RefCell::new(CoverTextures::new(cc.egui_ctx.clone())),
            tray: None,
            tray_tx,
            tray_rx,
            window_hidden: start_hidden,
            window_minimized: false,
            applied_theme: None,
            hidden_for_game: false,
            quitting: false,
            media: None,
            img_search: None,
            clip: None,
            logo: None,
            clip_count: 0,
            clip_next: 0.0,
            file_tx,
            file_rx,
            pending_relaunch: HashSet::new(),
            companions_for: None,
            companion_input: String::new(),
            notice: None,
            ctx: cc.egui_ctx.clone(),
        };
        // Une jaquette supprimée à la main ne doit pas laisser une carte vide.
        for g in &mut app.games {
            if g.cover.as_ref().is_some_and(|p| !p.exists()) {
                g.cover = None;
                g.cover_custom = false;
            }
        }
        if app.settings.tray_enabled {
            app.tray = Tray::new(
                app.tray_tx.clone(),
                app.ctx.clone(),
                &app.recent_games(),
                icon_colors(),
            );
        }
        // Pas d'icône dans la zone de notification : on ne reste jamais invisible.
        if start_hidden && app.tray.is_none() {
            app.show_window();
        }
        // Le chemin de l'exécutable a pu changer (mise à jour, déplacement).
        if app.settings.autostart {
            let _ = autostart::set(true);
        }
        app.start_scan();
        app
    }

    // ------------------------------------------------------------ outils

    fn notify(&mut self, kind: NoticeKind, text: impl Into<String>) {
        self.notice = Some(Notice {
            text: text.into(),
            kind,
        });
    }

    fn game(&self, id: &str) -> Option<&Game> {
        self.games.iter().find(|g| g.id == id)
    }

    fn game_mut(&mut self, id: &str) -> Option<&mut Game> {
        self.games.iter_mut().find(|g| g.id == id)
    }

    fn name_of(&self, id: &str) -> String {
        self.game(id)
            .map(|g| g.name.clone())
            .or_else(|| self.sessions.get(id).map(|s| s.name.clone()))
            .unwrap_or_else(|| id.to_string())
    }

    fn recent_games(&self) -> Vec<RecentGame> {
        let mut list: Vec<&Game> = self
            .games
            .iter()
            .filter(|g| g.last_played.is_some())
            .collect();
        list.sort_by_key(|g| std::cmp::Reverse(g.last_played));
        list.iter()
            .take(5)
            .map(|g| (g.id.clone(), g.name.clone()))
            .collect()
    }

    fn refresh_tray(&mut self) {
        let recent = self.recent_games();
        if let Some(t) = self.tray.as_mut() {
            t.set_recent(&recent);
        }
    }

    fn show_window(&mut self) {
        self.ctx.send_viewport_cmd(ViewportCommand::Visible(true));
        self.ctx
            .send_viewport_cmd(ViewportCommand::Minimized(false));
        self.ctx.send_viewport_cmd(ViewportCommand::Focus);
        self.window_hidden = false;
        self.hidden_for_game = false;
    }

    fn hide_window(&mut self) {
        self.ctx.send_viewport_cmd(ViewportCommand::Visible(false));
        self.window_hidden = true;
    }

    fn start_scan(&mut self) {
        if self.scan_rx.is_some() {
            return;
        }
        let (tx, rx) = channel();
        let ctx = self.ctx.clone();
        let enabled: Vec<Source> = Source::ALL
            .into_iter()
            .filter(|s| self.settings.integration(*s).enabled)
            .collect();
        let mc = self.minecraft_dir();
        std::thread::spawn(move || {
            let _ = tx.send(scan::scan_all(|s| enabled.contains(&s), mc));
            ctx.request_repaint();
        });
        self.scan_rx = Some(rx);
    }

    /// Dossier de MultiMC / Prism choisi dans les Intégrations, s'il y en a un.
    fn minecraft_dir(&self) -> Option<std::path::PathBuf> {
        let d = self.settings.integration(Source::MultiMc).launcher_dir;
        let d = d.trim().trim_matches('"');
        (!d.is_empty()).then(|| std::path::PathBuf::from(d))
    }

    fn game_info(&self, game: &Game) -> GameInfo {
        GameInfo {
            name: game.cover_query(),
            steam_appid: game.steam_appid,
            format: self.settings.cover_format,
            steam_lookup: !matches!(game.source, Source::Riot | Source::MultiMc),
            web_search: self.settings.web_search,
            install_dir: game.install_dir.clone(),
            icon_source: game.icon_source.clone(),
            cover_source: game.cover_source.clone(),
        }
    }

    /// Lance la recherche automatique des jaquettes et des icônes manquantes.
    fn queue_auto_covers(&mut self) {
        if !self.settings.auto_covers {
            return;
        }
        let mut todo: Vec<(Game, MediaKind)> = Vec::new();
        for g in &self.games {
            if g.cover.is_none() && !g.cover_custom {
                todo.push((g.clone(), MediaKind::Cover));
            }
            if g.icon.is_none() && !g.icon_custom {
                todo.push((g.clone(), MediaKind::Icon));
            }
        }
        for (g, kind) in todo {
            let key = media_key(&g.id, kind);
            if !self.auto_tried.insert(key.clone()) {
                continue;
            }
            self.auto_pending.insert(key);
            let info = self.game_info(&g);
            let _ = self.cover_tx.send(CoverJob::Auto {
                game_id: g.id,
                kind,
                info,
            });
        }
    }

    /// Image d'un jeu (jaquette ou icône) : chemin et « choisie par l'utilisateur ».
    fn set_media(
        &mut self,
        id: &str,
        kind: MediaKind,
        path: Option<std::path::PathBuf>,
        custom: bool,
    ) {
        let mut old = None;
        if let Some(g) = self.game_mut(id) {
            let (slot, flag) = match kind {
                MediaKind::Cover => (&mut g.cover, &mut g.cover_custom),
                MediaKind::Icon => (&mut g.icon, &mut g.icon_custom),
            };
            old = std::mem::replace(slot, path);
            *flag = custom;
        }
        if let Some(old) = old {
            covers::remove_cached(&old);
            self.textures.borrow_mut().forget(&old);
        }
        config::save_library(&self.games);
    }

    /// Supprime les jaquettes automatiques et relance la recherche (changement de format…).
    fn refetch_auto_covers(&mut self) {
        let mut forgotten = Vec::new();
        for g in self.games.iter_mut().filter(|g| !g.cover_custom) {
            if let Some(old) = g.cover.take() {
                covers::remove_cached(&old);
                forgotten.push(old);
            }
        }
        for p in forgotten {
            self.textures.borrow_mut().forget(&p);
        }
        self.auto_tried.clear();
        config::save_library(&self.games);
        self.queue_auto_covers();
    }

    // ------------------------------------------------------------ événements

    fn poll_background(&mut self) {
        self.textures.borrow_mut().poll();

        // Résultat du scan.
        if let Some(rx) = &self.scan_rx
            && let Ok(fresh) = rx.try_recv()
        {
            self.scan_rx = None;
            self.games = scan::merge(&self.games, fresh);
            config::save_library(&self.games);
            self.queue_auto_covers();
            self.refresh_tray();
        }

        // Commandes de la zone de notification.
        while let Ok(cmd) = self.tray_rx.try_recv() {
            match cmd {
                TrayCommand::Show => self.show_window(),
                TrayCommand::Toggle => {
                    if self.window_hidden || self.window_minimized {
                        self.show_window();
                    } else {
                        self.hide_window();
                    }
                }
                TrayCommand::Launch(id) => self.apply(Action::Launch(id)),
                TrayCommand::Quit => {
                    self.quitting = true;
                    self.ctx.send_viewport_cmd(ViewportCommand::Close);
                }
            }
        }

        while let Ok(ev) = self.run_rx.try_recv() {
            self.on_run_event(ev);
        }

        while let Ok(res) = self.cover_rx.try_recv() {
            self.on_cover_result(res);
        }
    }

    fn on_run_event(&mut self, ev: RunEvent) {
        match ev {
            RunEvent::Waiting(id) => {
                if let Some(s) = self.sessions.get_mut(&id) {
                    s.phase = Phase::Waiting;
                }
            }
            RunEvent::Playing(id) => {
                if let Some(s) = self.sessions.get_mut(&id) {
                    s.phase = Phase::Playing;
                    s.since = Instant::now();
                }
                // Le jeu est à l'écran : on s'efface.
                match self.settings.on_game_start {
                    GameStartAction::Rien => {}
                    GameStartAction::ZoneNotification if self.tray.is_some() => {
                        if !self.window_hidden {
                            self.hide_window();
                            self.hidden_for_game = true;
                        }
                    }
                    _ => {
                        if !self.window_hidden {
                            self.ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
                            self.hidden_for_game = true;
                        }
                    }
                }
            }
            RunEvent::Ended { id, seconds } => {
                if let Some(s) = self.sessions.get_mut(&id) {
                    s.phase = Phase::Ended;
                    s.played = Some(seconds);
                    s.since = Instant::now();
                }
                if let Some(g) = self.game_mut(&id) {
                    g.playtime_secs += seconds;
                }
                config::save_library(&self.games);
            }
            RunEvent::Closing { id, delay, .. } => {
                if let Some(s) = self.sessions.get_mut(&id) {
                    s.phase = Phase::Closing;
                    s.since = Instant::now();
                    s.close_at = Some(Instant::now() + Duration::from_secs(delay as u64));
                }
            }
            RunEvent::Finished {
                id,
                outcome,
                message,
            } => {
                let session = self.sessions.remove(&id);
                if self.pending_relaunch.remove(&id) {
                    self.apply(Action::Launch(id));
                    return;
                }
                let name = self.name_of(&id);
                let launcher = session.as_ref().map(|s| s.source.label()).unwrap_or("");
                let played = session
                    .as_ref()
                    .and_then(|s| s.played)
                    .map(|p| format!(" ({})", human_duration(p)))
                    .unwrap_or_default();
                match outcome {
                    Outcome::LauncherClosed => self.notify(
                        NoticeKind::Success,
                        format!("Partie terminée : {name}{played}. {launcher} a été fermé."),
                    ),
                    Outcome::LauncherKept(reason) => {
                        let why = match reason {
                            KeepReason::Disabled => format!(
                                "{launcher} reste ouvert : fermeture automatique désactivée \
                                 (Intégrations → {launcher})."
                            ),
                            KeepReason::AlreadyOpen => format!(
                                "{launcher} reste ouvert : il était déjà ouvert avant le lancement \
                                 (réglable dans Intégrations → {launcher})."
                            ),
                            KeepReason::NotRunning => String::new(),
                            KeepReason::UserChoice => format!("{launcher} reste ouvert."),
                            KeepReason::OtherGame => format!(
                                "{launcher} reste ouvert : un autre jeu {launcher} est lancé."
                            ),
                        };
                        self.notify(
                            NoticeKind::Success,
                            format!("Partie terminée : {name}{played}. {why}"),
                        )
                    }
                    Outcome::CloseFailed => self.notify(
                        NoticeKind::Error,
                        format!(
                            "Partie terminée : {name}{played}. {launcher} n'a pas pu être fermé \
                             (détails dans le journal, Paramètres → À propos)."
                        ),
                    ),
                    Outcome::Stopped => {
                        self.notify(NoticeKind::Info, format!("Suivi de {name} arrêté{played}."))
                    }
                    Outcome::NotDetected => self.notify(
                        NoticeKind::Info,
                        format!(
                            "{name} a été lancé, mais son processus n'a pas été repéré{}. \
                             {launcher} reste ouvert.",
                            message.map(|m| format!(" ({m})")).unwrap_or_default()
                        ),
                    ),
                    Outcome::Failed => self.notify(
                        NoticeKind::Error,
                        format!(
                            "Impossible de lancer {name} : {}",
                            message.unwrap_or_default()
                        ),
                    ),
                }
                if self.hidden_for_game && self.sessions.is_empty() {
                    if self.settings.restore_on_game_end {
                        self.show_window();
                    }
                    self.hidden_for_game = false;
                }
            }
        }
    }

    fn on_cover_result(&mut self, res: CoverResult) {
        match res {
            CoverResult::Applied {
                game_id,
                kind,
                path,
                custom,
            } => {
                self.auto_pending.remove(&media_key(&game_id, kind));
                let already_custom = self.game(&game_id).is_some_and(|g| match kind {
                    MediaKind::Cover => g.cover_custom,
                    MediaKind::Icon => g.icon_custom,
                });
                // Une image choisie à la main n'est jamais écrasée par l'automatique.
                if !custom && already_custom {
                    covers::remove_cached(&path);
                    return;
                }
                self.set_media(&game_id, kind, Some(path), custom);
                if custom {
                    if self
                        .img_search
                        .as_ref()
                        .is_some_and(|s| s.game_id == game_id && s.kind == kind)
                    {
                        self.img_search = None;
                    }
                    let name = self.name_of(&game_id);
                    self.notify(
                        NoticeKind::Success,
                        format!("{} de {name} mise à jour.", kind.label()),
                    );
                }
            }
            CoverResult::Official {
                game_id,
                kind,
                list,
            } => {
                if let Some(s) = self
                    .img_search
                    .as_mut()
                    .filter(|s| s.game_id == game_id && s.kind == kind)
                {
                    s.official_loading = false;
                    s.official = list;
                }
            }
            CoverResult::Web {
                game_id,
                kind,
                query,
                result,
            } => {
                let Some(s) = self
                    .img_search
                    .as_mut()
                    .filter(|s| s.game_id == game_id && s.kind == kind)
                    .filter(|s| s.query.as_ref() == Some(&query))
                else {
                    return;
                };
                s.loading = false;
                match result {
                    Ok(list) => {
                        let before = s.results.len();
                        for c in list {
                            if !s.results.iter().any(|x| x.url == c.url) {
                                s.results.push(c);
                            }
                        }
                        s.message = (s.results.len() == before && query.page > 0)
                            .then(|| "Plus de résultats.".to_string());
                    }
                    Err(e) if s.auto_fallback && query.page == 0 && s.results.is_empty() => {
                        // Le moteur n'a rien donné : on essaie automatiquement le suivant.
                        s.tried.push(query.engine);
                        match Engine::AUTOMATIC.into_iter().find(|e| !s.tried.contains(e)) {
                            Some(next) => {
                                s.message = Some(format!(
                                    "{} n'a rien renvoyé ({e}). Résultats de {} à la place ; \
                                     le moteur se change en bas à gauche.",
                                    query.engine.label(),
                                    next.label()
                                ));
                                s.engine = next;
                                let q = s.web_query(0);
                                s.query = Some(q.clone());
                                s.loading = true;
                                let _ = self.cover_tx.send(CoverJob::Web {
                                    game_id,
                                    kind,
                                    query: q,
                                });
                            }
                            None => {
                                s.message = Some(format!(
                                    "Aucun moteur n'a répondu. Dernière erreur : {e}"
                                ));
                            }
                        }
                    }
                    Err(e) => {
                        s.message = Some(if s.results.is_empty() {
                            format!(
                                "{e}. Essaie un autre moteur, ou « Ouvrir dans le navigateur » \
                                 puis colle l'adresse de l'image avec le bouton lien."
                            )
                        } else {
                            e
                        })
                    }
                }
            }
            CoverResult::NotFound { game_id, kind } => {
                self.auto_pending.remove(&media_key(&game_id, kind));
            }
            CoverResult::Error {
                game_id,
                kind,
                message,
            } => {
                self.auto_pending.remove(&media_key(&game_id, kind));
                if let Some(s) = self
                    .img_search
                    .as_mut()
                    .filter(|s| s.game_id == game_id && s.kind == kind)
                {
                    s.message = Some(message);
                } else {
                    self.notify(NoticeKind::Error, format!("{} : {message}", kind.label()));
                }
            }
        }
    }

    /// Ouvre la fenêtre de recherche d'images pour un jeu.
    fn open_search(&mut self, id: &str, kind: MediaKind) {
        let Some(game) = self.game(id).cloned() else {
            return;
        };
        let mut s = ImageSearch {
            game_id: id.to_string(),
            game_name: game.name.clone(),
            kind,
            engine: self.settings.image_engine.unwrap_or_default(),
            text: covers::default_query(&game.cover_query(), kind),
            transparent: false,
            width: String::new(),
            height: String::new(),
            query: None,
            official: Vec::new(),
            official_loading: true,
            results: Vec::new(),
            loading: true,
            message: None,
            tried: Vec::new(),
            // Moteur choisi par l'utilisateur : on s'y tient, même s'il ne répond pas.
            auto_fallback: self.settings.image_engine.is_none(),
            selected: None,
            copied: Vec::new(),
            paste: String::new(),
        };
        let q = s.web_query(0);
        s.query = Some(q.clone());
        let browser = s.engine.in_browser();
        if browser {
            s.loading = false;
            self.clip = None;
        }
        let info = self.game_info(&game);
        let _ = self.cover_tx.send(CoverJob::Official {
            game_id: id.to_string(),
            kind,
            info,
        });
        if !browser {
            let _ = self.cover_tx.send(CoverJob::Web {
                game_id: id.to_string(),
                kind,
                query: q,
            });
        }
        self.img_search = Some(s);
    }

    /// Image automatique (sources officielles) pour un jeu.
    fn auto_media(&mut self, id: &str, kind: MediaKind) {
        let Some(game) = self.game(id).cloned() else {
            return;
        };
        let info = self.game_info(&game);
        self.auto_pending.insert(media_key(id, kind));
        let _ = self.cover_tx.send(CoverJob::Auto {
            game_id: id.to_string(),
            kind,
            info,
        });
    }

    fn apply(&mut self, action: Action) {
        match action {
            Action::Launch(id) => {
                if let Some(s) = self.sessions.get(&id) {
                    let name = self.name_of(&id);
                    if matches!(s.phase, Phase::Ended | Phase::Closing) {
                        // Partie finie, launcher sur le point de se fermer : on annule la
                        // fermeture et on relance le jeu dès que la session se termine.
                        s.control.keep_launcher.store(true, Ordering::Relaxed);
                        self.pending_relaunch.insert(id);
                        self.notify(NoticeKind::Info, format!("Relance de {name}…"));
                    } else {
                        self.notify(NoticeKind::Info, format!("{name} est déjà lancé."));
                    }
                    return;
                }
                let Some(game) = self.game_mut(&id) else {
                    return;
                };
                game.last_played = Some(now_unix());
                let mut game = game.clone();
                config::save_library(&self.games);
                self.refresh_tray();

                // Porofessor avec les jeux Riot choisis (ajouté pour cette partie seulement).
                let poro = &self.settings.porofessor;
                if game.source == Source::Riot
                    && poro.enabled
                    && poro.products.iter().any(|p| p == &riot_product(&game.id))
                {
                    match crate::porofessor::detect(&poro.path) {
                        Some(found) => {
                            let c = found.companion(poro.close_on_exit);
                            if !game.companions.iter().any(|x| x.path == c.path) {
                                game.companions.push(c);
                            }
                        }
                        None => self.notify(
                            NoticeKind::Error,
                            "Porofessor est activé mais introuvable : indique son emplacement \
                             dans Intégrations → Riot Games.",
                        ),
                    }
                }

                let integ = self.settings.integration(game.source);
                let opts = RunOptions {
                    close_launcher: integ.close_launcher,
                    close_delay_secs: integ.close_delay_secs,
                    only_if_started_by_us: integ.only_if_started_by_us,
                };
                let control = Arc::new(Control::default());
                self.sessions.insert(
                    id,
                    Session {
                        name: game.name.clone(),
                        source: game.source,
                        phase: Phase::Waiting,
                        since: Instant::now(),
                        played: None,
                        close_at: None,
                        control: control.clone(),
                    },
                );
                self.notice = None;
                runner::launch(game, opts, control, self.run_tx.clone(), self.ctx.clone());
            }
            Action::StopTracking(id) => {
                if let Some(s) = self.sessions.get(&id) {
                    s.control.stop.store(true, Ordering::Relaxed);
                }
            }
            Action::KeepLauncher(id) => {
                if let Some(s) = self.sessions.get(&id) {
                    s.control.keep_launcher.store(true, Ordering::Relaxed);
                }
            }
            Action::CloseLauncherNow(id) => {
                if let Some(s) = self.sessions.get(&id) {
                    s.control.close_now.store(true, Ordering::Relaxed);
                }
            }
            Action::OpenCompanions(id) => {
                self.companions_for = Some(id);
                self.companion_input.clear();
            }
            Action::OpenMedia(id) => {
                self.media = Some(MediaEditor {
                    game_id: id,
                    link_for: None,
                    link_text: String::new(),
                });
            }
            Action::OpenFolder(id) => {
                if let Some(dir) = self.game(&id).and_then(|g| g.install_dir.clone()) {
                    let _ = open::that_detached(dir);
                }
            }
        }
    }

    /// Réagit aux réglages modifiés depuis la dernière image, puis les enregistre.
    fn on_settings_changed(&mut self) {
        if self.settings == self.saved_settings {
            return;
        }
        let old = self.saved_settings.clone();
        let new = self.settings.clone();

        if old.autostart != new.autostart
            && let Err(e) = autostart::set(new.autostart)
        {
            self.settings.autostart = old.autostart;
            self.notify(NoticeKind::Error, format!("Démarrage automatique : {e}"));
        }
        if old.tray_enabled != new.tray_enabled {
            if new.tray_enabled {
                self.tray = Tray::new(
                    self.tray_tx.clone(),
                    self.ctx.clone(),
                    &self.recent_games(),
                    icon_colors(),
                );
                if self.tray.is_none() {
                    self.notify(
                        NoticeKind::Error,
                        "La zone de notification n'est pas disponible sur ce bureau.",
                    );
                }
            } else {
                self.tray = None;
            }
        }
        if old.cover_format != new.cover_format {
            self.refetch_auto_covers();
        } else if (!old.web_search && new.web_search) || (!old.auto_covers && new.auto_covers) {
            self.auto_tried.clear();
            self.queue_auto_covers();
        }
        let enabled = |s: &Settings| Source::ALL.map(|src| s.integration(src).enabled);
        if enabled(&old) != enabled(&new) {
            self.start_scan();
        }

        config::save_settings(&self.settings);
        self.saved_settings = self.settings.clone();
    }

    /// Jeux visibles avec le filtre, la recherche et le tri actuels.
    fn visible(&self, filter: Filter) -> Vec<usize> {
        let q = self.search.trim().to_lowercase();
        let mut idx: Vec<usize> = self
            .games
            .iter()
            .enumerate()
            .filter(|(_, g)| match filter {
                Filter::All => true,
                Filter::Recent => g.last_played.is_some(),
                Filter::Source(s) => g.source == s,
            })
            .filter(|(_, g)| q.is_empty() || g.name.to_lowercase().contains(&q))
            .map(|(i, _)| i)
            .collect();
        let sort = if filter == Filter::Recent {
            Sort::LastPlayed
        } else {
            self.sort
        };
        match sort {
            Sort::Name => idx.sort_by_key(|&i| self.games[i].name.to_lowercase()),
            Sort::LastPlayed => idx.sort_by_key(|&i| std::cmp::Reverse(self.games[i].last_played)),
            Sort::Playtime => idx.sort_by_key(|&i| std::cmp::Reverse(self.games[i].playtime_secs)),
        }
        if filter == Filter::Recent {
            idx.truncate(24);
        }
        idx
    }

    // ------------------------------------------------------------ barre du haut

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_centered(|ui| {
            ui.add_space(4.0);
            // Logo : la vraie icône de l'application (la même que la fenêtre et la zone de
            // notification), aux couleurs du thème.
            let (r, logo) = ui.allocate_exact_size(vec2(132.0, BAR_H), Sense::click());
            let icon_rect =
                Rect::from_center_size(Pos2::new(r.left() + 14.0, r.center().y), vec2(28.0, 28.0));
            let accent = p().accent;
            if self.logo.as_ref().is_none_or(|(c, _)| *c != accent) {
                let size = 64;
                let image = egui::ColorImage::from_rgba_unmultiplied(
                    [size, size],
                    &crate::icon::rgba(size as u32, accent, Color32::WHITE),
                );
                let tex =
                    ui.ctx()
                        .load_texture("logo-playnow", image, egui::TextureOptions::LINEAR);
                self.logo = Some((accent, tex));
            }
            if let Some((_, tex)) = &self.logo {
                ui.painter().image(
                    tex.id(),
                    icon_rect,
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    Color32::WHITE,
                );
            }
            ui.painter().text(
                Pos2::new(icon_rect.right() + 10.0, r.center().y),
                Align2::LEFT_CENTER,
                "PlayNow",
                fonts::semibold(19.0),
                p().text,
            );
            if logo
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                self.view = View::Library;
            }
            ui.add_space(18.0);
            let search = ui.add(
                egui::TextEdit::singleline(&mut self.search)
                    .hint_text(format!("{}   Rechercher un jeu…", icons::SEARCH))
                    .desired_width(280.0)
                    .min_size(vec2(280.0, BAR_H))
                    .align(Align2::LEFT_CENTER)
                    .margin(vec2(12.0, 0.0)),
            );
            if search.changed() {
                self.view = View::Library;
            }
            if !self.search.is_empty()
                && icon_button_sized(
                    ui,
                    icons::CLOSE,
                    false,
                    "Effacer la recherche",
                    vec2(BAR_H, BAR_H),
                )
                .clicked()
            {
                self.search.clear();
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(4.0);
                ui.spacing_mut().item_spacing.x = 4.0;
                // Tous les contrôles de la barre font la même hauteur.
                ui.spacing_mut().interact_size.y = BAR_H;
                let in_integrations = matches!(self.view, View::Integrations(_));
                if nav_button(ui, in_integrations, icons::PUZZLE, "Intégrations").clicked() {
                    self.view = View::Integrations(None);
                }
                let in_settings = matches!(self.view, View::Settings(_));
                if nav_button(ui, in_settings, icons::SETTINGS, "Paramètres").clicked() {
                    self.view = View::Settings(SettingsPage::General);
                }
                if nav_button(
                    ui,
                    self.view == View::Library,
                    icons::LIBRARY,
                    "Bibliothèque",
                )
                .clicked()
                {
                    self.view = View::Library;
                }
                ui.add_space(12.0);
                if self.scan_rx.is_some() {
                    ui.add_sized([BAR_H, BAR_H], egui::Spinner::new().size(16.0));
                } else if icon_button_sized(
                    ui,
                    icons::REFRESH,
                    false,
                    "Actualiser : relire les launchers (jeux installés ou désinstallés)",
                    vec2(BAR_H, BAR_H),
                )
                .clicked()
                {
                    self.start_scan();
                }

                if self.view == View::Library {
                    ui.add_space(8.0);
                    // Boutons d'affichage, comme dans l'explorateur de fichiers : un groupe
                    // de la hauteur de la barre, chaque bouton centré dans sa case.
                    let modes = [
                        (ViewMode::Liste, icons::LIST, "Liste détaillée"),
                        (
                            ViewMode::GrilleCompacte,
                            icons::GRID_SMALL,
                            "Petites jaquettes",
                        ),
                        (ViewMode::Grille, icons::GRID, "Grandes jaquettes"),
                    ];
                    let (pad, gap, cell) = (2.0, 2.0, vec2(30.0, BAR_H - 4.0));
                    let n = modes.len() as f32;
                    let (group, _) = ui.allocate_exact_size(
                        vec2(pad * 2.0 + cell.x * n + gap * (n - 1.0), BAR_H),
                        Sense::hover(),
                    );
                    ui.painter()
                        .rect_filled(group, CornerRadius::same(8), p().button);
                    // Affichés de gauche à droite : grandes, petites, liste.
                    for (i, (mode, icon, tip)) in modes.iter().rev().enumerate() {
                        let rect = Rect::from_min_size(
                            group.min + vec2(pad + i as f32 * (cell.x + gap), pad),
                            cell,
                        );
                        let selected = self.settings.view_mode == *mode;
                        let resp =
                            ui.interact(rect, ui.scope_id().with(("vue", i)), Sense::click());
                        let radius = CornerRadius::same(6);
                        if selected {
                            ui.painter()
                                .rect_filled(rect, radius, p().accent.gamma_multiply(0.22));
                        } else if resp.hovered() {
                            ui.painter().rect_filled(rect, radius, p().button_hover);
                        }
                        paint_icon(
                            ui.painter(),
                            rect.center(),
                            icon,
                            16.0,
                            if selected { p().accent } else { p().text },
                        );
                        if resp
                            .on_hover_text(*tip)
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            self.settings.view_mode = *mode;
                        }
                    }
                    ui.add_space(8.0);
                    egui::ComboBox::from_id_salt("sort")
                        .selected_text(format!(
                            "{}  {}",
                            icons::SORT,
                            match self.sort {
                                Sort::Name => "Nom",
                                Sort::LastPlayed => "Dernière partie",
                                Sort::Playtime => "Temps de jeu",
                            }
                        ))
                        .width(170.0)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut self.sort, Sort::Name, "Nom");
                            ui.selectable_value(
                                &mut self.sort,
                                Sort::LastPlayed,
                                "Dernière partie",
                            );
                            ui.selectable_value(&mut self.sort, Sort::Playtime, "Temps de jeu");
                        });
                }
            });
        });
    }

    // ------------------------------------------------------------ barre latérale

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        ui.add_space(14.0);
        match self.view {
            View::Library => self.sidebar_library(ui),
            View::Settings(current) => {
                side_title(ui, "PARAMÈTRES");
                for page in SettingsPage::ALL {
                    if sidebar_item(
                        ui,
                        current == page,
                        Some(page.icon()),
                        page.label(),
                        None,
                        p().accent,
                    )
                    .clicked()
                    {
                        self.view = View::Settings(page);
                    }
                }
            }
            View::Integrations(current) => {
                if sidebar_item(
                    ui,
                    current.is_none(),
                    Some(icons::LAYERS),
                    "Vue d'ensemble",
                    None,
                    p().accent,
                )
                .clicked()
                {
                    self.view = View::Integrations(None);
                }
                ui.add_space(14.0);
                side_title(ui, "LAUNCHERS");
                for s in Source::ALL.into_iter().filter(|s| s.available()) {
                    let color = if self.settings.integration(s).enabled {
                        s.color()
                    } else {
                        p().muted
                    };
                    if sidebar_item(ui, current == Some(s), None, s.label(), None, color).clicked()
                    {
                        self.view = View::Integrations(Some(s));
                    }
                }
            }
        }
    }

    fn sidebar_library(&mut self, ui: &mut egui::Ui) {
        side_title(ui, "BIBLIOTHÈQUE");
        let total = self.games.len();
        let recent = self
            .games
            .iter()
            .filter(|g| g.last_played.is_some())
            .count();
        if sidebar_item(
            ui,
            self.filter == Filter::All,
            Some(icons::GAMEPAD),
            "Tous les jeux",
            Some(total),
            p().accent,
        )
        .clicked()
        {
            self.filter = Filter::All;
        }
        if sidebar_item(
            ui,
            self.filter == Filter::Recent,
            Some(icons::HISTORY),
            "Récents",
            Some(recent.min(24)),
            p().accent,
        )
        .clicked()
        {
            self.filter = Filter::Recent;
        }
        ui.add_space(14.0);
        side_title(ui, "SOURCES");
        for s in Source::ALL {
            let n = self.games.iter().filter(|g| g.source == s).count();
            if n == 0 {
                continue;
            }
            let f = Filter::Source(s);
            if sidebar_item(ui, self.filter == f, None, s.label(), Some(n), s.color()).clicked() {
                self.filter = f;
            }
        }
        if self.games.is_empty() && self.scan_rx.is_none() {
            ui.label(RichText::new("Aucune source active.").color(p().muted));
        }
    }

    // ------------------------------------------------------------ bandeau « en cours »

    fn now_playing(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let mut ids: Vec<String> = self.sessions.keys().cloned().collect();
        ids.sort();
        for id in ids {
            let s = &self.sessions[&id];
            let cover = self
                .game(&id)
                .and_then(|g| g.cover.clone())
                .and_then(|p| self.textures.borrow_mut().get(&p).cloned());

            egui::Frame::new()
                .fill(p().section)
                .corner_radius(CornerRadius::same(12))
                .stroke(Stroke::new(1.0, phase_color(s.phase).gamma_multiply(0.6)))
                .inner_margin(egui::Margin::same(10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        // Mini-jaquette.
                        let (r, _) = ui.allocate_exact_size(vec2(40.0, 60.0), Sense::hover());
                        match &cover {
                            Some(t) => paint_texture(ui, r, t, 6),
                            None => {
                                ui.painter().rect_filled(r, CornerRadius::same(6), p().card);
                            }
                        }
                        ui.add_space(6.0);
                        ui.vertical(|ui| {
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new(&s.name)
                                    .family(fonts::semibold_family())
                                    .size(17.0)
                                    .color(p().text),
                            );
                            ui.horizontal(|ui| {
                                let (text, color) = phase_text(s);
                                let icon = match s.phase {
                                    Phase::Waiting => icons::HOURGLASS,
                                    Phase::Playing => icons::GAMEPAD,
                                    Phase::Ended => icons::CHECK,
                                    Phase::Closing => icons::TIMER,
                                };
                                ui.label(RichText::new(icon).size(15.0).color(color));
                                ui.label(RichText::new(text).color(color));
                                if matches!(s.phase, Phase::Waiting | Phase::Ended) {
                                    ui.add(egui::Spinner::new().size(12.0).color(color));
                                }
                            });
                            if s.phase == Phase::Waiting && s.since.elapsed() > Duration::from_secs(30) {
                                ui.label(
                                    RichText::new(format!(
                                        "{} fait peut-être une mise à jour ou attend une connexion.",
                                        s.source.label()
                                    ))
                                    .size(12.0)
                                    .color(p().muted),
                                );
                            }
                        });

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            match s.phase {
                                Phase::Closing => {
                                    if ui
                                        .button(format!("{}  Garder ouvert", icons::EYE_OFF))
                                        .on_hover_text(format!(
                                            "Laisser {} ouvert cette fois-ci",
                                            s.source.label()
                                        ))
                                        .clicked()
                                    {
                                        actions.push(Action::KeepLauncher(id.clone()));
                                    }
                                    if nav_button(ui, true, icons::DOOR, "Fermer maintenant")
                                        .on_hover_text(format!(
                                            "Fermer {} sans attendre la fin du compte à rebours",
                                            s.source.label()
                                        ))
                                        .clicked()
                                    {
                                        actions.push(Action::CloseLauncherNow(id.clone()));
                                    }
                                }
                                Phase::Waiting | Phase::Playing => {
                                    if ui
                                        .button(format!("{}  Arrêter le suivi", icons::STOP))
                                        .on_hover_text(
                                            "PlayNow arrête de surveiller le jeu et ne fermera pas le launcher.",
                                        )
                                        .clicked()
                                    {
                                        actions.push(Action::StopTracking(id.clone()));
                                    }
                                }
                                Phase::Ended => {}
                            }
                            ui.add_space(12.0);
                            let clock = match s.phase {
                                Phase::Closing => s
                                    .close_at
                                    .map(|t| {
                                        format!(
                                            "{} s",
                                            t.saturating_duration_since(Instant::now()).as_secs() + 1
                                        )
                                    })
                                    .unwrap_or_default(),
                                Phase::Ended => s.played.map(clock).unwrap_or_default(),
                                _ => clock(s.since.elapsed().as_secs()),
                            };
                            ui.label(
                                RichText::new(clock)
                                    .size(24.0)
                                    .monospace()
                                    .color(phase_color(s.phase)),
                            );
                        });
                    });
                    // Barre de progression du compte à rebours.
                    if let (Phase::Closing, Some(at)) = (s.phase, s.close_at) {
                        let total = at.saturating_duration_since(s.since).as_secs_f32().max(0.01);
                        let left = at.saturating_duration_since(Instant::now()).as_secs_f32();
                        ui.add(
                            egui::ProgressBar::new(1.0 - left / total)
                                .desired_height(4.0)
                                .fill(p().orange),
                        );
                    }
                });
            ui.add_space(10.0);
        }
    }

    // ------------------------------------------------------------ bibliothèque

    fn library(&mut self, ui: &mut egui::Ui) -> Vec<Action> {
        let mut actions = Vec::new();
        self.now_playing(ui, &mut actions);

        if self.games.is_empty() {
            ui.centered_and_justified(|ui| {
                let msg = if self.scan_rx.is_some() {
                    "Recherche des jeux installés…"
                } else {
                    "Aucun jeu trouvé.\nInstalle des jeux avec un launcher pris en charge, \
                     vérifie les Intégrations, puis clique sur « Actualiser »."
                };
                ui.label(RichText::new(msg).size(16.0).color(p().muted));
            });
            return actions;
        }

        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_space(8.0);
                match self.filter {
                    // Vue « Tous » sans recherche : rangée par source.
                    Filter::All if self.search.trim().is_empty() => {
                        for s in Source::ALL {
                            let list = self.visible(Filter::Source(s));
                            if list.is_empty() {
                                continue;
                            }
                            section_title(ui, s.label(), Some(list.len()), s.color());
                            self.grid(ui, &list, &mut actions);
                            ui.add_space(18.0);
                        }
                    }
                    f => {
                        let list = self.visible(f);
                        let (title, color) = match f {
                            Filter::All => ("Résultats".to_string(), p().accent),
                            Filter::Recent => ("Joués récemment".to_string(), p().accent),
                            Filter::Source(s) => (s.label().to_string(), s.color()),
                        };
                        section_title(ui, &title, Some(list.len()), color);
                        if list.is_empty() {
                            ui.label(RichText::new("Aucun jeu.").color(p().muted));
                        }
                        self.grid(ui, &list, &mut actions);
                    }
                }
                ui.add_space(20.0);
            });
        actions
    }

    /// Affiche une liste de jeux selon le mode choisi (grandes / petites jaquettes, liste).
    fn grid(&self, ui: &mut egui::Ui, list: &[usize], actions: &mut Vec<Action>) {
        match self.settings.view_mode {
            ViewMode::Liste => self.list_view(ui, list, actions),
            mode => {
                let compact = mode == ViewMode::GrilleCompacte;
                let gap = if compact { 12.0 } else { 18.0 };
                ui.spacing_mut().item_spacing = vec2(gap, gap);
                ui.horizontal_wrapped(|ui| {
                    for &i in list {
                        self.card(ui, &self.games[i], compact, actions);
                    }
                });
            }
        }
    }

    /// Vue en liste : une ligne par jeu, avec source, temps de jeu et dernière partie.
    fn list_view(&self, ui: &mut egui::Ui, list: &[usize], actions: &mut Vec<Action>) {
        let width = ui.available_width();
        let row_h = 38.0;
        // Colonnes (positions relatives au bord gauche).
        let col_source = (width * 0.48).max(260.0);
        let col_time = col_source + 150.0;
        let col_last = col_time + 120.0;
        let show_cols = width > col_last + 160.0;

        // En-tête.
        let (head, _) = ui.allocate_exact_size(vec2(width, 22.0), Sense::hover());
        let hp = ui.painter();
        let hfont = FontId::proportional(12.0);
        hp.text(
            head.left_center() + vec2(52.0, 0.0),
            Align2::LEFT_CENTER,
            "NOM",
            hfont.clone(),
            p().muted,
        );
        if show_cols {
            for (x, t) in [
                (col_source, "SOURCE"),
                (col_time, "TEMPS DE JEU"),
                (col_last, "DERNIÈRE PARTIE"),
            ] {
                hp.text(
                    head.left_center() + vec2(x, 0.0),
                    Align2::LEFT_CENTER,
                    t,
                    hfont.clone(),
                    p().muted,
                );
            }
        }
        ui.spacing_mut().item_spacing.y = 2.0;

        let mut textures = self.textures.borrow_mut();
        for &i in list {
            let game = &self.games[i];
            let (rect, resp) = ui.allocate_exact_size(vec2(width, row_h), Sense::click());
            if !ui.is_rect_visible(rect) {
                continue;
            }
            let session = self.sessions.get(&game.id);
            let painter = ui.painter();
            let radius = CornerRadius::same(p().radius.min(8));
            if resp.hovered() {
                painter.rect_filled(rect, radius, p().button.gamma_multiply(0.8));
            } else if i % 2 == 0 {
                painter.rect_filled(rect, radius, p().section.gamma_multiply(0.35));
            }
            // Icône officielle du jeu, sinon initiales sur la couleur de la source.
            let icon = Rect::from_center_size(
                Pos2::new(rect.left() + 28.0, rect.center().y),
                vec2(26.0, 26.0),
            );
            match game.icon.as_ref().and_then(|c| textures.get(c).cloned()) {
                Some(t) => paint_texture_fit(ui, icon, &t, 4),
                None => {
                    painter.rect_filled(
                        icon,
                        CornerRadius::same(6),
                        game.source.color().gamma_multiply(0.45),
                    );
                    painter.text(
                        icon.center(),
                        Align2::CENTER_CENTER,
                        initials(&game.name),
                        fonts::semibold(11.0),
                        p().text,
                    );
                }
            }
            let mid = rect.center().y;
            let name_w = if show_cols {
                col_source - 80.0
            } else {
                width - 200.0
            };
            let mut job =
                LayoutJob::simple_singleline(game.name.clone(), fonts::semibold(13.5), p().text);
            job.wrap = TextWrapping::truncate_at_width(name_w);
            let galley = painter.layout_job(job);
            painter.galley(
                Pos2::new(rect.left() + 52.0, mid - galley.size().y / 2.0),
                galley,
                p().text,
            );
            if show_cols {
                let x = rect.left();
                painter.circle_filled(
                    Pos2::new(x + col_source + 4.0, mid),
                    4.0,
                    game.source.color(),
                );
                let small = FontId::proportional(13.0);
                painter.text(
                    Pos2::new(x + col_source + 14.0, mid),
                    Align2::LEFT_CENTER,
                    game.source.label(),
                    small.clone(),
                    p().text,
                );
                // Format court pour tenir dans la colonne.
                let time = match game.playtime_secs {
                    0 => "—".to_string(),
                    1..60 => "< 1 min".to_string(),
                    secs => human_duration(secs),
                };
                painter.text(
                    Pos2::new(x + col_time, mid),
                    Align2::LEFT_CENTER,
                    time,
                    small.clone(),
                    p().muted,
                );
                let last = game
                    .last_played
                    .map(relative_day)
                    .unwrap_or_else(|| "—".into());
                painter.text(
                    Pos2::new(x + col_last, mid),
                    Align2::LEFT_CENTER,
                    last,
                    small,
                    p().muted,
                );
            }
            // À droite : état de la partie, ou bouton Jouer au survol.
            let right = Pos2::new(rect.right() - 16.0, mid);
            if let Some(s) = session {
                let (label, color) = match s.phase {
                    Phase::Waiting => ("LANCEMENT…".to_string(), p().accent),
                    Phase::Playing => (
                        format!("EN COURS  {}", clock(s.since.elapsed().as_secs())),
                        p().green,
                    ),
                    Phase::Ended | Phase::Closing => ("TERMINÉ".to_string(), p().orange),
                };
                painter.text(
                    right,
                    Align2::RIGHT_CENTER,
                    label,
                    fonts::semibold(12.5),
                    color,
                );
            } else if resp.hovered() {
                play_button(painter, right - vec2(12.0, 0.0), 12.0);
            }
            if resp.double_clicked()
                || (resp.clicked()
                    && resp
                        .interact_pointer_pos()
                        .is_some_and(|pos| pos.x > rect.right() - 48.0))
            {
                actions.push(Action::Launch(game.id.clone()));
            }
            let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
            resp.context_menu(|ui| game_menu(ui, game, session.is_some(), actions));
        }
    }

    fn card(&self, ui: &mut egui::Ui, game: &Game, compact: bool, actions: &mut Vec<Action>) {
        let w = if compact {
            (self.settings.card_width * 0.62).round()
        } else {
            self.settings.card_width
        };
        let h = (w * self.settings.cover_format.aspect()).round();
        let below = if compact { 24.0 } else { 42.0 };
        let (rect, resp) = ui.allocate_exact_size(vec2(w, h + below), Sense::click());
        if !ui.is_rect_visible(rect) {
            return;
        }
        let session = self.sessions.get(&game.id);
        let hovered = resp.hovered();
        let anim = ui.ctx().animate_bool(resp.id, hovered);
        let lift = 4.0 * anim;
        let cover = Rect::from_min_size(rect.min - vec2(0.0, lift), vec2(w, h));
        let painter = ui.painter();

        // Ombre légère.
        painter.rect_filled(
            cover.translate(vec2(0.0, 4.0 + lift)),
            CornerRadius::same(p().radius),
            Color32::from_black_alpha(((if p().dark { 60.0 } else { 18.0 }) * (1.0 + anim)) as u8),
        );

        // Jaquette (chargée en arrière-plan), sinon carte avec le nom.
        let mut textures = self.textures.borrow_mut();
        match &game.cover {
            Some(path) => match textures.get(path).cloned() {
                Some(t) => paint_texture(ui, cover, &t, p().radius),
                None if textures.is_loading(path) => {
                    painter.rect_filled(cover, CornerRadius::same(p().radius), p().card);
                }
                None => placeholder(ui, cover, game),
            },
            None => placeholder(ui, cover, game),
        }
        drop(textures);
        if game.cover.is_none()
            && self
                .auto_pending
                .contains(&media_key(&game.id, MediaKind::Cover))
        {
            let c = cover.right_bottom() - vec2(14.0, 14.0);
            egui::Spinner::new()
                .size(14.0)
                .color(p().muted)
                .paint_at(ui, Rect::from_center_size(c, vec2(14.0, 14.0)));
        }

        // Overlays : survol, partie en cours.
        if let Some(s) = session {
            painter.rect_filled(
                cover,
                CornerRadius::same(p().radius),
                Color32::from_black_alpha(140),
            );
            let (label, color) = match s.phase {
                Phase::Waiting => ("LANCEMENT…", p().accent),
                Phase::Playing => ("EN COURS", p().green),
                Phase::Ended | Phase::Closing => ("TERMINÉ", p().orange),
            };
            badge(painter, cover.left_top() + vec2(8.0, 8.0), label, color);
            match s.phase {
                Phase::Waiting | Phase::Ended => {
                    egui::Spinner::new()
                        .size(30.0)
                        .color(color)
                        .paint_at(ui, Rect::from_center_size(cover.center(), vec2(30.0, 30.0)));
                }
                Phase::Playing | Phase::Closing => {
                    // En jeu : chrono ; après la partie : durée jouée.
                    let secs = match s.phase {
                        Phase::Playing => s.since.elapsed().as_secs(),
                        _ => s.played.unwrap_or(0),
                    };
                    painter.text(
                        cover.center(),
                        Align2::CENTER_CENTER,
                        clock(secs),
                        FontId::monospace(20.0),
                        p().text,
                    );
                }
            }
        } else if hovered {
            painter.rect_filled(
                cover,
                CornerRadius::same(p().radius),
                Color32::from_black_alpha((110.0 * anim) as u8),
            );
            play_button(
                painter,
                cover.center(),
                (w / 160.0).clamp(0.6, 1.2) * 28.0 * (0.85 + 0.15 * anim),
            );
        }
        let border = match session.map(|s| s.phase) {
            Some(p) => Stroke::new(2.0, phase_color(p)),
            None if hovered => Stroke::new(2.0, p().accent),
            None => Stroke::new(1.0, Color32::from_white_alpha(14)),
        };
        painter.rect_stroke(
            cover,
            CornerRadius::same(p().radius),
            border,
            StrokeKind::Inside,
        );

        // Grandes jaquettes : petite icône officielle dans le coin, comme un badge.
        if !compact
            && session.is_none()
            && let Some(icon) = game
                .icon
                .as_ref()
                .and_then(|i| self.textures.borrow_mut().get(i).cloned())
        {
            let size = (w * 0.2).clamp(24.0, 40.0);
            let badge_rect = Rect::from_min_size(
                cover.left_bottom() + vec2(8.0, -size - 8.0),
                vec2(size, size),
            );
            painter.rect_filled(
                badge_rect.expand(3.0).translate(vec2(0.0, 1.5)),
                CornerRadius::same(8),
                Color32::from_black_alpha(90),
            );
            painter.rect_filled(badge_rect.expand(2.0), CornerRadius::same(7), p().panel);
            paint_texture_fit(ui, badge_rect, &icon, 5);
        }

        // Nom (+ source en grand format).
        let name_font = if compact {
            FontId::proportional(12.5)
        } else {
            fonts::semibold(13.5)
        };
        let mut job = LayoutJob::simple_singleline(game.name.clone(), name_font, p().text);
        job.wrap = TextWrapping::truncate_at_width(w);
        let galley = painter.layout_job(job);
        painter.galley(
            Pos2::new(rect.left(), rect.top() + h + 7.0),
            galley,
            p().text,
        );
        if !compact {
            painter.circle_filled(
                Pos2::new(rect.left() + 4.0, rect.top() + h + 32.0),
                3.5,
                game.source.color(),
            );
            painter.text(
                Pos2::new(rect.left() + 12.0, rect.top() + h + 32.0),
                Align2::LEFT_CENTER,
                game.source.label(),
                FontId::proportional(12.0),
                p().muted,
            );
        }

        if resp.clicked() {
            actions.push(Action::Launch(game.id.clone()));
        }
        let resp = resp
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(game_tooltip(game));
        resp.context_menu(|ui| game_menu(ui, game, session.is_some(), actions));
    }

    // ------------------------------------------------------------ sélecteur de jaquette

    // ------------------------------------------------------------ jaquette et icône

    /// Fenêtre « Jaquette et icône » : aperçu, taille, et les boutons de Playnite
    /// (fichier, lien, retirer, recherche web) + automatique.
    fn media_window(&mut self, ctx: &egui::Context) {
        // Fichiers choisis dans le sélecteur du système.
        while let Ok((id, kind, path)) = self.file_rx.try_recv() {
            let _ = self.cover_tx.send(CoverJob::Apply {
                game_id: id,
                kind,
                source: path.to_string_lossy().to_string(),
            });
        }
        let Some(mut ed) = self.media.take() else {
            return;
        };
        let Some(game) = self.game(&ed.game_id).cloned() else {
            return;
        };
        let mut open = true;
        let mut todo: Vec<(MediaKind, MediaAction)> = Vec::new();

        egui::Window::new(format!("Jaquette et icône — {}", game.name))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(620.0)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.columns(2, |cols| {
                    for (ui, kind) in cols.iter_mut().zip([MediaKind::Icon, MediaKind::Cover]) {
                        let path = match kind {
                            MediaKind::Cover => game.cover.clone(),
                            MediaKind::Icon => game.icon.clone(),
                        };
                        ui.label(fonts_label(kind.label()));
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            let buttons = [
                                (icons::PLUS, "Choisir un fichier (image, ou programme pour son icône)", MediaAction::File),
                                (icons::LINK, "Depuis un lien", MediaAction::Link),
                                (icons::TRASH, "Retirer", MediaAction::Remove),
                                (icons::GLOBE, "Rechercher sur Internet", MediaAction::Web),
                                (icons::WAND, "Automatique (source officielle)", MediaAction::Auto),
                            ];
                            for (icon, tip, action) in buttons {
                                if kind == MediaKind::Cover && icon == icons::PLUS {
                                    // Pas d'exécutable pour une jaquette : le texte d'aide change.
                                    if icon_button(ui, icon, false, "Choisir un fichier image").clicked() {
                                        todo.push((kind, action));
                                    }
                                    continue;
                                }
                                if icon_button(ui, icon, false, tip).clicked() {
                                    todo.push((kind, action));
                                }
                            }
                        });
                        let texture = path
                            .as_ref()
                            .and_then(|p| self.textures.borrow_mut().get(p).cloned());
                        let size_text = texture
                            .as_ref()
                            .map(|t| format!("{}×{} px", t.resolution()[0], t.resolution()[1]))
                            .unwrap_or_else(|| "Aucune".into());
                        ui.label(RichText::new(size_text).size(12.0).color(p().muted));
                        if ed.link_for == Some(kind) {
                            ui.horizontal(|ui| {
                                let r = ui.add(
                                    egui::TextEdit::singleline(&mut ed.link_text)
                                        .hint_text("https://… ou chemin du fichier")
                                        .desired_width(200.0),
                                );
                                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                if ui.button("OK").clicked() || enter {
                                    todo.push((kind, MediaAction::LinkOk));
                                }
                            });
                        }
                        ui.add_space(6.0);
                        let area = match kind {
                            MediaKind::Icon => vec2(128.0, 128.0),
                            MediaKind::Cover => vec2(200.0, 300.0),
                        };
                        let (rect, _) = ui.allocate_exact_size(area, Sense::hover());
                        match &texture {
                            Some(t) => paint_texture_fit(ui, rect, t, 6),
                            None => {
                                ui.painter().rect_filled(rect, CornerRadius::same(6), p().card);
                                paint_icon(
                                    ui.painter(),
                                    rect.center(),
                                    icons::IMAGE,
                                    28.0,
                                    p().muted,
                                );
                            }
                        }
                    }
                });
                ui.add_space(6.0);
                hint(
                    ui,
                    "« Automatique » reprend l'image officielle : icône du jeu (son exécutable ou le \
                     fichier du launcher), jaquette du launcher ou de Steam.",
                );
            });

        for (kind, action) in todo {
            let id = game.id.clone();
            match action {
                MediaAction::File => {
                    let tx = self.file_tx.clone();
                    let ctx = ctx.clone();
                    let title = format!("{} de {}", kind.label(), game.name);
                    // Le sélecteur du système est bloquant : on l'ouvre dans un thread.
                    std::thread::spawn(move || {
                        let mut dialog = rfd::FileDialog::new()
                            .set_title(title)
                            .add_filter("Images", &["png", "jpg", "jpeg", "webp", "bmp", "ico"]);
                        if kind == MediaKind::Icon {
                            dialog = dialog.add_filter("Programme (son icône)", &["exe"]);
                        }
                        if let Some(path) = dialog.pick_file() {
                            let _ = tx.send((id, kind, path));
                            ctx.request_repaint();
                        }
                    });
                }
                MediaAction::Link => {
                    ed.link_for = (ed.link_for != Some(kind)).then_some(kind);
                    ed.link_text.clear();
                }
                MediaAction::LinkOk => {
                    let source = ed.link_text.trim().trim_matches('"').to_string();
                    if !source.is_empty() {
                        let _ = self.cover_tx.send(CoverJob::Apply {
                            game_id: id,
                            kind,
                            source,
                        });
                    }
                    ed.link_for = None;
                }
                // Marquée « choisie » pour que l'automatique ne la remette pas.
                MediaAction::Remove => self.set_media(&id, kind, None, true),
                MediaAction::Web => self.open_search(&id, kind),
                MediaAction::Auto => {
                    if let Some(g) = self.game_mut(&id) {
                        match kind {
                            MediaKind::Cover => g.cover_custom = false,
                            MediaKind::Icon => g.icon_custom = false,
                        }
                    }
                    self.auto_media(&id, kind);
                }
            }
        }
        if open {
            self.media = Some(ed);
        }
    }

    /// Google dans le navigateur : regarde (deux fois par seconde) si une image a été copiée.
    fn poll_clipboard(&mut self, ctx: &egui::Context, s: &mut ImageSearch) {
        let now = ctx.input(|i| i.time);
        ctx.request_repaint_after(std::time::Duration::from_millis(500));
        if now < self.clip_next {
            return;
        }
        self.clip_next = now + 0.5;
        let watcher = self.clip.get_or_insert_with(crate::clipboard::Watcher::new);
        if !watcher.available() {
            s.message = Some(
                "Presse-papiers inaccessible : colle l'adresse de l'image dans le champ.".into(),
            );
            return;
        }
        self.clip_count += 1;
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis());
        let file = config::covers_dir().join(format!("copie-{stamp}-{}.png", self.clip_count));
        match watcher.poll(&file) {
            Some(crate::clipboard::Copied::Url(url)) => add_copied_url(s, url),
            Some(crate::clipboard::Copied::File(path)) => {
                let path_str = path.to_string_lossy().into_owned();
                push_copied(s, path_str, covers::file_uri(&path));
                if let Some(c) = s.copied.first_mut() {
                    c.size = image::image_dimensions(&path).ok();
                }
            }
            None => {}
        }
    }

    /// Recherche d'images, comme « Google Images » dans Playnite : grille aux vraies
    /// proportions, taille sous chaque image, moteur, recherche, résolution, transparent.
    fn search_window(&mut self, ctx: &egui::Context) {
        let Some(mut s) = self.img_search.take() else {
            return;
        };
        let mut open = true;
        let mut apply: Option<String> = None;
        let mut search = false;
        let mut engine_chosen = false;
        let mut open_browser = false;
        let mut more = false;
        let mut cancel = false;
        let kind = s.kind;
        let cell = match kind {
            MediaKind::Cover => vec2(196.0, 244.0),
            MediaKind::Icon => vec2(124.0, 154.0),
        };

        egui::Window::new(format!(
            "Recherche d'images — {} ({})",
            s.game_name,
            kind.label().to_lowercase()
        ))
        .open(&mut open)
        .collapsible(false)
        .resizable(true)
        .default_size([900.0, 660.0])
        .min_size([620.0, 420.0])
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .show(ctx, |ui| {
            let list_h = (ui.available_height() - 96.0).max(200.0);
            egui::ScrollArea::vertical()
                .max_height(list_h)
                .min_scrolled_height(list_h)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(10.0, 10.0);
                    if s.official_loading || !s.official.is_empty() {
                        ui.label(fonts_label("Images officielles"));
                        if s.official_loading {
                            ui.add(egui::Spinner::new().size(16.0));
                        }
                        ui.horizontal_wrapped(|ui| {
                            for c in &s.official {
                                // Une image officielle introuvable (ancienne adresse Steam…) est masquée.
                                let failed = ui
                                    .ctx()
                                    .try_load_texture(
                                        &c.thumb,
                                        egui::TextureOptions::LINEAR,
                                        egui::load::SizeHint::default(),
                                    )
                                    .is_err();
                                if failed {
                                    continue;
                                }
                                let r =
                                    image_cell(ui, c, cell, s.selected.as_ref() == Some(&c.url));
                                if r.double_clicked() {
                                    apply = Some(c.url.clone());
                                } else if r.clicked() {
                                    s.selected = Some(c.url.clone());
                                }
                            }
                        });
                        ui.add_space(6.0);
                    }
                    if s.engine.in_browser() {
                        google_panel(ui, &mut s, cell, &mut apply, &mut open_browser);
                    } else {
                        ui.label(fonts_label(&format!("Internet — {}", s.engine.label())));
                        if let Some(m) = &s.message {
                            ui.label(RichText::new(m).size(12.5).color(p().orange));
                        }
                        ui.horizontal_wrapped(|ui| {
                            for c in &s.results {
                                let r =
                                    image_cell(ui, c, cell, s.selected.as_ref() == Some(&c.url));
                                if r.double_clicked() {
                                    apply = Some(c.url.clone());
                                } else if r.clicked() {
                                    s.selected = Some(c.url.clone());
                                }
                            }
                        });
                        if s.loading {
                            ui.add(egui::Spinner::new().size(22.0));
                        } else if !s.results.is_empty() {
                            ui.vertical_centered(|ui| {
                                if ui.button("Charger plus").clicked() {
                                    more = true;
                                }
                            });
                        }
                    }
                });
            ui.separator();
            ui.horizontal(|ui| {
                if ui.button(format!("{}  Chercher", icons::SEARCH)).clicked() {
                    search = true;
                }
                egui::ComboBox::from_id_salt("moteur")
                    .selected_text(s.engine.label())
                    .width(110.0)
                    .show_ui(ui, |ui| {
                        for e in Engine::ALL {
                            if ui.selectable_value(&mut s.engine, e, e.label()).clicked() {
                                search = true;
                                engine_chosen = true;
                            }
                        }
                    });
                let r = ui.add(
                    egui::TextEdit::singleline(&mut s.text)
                        .desired_width(300.0)
                        .margin(vec2(8.0, 5.0)),
                );
                if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    search = true;
                }
                if ui
                    .button(format!("{}  Ouvrir dans le navigateur", icons::GLOBE))
                    .on_hover_text(
                        "Ouvre la même recherche dans ton navigateur. Clic droit sur une image → \
                         « Copier l'adresse de l'image », puis bouton lien dans Jaquette et icône.",
                    )
                    .clicked()
                {
                    let _ = open::that(s.engine.browser_url(s.text.trim()));
                }
            });
            ui.horizontal(|ui| {
                ui.label("Résolution :");
                ui.add(egui::TextEdit::singleline(&mut s.width).desired_width(46.0));
                ui.label("×");
                ui.add(egui::TextEdit::singleline(&mut s.height).desired_width(46.0));
                let presets: &[(&str, &str, &str)] = match kind {
                    MediaKind::Cover => &[
                        ("600 × 900 (Steam)", "600", "900"),
                        ("460 × 215 (bannière)", "460", "215"),
                        ("1024 × 1024 (carré)", "1024", "1024"),
                        ("Toutes", "", ""),
                    ],
                    MediaKind::Icon => &[
                        ("256 × 256", "256", "256"),
                        ("128 × 128", "128", "128"),
                        ("64 × 64", "64", "64"),
                        ("Toutes", "", ""),
                    ],
                };
                ui.menu_button("Préréglages", |ui| {
                    for (label, w, h) in presets {
                        if ui.button(*label).clicked() {
                            s.width = w.to_string();
                            s.height = h.to_string();
                            search = true;
                            ui.close();
                        }
                    }
                });
                if ui.checkbox(&mut s.transparent, "Transparent").changed() {
                    search = true;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Annuler").clicked() {
                        cancel = true;
                    }
                    let can = s.selected.is_some();
                    if ui
                        .add_enabled(
                            can,
                            egui::Button::new(format!("{}  Sélectionner", icons::CHECK)),
                        )
                        .clicked()
                    {
                        apply = s.selected.clone();
                    }
                });
            });
        });

        if s.engine.in_browser() {
            if search || engine_chosen {
                // Google : pas de recherche par PlayNow, on surveille le presse-papiers.
                s.message = None;
                s.loading = false;
                if engine_chosen || self.clip.is_none() {
                    self.clip = Some(crate::clipboard::Watcher::new());
                }
            }
            if search {
                open_browser = true;
            }
            more = false;
        }
        if open_browser {
            let _ = open::that(s.engine.browser_url(s.text.trim()));
        }
        if engine_chosen && self.settings.image_engine != Some(s.engine) {
            self.settings.image_engine = Some(s.engine);
            config::save_settings(&self.settings);
        }
        if s.engine.in_browser() {
            self.poll_clipboard(ctx, &mut s);
        } else if search || more {
            // L'utilisateur a relancé lui-même : plus de changement de moteur automatique.
            s.auto_fallback = false;
            let page = if more {
                s.query.as_ref().map_or(0, |q| q.page + 1)
            } else {
                s.results.clear();
                s.tried.clear();
                s.selected = None;
                0
            };
            let q = s.web_query(page);
            s.query = Some(q.clone());
            s.loading = true;
            s.message = None;
            let _ = self.cover_tx.send(CoverJob::Web {
                game_id: s.game_id.clone(),
                kind,
                query: q,
            });
        }
        if let Some(source) = apply {
            s.message = Some("Téléchargement de l'image…".into());
            let _ = self.cover_tx.send(CoverJob::Apply {
                game_id: s.game_id.clone(),
                kind,
                source,
            });
        }
        if open && !cancel {
            self.img_search = Some(s);
        }
    }

    // ------------------------------------------------------------ paramètres

    fn settings_view(&mut self, ui: &mut egui::Ui, page: SettingsPage) {
        page_title(ui, page.label());
        let tray_ok = self.tray.is_some();
        let s = &mut self.settings;
        match page {
            SettingsPage::General => {
                group(ui, "Démarrage", |ui| {
                    let label = if cfg!(windows) {
                        "Démarrer PlayNow avec Windows"
                    } else {
                        "Démarrer PlayNow à l'ouverture de la session"
                    };
                    ui.checkbox(&mut s.autostart, label);
                    ui.add_enabled(
                        s.autostart && s.tray_enabled,
                        egui::Checkbox::new(
                            &mut s.start_minimized,
                            "Démarrer caché dans la zone de notification",
                        ),
                    );
                });
                group(ui, "Zone de notification", |ui| {
                    ui.checkbox(
                        &mut s.tray_enabled,
                        "Afficher l'icône de PlayNow dans la zone de notification",
                    );
                    ui.add_enabled_ui(s.tray_enabled, |ui| {
                        ui.horizontal(|ui| {
                            ui.label("Bouton fermer (×) de la fenêtre :");
                            let label = |tray: bool| {
                                if tray {
                                    "Réduire dans la zone de notification"
                                } else {
                                    "Quitter PlayNow complètement"
                                }
                            };
                            egui::ComboBox::from_id_salt("close_action")
                                .selected_text(label(s.close_to_tray && s.tray_enabled))
                                .width(260.0)
                                .show_ui(ui, |ui| {
                                    for v in [true, false] {
                                        ui.selectable_value(&mut s.close_to_tray, v, label(v));
                                    }
                                });
                        });
                    });
                    hint(
                        ui,
                        "Le menu de l'icône permet de rouvrir PlayNow, de relancer un jeu récent ou de quitter.",
                    );
                    if s.tray_enabled && !tray_ok {
                        ui.label(
                            RichText::new(
                                "L'icône n'a pas pu être créée sur ce bureau (sous GNOME, il faut l'extension « AppIndicator »).",
                            )
                            .color(p().orange)
                            .size(12.0),
                        );
                    }
                });
            }
            SettingsPage::Games => {
                group(ui, "Quand un jeu démarre", |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Fenêtre de PlayNow :");
                        egui::ComboBox::from_id_salt("on_start")
                            .selected_text(s.on_game_start.label())
                            .width(260.0)
                            .show_ui(ui, |ui| {
                                for a in GameStartAction::ALL {
                                    let enabled = a != GameStartAction::ZoneNotification || tray_ok;
                                    ui.add_enabled_ui(enabled, |ui| {
                                        ui.selectable_value(&mut s.on_game_start, a, a.label());
                                    });
                                }
                            });
                    });
                    ui.checkbox(
                        &mut s.restore_on_game_end,
                        "Réafficher PlayNow quand la partie est terminée",
                    );
                });
                group(ui, "Comment ça marche", |ui| {
                    hint(
                        ui,
                        "1. PlayNow démarre le jeu via son launcher.\n\
                         2. Il attend que le jeu apparaisse (jusqu'à 5 minutes, le temps d'une mise à jour).\n\
                         3. Il mesure le temps de jeu tant que le jeu tourne.\n\
                         4. Quand le jeu se ferme, il ferme le launcher après le délai choisi \
                         dans les Intégrations (annulable depuis le bandeau).",
                    );
                });
            }
            SettingsPage::Appearance => {
                group(ui, "Mode", |ui| {
                    ui.horizontal(|ui| {
                        for m in ThemeMode::ALL {
                            let icon = match m {
                                ThemeMode::Systeme => icons::MONITOR,
                                ThemeMode::Clair => icons::SUN,
                                ThemeMode::Sombre => icons::MOON,
                            };
                            ui.selectable_value(
                                &mut s.theme_mode,
                                m,
                                format!("{icon}  {}", m.label()),
                            );
                        }
                    });
                    hint(
                        ui,
                        "« Système » suit le réglage clair / sombre de Windows ou de ton bureau Linux.",
                    );
                });
                group(ui, "Couleur", |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 14.0;
                        let custom = s.custom_color32();
                        for c in ThemeColor::ALL {
                            if color_swatch(ui, c, s.theme_color == c, custom).clicked() {
                                s.theme_color = c;
                            }
                        }
                    });
                    hint(
                        ui,
                        "La couleur change toute l'ambiance : fonds, panneaux, cartes et accents.",
                    );
                    if s.theme_color == ThemeColor::Personnalise {
                        ui.add_space(6.0);
                        ui.separator();
                        ui.label(fonts_label("Couleur personnalisée"));
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            // Quelques teintes prêtes à l'emploi…
                            for [r, g, b] in [
                                [138, 99, 255],
                                [88, 166, 255],
                                [0, 188, 212],
                                [62, 207, 142],
                                [255, 193, 7],
                                [255, 128, 64],
                                [244, 67, 54],
                                [255, 105, 180],
                                [102, 192, 244],
                                [160, 160, 170],
                            ] {
                                let c = Color32::from_rgb(r, g, b);
                                let (rect, resp) =
                                    ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
                                ui.painter().circle_filled(rect.center(), 11.0, c);
                                if s.custom_color == [r, g, b] {
                                    ui.painter().circle_stroke(
                                        rect.center(),
                                        12.5,
                                        Stroke::new(2.0, p().text),
                                    );
                                }
                                if resp
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .clicked()
                                {
                                    s.custom_color = [r, g, b];
                                }
                            }
                            ui.add_space(8.0);
                            // … ou n'importe quelle couleur avec le sélecteur.
                            ui.label(RichText::new("Autre :").color(p().muted));
                            ui.color_edit_button_srgb(&mut s.custom_color);
                        });
                        hint(
                            ui,
                            "Fonds, panneaux et boutons sont légèrement teintés de cette couleur ; \
                             elle est éclaircie ou assombrie si besoin pour rester lisible.",
                        );
                    }
                });
                group(ui, "Bibliothèque", |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Taille des jaquettes :");
                        ui.add(
                            egui::Slider::new(&mut s.card_width, 110.0..=260.0).show_value(false),
                        );
                    });
                    ui.horizontal(|ui| {
                        ui.label("Format des jaquettes :");
                        egui::ComboBox::from_id_salt("format")
                            .selected_text(s.cover_format.label())
                            .show_ui(ui, |ui| {
                                for f in CoverFormat::ALL {
                                    ui.selectable_value(&mut s.cover_format, f, f.label());
                                }
                            });
                    });
                    hint(
                        ui,
                        "Changer de format remplace les jaquettes automatiques (pas celles que tu as choisies).",
                    );
                });
            }
            SettingsPage::Covers => {
                let mut missing = false;
                let mut refetch = false;
                group(ui, "Recherche automatique", |ui| {
                    ui.checkbox(
                        &mut s.auto_covers,
                        "Chercher une jaquette pour chaque nouveau jeu",
                    );
                    ui.checkbox(
                        &mut s.web_search,
                        "Autoriser la recherche d'images sur Internet",
                    );
                    hint(
                        ui,
                        "Comme Playnite, sans clé ni compte. Ordre : jaquette du client Steam (sur ton disque), \
                         image officielle de la boutique Steam (aussi pour les jeux Epic, GOG… présents sur Steam), \
                         puis recherche d'images « nom du jeu cover » (Bing, puis DuckDuckGo et Qwant en secours). \
                         Les images qui ont déjà la bonne forme passent en premier ; sinon l'image est recadrée.",
                    );
                });
                group(ui, "Actions", |ui| {
                    ui.horizontal(|ui| {
                        if ui.button("Chercher les jaquettes manquantes").clicked() {
                            missing = true;
                        }
                        if ui
                            .button("Re-télécharger les jaquettes automatiques")
                            .clicked()
                        {
                            refetch = true;
                        }
                    });
                    hint(
                        ui,
                        "Les jaquettes que tu as choisies toi-même ne sont jamais remplacées.",
                    );
                });
                if missing {
                    self.auto_tried.clear();
                    self.queue_auto_covers();
                    self.notify(NoticeKind::Info, "Recherche des jaquettes manquantes…");
                }
                if refetch {
                    self.refetch_auto_covers();
                    self.notify(NoticeKind::Info, "Re-téléchargement des jaquettes…");
                }
            }
            SettingsPage::About => {
                group(ui, "PlayNow", |ui| {
                    ui.label(format!("Version {}", env!("CARGO_PKG_VERSION")));
                    ui.hyperlink_to(
                        "Code source sur GitHub",
                        "https://github.com/NayxYann/PlayNow",
                    );
                });
                group(ui, "Données", |ui| {
                    ui.label(
                        RichText::new(config::data_dir().display().to_string())
                            .monospace()
                            .color(p().muted),
                    );
                    ui.horizontal(|ui| {
                        if ui.button("📁 Ouvrir le dossier").clicked() {
                            let _ = open::that_detached(config::data_dir());
                        }
                        if ui
                            .button("📄 Ouvrir le journal")
                            .on_hover_text(
                                "Détail des lancements (jeu repéré, launcher fermé…) et des jaquettes introuvables.",
                            )
                            .clicked()
                        {
                            if !config::log_path().exists() {
                                config::log("journal créé");
                            }
                            let _ = open::that_detached(config::log_path());
                        }
                    });
                });
            }
        }
    }

    fn integrations_view(&mut self, ui: &mut egui::Ui, source: Source) {
        {
            {
                let count = self.games.iter().filter(|g| g.source == source).count();
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(6.0, 26.0), Sense::hover());
                    ui.painter()
                        .rect_filled(r, CornerRadius::same(3), source.color());
                    ui.label(
                        RichText::new(source.label())
                            .size(24.0)
                            .strong()
                            .color(p().text),
                    );
                });
                ui.label(RichText::new(source.description()).color(p().muted));
                ui.add_space(12.0);

                let integ = self.settings.integration_mut(source);
                group(ui, "Bibliothèque", |ui| {
                    ui.checkbox(
                        &mut integ.enabled,
                        format!("Importer les jeux de {}", source.label()),
                    );
                    let status = if !integ.enabled {
                        "Intégration désactivée.".to_string()
                    } else if count == 0 {
                        "Aucun jeu trouvé pour l'instant.".to_string()
                    } else {
                        format!("{count} jeu(x) importé(s).")
                    };
                    hint(ui, &status);
                });
                if source == Source::Riot {
                    self.porofessor_group(ui);
                }
                let integ = self.settings.integration_mut(source);
                if source == Source::MultiMc {
                    let mut rescan = false;
                    let user_dir = integ.launcher_dir.trim().trim_matches('"').to_string();
                    group(ui, "Emplacement du launcher", |ui| {
                        ui.label("Dossier de MultiMC ou de Prism Launcher :");
                        let r = ui.add(
                            egui::TextEdit::singleline(&mut integ.launcher_dir)
                                .hint_text(
                                    "ex. C:\\Jeux\\MultiMC (laisser vide : détection automatique)",
                                )
                                .desired_width(f32::INFINITY),
                        );
                        rescan |= r.lost_focus();
                        // Glisser-déposer d'un dossier dans la fenêtre.
                        if let Some(dir) = ui
                            .ctx()
                            .input(|i| i.raw.dropped_files.first().map(|f| f.path().to_path_buf()))
                            && dir.is_dir()
                        {
                            integ.launcher_dir = dir.to_string_lossy().to_string();
                            rescan = true;
                        }
                        hint(
                            ui,
                            "Comme dans Playnite : indique le dossier où se trouve MultiMC.exe / \
                             prismlauncher.exe (ou leur dossier de données). Tu peux aussi y glisser le dossier. \
                             Prism installé normalement est trouvé tout seul.",
                        );
                        let found = crate::scan::multimc::detect(
                            (!user_dir.is_empty()).then(|| std::path::Path::new(&user_dir)),
                        );
                        ui.add_space(4.0);
                        if found.is_empty() {
                            ui.label(
                                RichText::new(format!(
                                    "{}  Aucun launcher Minecraft trouvé.",
                                    icons::INFO
                                ))
                                .color(p().orange)
                                .size(12.5),
                            );
                        }
                        for f in &found {
                            ui.label(
                                RichText::new(format!(
                                    "{}  {} : {}",
                                    icons::CHECK,
                                    f.kind.label(),
                                    f.data_dir.display()
                                ))
                                .color(p().green)
                                .size(12.5),
                            );
                        }
                    });
                    if rescan {
                        self.start_scan();
                        return;
                    }
                }
                let integ = self.settings.integration_mut(source);
                let name = source.label();
                group(ui, "Après la partie", |ui| {
                    ui.add_enabled_ui(integ.enabled, |ui| {
                        ui.checkbox(
                            &mut integ.close_launcher,
                            format!("Fermer {name} automatiquement"),
                        );
                        ui.add_enabled_ui(integ.close_launcher, |ui| {
                            ui.horizontal(|ui| {
                                ui.label("Délai avant la fermeture :");
                                ui.add(
                                    egui::DragValue::new(&mut integ.close_delay_secs)
                                        .range(0..=600)
                                        .suffix(" s")
                                        .speed(0.5),
                                );
                            });
                            hint(
                                ui,
                                "Laisse le temps au launcher de synchroniser les sauvegardes dans le cloud. \
                                 Un bandeau permet d'annuler pendant le compte à rebours.",
                            );
                            ui.checkbox(
                                &mut integ.only_if_started_by_us,
                                format!("Seulement si {name} n'était pas déjà ouvert avant le lancement"),
                            );
                        });
                    });
                });
            }
        }
    }

    /// Réglages de Porofessor (page Riot Games).
    fn porofessor_group(&mut self, ui: &mut egui::Ui) {
        // Jeux Riot détectés (un par produit), League of Legends proposé par défaut.
        let mut products: Vec<(String, String)> = Vec::new();
        for g in self.games.iter().filter(|g| g.source == Source::Riot) {
            let p = riot_product(&g.id);
            if !products.iter().any(|(id, _)| *id == p) {
                let name = g.name.split(" (").next().unwrap_or(&g.name).to_string();
                products.push((p, name));
            }
        }
        // Les jeux compatibles avec Porofessor sont toujours proposés, même pas encore détectés.
        for (id, name) in [
            ("tft", "Teamfight Tactics"),
            ("league_of_legends", "League of Legends"),
        ] {
            if !products.iter().any(|(p, _)| p == id) {
                products.insert(0, (id.into(), name.into()));
            }
        }
        let poro = &mut self.settings.porofessor;
        group(ui, "Porofessor", |ui| {
            ui.horizontal(|ui| {
                toggle(ui, &mut poro.enabled);
                ui.label("Lancer Porofessor avec les jeux Riot");
            });
            hint(
                ui,
                "Porofessor démarre en même temps que le jeu (sauf s'il est déjà ouvert). \
                 Il est compatible avec League of Legends et Teamfight Tactics.",
            );
            ui.add_enabled_ui(poro.enabled, |ui| {
                ui.add_space(6.0);
                ui.label(fonts_label("Avec quels jeux ?"));
                for (id, name) in &products {
                    let mut on = poro.products.contains(id);
                    if ui.checkbox(&mut on, name).changed() {
                        if on {
                            poro.products.push(id.clone());
                        } else {
                            poro.products.retain(|p| p != id);
                        }
                    }
                }

                ui.add_space(6.0);
                ui.label(fonts_label("Emplacement"));
                ui.add(
                    egui::TextEdit::singleline(&mut poro.path)
                        .hint_text("laisser vide : détection automatique (autonome ou Overwolf)")
                        .desired_width(f32::INFINITY),
                );
                if let Some(path) = ui
                    .ctx()
                    .input(|i| i.raw.dropped_files.first().map(|f| f.path().to_path_buf()))
                    .filter(|p| p.exists())
                {
                    poro.path = path.to_string_lossy().to_string();
                }
                hint(
                    ui,
                    "Exécutable de Porofessor, son dossier, ou un raccourci (.lnk). \
                     Tu peux aussi glisser le fichier dans la fenêtre.",
                );
                let found = crate::porofessor::detect(&poro.path);
                match &found {
                    Some(f) => ui.label(
                        RichText::new(format!(
                            "{}  Trouvé ({}) : {}",
                            icons::CHECK,
                            f.kind.label(),
                            f.path.display()
                        ))
                        .size(12.5)
                        .color(p().green),
                    ),
                    None => ui.label(
                        RichText::new(format!(
                            "{}  Porofessor introuvable : indique son emplacement.",
                            icons::INFO
                        ))
                        .size(12.5)
                        .color(p().orange),
                    ),
                };

                ui.add_space(6.0);
                let can_close = found.as_ref().is_none_or(|f| f.kind.can_close());
                ui.add_enabled(
                    can_close,
                    egui::Checkbox::new(
                        &mut poro.close_on_exit,
                        "Fermer Porofessor à la fin de la partie",
                    ),
                );
                if !can_close {
                    hint(
                        ui,
                        "Impossible avec la version Overwolf ou un raccourci : fermer Overwolf \
                         fermerait aussi ses autres applications. Porofessor reste ouvert.",
                    );
                }
            });
        });
    }

    /// Toutes les intégrations sur une page, avec un interrupteur chacune.
    fn integrations_overview(&mut self, ui: &mut egui::Ui) {
        page_title(ui, "Intégrations");
        ui.label(
            RichText::new(
                "Toutes les intégrations sont incluses et activées par défaut. \
                 Désactive celles dont tu ne te sers pas : leurs jeux disparaissent de la bibliothèque.",
            )
            .color(p().muted),
        );
        ui.add_space(12.0);
        let mut open = None;
        for source in Source::ALL.into_iter().filter(|s| s.available()) {
            let count = self.games.iter().filter(|g| g.source == source).count();
            let integ = self.settings.integration_mut(source);
            egui::Frame::new()
                .fill(p().section)
                .corner_radius(CornerRadius::same(p().radius.saturating_add(2)))
                .inner_margin(egui::Margin::symmetric(16, 12))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width().min(720.0));
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(10.0, 36.0), Sense::hover());
                        ui.painter().circle_filled(r.center(), 5.0, source.color());
                        ui.vertical(|ui| {
                            ui.label(fonts_label(source.label()));
                            let status = if !integ.enabled {
                                "Désactivée".to_string()
                            } else if count == 0 {
                                "Aucun jeu trouvé".to_string()
                            } else {
                                format!("{count} jeu(x)")
                            };
                            ui.label(RichText::new(status).size(12.0).color(p().muted));
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            toggle(ui, &mut integ.enabled);
                            if icon_button(ui, icons::SLIDERS, false, "Réglages de l'intégration")
                                .clicked()
                            {
                                open = Some(source);
                            }
                        });
                    });
                });
            ui.add_space(8.0);
        }
        if let Some(s) = open {
            self.view = View::Integrations(Some(s));
        }
    }

    // ------------------------------------------------------------ programmes associés

    fn companions_window(&mut self, ctx: &egui::Context) {
        let Some(id) = self.companions_for.clone() else {
            return;
        };
        let Some(idx) = self.games.iter().position(|g| g.id == id) else {
            self.companions_for = None;
            return;
        };
        let mut open = true;
        let mut changed = false;
        let mut add: Option<String> = None;
        let input = &mut self.companion_input;
        let game = &mut self.games[idx];

        egui::Window::new(format!("Programmes associés — {}", game.name))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(560.0)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(
                        "Ces programmes démarrent en même temps que le jeu (par exemple Porofessor \
                         avec League of Legends). PlayNow ne les relance pas s'ils sont déjà ouverts.",
                    )
                    .color(p().muted),
                );
                ui.add_space(8.0);
                let mut remove = None;
                for (i, c) in game.companions.iter_mut().enumerate() {
                    egui::Frame::new()
                        .fill(p().card.gamma_multiply(0.6))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(egui::Margin::symmetric(10, 6))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(icons::WINDOW).color(p().accent));
                                let name = c
                                    .path
                                    .file_name()
                                    .map(|n| n.to_string_lossy().to_string())
                                    .unwrap_or_default();
                                ui.label(fonts_label(&name))
                                    .on_hover_text(c.path.display().to_string());
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if icon_button(ui, icons::TRASH, false, "Retirer").clicked() {
                                            remove = Some(i);
                                        }
                                        changed |= ui
                                            .checkbox(&mut c.close_on_exit, "Fermer à la fin")
                                            .changed();
                                    },
                                );
                            });
                            if !c.path.is_file() {
                                ui.label(
                                    RichText::new("Fichier introuvable")
                                        .size(12.0)
                                        .color(p().red),
                                );
                            }
                        });
                    ui.add_space(4.0);
                }
                if let Some(i) = remove {
                    game.companions.remove(i);
                    changed = true;
                }
                if game.companions.is_empty() {
                    ui.label(RichText::new("Aucun programme pour l'instant.").color(p().muted));
                }
                ui.add_space(8.0);
                ui.separator();
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(input)
                            .hint_text("Chemin du programme (.exe) — ou glisse-le ici")
                            .desired_width(380.0),
                    );
                    if ui
                        .add_enabled(
                            !input.trim().is_empty(),
                            egui::Button::new(format!("{}  Ajouter", icons::CHECK)),
                        )
                        .clicked()
                    {
                        add = Some(input.trim().trim_matches('"').to_string());
                    }
                });
            });

        // Glisser-déposer d'un programme sur la fenêtre.
        if let Some(path) = ctx.input(|i| {
            i.raw
                .dropped_files
                .first()
                .map(|f| f.path().to_path_buf())
                .filter(|p| p.is_file())
        }) {
            add = Some(path.to_string_lossy().to_string());
        }
        if let Some(path) = add {
            let path = std::path::PathBuf::from(path);
            if path.is_file() {
                let game = &mut self.games[idx];
                if !game.companions.iter().any(|c| c.path == path) {
                    game.companions.push(crate::model::Companion {
                        path,
                        args: Vec::new(),
                        close_on_exit: true,
                    });
                    changed = true;
                }
                self.companion_input.clear();
            } else {
                self.notify(NoticeKind::Error, "Ce fichier n'existe pas.");
            }
        }
        if changed {
            config::save_library(&self.games);
        }
        if !open {
            self.companions_for = None;
        }
    }

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_centered(|ui| {
            if let Some(n) = &self.notice {
                let color = match n.kind {
                    NoticeKind::Info => p().muted,
                    NoticeKind::Success => p().green,
                    NoticeKind::Error => p().red,
                };
                let icon = match n.kind {
                    NoticeKind::Info => icons::INFO,
                    NoticeKind::Success => icons::CHECK,
                    NoticeKind::Error => icons::CLOSE,
                };
                ui.label(
                    RichText::new(format!("{icon}  {}", n.text))
                        .size(12.5)
                        .color(color),
                );
                if ui.small_button(icons::CLOSE).clicked() {
                    self.notice = None;
                }
            } else if self.scan_rx.is_some() {
                ui.label(
                    RichText::new("Recherche des jeux installés…")
                        .size(12.5)
                        .color(p().muted),
                );
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let covers_left = self.auto_pending.len();
                let mut text = format!("{} jeux", self.games.len());
                if covers_left > 0 {
                    text = format!("{covers_left} jaquette(s) en recherche · {text}");
                }
                ui.label(RichText::new(text).size(12.0).color(p().muted));
            });
        });
    }
}

impl eframe::App for PlayNowApp {
    /// Appelé aussi quand la fenêtre est cachée : les événements des parties
    /// et de la zone de notification sont traités même sans affichage.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.window_minimized = ctx.input(|i| i.viewport().minimized.unwrap_or(false));
        self.poll_background();

        // Thème : réappliqué si le réglage ou le mode clair/sombre du système change.
        let wanted = (
            self.settings.theme_color,
            theme::resolve_dark(ctx, self.settings.theme_mode),
            self.settings.custom_color32(),
        );
        if self.applied_theme != Some(wanted) {
            theme::apply(ctx, wanted.0, wanted.1, wanted.2);
            self.applied_theme = Some(wanted);
            // L'icône de la fenêtre et celle de la zone de notification suivent le thème.
            let (bg, fg) = icon_colors();
            let size = 64;
            ctx.send_viewport_cmd(ViewportCommand::Icon(Some(Arc::new(egui::IconData {
                rgba: crate::icon::rgba(size, bg, fg),
                width: size,
                height: size,
            }))));
            if let Some(t) = self.tray.as_mut() {
                t.set_colors((bg, fg));
            }
        }

        // Fermer la fenêtre = la cacher, si c'est réglé ainsi.
        if ctx.input(|i| i.viewport().close_requested())
            && !self.quitting
            && self.settings.close_to_tray
            && self.tray.is_some()
        {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.hide_window();
        }

        // Rafraîchit les chronomètres sans dépendre de la souris.
        if !self.sessions.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(500));
        } else if self.scan_rx.is_some() || !self.auto_pending.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();

        egui::Panel::top("top")
            .exact_size(56.0)
            .frame(
                egui::Frame::new()
                    .fill(p().panel)
                    .inner_margin(egui::Margin::symmetric(12, 8)),
            )
            .show(ui, |ui| self.top_bar(ui));

        egui::Panel::bottom("status")
            .exact_size(28.0)
            .frame(
                egui::Frame::new()
                    .fill(p().panel)
                    .inner_margin(egui::Margin::symmetric(14, 4)),
            )
            .show(ui, |ui| self.status_bar(ui));

        egui::Panel::left("side")
            .exact_size(210.0)
            .frame(
                egui::Frame::new()
                    .fill(p().panel)
                    .inner_margin(egui::Margin::symmetric(12, 4)),
            )
            .show(ui, |ui| self.sidebar(ui));

        let view = self.view;
        let actions = egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(p().bg)
                    .inner_margin(egui::Margin::symmetric(24, 12)),
            )
            .show(ui, |ui| match view {
                View::Library => self.library(ui),
                View::Settings(page) => {
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| self.settings_view(ui, page));
                    Vec::new()
                }
                View::Integrations(page) => {
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| match page {
                            Some(source) => self.integrations_view(ui, source),
                            None => self.integrations_overview(ui),
                        });
                    Vec::new()
                }
            })
            .inner;

        for a in actions {
            self.apply(a);
        }
        self.media_window(&ctx);
        self.search_window(&ctx);
        self.companions_window(&ctx);
        self.on_settings_changed();
    }
}

// ---------------------------------------------------------------- menu d'un jeu

/// Menu du clic droit (grille et liste).
fn game_menu(ui: &mut egui::Ui, game: &Game, running: bool, actions: &mut Vec<Action>) {
    ui.set_min_width(250.0);
    ui.label(fonts_label(&game.name));
    ui.label(
        RichText::new(game_tooltip(game))
            .size(12.0)
            .color(p().muted),
    );
    ui.separator();
    let mut item = |ui: &mut egui::Ui, icon: &str, text: &str, action: Action| {
        if ui.button(format!("{icon}   {text}")).clicked() {
            actions.push(action);
            ui.close();
        }
    };
    let id = game.id.clone();
    if running {
        item(
            ui,
            icons::STOP,
            "Arrêter le suivi",
            Action::StopTracking(id.clone()),
        );
    } else {
        item(ui, icons::PLAY, "Jouer", Action::Launch(id.clone()));
    }
    ui.separator();
    item(
        ui,
        icons::IMAGE,
        "Jaquette et icône…",
        Action::OpenMedia(id.clone()),
    );
    ui.separator();
    let label = if game.companions.is_empty() {
        "Programmes associés…".to_string()
    } else {
        format!("Programmes associés ({})…", game.companions.len())
    };
    item(
        ui,
        icons::LAYERS,
        &label,
        Action::OpenCompanions(id.clone()),
    );
    if game.install_dir.is_some() {
        item(
            ui,
            icons::FOLDER,
            "Ouvrir le dossier du jeu",
            Action::OpenFolder(id),
        );
    }
}

// ---------------------------------------------------------------- textes

/// Deux premières initiales d'un nom (« League of Legends » → « LL »).
fn initials(name: &str) -> String {
    name.split(|c: char| !c.is_alphanumeric())
        // « Baldur's » → on ignore le « s » isolé après l'apostrophe.
        .filter(|w| !(w.len() == 1 && w.chars().all(|c| c.is_lowercase())))
        .filter(|w| {
            !w.is_empty()
                && !["of", "the", "de", "la", "le", "les"].contains(&w.to_lowercase().as_str())
        })
        .filter_map(|w| w.chars().next())
        .take(2)
        .flat_map(char::to_uppercase)
        .collect()
}

/// Produit Riot d'un jeu : « riot:league_of_legends.live » → « league_of_legends ».
/// Teamfight Tactics est ramené à « tft », quel que soit le nom que lui donne le client Riot.
fn riot_product(id: &str) -> String {
    let p = id
        .trim_start_matches("riot:")
        .split('.')
        .next()
        .unwrap_or_default()
        .to_string();
    if p == "tft" || p.contains("teamfight") {
        "tft".into()
    } else {
        p
    }
}

/// Clé « type d'image + jeu » (recherches automatiques en cours ou déjà tentées).
fn media_key(id: &str, kind: MediaKind) -> String {
    format!("{kind:?}:{id}")
}

/// Couleurs de l'icône de l'application pour le thème actuel.
fn icon_colors() -> (Color32, Color32) {
    (p().accent, p().on_accent)
}

fn phase_color(phase: Phase) -> Color32 {
    match phase {
        Phase::Waiting => p().accent,
        Phase::Playing => p().green,
        Phase::Ended | Phase::Closing => p().orange,
    }
}

fn phase_text(s: &Session) -> (String, Color32) {
    let launcher = s.source.label();
    let text = match s.phase {
        Phase::Waiting => format!("Lancement via {launcher}… en attente du jeu"),
        Phase::Playing => "En cours".to_string(),
        Phase::Ended => "Partie terminée".to_string(),
        Phase::Closing => format!("Partie terminée · fermeture de {launcher} dans"),
    };
    (text, phase_color(s.phase))
}

/// 75 → « 1:15 », 3725 → « 1:02:05 »
fn clock(secs: u64) -> String {
    let (h, m, s) = (secs / 3600, (secs / 60) % 60, secs % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

fn human_duration(seconds: u64) -> String {
    let m = seconds / 60;
    if m < 1 {
        "moins d'une minute".into()
    } else if m < 60 {
        format!("{m} min")
    } else {
        format!("{} h {:02}", m / 60, m % 60)
    }
}

fn relative_day(ts: u64) -> String {
    let days = now_unix().saturating_sub(ts) / 86_400;
    match days {
        0 => "aujourd'hui".into(),
        1 => "hier".into(),
        d if d < 30 => format!("il y a {d} jours"),
        d if d < 365 => format!("il y a {} mois", d / 30),
        d => format!("il y a {} an(s)", d / 365),
    }
}

fn game_tooltip(g: &Game) -> String {
    let played = if g.playtime_secs > 0 {
        human_duration(g.playtime_secs)
    } else {
        "jamais mesuré".into()
    };
    let last = g
        .last_played
        .map(relative_day)
        .unwrap_or_else(|| "jamais".into());
    format!("Temps de jeu : {played} · Dernière partie : {last}")
}

// ---------------------------------------------------------------- dessin

/// Peint une texture entière dans `rect`, sans la déformer (bandes si besoin).
fn paint_texture_fit(ui: &egui::Ui, rect: Rect, texture: &TextureHandle, radius: u8) {
    let img = texture.resolution_vec2();
    if img.x <= 0.0 || img.y <= 0.0 {
        return;
    }
    let scale = (rect.width() / img.x).min(rect.height() / img.y);
    let fit = Rect::from_center_size(rect.center(), img * scale);
    ui.painter().add(
        RectShape::filled(fit, CornerRadius::same(radius), Color32::WHITE).with_texture(
            texture.id(),
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
        ),
    );
}

/// Case de la fenêtre de recherche : image aux vraies proportions, taille et source dessous.
/// Partie « Google Images » de la fenêtre de recherche : la recherche se fait dans le
/// navigateur, les images copiées apparaissent ici.
fn google_panel(
    ui: &mut egui::Ui,
    s: &mut ImageSearch,
    cell: Vec2,
    apply: &mut Option<String>,
    open_browser: &mut bool,
) {
    ui.label(fonts_label("Google Images — dans ton navigateur"));
    ui.label(
        RichText::new(
            "Google n'accepte les recherches que depuis un navigateur. Ouvre la recherche, \
             clique sur l'image voulue puis clic droit → « Copier l'image » (ou « Copier \
             l'adresse de l'image ») : elle apparaît ici aussitôt.",
        )
        .size(12.5)
        .color(p().muted),
    );
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        if ui
            .add(
                egui::Button::new(
                    RichText::new(format!("{}  Ouvrir Google Images", icons::GLOBE))
                        .color(p().on_accent),
                )
                .fill(p().accent)
                .min_size(vec2(0.0, 30.0)),
            )
            .clicked()
        {
            *open_browser = true;
        }
        let r = ui.add(
            egui::TextEdit::singleline(&mut s.paste)
                .hint_text("ou colle l'adresse d'une image (Ctrl+V)")
                .desired_width(320.0)
                .margin(vec2(8.0, 7.0)),
        );
        if r.changed()
            && let Some(url) = crate::clipboard::image_url(&s.paste)
        {
            add_copied_url(s, url);
            s.paste.clear();
        }
    });
    if s.copied.is_empty() {
        ui.add_space(10.0);
        ui.label(RichText::new("En attente d'une image copiée…").color(p().muted));
        return;
    }
    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        for c in &s.copied {
            let r = image_cell(ui, c, cell, s.selected.as_ref() == Some(&c.url));
            if r.double_clicked() {
                *apply = Some(c.url.clone());
            } else if r.clicked() {
                s.selected = Some(c.url.clone());
            }
        }
    });
}

/// Adresse copiée : une image intégrée (`data:`) est d'abord enregistrée dans un fichier.
fn add_copied_url(s: &mut ImageSearch, url: String) {
    if url.starts_with("data:") {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let path = config::covers_dir().join(format!("copie-{stamp}.png"));
        if crate::clipboard::save_data_url(&url, &path).is_some() {
            push_copied(
                s,
                path.to_string_lossy().into_owned(),
                covers::file_uri(&path),
            );
        } else {
            s.message = Some("Image copiée illisible.".into());
        }
    } else {
        push_copied(s, url.clone(), url);
    }
}

/// Ajoute une image copiée en tête de liste et la sélectionne.
fn push_copied(s: &mut ImageSearch, url: String, thumb: String) {
    s.copied.retain(|c| c.url != url);
    s.copied.insert(
        0,
        Candidate {
            url: url.clone(),
            thumb,
            origin: "Google".into(),
            size: None,
        },
    );
    s.selected = Some(url);
}

fn image_cell(ui: &mut egui::Ui, c: &Candidate, cell: Vec2, selected: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(cell, Sense::click());
    if !ui.is_rect_visible(rect) {
        return resp;
    }
    let painter = ui.painter();
    let radius = CornerRadius::same(p().radius.min(8));
    if selected {
        painter.rect_filled(rect, radius, p().accent.gamma_multiply(0.25));
        painter.rect_stroke(
            rect,
            radius,
            Stroke::new(2.0, p().accent),
            StrokeKind::Inside,
        );
    } else {
        painter.rect_filled(
            rect,
            radius,
            if resp.hovered() {
                p().button_hover
            } else {
                p().card.gamma_multiply(0.7)
            },
        );
    }
    let area = Rect::from_min_max(rect.min + vec2(8.0, 8.0), rect.max - vec2(8.0, 38.0));
    let poll = ui.ctx().try_load_texture(
        &c.thumb,
        egui::TextureOptions::LINEAR,
        egui::load::SizeHint::default(),
    );
    match poll {
        Ok(egui::load::TexturePoll::Ready { texture }) => {
            let img = texture.size;
            if img.x > 0.0 && img.y > 0.0 {
                let scale = (area.width() / img.x).min(area.height() / img.y);
                let fit = Rect::from_center_size(area.center(), img * scale);
                painter.add(
                    RectShape::filled(fit, CornerRadius::same(3), Color32::WHITE).with_texture(
                        texture.id,
                        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    ),
                );
            }
        }
        Ok(egui::load::TexturePoll::Pending { .. }) => {
            egui::Spinner::new()
                .size(18.0)
                .paint_at(ui, Rect::from_center_size(area.center(), vec2(18.0, 18.0)));
        }
        Err(_) => {
            painter.text(
                area.center(),
                Align2::CENTER_CENTER,
                "Aperçu indisponible",
                FontId::proportional(11.5),
                p().muted,
            );
        }
    }
    let label = match c.size {
        Some((w, h)) => format!("{w}×{h} px"),
        None => String::new(),
    };
    painter.text(
        Pos2::new(rect.center().x, rect.bottom() - 25.0),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(12.5),
        p().text,
    );
    painter.text(
        Pos2::new(rect.center().x, rect.bottom() - 11.0),
        Align2::CENTER_CENTER,
        &c.origin,
        FontId::proportional(10.5),
        p().muted,
    );
    resp.on_hover_text(format!("{} — double-clic pour choisir", c.origin))
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Peint une texture en mode « remplir » (recadrée au centre, coins arrondis).
fn paint_texture(ui: &egui::Ui, rect: Rect, texture: &TextureHandle, radius: u8) {
    let img = texture.resolution_vec2();
    if img.x <= 0.0 || img.y <= 0.0 {
        return;
    }
    let target = rect.width() / rect.height();
    let actual = img.x / img.y;
    let uv = if actual > target {
        let f = target / actual;
        Rect::from_min_max(
            Pos2::new((1.0 - f) / 2.0, 0.0),
            Pos2::new((1.0 + f) / 2.0, 1.0),
        )
    } else {
        let f = actual / target;
        Rect::from_min_max(
            Pos2::new(0.0, (1.0 - f) / 2.0),
            Pos2::new(1.0, (1.0 + f) / 2.0),
        )
    };
    ui.painter().add(
        RectShape::filled(rect, CornerRadius::same(radius), Color32::WHITE)
            .with_texture(texture.id(), uv),
    );
}

/// Carte sans jaquette : fond teinté de la couleur de la source + nom du jeu.
fn placeholder(ui: &egui::Ui, rect: Rect, game: &Game) {
    let painter = ui.painter();
    let tint = game.source.color().gamma_multiply(0.18);
    painter.rect_filled(rect, CornerRadius::same(p().radius), p().card);
    painter.rect_filled(rect, CornerRadius::same(p().radius), tint);
    let mut job = LayoutJob::simple(
        game.name.clone(),
        FontId::proportional((rect.width() / 9.0).clamp(13.0, 20.0)),
        p().text,
        rect.width() - 20.0,
    );
    job.halign = egui::Align::Center;
    job.wrap.max_rows = 5;
    let galley = painter.layout_job(job);
    let pos = Pos2::new(rect.center().x, rect.center().y - galley.size().y / 2.0);
    painter.galley(pos, galley, p().text);
}

fn play_button(painter: &egui::Painter, c: Pos2, r: f32) {
    painter.circle_filled(c, r, p().accent);
    let s = r * 0.45;
    let pts = vec![
        Pos2::new(c.x - s * 0.7, c.y - s),
        Pos2::new(c.x + s, c.y),
        Pos2::new(c.x - s * 0.7, c.y + s),
    ];
    painter.add(egui::Shape::convex_polygon(
        pts,
        p().on_accent,
        Stroke::NONE,
    ));
}

fn badge(painter: &egui::Painter, pos: Pos2, text: &str, color: Color32) {
    let galley =
        painter.layout_no_wrap(text.to_string(), FontId::proportional(11.0), Color32::WHITE);
    let rect = Rect::from_min_size(pos, galley.size() + vec2(12.0, 6.0));
    painter.rect_filled(rect, CornerRadius::same(6), color);
    painter.galley(pos + vec2(6.0, 3.0), galley, Color32::WHITE);
}

fn section_title(ui: &mut egui::Ui, title: &str, count: Option<usize>, color: Color32) {
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(4.0, 20.0), Sense::hover());
        ui.painter().rect_filled(r, CornerRadius::same(2), color);
        ui.label(
            RichText::new(title)
                .family(fonts::semibold_family())
                .size(18.0)
                .color(p().text),
        );
        if let Some(n) = count {
            ui.label(RichText::new(n.to_string()).size(14.0).color(p().muted));
        }
    });
    ui.add_space(8.0);
}

/// Petit titre en semi-gras.
fn fonts_label(text: &str) -> RichText {
    RichText::new(text)
        .family(fonts::semibold_family())
        .size(14.0)
        .color(p().text)
}

fn page_title(ui: &mut egui::Ui, title: &str) {
    ui.label(
        RichText::new(title)
            .family(fonts::semibold_family())
            .size(24.0)
            .color(p().text),
    );
    ui.add_space(10.0);
}

/// Bloc de réglages encadré, avec un titre.
fn group(ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new()
        .fill(p().section)
        .corner_radius(CornerRadius::same(12))
        .inner_margin(egui::Margin::same(16))
        .show(ui, |ui| {
            ui.set_width(ui.available_width().min(720.0));
            ui.label(
                RichText::new(title)
                    .family(fonts::semibold_family())
                    .size(15.0)
                    .color(p().text),
            );
            ui.add_space(4.0);
            add(ui);
        });
    ui.add_space(12.0);
}

fn hint(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).size(12.0).color(p().muted));
}

fn side_title(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).size(11.0).color(p().muted).strong());
    ui.add_space(6.0);
}

/// Aperçu cliquable d'une couleur de thème (fond + panneau + accent, dans le mode actuel).
fn color_swatch(
    ui: &mut egui::Ui,
    color: ThemeColor,
    selected: bool,
    custom: Color32,
) -> egui::Response {
    let pal = theme::palette(color, p().dark, custom);
    let (rect, resp) = ui.allocate_exact_size(vec2(96.0, 86.0), Sense::click());
    let painter = ui.painter();
    let preview = Rect::from_min_size(rect.min, vec2(96.0, 58.0));
    let r = CornerRadius::same(pal.radius.min(8));
    painter.rect_filled(preview, r, pal.bg);
    painter.rect_filled(
        Rect::from_min_size(preview.min, vec2(26.0, preview.height())),
        r,
        pal.panel,
    );
    painter.rect_filled(
        Rect::from_min_size(preview.min + vec2(34.0, 10.0), vec2(22.0, 32.0)),
        CornerRadius::same(3),
        pal.card,
    );
    painter.rect_filled(
        Rect::from_min_size(preview.min + vec2(62.0, 10.0), vec2(22.0, 32.0)),
        CornerRadius::same(3),
        pal.card,
    );
    painter.circle_filled(preview.min + vec2(13.0, 14.0), 5.0, pal.accent);
    painter.rect_filled(
        Rect::from_min_size(preview.min + vec2(34.0, 46.0), vec2(50.0, 4.0)),
        CornerRadius::same(2),
        pal.accent,
    );
    let stroke = if selected {
        Stroke::new(2.5, p().accent)
    } else if resp.hovered() {
        Stroke::new(1.5, p().muted)
    } else {
        Stroke::new(1.0, p().card)
    };
    painter.rect_stroke(preview, r, stroke, StrokeKind::Outside);
    painter.text(
        Pos2::new(rect.center().x, rect.bottom() - 12.0),
        Align2::CENTER_CENTER,
        color.label(),
        FontId::proportional(13.0),
        if selected { p().text } else { p().muted },
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn sidebar_item(
    ui: &mut egui::Ui,
    selected: bool,
    icon: Option<&str>,
    label: &str,
    count: Option<usize>,
    color: Color32,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
    let painter = ui.painter();
    let radius = CornerRadius::same(p().radius.min(8));
    if selected {
        painter.rect_filled(rect, radius, p().accent.gamma_multiply(0.16));
    } else if resp.hovered() {
        painter.rect_filled(rect, radius, p().button.gamma_multiply(0.7));
    }
    let x = rect.left() + 16.0;
    match icon {
        Some(icon) => {
            paint_icon(
                painter,
                Pos2::new(x, rect.center().y),
                icon,
                16.0,
                if selected { p().accent } else { p().muted },
            );
        }
        None => {
            painter.circle_filled(Pos2::new(x, rect.center().y), 4.0, color);
        }
    }
    painter.text(
        Pos2::new(rect.left() + 34.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        if selected {
            fonts::semibold(14.5)
        } else {
            FontId::proportional(14.5)
        },
        p().text,
    );
    if let Some(count) = count {
        painter.text(
            Pos2::new(rect.right() - 10.0, rect.center().y),
            Align2::RIGHT_CENTER,
            count.to_string(),
            FontId::proportional(12.5),
            p().muted,
        );
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Bouton de navigation (Bibliothèque, Paramètres, Intégrations) : pilule colorée si actif.
fn nav_button(ui: &mut egui::Ui, selected: bool, icon: &str, label: &str) -> egui::Response {
    let font = if selected {
        fonts::semibold(14.0)
    } else {
        FontId::proportional(14.0)
    };
    let color = if selected { p().on_accent } else { p().text };
    let galley = ui.painter().layout_no_wrap(label.to_string(), font, color);
    let (icon_w, gap, pad) = (16.0, 8.0, 13.0);
    let size = vec2(pad * 2.0 + icon_w + gap + galley.size().x, BAR_H);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let radius = CornerRadius::same(p().radius.min(8));
    if selected {
        ui.painter().rect_filled(rect, radius, p().accent);
    } else if resp.hovered() {
        ui.painter().rect_filled(rect, radius, p().button);
    }
    let y = rect.center().y;
    paint_icon(
        ui.painter(),
        Pos2::new(rect.left() + pad + icon_w / 2.0, y),
        icon,
        16.0,
        color,
    );
    let text_pos = Pos2::new(rect.left() + pad + icon_w + gap, y - galley.size().y / 2.0);
    ui.painter().galley(text_pos.round(), galley, color);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Interrupteur marche / arrêt.
fn toggle(ui: &mut egui::Ui, on: &mut bool) -> egui::Response {
    let (rect, mut resp) = ui.allocate_exact_size(vec2(40.0, 22.0), Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let t = ui.ctx().animate_bool(resp.id, *on);
    let bg = if *on { p().accent } else { p().button_hover };
    let r = rect.height() / 2.0;
    ui.painter()
        .rect_filled(rect, CornerRadius::same(r as u8), bg);
    let x = egui::lerp((rect.left() + r)..=(rect.right() - r), t);
    ui.painter().circle_filled(
        Pos2::new(x, rect.center().y),
        r - 3.0,
        if *on { p().on_accent } else { p().text },
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Petit bouton carré avec une icône (et une infobulle).
/// Hauteur commune des contrôles de la barre du haut (recherche, tri, boutons).
const BAR_H: f32 = 32.0;

/// Dessine une icône Lucide centrée sur son dessin réel (et non sur la boîte de la ligne de
/// texte, plus haute que le dessin) : elle tombe pile au milieu de sa case.
fn paint_icon(painter: &egui::Painter, center: Pos2, icon: &str, size: f32, color: Color32) {
    let galley = painter.layout_no_wrap(icon.to_string(), FontId::proportional(size), color);
    let bounds = galley.mesh_bounds;
    let offset = if bounds.is_finite() && bounds.is_positive() {
        bounds.center().to_vec2()
    } else {
        galley.size() / 2.0
    };
    painter.galley((center - offset).round(), galley, color);
}

fn icon_button(ui: &mut egui::Ui, icon: &str, selected: bool, tip: &str) -> egui::Response {
    icon_button_sized(ui, icon, selected, tip, vec2(32.0, 28.0))
}

fn icon_button_sized(
    ui: &mut egui::Ui,
    icon: &str,
    selected: bool,
    tip: &str,
    size: Vec2,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let radius = CornerRadius::same(p().radius.min(7));
    if selected {
        ui.painter()
            .rect_filled(rect, radius, p().accent.gamma_multiply(0.22));
    } else if resp.hovered() {
        ui.painter().rect_filled(rect, radius, p().button_hover);
    }
    paint_icon(
        ui.painter(),
        rect.center(),
        icon,
        16.0,
        if selected { p().accent } else { p().text },
    );
    resp.on_hover_text(tip)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn textes() {
        assert_eq!(clock(75), "1:15");
        assert_eq!(clock(3725), "1:02:05");
        assert_eq!(human_duration(30), "moins d'une minute");
        assert_eq!(human_duration(3720), "1 h 02");
    }
}

#[cfg(test)]
mod riot_tests {
    #[test]
    fn produits_riot() {
        assert_eq!(
            super::riot_product("riot:league_of_legends.live"),
            "league_of_legends"
        );
        assert_eq!(super::riot_product("riot:tft.live"), "tft");
        assert_eq!(super::riot_product("riot:teamfight_tactics.pbe"), "tft");
        assert_eq!(super::riot_product("riot:valorant.live"), "valorant");
        assert_eq!(super::initials("League of Legends"), "LL");
        assert_eq!(super::initials("ELDEN RING"), "ER");
        assert_eq!(super::initials("Celeste"), "C");
        assert_eq!(super::initials("Baldur's Gate 3"), "BG");
    }
}
