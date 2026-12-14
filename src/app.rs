//! Interface PlayNow (egui).
//!
//! Trois vues :
//! - **Bibliothèque** : barre latérale des sources, grille de jaquettes, bandeau « partie en cours » ;
//! - **Paramètres** : l'application (général, lancement des jeux, apparence, jaquettes, à propos) ;
//! - **Intégrations** : un écran par launcher.

use crate::autostart;
use crate::config::{self, CoverFormat, GameStartAction, Settings};
use crate::covers::{self, Candidate, CoverJob, CoverResult, SearchParams};
use crate::model::{Game, Source, now_unix};
use crate::runner::{self, Control, KeepReason, Outcome, RunEvent, RunOptions};
use crate::scan;
use crate::textures::CoverTextures;
use crate::theme::{self, ThemeColor, ThemeMode, p};
use crate::tray::{RecentGame, Tray, TrayCommand};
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
    Integrations(Source),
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
    OpenPicker(String),
    AutoCover(String),
    RemoveCover(String),
    OpenFolder(String),
}

struct Picker {
    game_id: String,
    game_name: String,
    query: String,
    loading: bool,
    candidates: Vec<Candidate>,
    notes: Vec<String>,
    error: Option<String>,
    custom: String,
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
    applied_theme: Option<(ThemeColor, bool)>,
    /// La fenêtre a été cachée/réduite par PlayNow au lancement d'un jeu.
    hidden_for_game: bool,
    quitting: bool,

    picker: Option<Picker>,
    notice: Option<Notice>,
    ctx: egui::Context,
}

impl PlayNowApp {
    pub fn new(cc: &eframe::CreationContext<'_>, start_hidden: bool) -> Self {
        egui_extras::install_image_loaders(&cc.egui_ctx);
        let settings = config::load_settings();
        let dark = theme::resolve_dark(&cc.egui_ctx, settings.theme_mode);
        theme::apply(&cc.egui_ctx, settings.theme_color, dark);

        let (run_tx, run_rx) = channel();
        let (cover_res_tx, cover_rx) = channel();
        let cover_tx = covers::start_worker(cover_res_tx, cc.egui_ctx.clone());
        let (tray_tx, tray_rx) = channel();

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
            picker: None,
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
            app.tray = Tray::new(app.tray_tx.clone(), app.ctx.clone(), &app.recent_games());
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
        std::thread::spawn(move || {
            let _ = tx.send(scan::scan_all(|s| enabled.contains(&s)));
            ctx.request_repaint();
        });
        self.scan_rx = Some(rx);
    }

    fn search_params(&self, game: &Game, query: Option<String>) -> SearchParams {
        SearchParams {
            query: query.unwrap_or_else(|| game.name.clone()),
            steam_appid: game.steam_appid,
            format: self.settings.cover_format,
            web_search: self.settings.web_search,
        }
    }

    /// Lance la recherche automatique de jaquette pour les jeux qui n'en ont pas.
    fn queue_auto_covers(&mut self) {
        if !self.settings.auto_covers {
            return;
        }
        let todo: Vec<Game> = self
            .games
            .iter()
            .filter(|g| g.cover.is_none() && !g.cover_custom && !self.auto_tried.contains(&g.id))
            .cloned()
            .collect();
        for g in todo {
            self.auto_tried.insert(g.id.clone());
            self.auto_pending.insert(g.id.clone());
            let params = self.search_params(&g, None);
            let _ = self.cover_tx.send(CoverJob::Auto {
                game_id: g.id,
                params,
            });
        }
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
                path,
                custom,
            } => {
                self.auto_pending.remove(&game_id);
                let close_picker = self.picker.as_ref().is_some_and(|p| p.game_id == game_id);
                let mut old_path = None;
                if let Some(g) = self.game_mut(&game_id) {
                    // Une jaquette choisie à la main n'est jamais écrasée par l'automatique.
                    if !custom && g.cover_custom {
                        covers::remove_cached(&path);
                        return;
                    }
                    old_path = g.cover.replace(path);
                    g.cover_custom = custom;
                }
                if let Some(old) = old_path {
                    covers::remove_cached(&old);
                    self.textures.borrow_mut().forget(&old);
                }
                if close_picker && custom {
                    self.picker = None;
                    let name = self.name_of(&game_id);
                    self.notify(
                        NoticeKind::Success,
                        format!("Jaquette de {name} mise à jour."),
                    );
                }
                config::save_library(&self.games);
            }
            CoverResult::Candidates {
                game_id,
                list,
                notes,
            } => {
                if let Some(p) = self.picker.as_mut().filter(|p| p.game_id == game_id) {
                    p.loading = false;
                    p.error = None;
                    p.candidates = list;
                    p.notes = notes;
                }
            }
            CoverResult::NotFound { game_id } => {
                self.auto_pending.remove(&game_id);
            }
            CoverResult::Error { game_id, message } => {
                self.auto_pending.remove(&game_id);
                if let Some(p) = self.picker.as_mut().filter(|p| p.game_id == game_id) {
                    p.loading = false;
                    p.error = Some(message);
                } else {
                    self.notify(NoticeKind::Error, format!("Jaquette : {message}"));
                }
            }
        }
    }

    fn apply(&mut self, action: Action) {
        match action {
            Action::Launch(id) => {
                if self.sessions.contains_key(&id) {
                    let name = self.name_of(&id);
                    self.notify(NoticeKind::Info, format!("{name} est déjà lancé."));
                    return;
                }
                let Some(game) = self.game_mut(&id) else {
                    return;
                };
                game.last_played = Some(now_unix());
                let game = game.clone();
                config::save_library(&self.games);
                self.refresh_tray();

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
            Action::OpenPicker(id) => {
                let Some(game) = self.game(&id).cloned() else {
                    return;
                };
                let params = self.search_params(&game, None);
                let _ = self.cover_tx.send(CoverJob::Search {
                    game_id: id.clone(),
                    params,
                });
                self.picker = Some(Picker {
                    game_id: id,
                    query: game.name.clone(),
                    game_name: game.name,
                    loading: true,
                    candidates: Vec::new(),
                    notes: Vec::new(),
                    error: None,
                    custom: String::new(),
                });
            }
            Action::AutoCover(id) => {
                let Some(game) = self.game_mut(&id) else {
                    return;
                };
                game.cover_custom = false;
                let game = game.clone();
                let params = self.search_params(&game, None);
                self.auto_pending.insert(id.clone());
                let _ = self.cover_tx.send(CoverJob::Auto {
                    game_id: id,
                    params,
                });
            }
            Action::RemoveCover(id) => {
                let mut old_path = None;
                if let Some(g) = self.game_mut(&id) {
                    old_path = g.cover.take();
                    // Marquée « personnalisée » pour que l'automatique ne la remette pas.
                    g.cover_custom = true;
                }
                if let Some(old) = old_path {
                    covers::remove_cached(&old);
                    self.textures.borrow_mut().forget(&old);
                }
                config::save_library(&self.games);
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
                self.tray = Tray::new(self.tray_tx.clone(), self.ctx.clone(), &self.recent_games());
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
            ui.add_space(6.0);
            let logo = ui.add(
                egui::Label::new(
                    RichText::new("▶ PlayNow")
                        .size(22.0)
                        .strong()
                        .color(p().accent),
                )
                .sense(Sense::click()),
            );
            if logo.clicked() {
                self.view = View::Library;
            }
            ui.add_space(24.0);
            let search = ui.add(
                egui::TextEdit::singleline(&mut self.search)
                    .hint_text("Rechercher un jeu…")
                    .desired_width(300.0)
                    .margin(vec2(10.0, 7.0)),
            );
            if search.changed() {
                self.view = View::Library;
            }
            if !self.search.is_empty() && ui.small_button("✕").clicked() {
                self.search.clear();
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(6.0);
                let in_integrations = matches!(self.view, View::Integrations(_));
                if ui
                    .add(egui::Button::selectable(
                        in_integrations,
                        RichText::new("🧩 Intégrations").size(15.0),
                    ))
                    .clicked()
                {
                    self.view = if in_integrations {
                        View::Library
                    } else {
                        View::Integrations(first_available())
                    };
                }
                let in_settings = matches!(self.view, View::Settings(_));
                if ui
                    .add(egui::Button::selectable(
                        in_settings,
                        RichText::new("⚙ Paramètres").size(15.0),
                    ))
                    .clicked()
                {
                    self.view = if in_settings {
                        View::Library
                    } else {
                        View::Settings(SettingsPage::General)
                    };
                }
                if ui
                    .add(egui::Button::selectable(
                        self.view == View::Library,
                        RichText::new("📚 Bibliothèque").size(15.0),
                    ))
                    .clicked()
                {
                    self.view = View::Library;
                }
                ui.add_space(10.0);
                let scanning = self.scan_rx.is_some();
                let refresh = ui
                    .add_enabled(
                        !scanning,
                        egui::Button::new(RichText::new("⟳ Actualiser").size(15.0)),
                    )
                    .on_hover_text("Relire les launchers (jeux installés ou désinstallés)");
                if refresh.clicked() {
                    self.start_scan();
                }
                if scanning {
                    ui.spinner();
                }
                if self.view == View::Library {
                    ui.add_space(12.0);
                    egui::ComboBox::from_id_salt("sort")
                        .selected_text(match self.sort {
                            Sort::Name => "Nom",
                            Sort::LastPlayed => "Dernière partie",
                            Sort::Playtime => "Temps de jeu",
                        })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut self.sort, Sort::Name, "Nom");
                            ui.selectable_value(
                                &mut self.sort,
                                Sort::LastPlayed,
                                "Dernière partie",
                            );
                            ui.selectable_value(&mut self.sort, Sort::Playtime, "Temps de jeu");
                        });
                    ui.label(RichText::new("Tri").color(p().muted));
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
                    if sidebar_item(ui, current == page, page.label(), None, p().accent).clicked() {
                        self.view = View::Settings(page);
                    }
                }
            }
            View::Integrations(current) => {
                side_title(ui, "LAUNCHERS");
                for s in Source::ALL.into_iter().filter(|s| s.available()) {
                    let page = s;
                    let color = if self.settings.integration(s).enabled {
                        s.color()
                    } else {
                        p().muted
                    };
                    if sidebar_item(ui, current == page, s.label(), None, color).clicked() {
                        self.view = View::Integrations(page);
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
            "Récents",
            Some(recent.min(24)),
            p().muted,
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
            if sidebar_item(ui, self.filter == f, s.label(), Some(n), s.color()).clicked() {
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
                            ui.label(RichText::new(&s.name).size(17.0).strong().color(p().text));
                            ui.horizontal(|ui| {
                                let (text, color) = phase_text(s);
                                if matches!(s.phase, Phase::Waiting | Phase::Ended) {
                                    ui.add(egui::Spinner::new().size(14.0).color(color));
                                } else {
                                    let (d, _) = ui.allocate_exact_size(vec2(10.0, 14.0), Sense::hover());
                                    ui.painter().circle_filled(d.center(), 4.5, color);
                                }
                                ui.label(RichText::new(text).color(color));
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
                                        .button(format!("Garder {} ouvert", s.source.label()))
                                        .clicked()
                                    {
                                        actions.push(Action::KeepLauncher(id.clone()));
                                    }
                                }
                                Phase::Waiting | Phase::Playing => {
                                    if ui
                                        .button("Arrêter le suivi")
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

    fn grid(&self, ui: &mut egui::Ui, list: &[usize], actions: &mut Vec<Action>) {
        ui.spacing_mut().item_spacing = vec2(18.0, 18.0);
        ui.horizontal_wrapped(|ui| {
            for &i in list {
                self.card(ui, &self.games[i], actions);
            }
        });
    }

    fn card(&self, ui: &mut egui::Ui, game: &Game, actions: &mut Vec<Action>) {
        let w = self.settings.card_width;
        let h = (w * self.settings.cover_format.aspect()).round();
        let (rect, resp) = ui.allocate_exact_size(vec2(w, h + 42.0), Sense::click());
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
        if game.cover.is_none() && self.auto_pending.contains(&game.id) {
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
            play_button(painter, cover.center(), 28.0 * (0.85 + 0.15 * anim));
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

        // Nom + source.
        let mut job =
            LayoutJob::simple_singleline(game.name.clone(), FontId::proportional(14.0), p().text);
        job.wrap = TextWrapping::truncate_at_width(w);
        let galley = painter.layout_job(job);
        painter.galley(
            Pos2::new(rect.left(), rect.top() + h + 8.0),
            galley,
            p().text,
        );
        painter.circle_filled(
            Pos2::new(rect.left() + 4.0, rect.top() + h + 33.0),
            3.5,
            game.source.color(),
        );
        painter.text(
            Pos2::new(rect.left() + 12.0, rect.top() + h + 33.0),
            Align2::LEFT_CENTER,
            game.source.label(),
            FontId::proportional(12.0),
            p().muted,
        );

        if resp.clicked() {
            actions.push(Action::Launch(game.id.clone()));
        }
        let resp = resp
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(game_tooltip(game));
        resp.context_menu(|ui| {
            ui.set_min_width(230.0);
            ui.label(RichText::new(&game.name).strong());
            ui.label(
                RichText::new(game_tooltip(game))
                    .size(12.0)
                    .color(p().muted),
            );
            ui.separator();
            if session.is_some() {
                if ui.button("⏹  Arrêter le suivi").clicked() {
                    actions.push(Action::StopTracking(game.id.clone()));
                    ui.close();
                }
            } else if ui.button("▶  Jouer").clicked() {
                actions.push(Action::Launch(game.id.clone()));
                ui.close();
            }
            if ui.button("🖼  Changer la jaquette…").clicked() {
                actions.push(Action::OpenPicker(game.id.clone()));
                ui.close();
            }
            if ui.button("⟳  Jaquette automatique").clicked() {
                actions.push(Action::AutoCover(game.id.clone()));
                ui.close();
            }
            if game.cover.is_some() && ui.button("🗑  Retirer la jaquette").clicked() {
                actions.push(Action::RemoveCover(game.id.clone()));
                ui.close();
            }
            if game.install_dir.is_some() && ui.button("📁  Ouvrir le dossier du jeu").clicked() {
                actions.push(Action::OpenFolder(game.id.clone()));
                ui.close();
            }
        });
    }

    // ------------------------------------------------------------ sélecteur de jaquette

    fn picker_window(&mut self, ctx: &egui::Context) {
        let Some(picker) = self.picker.as_mut() else {
            return;
        };
        let mut open = true;
        let mut search = false;
        let mut chosen: Option<String> = None;
        let format = self.settings.cover_format;

        egui::Window::new(format!("Jaquette — {}", picker.game_name))
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_size([780.0, 580.0])
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let r = ui.add(
                        egui::TextEdit::singleline(&mut picker.query)
                            .hint_text("Nom du jeu")
                            .desired_width(360.0),
                    );
                    if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        search = true;
                    }
                    if ui.button("🔍 Rechercher").clicked() {
                        search = true;
                    }
                    ui.label(
                        RichText::new(format!("Format : {}", format.label())).color(p().muted),
                    );
                });
                ui.add_space(8.0);

                egui::ScrollArea::vertical()
                    .max_height(400.0)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if picker.loading {
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.label("Recherche en cours…");
                            });
                        } else if let Some(err) = &picker.error {
                            ui.label(RichText::new(err).color(p().red));
                        }
                        let tw = 120.0;
                        let th = (tw * format.aspect()).round();
                        ui.spacing_mut().item_spacing = vec2(12.0, 12.0);
                        ui.horizontal_wrapped(|ui| {
                            for (i, c) in picker.candidates.iter().enumerate() {
                                let (rect, resp) =
                                    ui.allocate_exact_size(vec2(tw, th), Sense::click());
                                if ui.is_rect_visible(rect) {
                                    ui.painter()
                                        .rect_filled(rect, CornerRadius::same(8), p().card);
                                    egui::Image::new(c.thumb.as_str())
                                        .corner_radius(CornerRadius::same(8))
                                        .maintain_aspect_ratio(false)
                                        .show_loading_spinner(true)
                                        .paint_at(ui, rect);
                                    let stroke = if resp.hovered() {
                                        Stroke::new(2.0, p().accent)
                                    } else if i == 0 {
                                        Stroke::new(1.0, Color32::from_white_alpha(60))
                                    } else {
                                        Stroke::NONE
                                    };
                                    ui.painter().rect_stroke(
                                        rect,
                                        CornerRadius::same(8),
                                        stroke,
                                        StrokeKind::Inside,
                                    );
                                    let label = match c.size {
                                        Some((w, h)) => format!("{} · {w}×{h}", c.origin),
                                        None => c.origin.to_string(),
                                    };
                                    badge(
                                        ui.painter(),
                                        rect.left_bottom() + vec2(5.0, -22.0),
                                        &label,
                                        Color32::from_black_alpha(170),
                                    );
                                }
                                let tip = if i == 0 {
                                    format!("{} (choix par défaut)", c.origin)
                                } else {
                                    c.origin.to_string()
                                };
                                let resp = resp
                                    .on_hover_text(tip)
                                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                                if resp.clicked() {
                                    chosen = Some(c.url.clone());
                                }
                            }
                        });
                        if !picker.loading && !picker.notes.is_empty() && picker.error.is_none() {
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new(picker.notes.join(" · "))
                                    .size(11.0)
                                    .color(p().muted),
                            );
                        }
                    });

                ui.add_space(8.0);
                ui.separator();
                ui.horizontal(|ui| {
                    ui.label("Ou une image à toi :");
                    ui.add(
                        egui::TextEdit::singleline(&mut picker.custom)
                            .hint_text("lien https://… ou chemin du fichier")
                            .desired_width(340.0),
                    );
                    if ui
                        .add_enabled(
                            !picker.custom.trim().is_empty(),
                            egui::Button::new("Utiliser"),
                        )
                        .clicked()
                    {
                        chosen = Some(picker.custom.trim().to_string());
                    }
                });
                ui.label(
                    RichText::new(
                        "Astuce : tu peux aussi glisser-déposer une image sur cette fenêtre.",
                    )
                    .size(12.0)
                    .color(p().muted),
                );
            });

        // Glisser-déposer d'un fichier image.
        let dropped = ctx.input(|i| {
            i.raw
                .dropped_files
                .first()
                .map(|f| f.path().to_path_buf())
                .filter(|p| !p.as_os_str().is_empty())
        });
        if let Some(path) = dropped {
            chosen = Some(path.to_string_lossy().to_string());
        }

        let game_id = picker.game_id.clone();
        if search {
            picker.loading = true;
            picker.error = None;
            picker.candidates.clear();
            let query = picker.query.clone();
            if let Some(game) = self.game(&game_id).cloned() {
                let params = self.search_params(&game, Some(query));
                let _ = self.cover_tx.send(CoverJob::Search {
                    game_id: game_id.clone(),
                    params,
                });
            }
        }
        if let Some(source) = chosen {
            if let Some(p) = self.picker.as_mut() {
                p.loading = true;
            }
            let _ = self.cover_tx.send(CoverJob::Apply { game_id, source });
        }
        if !open {
            self.picker = None;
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
                    ui.add_enabled(
                        s.tray_enabled,
                        egui::Checkbox::new(
                            &mut s.close_to_tray,
                            "Fermer la fenêtre la cache au lieu de quitter PlayNow",
                        ),
                    );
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
                            ui.selectable_value(&mut s.theme_mode, m, m.label());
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
                        for c in ThemeColor::ALL {
                            if color_swatch(ui, c, s.theme_color == c).clicked() {
                                s.theme_color = c;
                            }
                        }
                    });
                    hint(
                        ui,
                        "La couleur change toute l'ambiance : fonds, panneaux, cartes et accents. \
                         « Steam » reprend les couleurs du client Steam (dans l'esprit du thème Helium de Playnite).",
                    );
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
                         puis recherche d'images « nom du jeu cover » (DuckDuckGo, Bing en secours). \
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

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_centered(|ui| {
            if let Some(n) = &self.notice {
                let color = match n.kind {
                    NoticeKind::Info => p().muted,
                    NoticeKind::Success => p().green,
                    NoticeKind::Error => p().red,
                };
                ui.label(RichText::new(&n.text).size(12.5).color(color));
                if ui.small_button("✕").clicked() {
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
        );
        if self.applied_theme != Some(wanted) {
            theme::apply(ctx, wanted.0, wanted.1);
            self.applied_theme = Some(wanted);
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
                        .show(ui, |ui| self.integrations_view(ui, page));
                    Vec::new()
                }
            })
            .inner;

        for a in actions {
            self.apply(a);
        }
        self.picker_window(&ctx);
        self.on_settings_changed();
    }
}

// ---------------------------------------------------------------- textes

fn first_available() -> Source {
    Source::ALL
        .into_iter()
        .find(|s| s.available())
        .unwrap_or(Source::Steam)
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
        ui.label(RichText::new(title).size(19.0).strong().color(p().text));
        if let Some(n) = count {
            ui.label(RichText::new(n.to_string()).size(14.0).color(p().muted));
        }
    });
    ui.add_space(8.0);
}

fn page_title(ui: &mut egui::Ui, title: &str) {
    ui.label(RichText::new(title).size(24.0).strong().color(p().text));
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
            ui.label(RichText::new(title).size(15.0).strong().color(p().text));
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
fn color_swatch(ui: &mut egui::Ui, color: ThemeColor, selected: bool) -> egui::Response {
    let pal = theme::palette(color, p().dark);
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
    label: &str,
    count: Option<usize>,
    color: Color32,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
    let painter = ui.painter();
    if selected {
        painter.rect_filled(rect, CornerRadius::same(8), Color32::from_white_alpha(14));
        painter.rect_filled(
            Rect::from_min_size(rect.left_top() + vec2(0.0, 8.0), vec2(3.0, 18.0)),
            CornerRadius::same(2),
            color,
        );
    } else if resp.hovered() {
        painter.rect_filled(rect, CornerRadius::same(8), Color32::from_white_alpha(7));
    }
    painter.circle_filled(Pos2::new(rect.left() + 16.0, rect.center().y), 4.0, color);
    painter.text(
        Pos2::new(rect.left() + 30.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(15.0),
        p().text,
    );
    if let Some(count) = count {
        painter.text(
            Pos2::new(rect.right() - 10.0, rect.center().y),
            Align2::RIGHT_CENTER,
            count.to_string(),
            FontId::proportional(13.0),
            p().muted,
        );
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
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
