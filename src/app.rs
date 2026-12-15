//! Interface PlayNow (egui).
//!
//! Trois vues :
//! - **Bibliothèque** : barre latérale des sources, grille de jaquettes, bandeau « partie en cours » ;
//! - **Paramètres** : l'application (général, lancement des jeux, apparence, jaquettes, à propos) ;
//! - **Intégrations** : un écran par launcher.

use crate::autostart;
use crate::config::{self, CoverFormat, GameStartAction, Settings, ViewMode};
use crate::covers::{self, CoverJob, CoverResult, GameInfo, MediaKind};
use crate::fonts;
use crate::icons;
use crate::model::{self, Game, LaunchMethod, Source, now_unix};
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
    /// Jeux masqués (pour les réafficher).
    Hidden,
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
            SettingsPage::Games => "Jeux",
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
    /// Jeu ajouté à la main : modifier / retirer.
    EditManual(String),
    RemoveManual(String),
    /// Masquer / réafficher un jeu dans la bibliothèque.
    Hide(String),
    Unhide(String),
}

/// Fenêtre « Ajouter un jeu » / « Modifier le jeu » (jeux ajoutés à la main).
struct ManualEditor {
    /// Jeu modifié ; `None` pour un nouveau jeu.
    id: Option<String>,
    name: String,
    path: String,
    args: String,
    cwd: String,
    error: Option<String>,
}

impl ManualEditor {
    fn new_game(path: Option<std::path::PathBuf>) -> Self {
        let name = path
            .as_ref()
            .and_then(|p| p.file_stem())
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        Self {
            id: None,
            name,
            path: path
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_default(),
            args: String::new(),
            cwd: String::new(),
            error: None,
        }
    }

    fn edit(game: &Game) -> Self {
        let (path, args, cwd) = match &game.launch {
            LaunchMethod::Exe { path, args, cwd } => (
                path.to_string_lossy().to_string(),
                scan::join_args(args),
                cwd.as_ref()
                    .map(|c| c.to_string_lossy().to_string())
                    .unwrap_or_default(),
            ),
            LaunchMethod::Uri(u) => (u.clone(), String::new(), String::new()),
        };
        Self {
            id: Some(game.id.clone()),
            name: game.name.clone(),
            path,
            args,
            cwd,
            error: None,
        }
    }
}

/// Fenêtre « Jaquette et icône » d'un jeu (comme l'onglet Média de Playnite).
#[derive(Clone, Copy)]
enum MediaAction {
    Gallery,
    File,
    Paste,
    Link,
    Remove,
    Auto,
}

/// Fenêtre « Jaquette et icône » d'un jeu.
struct MediaEditor {
    game_id: String,
    /// Champ « lien d'image » de chaque case (icône, jaquette).
    link: [String; 2],
    /// Image en cours d'application (téléchargement, copie, extraction).
    busy: [bool; 2],
    /// Dernière erreur de chaque case.
    error: [Option<String>; 2],
    /// Galerie SteamGridDB ouverte.
    gallery: Option<Gallery>,
    /// Image où la fenêtre s'est ouverte (le clic qui l'ouvre ne doit pas la refermer).
    opened_frame: u64,
}

/// Images SteamGridDB proposées pour une case.
struct Gallery {
    kind: MediaKind,
    loading: bool,
    images: Vec<crate::sgdb::Image>,
    error: Option<String>,
    opened_frame: u64,
}

impl MediaEditor {
    fn new(game_id: &str) -> Self {
        Self {
            game_id: game_id.to_string(),
            link: Default::default(),
            busy: [false; 2],
            error: [None, None],
            gallery: None,
            opened_frame: 0,
        }
    }
}

/// Vignette d'une intégration : carré arrondi teinté avec ses lettres (pas de logo de marque).
/// Icône d'une intégration : celle du launcher installé, sinon sa vignette.
fn source_icon(ui: &egui::Ui, rect: Rect, source: Source, icons: &HashMap<Source, TextureHandle>) {
    match icons.get(&source) {
        Some(t) => paint_texture_fit(ui, rect, t, 0),
        None => source_tile(ui.painter(), rect, source),
    }
}

fn source_tile(painter: &egui::Painter, rect: Rect, source: Source) {
    let color = source.color();
    let radius = CornerRadius::same((rect.height() * 0.28) as u8);
    painter.rect_filled(rect, radius, color.gamma_multiply(0.2));
    painter.rect_stroke(
        rect,
        radius,
        Stroke::new(1.0, color.gamma_multiply(0.45)),
        StrokeKind::Inside,
    );
    let text = source.monogram();
    let size = rect.height() * if text.chars().count() > 1 { 0.38 } else { 0.48 };
    if text == "+" {
        paint_icon(painter, rect.center(), icons::PLUS, size, color);
        return;
    }
    let galley = painter.layout_no_wrap(text.to_string(), fonts::semibold(size), color);
    let pos = rect.center() - galley.size() / 2.0;
    painter.galley(pos.round(), galley, color);
}

/// Sélecteur de fichier (champ 0) ou de dossier (champ 1) du système, dans un thread (il est
/// bloquant) ; le résultat arrive par `tx`.
fn pick_file(tx: Sender<(u8, std::path::PathBuf)>, ctx: egui::Context, field: u8) {
    std::thread::spawn(move || {
        let dialog = rfd::FileDialog::new();
        let picked = if field == 0 {
            dialog.set_title("Programme du jeu").pick_file()
        } else {
            dialog.set_title("Dossier de travail").pick_folder()
        };
        if let Some(path) = picked {
            let _ = tx.send((field, path));
            ctx.request_repaint();
        }
    });
}

/// Fenêtre à fermer : clic en dehors (pas celui qui l'a ouverte) ou touche Échap.
fn popup_dismissed(ctx: &egui::Context, rect: Rect, opened_frame: u64) -> bool {
    if ctx.cumulative_frame_nr() <= opened_frame + 1 {
        return false;
    }
    ctx.input(|i| {
        let escape = i.key_pressed(egui::Key::Escape);
        let outside = i.pointer.any_pressed()
            && i.pointer
                .interact_pos()
                .is_some_and(|p| !rect.expand(4.0).contains(p));
        escape || outside
    })
}

/// Première lettre en majuscule (messages d'erreur).
fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
        .unwrap_or_default()
}

/// Case d'une image dans la fenêtre « Jaquette et icône ».
fn slot(kind: MediaKind) -> usize {
    match kind {
        MediaKind::Icon => 0,
        MediaKind::Cover => 1,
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
    /// Logo de la barre du haut : la vraie icône de l'application, à la couleur du thème.
    logo: Option<(Color32, egui::TextureHandle)>,
    cover_rx: Receiver<CoverResult>,
    auto_tried: HashSet<String>,
    auto_pending: HashSet<String>,
    textures: RefCell<CoverTextures>,
    /// Icônes des launchers installés (page Intégrations), cherchées en arrière-plan.
    launcher_icons: HashMap<Source, std::path::PathBuf>,
    launcher_icons_rx: Option<Receiver<HashMap<Source, std::path::PathBuf>>>,
    /// Vérification de la clé SteamGridDB : (clé vérifiée, résultat).
    sgdb_status: Option<Result<(), String>>,
    sgdb_rx: Option<Receiver<(String, Result<(), String>)>>,
    /// Une clé validée par l'utilisateur : rechercher à nouveau les images.
    sgdb_refresh: bool,
    /// Option « toutes les jaquettes depuis SteamGridDB » : remplacements en cours / jeux
    /// déjà essayés sans résultat.
    sgdb_pending: HashSet<String>,
    sgdb_tried: HashSet<String>,

    tray: Option<Tray>,
    tray_tx: Sender<TrayCommand>,
    tray_rx: Receiver<TrayCommand>,
    window_hidden: bool,
    window_minimized: bool,
    /// Fenêtre mise « toujours au-dessus » un court instant pour revenir au premier plan
    /// (Windows refuse sinon qu'une application en arrière-plan passe devant) : à quel moment
    /// la remettre en mode normal.
    unpin_at: Option<Instant>,
    /// Animation du bouton Actualiser : tourne jusqu'à cet instant (temps egui, secondes).
    spin_until: f64,
    /// Démarrage caché : eframe affiche la fenêtre de force après sa première image ; on la
    /// recache pendant les premières images.
    hide_on_start: u8,
    /// Thème appliqué (couleur, sombre ?), pour suivre le thème du système.
    applied_theme: Option<(ThemeColor, bool, Color32)>,
    /// Couleur de l'icône appliquée à la fenêtre et à la zone de notification.
    applied_icon: Option<Color32>,
    /// La fenêtre a été cachée/réduite par PlayNow au lancement d'un jeu.
    hidden_for_game: bool,
    quitting: bool,

    media: Option<MediaEditor>,
    /// Fichiers choisis dans le sélecteur du système (thread séparé).
    file_tx: Sender<(String, MediaKind, std::path::PathBuf)>,
    file_rx: Receiver<(String, MediaKind, std::path::PathBuf)>,
    /// Jeux relancés pendant leur compte à rebours : relancés dès la fin de la session.
    pending_relaunch: HashSet<String>,
    /// Jeu dont on modifie les programmes associés.
    companions_for: Option<String>,
    /// Image où la fenêtre des programmes associés s'est ouverte.
    companions_opened: u64,
    /// Ajout / modification d'un jeu à la main.
    manual: Option<ManualEditor>,
    /// Fichiers choisis dans le sélecteur pour cette fenêtre : (champ, chemin).
    manual_tx: Sender<(u8, std::path::PathBuf)>,
    manual_rx: Receiver<(u8, std::path::PathBuf)>,
    companion_input: String,
    notice: Option<Notice>,
    ctx: egui::Context,
}

impl PlayNowApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        start_hidden: bool,
        listener: Option<std::net::TcpListener>,
    ) -> Self {
        let settings = config::load_settings();
        crate::taskbar::attach(cc);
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
        let (manual_tx, manual_rx) = channel();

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
            launcher_icons: HashMap::new(),
            launcher_icons_rx: None,
            sgdb_status: None,
            sgdb_rx: None,
            sgdb_refresh: false,
            sgdb_pending: HashSet::new(),
            sgdb_tried: HashSet::new(),
            tray: None,
            tray_tx,
            tray_rx,
            window_hidden: start_hidden,
            unpin_at: None,
            spin_until: 0.0,
            hide_on_start: 0,
            window_minimized: false,
            applied_theme: None,
            applied_icon: None,
            hidden_for_game: false,
            quitting: false,
            media: None,
            logo: None,
            file_tx,
            file_rx,
            manual: None,
            companions_opened: 0,
            manual_tx,
            manual_rx,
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
                icon_colors(&app.settings),
            );
        }
        // Pas d'icône dans la zone de notification : on ne reste jamais invisible.
        if start_hidden && app.tray.is_none() {
            app.show_window();
        } else if start_hidden {
            // eframe montre la fenêtre de force après sa première image : réduite d'abord,
            // elle n'apparaît pas à l'écran avant d'être recachée.
            app.ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
            app.hide_on_start = 4;
        }
        // Le chemin de l'exécutable a pu changer (mise à jour, déplacement).
        if app.settings.autostart {
            let _ = autostart::set(true);
        }
        // Une autre ouverture de PlayNow demande à voir la fenêtre.
        if let Some(listener) = listener {
            let tx = app.tray_tx.clone();
            let ctx = app.ctx.clone();
            crate::instance::listen(listener, move || {
                let _ = tx.send(TrayCommand::Show);
                ctx.request_repaint();
            });
        }
        app.start_scan();
        app.find_launcher_icons();
        if !app.settings.sgdb_key.trim().is_empty() {
            app.check_sgdb_key();
        }
        app
    }

    /// Cherche les icônes des launchers installés (en arrière-plan : extraction des icônes
    /// des programmes).
    fn find_launcher_icons(&mut self) {
        let (tx, rx) = channel();
        let ctx = self.ctx.clone();
        let mc = self.minecraft_dir();
        std::thread::spawn(move || {
            // D'abord les launchers installés, puis les icônes des sites pour les autres.
            let local = crate::launcher_icons::find_local(mc.as_deref());
            let _ = tx.send(local.clone());
            ctx.request_repaint();
            let _ = tx.send(crate::launcher_icons::add_web(local));
            ctx.request_repaint();
        });
        self.launcher_icons_rx = Some(rx);
    }

    /// Logo de l'application (vraie icône, aux couleurs du thème).
    fn ensure_logo(&mut self) {
        let accent = icon_colors(&self.settings).0;
        if self.logo.as_ref().is_none_or(|(c, _)| *c != accent) {
            let size = 128;
            let image = egui::ColorImage::from_rgba_unmultiplied(
                [size, size],
                &crate::icon::rgba(size as u32, accent, Color32::WHITE),
            );
            let tex = self
                .ctx
                .load_texture("logo-playnow", image, egui::TextureOptions::LINEAR);
            self.logo = Some((accent, tex));
        }
    }

    /// Textures des icônes de launchers déjà chargées.
    fn source_textures(&self) -> HashMap<Source, TextureHandle> {
        let mut out = HashMap::new();
        let mut textures = self.textures.borrow_mut();
        for (source, path) in &self.launcher_icons {
            if let Some(t) = textures.get(path) {
                out.insert(*source, t.clone());
            }
        }
        out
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
            .filter(|g| g.last_played.is_some() && g.installed && !self.is_hidden(&g.id))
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

    /// Ramène PlayNow devant les autres fenêtres (fin de partie). Windows empêche une
    /// application en arrière-plan de prendre le premier plan : la fenêtre passe un court
    /// instant « toujours au-dessus », puis redevient normale.
    fn bring_to_front(&mut self) {
        self.show_window();
        self.ctx
            .send_viewport_cmd(ViewportCommand::WindowLevel(egui::WindowLevel::AlwaysOnTop));
        self.ctx.send_viewport_cmd(ViewportCommand::Focus);
        self.unpin_at = Some(Instant::now() + Duration::from_millis(600));
        self.ctx.request_repaint_after(Duration::from_millis(650));
    }

    fn hide_window(&mut self) {
        self.ctx.send_viewport_cmd(ViewportCommand::Visible(false));
        self.window_hidden = true;
        // Rien n'est affiché : les images quittent la mémoire jusqu'au retour de la fenêtre.
        self.textures.borrow_mut().clear();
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
        let owned = scan::OwnedOptions {
            sources: enabled
                .iter()
                .copied()
                .filter(|s| {
                    s.available() && s.supports_owned() && self.settings.integration(*s).show_owned
                })
                .collect(),
            steam_key: self.settings.steam_api_key.clone(),
            itch_key: self.settings.itch_api_key.clone(),
        };
        let mc = self.minecraft_dir();
        std::thread::spawn(move || {
            let mut games = scan::scan_all(|s| enabled.contains(&s), mc);
            if !owned.sources.is_empty() {
                let more = scan::scan_owned(&owned, &games);
                games.extend(more);
                games.sort_by_key(|g| g.name.to_lowercase());
            }
            let _ = tx.send(games);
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
            install_dir: game.install_dir.clone(),
            icon_source: game.icon_source.clone(),
            cover_source: game.cover_source.clone(),
            cover_url: game.cover_url.clone(),
            color: {
                let c = game.source.color();
                [c.r(), c.g(), c.b()]
            },
            sgdb_key: self
                .settings
                .sgdb_for(game.source)
                .then(|| self.settings.sgdb_key.trim().to_string()),
            sgdb_only: false,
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
        let mut dropped = None;
        if let Some(g) = self.game_mut(id) {
            // Une jaquette choisie à la main remplace aussi celle mise de côté par
            // SteamGridDB : c'est elle qui restera.
            if custom {
                let saved = match kind {
                    MediaKind::Cover => &mut g.cover_saved,
                    MediaKind::Icon => &mut g.icon_saved,
                };
                dropped = saved.take().and_then(|s| s.path);
            }
            let (slot, flag) = match kind {
                MediaKind::Cover => (&mut g.cover, &mut g.cover_custom),
                MediaKind::Icon => (&mut g.icon, &mut g.icon_custom),
            };
            old = std::mem::replace(slot, path);
            *flag = custom;
        }
        for p in [old, dropped].into_iter().flatten() {
            covers::remove_cached(&p);
            self.textures.borrow_mut().forget(&p);
        }
        config::save_library(&self.games);
    }

    /// Option « toutes les jaquettes depuis SteamGridDB » : demande les jaquettes des jeux
    /// concernés, et remet en place celles d'avant pour les autres.
    fn sync_sgdb_all(&mut self) {
        let mut jobs = Vec::new();
        let mut forgotten = Vec::new();
        for kind in [MediaKind::Cover, MediaKind::Icon] {
            let on = match kind {
                MediaKind::Cover => self.settings.sgdb_all_covers,
                MediaKind::Icon => self.settings.sgdb_all_icons,
            };
            for g in &mut self.games {
                let wanted = on && self.settings.sgdb_for(g.source);
                let key = media_key(&g.id, kind);
                let (slot, custom, saved) = match kind {
                    MediaKind::Cover => (&mut g.cover, &mut g.cover_custom, &mut g.cover_saved),
                    MediaKind::Icon => (&mut g.icon, &mut g.icon_custom, &mut g.icon_saved),
                };
                if wanted {
                    if saved.is_none()
                        && !self.sgdb_pending.contains(&key)
                        && !self.sgdb_tried.contains(&key)
                    {
                        jobs.push((g.id.clone(), kind));
                    }
                } else if let Some(old) = saved.take() {
                    if *slot != old.path
                        && let Some(current) = slot.take()
                    {
                        covers::remove_cached(&current);
                        forgotten.push(current);
                    }
                    *slot = old.path;
                    *custom = old.custom;
                }
            }
        }
        for p in forgotten {
            self.textures.borrow_mut().forget(&p);
        }
        config::save_library(&self.games);
        for (id, kind) in jobs {
            let Some(info) = self.game(&id).map(|g| covers::GameInfo {
                sgdb_only: true,
                ..self.game_info(g)
            }) else {
                continue;
            };
            self.sgdb_pending.insert(media_key(&id, kind));
            let _ = self.cover_tx.send(CoverJob::Auto {
                game_id: id,
                kind,
                info,
            });
        }
        // Jeux revenus à « aucune image » : l'automatique habituel reprend.
        self.queue_auto_covers();
    }

    /// Supprime les jaquettes automatiques et relance la recherche (changement de format…).
    fn refetch_auto_covers(&mut self) {
        // Jaquettes SteamGridDB : remises comme avant, puis redemandées au nouveau format.
        let all = std::mem::replace(&mut self.settings.sgdb_all_covers, false);
        self.sync_sgdb_all();
        self.settings.sgdb_all_covers = all;
        self.sgdb_tried.clear();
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
        self.sync_sgdb_all();
    }

    // ------------------------------------------------------------ événements

    fn poll_background(&mut self) {
        self.textures.borrow_mut().poll();

        // Recherche interrompue par une erreur : on garde la bibliothèque telle quelle et on
        // débloque le bouton Actualiser.
        let scanned = match &self.scan_rx {
            Some(rx) => match rx.try_recv() {
                Ok(fresh) => Some(fresh),
                Err(std::sync::mpsc::TryRecvError::Empty) => None,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.scan_rx = None;
                    config::log("recherche des jeux interrompue par une erreur");
                    self.notify(
                        NoticeKind::Error,
                        "La recherche des jeux a échoué (détails dans le journal, Paramètres → \
                         À propos). La bibliothèque n'a pas été modifiée.",
                    );
                    None
                }
            },
            None => None,
        };
        // Résultat du scan.
        if let Some(fresh) = scanned {
            self.scan_rx = None;
            // Une intégration a pu être désactivée pendant la recherche (page d'accueil).
            let fresh: Vec<Game> = fresh
                .into_iter()
                .filter(|g| self.settings.integration(g.source).enabled)
                .collect();
            self.games = scan::merge(&self.games, fresh);
            config::save_library(&self.games);
            self.queue_auto_covers();
            self.sync_sgdb_all();
            self.refresh_tray();
        }

        if let Some(rx) = &self.launcher_icons_rx {
            loop {
                match rx.try_recv() {
                    Ok(icons) => self.launcher_icons = icons,
                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        self.launcher_icons_rx = None;
                        break;
                    }
                }
            }
        }

        let checked = match &self.sgdb_rx {
            Some(rx) => match rx.try_recv() {
                Ok(v) => Some(v),
                Err(std::sync::mpsc::TryRecvError::Empty) => None,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.sgdb_rx = None;
                    self.sgdb_status = Some(Err("vérification interrompue, réessaie".into()));
                    None
                }
            },
            None => None,
        };
        if let Some((key, result)) = checked {
            self.sgdb_rx = None;
            if key == self.settings.sgdb_key.trim() {
                let ok = result.is_ok();
                self.sgdb_status = Some(result);
                if ok && std::mem::take(&mut self.sgdb_refresh) {
                    self.refresh_with_sgdb();
                }
            }
        }

        // Commandes de la zone de notification.
        while let Ok(cmd) = self.tray_rx.try_recv() {
            match cmd {
                TrayCommand::Show => self.bring_to_front(),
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
                // Le jeu est fermé : PlayNow revient tout de suite (sans attendre la
                // fermeture du launcher), pour qu'on voie le compte à rebours.
                let other_running = self
                    .sessions
                    .iter()
                    .any(|(k, s)| *k != id && matches!(s.phase, Phase::Waiting | Phase::Playing));
                if self.hidden_for_game && !other_running {
                    if self.settings.restore_on_game_end {
                        self.bring_to_front();
                    }
                    self.hidden_for_game = false;
                }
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
                                "{launcher} reste ouvert : un autre jeu {launcher} est en cours."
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
                        self.bring_to_front();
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
                custom: false,
            } if self.sgdb_pending.remove(&media_key(&game_id, kind)) => {
                self.auto_pending.remove(&media_key(&game_id, kind));
                // Image SteamGridDB : l'ancienne est mise de côté (et non supprimée).
                let wanted = match kind {
                    MediaKind::Cover => self.settings.sgdb_all_covers,
                    MediaKind::Icon => self.settings.sgdb_all_icons,
                };
                let mut forget = None;
                match self.game_mut(&game_id) {
                    Some(g) => {
                        let (slot, custom, saved) = match kind {
                            MediaKind::Cover => {
                                (&mut g.cover, &mut g.cover_custom, &mut g.cover_saved)
                            }
                            MediaKind::Icon => (&mut g.icon, &mut g.icon_custom, &mut g.icon_saved),
                        };
                        if wanted && saved.is_none() {
                            let old = slot.replace(path);
                            *saved = Some(model::SavedCover {
                                path: old.clone(),
                                custom: *custom,
                            });
                            *custom = false;
                            forget = old;
                        } else {
                            covers::remove_cached(&path);
                        }
                    }
                    None => covers::remove_cached(&path),
                }
                // L'ancienne image n'est plus affichée (mais gardée sur le disque).
                if let Some(old) = forget {
                    self.textures.borrow_mut().forget(&old);
                }
                config::save_library(&self.games);
            }
            CoverResult::Applied {
                game_id,
                kind,
                path,
                custom,
            } => {
                self.auto_pending.remove(&media_key(&game_id, kind));
                // Image choisie à la main, ou image SteamGridDB en place (option « toutes les
                // images ») : l'automatique habituel ne la remplace pas.
                let already_custom = self.game(&game_id).is_some_and(|g| match kind {
                    MediaKind::Cover => g.cover_custom || g.cover_saved.is_some(),
                    MediaKind::Icon => g.icon_custom || g.icon_saved.is_some(),
                });
                // Une image choisie à la main n'est jamais écrasée par l'automatique.
                if !custom && already_custom {
                    covers::remove_cached(&path);
                    return;
                }
                self.set_media(&game_id, kind, Some(path), custom);
                if let Some(ed) = self.media.as_mut().filter(|e| e.game_id == game_id) {
                    ed.busy[slot(kind)] = false;
                    ed.error[slot(kind)] = None;
                }
                if custom {
                    let name = self.name_of(&game_id);
                    self.notify(
                        NoticeKind::Success,
                        format!("{} de {name} mise à jour.", kind.label()),
                    );
                }
            }
            CoverResult::Gallery {
                game_id,
                kind,
                images,
            } => {
                if let Some(g) = self
                    .media
                    .as_mut()
                    .filter(|e| e.game_id == game_id)
                    .and_then(|e| e.gallery.as_mut())
                    .filter(|g| g.kind == kind)
                {
                    g.loading = false;
                    match images {
                        Ok(list) if list.is_empty() => {
                            g.error = Some("Aucune image sur SteamGridDB pour ce jeu.".into())
                        }
                        Ok(list) => g.images = list,
                        Err(e) => g.error = Some(capitalize(&e)),
                    }
                }
            }
            CoverResult::NotFound { game_id, kind } => {
                self.auto_pending.remove(&media_key(&game_id, kind));
                let key = media_key(&game_id, kind);
                if self.sgdb_pending.remove(&key) {
                    // Pas d'image SteamGridDB : le jeu garde la sienne.
                    self.sgdb_tried.insert(key);
                    return;
                }
                if let Some(ed) = self.media.as_mut().filter(|e| e.game_id == game_id) {
                    ed.busy[slot(kind)] = false;
                    ed.error[slot(kind)] = Some("Aucune image officielle trouvée.".into());
                }
            }
            CoverResult::Error {
                game_id,
                kind,
                message,
            } => {
                self.auto_pending.remove(&media_key(&game_id, kind));
                if let Some(ed) = self.media.as_mut().filter(|e| e.game_id == game_id) {
                    ed.busy[slot(kind)] = false;
                    ed.error[slot(kind)] = Some(message);
                } else {
                    self.notify(NoticeKind::Error, format!("{} : {message}", kind.label()));
                }
            }
        }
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
                if let Some(g) = self.game(&id).filter(|g| !g.installed) {
                    // Jeu possédé mais pas installé : on ouvre son launcher pour l'installer.
                    let name = g.name.clone();
                    let source = g.source.label();
                    match open_install(&g.launch) {
                        Ok(()) => self.notify(
                            NoticeKind::Info,
                            format!(
                                "Installation de {name} : suis les étapes dans {source}. Le jeu \
                                 deviendra jouable ici au prochain « Actualiser »."
                            ),
                        ),
                        Err(e) => self.notify(
                            NoticeKind::Error,
                            format!("Impossible d'ouvrir {source} pour installer {name} : {e}"),
                        ),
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
                    // Autres jeux du même launcher : s'il y en a un d'ouvert (même lancé
                    // hors de PlayNow), on ne ferme pas le launcher.
                    siblings: self
                        .games
                        .iter()
                        .filter(|g| g.source == game.source && g.id != game.id && g.installed)
                        .filter_map(|g| g.install_dir.clone())
                        .collect(),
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
                self.media = Some(MediaEditor::new(&id));
            }
            Action::OpenFolder(id) => {
                if let Some(dir) = self.game(&id).and_then(|g| g.install_dir.clone()) {
                    let _ = open::that_detached(dir);
                }
            }
            Action::EditManual(id) => {
                if let Some(g) = self.game(&id) {
                    self.manual = Some(ManualEditor::edit(g));
                }
            }
            Action::RemoveManual(id) => {
                self.games
                    .retain(|g| !(g.id == id && g.source == Source::Manual));
                config::save_library(&self.games);
                self.refresh_tray();
            }
            Action::Hide(id) => {
                if !self.settings.hidden_games.contains(&id) {
                    let name = self.name_of(&id);
                    self.settings.hidden_games.push(id);
                    self.notify(
                        NoticeKind::Info,
                        format!(
                            "« {name} » est masqué. Pour le réafficher : « Masqués » dans la \
                             barre de gauche, ou Paramètres → Jeux."
                        ),
                    );
                    self.refresh_tray();
                }
            }
            Action::Unhide(id) => {
                self.settings.hidden_games.retain(|h| *h != id);
                self.refresh_tray();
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
                    icon_colors(&self.settings),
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
        if old.sgdb_all_covers != new.sgdb_all_covers
            || old.sgdb_all_icons != new.sgdb_all_icons
            || old.sgdb_excluded != new.sgdb_excluded
            || old.sgdb_key.trim() != new.sgdb_key.trim()
        {
            self.sgdb_tried.clear();
            self.sync_sgdb_all();
        }
        if old.cover_format != new.cover_format {
            self.refetch_auto_covers();
        } else if !old.auto_covers && new.auto_covers {
            self.auto_tried.clear();
            self.queue_auto_covers();
        }
        if old.hidden_games != new.hidden_games {
            self.refresh_tray();
        }
        let enabled = |s: &Settings| {
            Source::ALL.map(|src| (s.integration(src).enabled, s.integration(src).show_owned))
        };
        let keys = |s: &Settings| {
            (
                s.steam_api_key.trim().to_string(),
                s.itch_api_key.trim().to_string(),
            )
        };
        if enabled(&old) != enabled(&new) || keys(&old) != keys(&new) {
            self.start_scan();
        }

        config::save_settings(&self.settings);
        self.saved_settings = self.settings.clone();
    }

    /// Jeu compté et affiché dans la bibliothèque (ni masqué, ni non installé filtré).
    fn listed(&self, g: &Game) -> bool {
        !self.is_hidden(&g.id) && (g.installed || self.settings.show_uninstalled)
    }

    fn is_hidden(&self, id: &str) -> bool {
        self.settings.hidden_games.iter().any(|h| h == id)
    }

    /// Nombre de jeux masqués encore présents dans la bibliothèque.
    fn hidden_count(&self) -> usize {
        self.games.iter().filter(|g| self.is_hidden(&g.id)).count()
    }

    /// Jeux visibles avec le filtre, la recherche et le tri actuels.
    fn visible(&self, filter: Filter) -> Vec<usize> {
        let q = self.search.trim().to_lowercase();
        let mut idx: Vec<usize> = self
            .games
            .iter()
            .enumerate()
            .filter(|(_, g)| {
                g.source != Source::Manual || self.settings.integration(Source::Manual).enabled
            })
            .filter(|(_, g)| (filter == Filter::Hidden) == self.is_hidden(&g.id))
            .filter(|(_, g)| {
                filter == Filter::Hidden || g.installed || self.settings.show_uninstalled
            })
            .filter(|(_, g)| match filter {
                Filter::All | Filter::Hidden => true,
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
        // Jeux installés d'abord (tri stable : l'ordre choisi est gardé dans chaque groupe).
        idx.sort_by_key(|&i| !self.games[i].installed);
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
            self.ensure_logo();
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
            let search_id = ui.scope_id().with("recherche-jeux");
            // Place laissée aux boutons de droite (navigation, actualiser, affichage, tri).
            let mut reserved = 450.0;
            if self.view == View::Library {
                reserved += 330.0;
                if self.games.iter().any(|g| !g.installed) {
                    reserved += 40.0;
                }
            }
            let search_w = (ui.available_width() - reserved).clamp(150.0, 280.0);
            let search = ui.add(
                egui::TextEdit::singleline(&mut self.search)
                    .id(search_id)
                    .hint_text(format!("{}   Rechercher un jeu…", icons::SEARCH))
                    .desired_width(search_w)
                    .min_size(vec2(search_w, BAR_H))
                    .align(Align2::LEFT_CENTER)
                    .margin(vec2(12.0, 0.0)),
            );
            if search.changed() {
                self.view = View::Library;
            }
            // Raccourcis : Ctrl+F pour chercher, Échap pour effacer, Entrée pour lancer le
            // seul jeu trouvé.
            let no_popup =
                self.media.is_none() && self.manual.is_none() && self.companions_for.is_none();
            if no_popup && ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::F)) {
                ui.memory_mut(|m| m.request_focus(search_id));
                self.view = View::Library;
            }
            if no_popup && ui.input(|i| i.key_pressed(egui::Key::F5)) {
                self.start_scan();
            }
            if search.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.search.clear();
                search.surrender_focus();
            }
            if search.lost_focus()
                && ui.input(|i| i.key_pressed(egui::Key::Enter))
                && !self.search.trim().is_empty()
            {
                let found = self.visible(Filter::All);
                if let [only] = found.as_slice() {
                    let id = self.games[*only].id.clone();
                    self.apply(Action::Launch(id));
                }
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
                // Bouton Actualiser : l'icône tourne pendant la relecture des launchers (au
                // moins un tour, même si elle est très rapide).
                let now = ui.input(|i| i.time);
                // Un tour = 0,8 s ; on ajoute des tours entiers pour que l'icône ne saute pas.
                if self.scan_rx.is_some() && self.spin_until < now + 0.2 {
                    self.spin_until = self.spin_until.max(now) + 0.8;
                }
                let spinning = now < self.spin_until;
                let (rect, resp) = ui.allocate_exact_size(vec2(BAR_H, BAR_H), Sense::click());
                if resp.hovered() {
                    ui.painter().rect_filled(
                        rect,
                        CornerRadius::same(p().radius.min(8)),
                        p().button,
                    );
                }
                let angle = if spinning {
                    ui.ctx().request_repaint();
                    ((self.spin_until - now) * -std::f64::consts::TAU * 1.25) as f32
                } else {
                    0.0
                };
                paint_refresh(
                    ui.painter(),
                    rect.center(),
                    if spinning { p().accent } else { p().text },
                    angle,
                );
                let resp = resp
                    .on_hover_text(
                        "Actualiser : relire les launchers (jeux installés ou désinstallés) — F5",
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                if resp.clicked() && self.scan_rx.is_none() {
                    self.spin_until = now + 0.8;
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
                    // Filtre « Installés / Tous », dès qu'il y a des jeux non installés.
                    if self.games.iter().any(|g| !g.installed) {
                        ui.add_space(8.0);
                        let on = self.settings.show_uninstalled;
                        let (rect, resp) =
                            ui.allocate_exact_size(vec2(BAR_H, BAR_H), Sense::click());
                        let radius = CornerRadius::same(8);
                        if on {
                            ui.painter()
                                .rect_filled(rect, radius, p().accent.gamma_multiply(0.22));
                        } else {
                            ui.painter().rect_filled(
                                rect,
                                radius,
                                if resp.hovered() { p().button_hover } else { p().button },
                            );
                        }
                        paint_icon(
                            ui.painter(),
                            rect.center(),
                            icons::DOWNLOAD,
                            16.0,
                            if on { p().accent } else { p().muted },
                        );
                        let tip = if on {
                            "Jeux non installés affichés (cliquer pour ne voir que les jeux installés)"
                        } else {
                            "Seulement les jeux installés (cliquer pour afficher aussi les jeux possédés non installés)"
                        };
                        if resp
                            .on_hover_text(tip)
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            self.settings.show_uninstalled = !on;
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
                let icons = self.source_textures();
                for s in self
                    .settings
                    .sources()
                    .into_iter()
                    .filter(|s| s.available())
                {
                    let enabled = self.settings.integration(s).enabled;
                    if sidebar_source(ui, current == Some(s), s, None, enabled, &icons).clicked() {
                        self.view = View::Integrations(Some(s));
                    }
                }
            }
        }
    }

    fn sidebar_library(&mut self, ui: &mut egui::Ui) {
        side_title(ui, "BIBLIOTHÈQUE");
        let shown = |g: &&Game| self.listed(g);
        let total = self.games.iter().filter(shown).count();
        let recent = self
            .games
            .iter()
            .filter(shown)
            .filter(|g| g.last_played.is_some())
            .count();
        let hidden = self.hidden_count();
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
        if hidden > 0
            && sidebar_item(
                ui,
                self.filter == Filter::Hidden,
                Some(icons::EYE_OFF),
                "Masqués",
                Some(hidden),
                p().muted,
            )
            .clicked()
        {
            self.filter = Filter::Hidden;
        }
        if hidden == 0 && self.filter == Filter::Hidden {
            self.filter = Filter::All;
        }
        // Jeux possédés non installés : affichés ou non, en un clic.
        let missing = self
            .games
            .iter()
            .filter(|g| !g.installed && !self.is_hidden(&g.id))
            .count();
        if missing > 0 {
            sidebar_switch(
                ui,
                icons::DOWNLOAD,
                "Non installés",
                missing,
                &mut self.settings.show_uninstalled,
            )
            .on_hover_text("Afficher aussi les jeux possédés mais pas installés");
        }
        ui.add_space(14.0);
        side_title(ui, "SOURCES");
        let icons = self.source_textures();
        for s in self.settings.sources() {
            let n = self
                .games
                .iter()
                .filter(|g| g.source == s && self.listed(g))
                .count();
            if n == 0 || !self.settings.integration(s).enabled {
                continue;
            }
            let f = Filter::Source(s);
            if sidebar_source(ui, self.filter == f, s, Some(n), true, &icons).clicked() {
                self.filter = f;
            }
        }
        if self.games.is_empty() && self.scan_rx.is_none() {
            ui.label(RichText::new("Aucune source active.").color(p().muted));
        }
        ui.add_space(10.0);
        if self.settings.integration(Source::Manual).enabled
            && sidebar_item(
                ui,
                false,
                Some(icons::PLUS),
                "Ajouter un jeu",
                None,
                p().accent,
            )
            .on_hover_text("Ajouter n'importe quel programme, script ou émulateur")
            .clicked()
        {
            self.manual = Some(ManualEditor::new_game(None));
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
                        for s in self.settings.sources() {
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
                            Filter::Hidden => ("Jeux masqués".to_string(), p().muted),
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
            let name_color = if game.installed { p().text } else { p().muted };
            let mut job =
                LayoutJob::simple_singleline(game.name.clone(), fonts::semibold(13.5), name_color);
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
                if game.installed {
                    play_button(painter, right - vec2(12.0, 0.0), 12.0);
                } else {
                    install_button(painter, right - vec2(12.0, 0.0), 12.0);
                }
            } else if !game.installed {
                painter.text(
                    right,
                    Align2::RIGHT_CENTER,
                    "NON INSTALLÉ",
                    FontId::proportional(11.5),
                    p().muted,
                );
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
            let hidden = self.is_hidden(&game.id);
            resp.context_menu(|ui| game_menu(ui, game, session.is_some(), hidden, actions));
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
            let r = (w / 160.0).clamp(0.6, 1.2) * 28.0 * (0.85 + 0.15 * anim);
            if game.installed {
                play_button(painter, cover.center(), r);
            } else {
                install_button(painter, cover.center(), r);
            }
        } else if !game.installed {
            // Jeu possédé mais pas installé : jaquette atténuée et pastille « à installer ».
            let veil = if p().dark {
                Color32::from_black_alpha(150)
            } else {
                Color32::from_white_alpha(150)
            };
            painter.rect_filled(cover, CornerRadius::same(p().radius), veil);
            let r = (w / 160.0).clamp(0.7, 1.0) * 13.0;
            let c = cover.right_top() + vec2(-r - 7.0, r + 7.0);
            painter.circle_filled(c, r + 1.5, Color32::from_black_alpha(90));
            painter.circle_filled(c, r, p().panel);
            paint_icon(painter, c, icons::DOWNLOAD, r * 1.1, p().muted);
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
        let name_color = if game.installed { p().text } else { p().muted };
        let mut job = LayoutJob::simple_singleline(game.name.clone(), name_font, name_color);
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
        let hidden = self.is_hidden(&game.id);
        resp.context_menu(|ui| game_menu(ui, game, session.is_some(), hidden, actions));
    }

    // ------------------------------------------------------------ sélecteur de jaquette

    // ------------------------------------------------------------ jaquette et icône

    /// Fenêtre « Jaquette et icône » : aperçu, taille, et les boutons de Playnite
    /// (fichier, image collée, lien, Google Images, retirer) + automatique.
    fn media_window(&mut self, ctx: &egui::Context) {
        // Fichiers choisis dans le sélecteur du système.
        while let Ok((id, kind, path)) = self.file_rx.try_recv() {
            self.apply_media(&id, kind, path.to_string_lossy().into_owned());
        }
        let Some(mut ed) = self.media.take() else {
            return;
        };
        let Some(game) = self.game(&ed.game_id).cloned() else {
            return;
        };
        let mut open = true;
        let mut todo: Vec<(MediaKind, MediaAction)> = Vec::new();
        // Fichiers glissés sur la fenêtre : posés sur la case sous la souris.
        let dropped: Vec<std::path::PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .collect()
        });
        let hovering_files = ctx.input(|i| !i.raw.hovered_files.is_empty());
        let pointer = ctx.input(|i| i.pointer.hover_pos());
        let mut drop_on: Option<MediaKind> = None;

        let sgdb_key = self.settings.sgdb_key.trim().to_string();
        let frame_nr = ctx.cumulative_frame_nr();
        if ed.opened_frame == 0 {
            ed.opened_frame = frame_nr;
        }
        let window = egui::Window::new(format!("Jaquette et icône — {}", game.name))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 14.0;
                    for kind in [MediaKind::Icon, MediaKind::Cover] {
                        let i = slot(kind);
                        let (path, custom) = match kind {
                            MediaKind::Cover => (game.cover.clone(), game.cover_custom),
                            MediaKind::Icon => (game.icon.clone(), game.icon_custom),
                        };
                        let texture = path
                            .as_ref()
                            .and_then(|p| self.textures.borrow_mut().get(p).cloned());
                        egui::Frame::new()
                            .fill(p().section)
                            .stroke(Stroke::new(1.0, p().button))
                            .corner_radius(CornerRadius::same(12))
                            .inner_margin(egui::Margin::same(14))
                            .show(ui, |ui| ui.vertical(|ui| {
                                const W: f32 = 260.0;
                                ui.set_width(W);
                                // En-tête : type d'image et origine.
                                ui.horizontal(|ui| {
                                    ui.label(fonts_label(kind.label()));
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            let origin = match (&texture, custom) {
                                                (None, _) => "Aucune",
                                                (Some(_), true) => "Choisie",
                                                (Some(_), false) => "Automatique",
                                            };
                                            ui.label(
                                                RichText::new(origin).size(12.0).color(p().muted),
                                            );
                                        },
                                    );
                                });
                                ui.add_space(6.0);

                                // Aperçu (même hauteur pour les deux cases).
                                let (rect, _) =
                                    ui.allocate_exact_size(vec2(W, 300.0), Sense::hover());
                                let over = hovering_files
                                    && pointer.is_some_and(|p| rect.contains(p));
                                if pointer.is_some_and(|p| rect.contains(p)) && !dropped.is_empty()
                                {
                                    drop_on = Some(kind);
                                }
                                let radius = CornerRadius::same(10);
                                ui.painter().rect_filled(rect, radius, p().card);
                                let inner = match kind {
                                    MediaKind::Icon => {
                                        Rect::from_center_size(rect.center(), vec2(160.0, 160.0))
                                    }
                                    MediaKind::Cover => rect.shrink(10.0),
                                };
                                if ed.busy[i] {
                                    egui::Spinner::new().size(24.0).paint_at(
                                        ui,
                                        Rect::from_center_size(rect.center(), vec2(24.0, 24.0)),
                                    );
                                } else if let Some(t) = &texture {
                                    paint_texture_fit(ui, inner, t, 8);
                                } else {
                                    paint_icon(
                                        ui.painter(),
                                        rect.center() - vec2(0.0, 12.0),
                                        icons::IMAGE,
                                        30.0,
                                        p().muted,
                                    );
                                    ui.painter().text(
                                        rect.center() + vec2(0.0, 18.0),
                                        Align2::CENTER_CENTER,
                                        "Glisse une image ici",
                                        FontId::proportional(12.5),
                                        p().muted,
                                    );
                                }
                                if over {
                                    ui.painter().rect_stroke(
                                        rect,
                                        radius,
                                        Stroke::new(2.0, p().accent),
                                        StrokeKind::Inside,
                                    );
                                }
                                // Taille réelle du fichier (l'image affichée est réduite).
                                let size = path
                                    .as_ref()
                                    .filter(|_| texture.is_some())
                                    .and_then(|p| image::image_dimensions(p).ok())
                                    .map(|(w, h)| format!("{w} × {h} px"))
                                    .unwrap_or_default();
                                ui.add_space(4.0);
                                ui.vertical_centered(|ui| {
                                    ui.label(RichText::new(size).size(12.0).color(p().muted));
                                });
                                ui.add_space(6.0);

                                // Actions.
                                let half = (W - ui.spacing().item_spacing.x) / 2.0;
                                let btn = |ui: &mut egui::Ui, icon: &str, text: &str, tip: &str| {
                                    ui.add_sized(
                                        [half, 30.0],
                                        egui::Button::new(format!("{icon}  {text}")),
                                    )
                                    .on_hover_text(tip)
                                };
                                ui.horizontal(|ui| {
                                    let tip = match kind {
                                        MediaKind::Icon => {
                                            "Une image, ou un programme (.exe) pour reprendre son icône"
                                        }
                                        MediaKind::Cover => "Une image de ton ordinateur",
                                    };
                                    if btn(ui, icons::FOLDER, "Fichier…", tip).clicked() {
                                        todo.push((kind, MediaAction::File));
                                    }
                                    if btn(
                                        ui,
                                        icons::CLIPBOARD,
                                        "Coller",
                                        "Une image copiée (clic droit → « Copier l'image »), \
                                         ou un lien d'image copié",
                                    )
                                    .clicked()
                                    {
                                        todo.push((kind, MediaAction::Paste));
                                    }
                                });
                                ui.horizontal(|ui| {
                                    if btn(
                                        ui,
                                        icons::WAND,
                                        "Automatique",
                                        "Reprendre l'image officielle (launcher, jeu, Steam)",
                                    )
                                    .clicked()
                                    {
                                        todo.push((kind, MediaAction::Auto));
                                    }
                                    let can_remove = texture.is_some();
                                    if ui
                                        .add_enabled_ui(can_remove, |ui| {
                                            btn(ui, icons::TRASH, "Retirer", "Ne plus afficher d'image")
                                        })
                                        .inner
                                        .clicked()
                                    {
                                        todo.push((kind, MediaAction::Remove));
                                    }
                                });
                                ui.horizontal(|ui| {
                                    let has_key = !sgdb_key.is_empty();
                                    let tip = if has_key {
                                        "Choisir parmi les images de SteamGridDB"
                                    } else {
                                        "Ajoute ta clé SteamGridDB dans Paramètres → Apparence"
                                    };
                                    let r = ui
                                        .add_enabled_ui(has_key, |ui| {
                                            ui.add_sized(
                                                [half, 30.0],
                                                egui::Button::new(format!(
                                                    "{}  SteamGridDB",
                                                    icons::GRID
                                                )),
                                            )
                                        })
                                        .inner;
                                    if r.on_hover_text(tip).on_disabled_hover_text(tip).clicked() {
                                        todo.push((kind, MediaAction::Gallery));
                                    }
                                    if btn(
                                        ui,
                                        icons::GLOBE,
                                        "Google Images",
                                        &format!(
                                            "Ouvre « \"{}\" {} » dans ton navigateur. Clic droit \
                                             sur l'image voulue → « Copier l'image », puis « Coller ».",
                                            game.cover_query(),
                                            kind.search_word()
                                        ),
                                    )
                                    .clicked()
                                    {
                                        let _ = open::that_detached(covers::google_images_url(
                                            &game.cover_query(),
                                            kind,
                                        ));
                                    }
                                });
                                ui.add_space(2.0);
                                ui.horizontal(|ui| {
                                    let field_w = W - 38.0 - ui.spacing().item_spacing.x;
                                    let r = ui.add_sized(
                                        [field_w, 28.0],
                                        egui::TextEdit::singleline(&mut ed.link[i])
                                            .hint_text(format!("{}  Lien d'une image", icons::LINK)),
                                    );
                                    let enter = r.lost_focus()
                                        && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                    let ok = filled_icon_button(
                                        ui,
                                        icons::CHECK,
                                        vec2(38.0, 28.0),
                                        !ed.link[i].trim().is_empty(),
                                    )
                                    .on_hover_text("Utiliser ce lien");
                                    if (ok.clicked() || enter) && !ed.link[i].trim().is_empty() {
                                        todo.push((kind, MediaAction::Link));
                                    }
                                });
                                if let Some(err) = &ed.error[i] {
                                    ui.add_space(2.0);
                                    ui.label(RichText::new(err).size(12.0).color(p().orange));
                                }
                            }));
                    }
                });
                ui.add_space(8.0);
                hint(
                    ui,
                    "Google Images : clic droit sur l'image voulue → « Copier l'image », puis \
                     « Coller » ici. On peut aussi glisser un fichier sur une case.",
                );
            });
        // Galerie SteamGridDB (par-dessus la fenêtre).
        let gallery_was_open = ed.gallery.is_some();
        let gallery_rect = self.gallery_window(ctx, &mut ed, &game);
        // Clic en dehors de la fenêtre (et de la galerie) ou Échap : on ferme.
        if let Some(w) = window {
            let outside = popup_dismissed(ctx, w.response.rect, ed.opened_frame);
            let in_gallery = gallery_rect.is_some_and(|r| {
                ctx.input(|i| i.pointer.interact_pos())
                    .is_some_and(|p| r.contains(p))
            });
            if outside && !in_gallery && !gallery_was_open {
                open = false;
            }
        }

        if let (Some(kind), Some(path)) = (drop_on, dropped.first()) {
            ed.busy[slot(kind)] = true;
            ed.error[slot(kind)] = None;
            self.apply_media(&game.id, kind, path.to_string_lossy().into_owned());
        }
        for (kind, action) in todo {
            let id = game.id.clone();
            let i = slot(kind);
            ed.error[i] = None;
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
                MediaAction::Paste => {
                    let stamp = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map_or(0, |d| d.as_millis());
                    let tmp = config::covers_dir().join(format!("colle-{stamp}.png"));
                    match crate::clipboard::read(&tmp) {
                        Ok(crate::clipboard::Pasted::Image(path)) => {
                            ed.busy[i] = true;
                            self.apply_media(&id, kind, path);
                        }
                        Ok(crate::clipboard::Pasted::Source(source)) => {
                            ed.busy[i] = true;
                            self.apply_media(&id, kind, source);
                        }
                        Err(e) => ed.error[i] = Some(capitalize(&e)),
                    }
                }
                MediaAction::Link => {
                    let text = std::mem::take(&mut ed.link[i]);
                    match crate::clipboard::source(&text) {
                        Some(source) => {
                            ed.busy[i] = true;
                            self.apply_media(&id, kind, source);
                        }
                        None => {
                            ed.link[i] = text;
                            ed.error[i] = Some(
                                "Ce n'est pas un lien d'image (https://…) ni un fichier.".into(),
                            );
                        }
                    }
                }
                // Marquée « choisie » pour que l'automatique ne la remette pas.
                MediaAction::Remove => self.set_media(&id, kind, None, true),
                MediaAction::Gallery => {
                    ed.gallery = Some(Gallery {
                        kind,
                        loading: true,
                        images: Vec::new(),
                        error: None,
                        opened_frame: ctx.cumulative_frame_nr(),
                    });
                    let key = self.settings.sgdb_key.trim().to_string();
                    let info = self.game(&id).map(|g| covers::GameInfo {
                        sgdb_key: Some(key.clone()),
                        ..self.game_info(g)
                    });
                    if let Some(info) = info {
                        let _ = self.cover_tx.send(CoverJob::Gallery {
                            game_id: id.clone(),
                            kind,
                            info,
                        });
                    }
                }
                MediaAction::Auto => {
                    if let Some(g) = self.game_mut(&id) {
                        match kind {
                            MediaKind::Cover => g.cover_custom = false,
                            MediaKind::Icon => g.icon_custom = false,
                        }
                    }
                    ed.busy[i] = true;
                    self.auto_media(&id, kind);
                }
            }
        }
        if open {
            self.media = Some(ed);
        }
    }

    /// Galerie SteamGridDB : miniatures à cliquer. Renvoie le cadre de la fenêtre.
    fn gallery_window(
        &mut self,
        ctx: &egui::Context,
        ed: &mut MediaEditor,
        game: &Game,
    ) -> Option<Rect> {
        let g = ed.gallery.take()?;
        let mut open = true;
        let mut chosen: Option<String> = None;
        let (cell, title) = match g.kind {
            MediaKind::Cover => {
                let w = 120.0;
                (
                    vec2(w, w * self.settings.cover_format.aspect()),
                    "Jaquettes",
                )
            }
            MediaKind::Icon => (vec2(84.0, 84.0), "Icônes"),
        };
        let resp = egui::Window::new(format!("SteamGridDB — {title} de {}", game.name))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(640.0)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                ui.set_width(640.0);
                if g.loading {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Recherche sur SteamGridDB…");
                    });
                    return;
                }
                if let Some(err) = &g.error {
                    ui.label(RichText::new(err).color(p().orange));
                    return;
                }
                hint(ui, "Clique sur une image pour l'utiliser.");
                ui.add_space(6.0);
                egui::ScrollArea::vertical()
                    .max_height(460.0)
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                            for img in &g.images {
                                let (rect, r) = ui.allocate_exact_size(cell, Sense::click());
                                let radius = CornerRadius::same(8);
                                ui.painter().rect_filled(rect, radius, p().card);
                                let thumb = std::path::PathBuf::from(&img.thumb);
                                let tex = self.textures.borrow_mut().get(&thumb).cloned();
                                match tex {
                                    Some(t) => paint_texture_fit(ui, rect.shrink(4.0), &t, 6),
                                    None => {
                                        egui::Spinner::new().size(16.0).paint_at(
                                            ui,
                                            Rect::from_center_size(rect.center(), vec2(16.0, 16.0)),
                                        );
                                        ui.ctx().request_repaint_after(Duration::from_millis(200));
                                    }
                                }
                                if r.hovered() {
                                    ui.painter().rect_stroke(
                                        rect,
                                        radius,
                                        Stroke::new(2.0, p().accent),
                                        StrokeKind::Inside,
                                    );
                                }
                                let r = r
                                    .on_hover_text(format!("{} × {} px", img.width, img.height))
                                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                                if r.clicked() {
                                    chosen = Some(img.url.clone());
                                }
                            }
                        });
                    });
            });
        let rect = resp.as_ref().map(|r| r.response.rect);
        if let Some(r) = rect
            && popup_dismissed(ctx, r, g.opened_frame)
        {
            open = false;
        }
        if let Some(url) = chosen {
            let kind = g.kind;
            let i = slot(kind);
            ed.busy[i] = true;
            ed.error[i] = None;
            self.apply_media(&game.id, kind, url);
            open = false;
        }
        if open {
            ed.gallery = Some(g);
        } else {
            // On ne garde pas les miniatures en mémoire.
            for img in &g.images {
                self.textures
                    .borrow_mut()
                    .forget(std::path::Path::new(&img.thumb));
            }
        }
        rect
    }

    /// Applique une image choisie (fichier, lien, image collée) ; le travail se fait en
    /// arrière-plan.
    fn apply_media(&mut self, id: &str, kind: MediaKind, source: String) {
        if let Some(ed) = self.media.as_mut().filter(|e| e.game_id == id) {
            ed.busy[slot(kind)] = true;
        }
        let _ = self.cover_tx.send(CoverJob::Apply {
            game_id: id.to_string(),
            kind,
            source,
        });
    }

    // ------------------------------------------------------------ paramètres

    fn settings_view(&mut self, ui: &mut egui::Ui, page: SettingsPage) {
        page_title(ui, page.label());
        let tray_ok = self.tray.is_some();
        let sgdb_status = self.sgdb_status.clone();
        let sgdb_checking = self.sgdb_rx.is_some();
        let mut sgdb_check = false;
        // Jeux masqués encore dans la bibliothèque : (identifiant, nom, source).
        let mut hidden_games: Vec<(String, String, Source)> = self
            .games
            .iter()
            .filter(|g| self.is_hidden(&g.id))
            .map(|g| (g.id.clone(), g.name.clone(), g.source))
            .collect();
        hidden_games.sort_by_key(|h| h.1.to_lowercase());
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
                group(ui, "Jeux masqués", |ui| {
                    if hidden_games.is_empty() {
                        hint(
                            ui,
                            "Aucun jeu masqué. Clic droit sur un jeu → « Masquer » pour le retirer \
                             de la bibliothèque sans le désinstaller.",
                        );
                        return;
                    }
                    hint(
                        ui,
                        "Ces jeux n'apparaissent plus dans la bibliothèque ni dans la recherche. \
                         On les retrouve aussi dans « Masqués », dans la barre de gauche.",
                    );
                    ui.add_space(4.0);
                    for (id, name, source) in &hidden_games {
                        ui.horizontal(|ui| {
                            ui.label(fonts_label(name));
                            ui.label(RichText::new(source.label()).size(12.0).color(p().muted));
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui.button(format!("{}   Afficher", icons::EYE)).clicked() {
                                        s.hidden_games.retain(|h| h != id);
                                    }
                                },
                            );
                        });
                    }
                    if hidden_games.len() > 1 {
                        ui.add_space(4.0);
                        if ui.button("Tout afficher").clicked() {
                            s.hidden_games.clear();
                        }
                    }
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
                group(ui, "SteamGridDB", |ui| {
                    hint(
                        ui,
                        "Facultatif : avec une clé gratuite, PlayNow va chercher sur SteamGridDB les \
                         jaquettes et icônes des jeux qui n'en ont pas d'officielle (Riot, Battle.net, \
                         jeux ajoutés à la main…), et tu peux y choisir une image dans « Jaquette et \
                         icône ».",
                    );
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("1.").strong());
                        if ui
                            .button(format!("{}  Se connecter et créer ma clé", icons::GLOBE))
                            .on_hover_text(
                                "Ouvre SteamGridDB : connexion avec ton compte Steam, puis \
                                 « Generate API Key ».",
                            )
                            .clicked()
                        {
                            let _ = open::that_detached(crate::sgdb::KEY_PAGE);
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("2.").strong());
                        ui.label("Copie la clé affichée, puis :");
                        if ui
                            .button(format!("{}  Coller ma clé", icons::CLIPBOARD))
                            .clicked()
                            && let Ok(mut cb) = arboard::Clipboard::new()
                            && let Ok(text) = cb.get_text()
                        {
                            s.sgdb_key = text.trim().to_string();
                            sgdb_check = true;
                        }
                    });
                    ui.horizontal(|ui| {
                        let r = ui.add(
                            egui::TextEdit::singleline(&mut s.sgdb_key)
                                .hint_text("Clé d'API SteamGridDB")
                                .password(true)
                                .desired_width(320.0),
                        );
                        if r.lost_focus() && !s.sgdb_key.trim().is_empty() {
                            sgdb_check = true;
                        }
                        if ui
                            .add_enabled(
                                !s.sgdb_key.trim().is_empty(),
                                egui::Button::new("Vérifier"),
                            )
                            .clicked()
                        {
                            sgdb_check = true;
                        }
                        if !s.sgdb_key.is_empty()
                            && ui
                                .button(icons::TRASH)
                                .on_hover_text("Retirer la clé")
                                .clicked()
                        {
                            s.sgdb_key.clear();
                        }
                    });
                    let (text, color) = if s.sgdb_key.trim().is_empty() {
                        (
                            "Aucune clé : SteamGridDB n'est pas utilisé.".to_string(),
                            p().muted,
                        )
                    } else if sgdb_checking {
                        ("Vérification…".to_string(), p().muted)
                    } else {
                        match &sgdb_status {
                            Some(Ok(())) => (
                                format!("{}  Clé valide : SteamGridDB est utilisé.", icons::CHECK),
                                p().green,
                            ),
                            Some(Err(e)) => (capitalize(e), p().orange),
                            None => ("Clé non vérifiée.".to_string(), p().muted),
                        }
                    };
                    ui.label(RichText::new(text).size(12.5).color(color));
                    ui.add_space(8.0);
                    let has_key = !s.sgdb_key.trim().is_empty();
                    ui.add_enabled_ui(has_key, |ui| {
                        ui.checkbox(
                            &mut s.sgdb_all_covers,
                            "Remplacer toutes les jaquettes par celles de SteamGridDB",
                        );
                        ui.checkbox(
                            &mut s.sgdb_all_icons,
                            "Remplacer aussi toutes les icônes par celles de SteamGridDB",
                        );
                        hint(
                            ui,
                            "L'image la plus populaire de chaque jeu, y compris à la place des \
                             images officielles ou choisies à la main. Décocher remet les \
                             jaquettes ou les icônes d'avant.",
                        );
                        ui.add_space(6.0);
                        ui.label("Intégrations qui reçoivent des images SteamGridDB :");
                        ui.horizontal_wrapped(|ui| {
                            for source in Source::ALL.into_iter().filter(|x| x.available()) {
                                let mut on = !s.sgdb_excluded.contains(&source);
                                if ui.checkbox(&mut on, source.label()).changed() {
                                    if on {
                                        s.sgdb_excluded.retain(|x| *x != source);
                                    } else {
                                        s.sgdb_excluded.push(source);
                                    }
                                }
                            }
                        });
                        hint(
                            ui,
                            "Vaut aussi pour les jeux sans jaquette officielle. Le bouton \
                             SteamGridDB de « Jaquette et icône » reste disponible pour tous.",
                        );
                    });
                });
            }
            SettingsPage::Covers => {
                let mut missing = false;
                let mut refetch = false;
                group(ui, "Attribution automatique", |ui| {
                    ui.checkbox(
                        &mut s.auto_covers,
                        "Donner une jaquette et une icône officielles à chaque nouveau jeu",
                    );
                    hint(
                        ui,
                        "Sans clé ni compte, uniquement des images officielles. Jaquette : image fournie \
                         par le launcher, cache du client Steam (sur ton disque), puis images officielles \
                         de Steam (aussi pour les jeux Epic, GOG… présents sur Steam). Icône : fichier du \
                         launcher, icône de l'exécutable du jeu, puis icône Steam. Avec une clé \
                         SteamGridDB (Paramètres → Apparence), les jeux sans image officielle \
                         reçoivent aussi une jaquette de SteamGridDB.",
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
                        "Les images que tu as choisies toi-même ne sont jamais remplacées. Pour changer \
                         l'image d'un jeu : clic droit → Jaquette et icône… (fichier, image collée ou lien).",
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
                        if ui.button(format!("{}  Ouvrir le dossier", icons::FOLDER)).clicked() {
                            let _ = open::that_detached(config::data_dir());
                        }
                        if ui
                            .button(format!("{}  Ouvrir le journal", icons::FILE))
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
        if sgdb_check {
            self.sgdb_refresh = true;
            self.check_sgdb_key();
        }
    }

    /// Vérifie la clé SteamGridDB en arrière-plan.
    fn check_sgdb_key(&mut self) {
        let key = self.settings.sgdb_key.trim().to_string();
        let (tx, rx) = channel();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let agent = crate::covers::make_agent();
            let _ = tx.send((key.clone(), crate::sgdb::check_key(&agent, &key)));
            ctx.request_repaint();
        });
        self.sgdb_rx = Some(rx);
    }

    /// Clé SteamGridDB valide : les jaquettes composées et les images manquantes sont
    /// cherchées à nouveau.
    fn refresh_with_sgdb(&mut self) {
        let mut forgotten = Vec::new();
        for g in &mut self.games {
            if !g.cover_custom
                && let Some(p) = g.cover.clone().filter(|p| covers::is_composed(p))
            {
                g.cover = None;
                forgotten.push(p);
            }
        }
        for p in forgotten {
            self.textures.borrow_mut().forget(&p);
            covers::remove_cached(&p);
        }
        self.auto_tried.clear();
        config::save_library(&self.games);
        self.queue_auto_covers();
    }

    fn integrations_view(&mut self, ui: &mut egui::Ui, source: Source) {
        let icons = self.source_textures();
        {
            {
                let count = self
                    .games
                    .iter()
                    .filter(|g| g.source == source && g.installed)
                    .count();
                let missing = self
                    .games
                    .iter()
                    .filter(|g| g.source == source && !g.installed)
                    .count();
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(40.0, 40.0), Sense::hover());
                    source_icon(ui, r, source, &icons);
                    ui.add_space(4.0);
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
                        format!("{count} jeu(x) installé(s) importé(s).")
                    };
                    hint(ui, &status);
                });
                if source.supports_owned() {
                    self.owned_group(ui, source, missing);
                }
                if source == Source::Riot {
                    self.porofessor_group(ui);
                }
                if source == Source::Manual {
                    let mut add = false;
                    group(ui, "Jeux ajoutés à la main", |ui| {
                        if ui
                            .button(format!("{}  Ajouter un jeu…", icons::PLUS))
                            .clicked()
                        {
                            add = true;
                        }
                        hint(
                            ui,
                            "On peut aussi glisser un programme sur la bibliothèque. Pour \
                             modifier ou retirer un jeu : clic droit dessus.",
                        );
                    });
                    if add {
                        self.manual = Some(ManualEditor::new_game(None));
                    }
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

    /// Jeux possédés non installés d'une intégration (bêta) : option, clés d'API, explications.
    fn owned_group(&mut self, ui: &mut egui::Ui, source: Source, missing: usize) {
        let enabled = self.settings.integration(source).enabled;
        let name = source.label();
        let s = &mut self.settings;
        group(ui, "Jeux possédés non installés (bêta)", |ui| {
            ui.add_enabled_ui(enabled, |ui| {
                let integ = s.integration_mut(source);
                ui.checkbox(
                    &mut integ.show_owned,
                    "Afficher aussi les jeux possédés mais pas installés",
                );
                let on = integ.show_owned;
                let how = match source {
                    Source::Steam => {
                        "Liste officielle de Steam pour le compte connecté à Steam sur cet ordinateur. \
                         Il faut une clé d'API Steam (gratuite) ; elle reste sur ton ordinateur. \
                         Si rien n'apparaît, rends publics les détails des jeux de ton profil Steam."
                    }
                    Source::Itch => {
                        "Jeux du compte connecté à l'application itch. Sans l'application, \
                         colle une clé d'API itch.io (elle reste sur ton ordinateur)."
                    }
                    Source::Gog => "Jeux du compte connecté à GOG Galaxy (Galaxy doit être installé).",
                    Source::Epic => {
                        "Jeux du compte connecté au launcher Epic, d'après son catalogue en cache \
                         (le launcher doit être installé et avoir été ouvert)."
                    }
                    Source::Heroic => {
                        "Bibliothèques Epic, GOG et Amazon connectées dans Heroic (gardées en \
                         cache par Heroic)."
                    }
                    Source::Lutris => "Jeux de ta bibliothèque Lutris qui ne sont pas installés.",
                    Source::Riot => "Les jeux Riot (gratuits), installables avec le client Riot.",
                    _ => "",
                };
                hint(ui, how);
                let key_field =
                    |ui: &mut egui::Ui, key: &mut String, label: &str, url: &str, link: &str| {
                        ui.horizontal(|ui| {
                            ui.label(label);
                            ui.add(
                                egui::TextEdit::singleline(key)
                                    .password(true)
                                    .desired_width(280.0),
                            );
                            if ui.button(format!("{}  {link}", icons::GLOBE)).clicked() {
                                let _ = open::that_detached(url);
                            }
                        });
                    };
                ui.add_enabled_ui(on, |ui| match source {
                    Source::Steam => key_field(
                        ui,
                        &mut s.steam_api_key,
                        "Clé d'API Steam :",
                        "https://steamcommunity.com/dev/apikey",
                        "Créer ma clé",
                    ),
                    Source::Itch => key_field(
                        ui,
                        &mut s.itch_api_key,
                        "Clé d'API itch.io (facultative) :",
                        "https://itch.io/user/settings/api-keys",
                        "Créer ma clé",
                    ),
                    _ => {}
                });
                if on {
                    let text = if missing == 0 {
                        format!(
                            "Aucun jeu non installé trouvé pour l'instant. Après « Actualiser », \
                             le journal (À propos) indique ce que {name} a répondu."
                        )
                    } else {
                        format!(
                            "{missing} jeu(x) non installé(s), grisés dans la bibliothèque : clic \
                             pour l'installer avec {name}."
                        )
                    };
                    hint(ui, &text);
                }
            });
        });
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
                 Désactive celles dont tu ne te sers pas : leurs jeux disparaissent de la bibliothèque. \
                 Glisse une carte vers le haut ou le bas pour changer l'ordre des sources dans la \
                 bibliothèque.",
            )
            .color(p().muted),
        );
        ui.add_space(12.0);
        let shown: Vec<Source> = self
            .settings
            .sources()
            .into_iter()
            .filter(|s| s.available())
            .collect();
        let active = shown
            .iter()
            .filter(|s| self.settings.integration(**s).enabled)
            .count();
        ui.label(
            RichText::new(format!(
                "{active} intégration(s) active(s) sur {} · {} jeu(x) dans la bibliothèque",
                shown.len(),
                self.games.len()
            ))
            .size(12.5)
            .color(p().muted),
        );
        ui.add_space(8.0);
        let mut open = None;
        let icons = self.source_textures();
        // Ordre affiché = ordre de la bibliothèque ; on le change en glissant les cartes.
        let order = self.settings.sources();
        let mut moved: Option<(usize, usize)> = None;
        // Largeur fixée ici : la carte glissée est redessinée dans un calque à part, où la
        // largeur disponible n'est pas la même.
        let card_w = ui.available_width().min(720.0);
        for (index, source) in order.iter().copied().enumerate() {
            if !source.available() {
                continue;
            }
            let count = self
                .games
                .iter()
                .filter(|g| g.source == source && g.installed)
                .count();
            let missing = self
                .games
                .iter()
                .filter(|g| g.source == source && !g.installed)
                .count();
            let integ = self.settings.integration_mut(source);
            let card = drag_source(
                ui,
                ui.scope_id().with(("integration", source)),
                index,
                140.0,
                |ui| {
                    egui::Frame::new()
                        .fill(p().section)
                        .corner_radius(CornerRadius::same(p().radius.saturating_add(2)))
                        .inner_margin(egui::Margin::symmetric(14, 8))
                        .show(ui, |ui| {
                            ui.set_width(card_w);
                            ui.horizontal(|ui| {
                                // Poignée : indique qu'on peut glisser la carte.
                                let (g, _) =
                                    ui.allocate_exact_size(vec2(14.0, 36.0), Sense::hover());
                                paint_icon(ui.painter(), g.center(), icons::GRIP, 16.0, p().muted);
                                let (r, _) =
                                    ui.allocate_exact_size(vec2(36.0, 36.0), Sense::hover());
                                source_icon(ui, r, source, &icons);
                                ui.add_space(4.0);
                                ui.vertical(|ui| {
                                    ui.label(fonts_label(source.label()));
                                    let status = if !integ.enabled {
                                        "Désactivée".to_string()
                                    } else if count == 0 && source == Source::Manual {
                                        "Aucun jeu ajouté".to_string()
                                    } else if count == 0 && missing == 0 {
                                        "Aucun jeu trouvé".to_string()
                                    } else if missing > 0 {
                                        format!("{count} installé(s) · {missing} non installé(s)")
                                    } else {
                                        format!("{count} jeu(x)")
                                    };
                                    ui.label(RichText::new(status).size(12.0).color(p().muted));
                                });
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        toggle(ui, &mut integ.enabled);
                                        if icon_button(
                                            ui,
                                            icons::SLIDERS,
                                            false,
                                            "Réglages de l'intégration",
                                        )
                                        .clicked()
                                        {
                                            open = Some(source);
                                        }
                                    },
                                );
                            });
                        });
                },
            )
            .response;
            // Dépôt : au-dessus ou en dessous de la carte survolée, selon la moitié.
            let zone = card.rect.expand2(vec2(0.0, 4.0));
            let pointer = ui.input(|i| i.pointer.interact_pos());
            if let Some(pos) = pointer.filter(|p| zone.contains(*p))
                && let Some(dragged) = egui::DragAndDrop::payload::<usize>(ui.ctx())
            {
                let above = pos.y < card.rect.center().y;
                if *dragged != index {
                    let y = if above {
                        card.rect.top() - 4.0
                    } else {
                        card.rect.bottom() + 4.0
                    };
                    ui.painter()
                        .hline(card.rect.x_range(), y, Stroke::new(3.0, p().accent));
                }
                if ui.input(|i| i.pointer.any_released())
                    && let Some(dragged) = egui::DragAndDrop::take_payload::<usize>(ui.ctx())
                {
                    moved = Some((*dragged, if above { index } else { index + 1 }));
                }
            }
            ui.add_space(6.0);
        }
        if let Some((from, to)) = moved {
            self.settings.move_source(from, to);
        }
        if egui::DragAndDrop::has_any_payload(ui.ctx()) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        }
        if let Some(s) = open {
            self.view = View::Integrations(Some(s));
        }
    }

    // ------------------------------------------------------------ premier démarrage

    /// Page d'accueil : choisir les intégrations à activer (les jeux trouvés sont comptés
    /// pendant ce temps, avec toutes les intégrations actives).
    fn welcome(&mut self, ui: &mut egui::Ui) {
        self.ensure_logo();
        let icons = self.source_textures();
        // Les icônes arrivent en arrière-plan : on redessine jusqu'à les avoir toutes.
        let missing = {
            let textures = self.textures.borrow();
            self.launcher_icons.values().any(|p| textures.is_loading(p))
        };
        if self.launcher_icons_rx.is_some() || missing {
            ui.ctx().request_repaint_after(Duration::from_millis(150));
        }
        let scanning = self.scan_rx.is_some();
        let mut sources: Vec<Source> = self
            .settings
            .sources()
            .into_iter()
            .filter(|s| s.available())
            .collect();
        let count = |s: Source| {
            self.games
                .iter()
                .filter(|g| g.source == s && g.installed)
                .count()
        };
        // Les launchers où des jeux ont été trouvés d'abord.
        sources.sort_by_key(|s| (count(*s) == 0, Source::ALL.iter().position(|x| x == s)));
        let counts: Vec<usize> = sources.iter().map(|s| count(*s)).collect();

        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.set_max_width(760.0);
                    ui.add_space(8.0);
                    let (r, _) = ui.allocate_exact_size(vec2(56.0, 56.0), Sense::hover());
                    if let Some((_, tex)) = &self.logo {
                        ui.painter().image(
                            tex.id(),
                            r,
                            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                            Color32::WHITE,
                        );
                    }
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new("Bienvenue dans PlayNow")
                            .size(26.0)
                            .strong()
                            .color(p().text),
                    );
                    ui.label(
                        RichText::new(
                            "Choisis les launchers dont PlayNow importe les jeux. Tu pourras changer \
                             ça à tout moment dans Intégrations.",
                        )
                        .color(p().muted),
                    );
                    ui.add_space(4.0);
                    let status = if scanning {
                        "Recherche des jeux installés…".to_string()
                    } else {
                        format!("{} jeu(x) trouvé(s) sur cet ordinateur.", self.games.len())
                    };
                    ui.label(RichText::new(status).size(12.5).color(p().muted));
                    ui.add_space(16.0);
                });
                // Deux colonnes de cartes.
                let total = ui.available_width().min(760.0);
                let pad = ((ui.available_width() - total) / 2.0).max(0.0);
                let gap = 10.0;
                let col = (total - gap) / 2.0;
                for (row, chunk) in sources.chunks(2).enumerate() {
                    ui.horizontal_top(|ui| {
                        ui.add_space(pad);
                        ui.spacing_mut().item_spacing.x = gap;
                        for (i, source) in chunk.iter().enumerate() {
                            let n = counts[row * 2 + i];
                            let integ = self.settings.integration_mut(*source);
                            egui::Frame::new()
                                .fill(p().section)
                                .corner_radius(CornerRadius::same(12))
                                .inner_margin(egui::Margin::symmetric(14, 10))
                                .show(ui, |ui| {
                                    ui.set_width(col - 28.0);
                                    ui.horizontal(|ui| {
                                        let (r, _) =
                                            ui.allocate_exact_size(vec2(36.0, 36.0), Sense::hover());
                                        source_icon(ui, r, *source, &icons);
                                        ui.add_space(4.0);
                                        ui.vertical(|ui| {
                                            ui.label(fonts_label(source.label()));
                                            let found = if *source == Source::Manual {
                                                "Tes propres jeux et programmes".to_string()
                                            } else if scanning && n == 0 {
                                                "Recherche…".to_string()
                                            } else if n == 0 {
                                                "Aucun jeu trouvé".to_string()
                                            } else {
                                                format!("{n} jeu(x) trouvé(s)")
                                            };
                                            ui.label(
                                                RichText::new(found).size(12.0).color(
                                                    if n > 0 { p().green } else { p().muted },
                                                ),
                                            );
                                        });
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                toggle(ui, &mut integ.enabled);
                                            },
                                        );
                                    });
                                });
                        }
                    });
                    ui.add_space(gap);
                }
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    ui.add_space(pad);
                    let label = if cfg!(windows) {
                        "Démarrer PlayNow avec Windows"
                    } else {
                        "Démarrer PlayNow à l'ouverture de la session"
                    };
                    ui.checkbox(&mut self.settings.autostart, label);
                });
                ui.add_space(14.0);
                ui.vertical_centered(|ui| {
                    if ui
                        .add_sized(
                            [200.0, 38.0],
                            egui::Button::new(
                                RichText::new("Commencer")
                                    .size(15.0)
                                    .color(p().on_accent),
                            )
                            .fill(p().accent),
                        )
                        .clicked()
                    {
                        self.settings.setup_done = true;
                        // Les jeux des intégrations désactivées disparaissent.
                        self.start_scan();
                    }
                });
                ui.add_space(20.0);
            });
    }

    // ------------------------------------------------------------ jeux ajoutés à la main

    fn manual_window(&mut self, ctx: &egui::Context) {
        while let Ok((field, path)) = self.manual_rx.try_recv() {
            if let Some(ed) = self.manual.as_mut() {
                let text = path.to_string_lossy().to_string();
                if field == 0 {
                    if ed.name.trim().is_empty()
                        && let Some(stem) = path.file_stem()
                    {
                        ed.name = stem.to_string_lossy().to_string();
                    }
                    ed.path = text;
                } else {
                    ed.cwd = text;
                }
            }
        }
        let Some(mut ed) = self.manual.take() else {
            return;
        };
        let mut open = true;
        let mut save = false;
        let mut cancel = false;
        let title = if ed.id.is_some() {
            "Modifier le jeu"
        } else {
            "Ajouter un jeu"
        };
        // Échap ferme (pas le clic en dehors : on perdrait ce qui a été tapé).
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            cancel = true;
        }
        egui::Window::new(title)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(560.0)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                hint(
                    ui,
                    "N'importe quel programme : un jeu, un script, un émulateur avec sa ROM en \
                     argument… PlayNow le lance et suit la partie.",
                );
                ui.add_space(8.0);
                const LABEL_W: f32 = 140.0;
                const FIELD_W: f32 = 400.0;
                let browse_w = 110.0;
                let row = |ui: &mut egui::Ui, label: &str, add: &mut dyn FnMut(&mut egui::Ui)| {
                    ui.horizontal(|ui| {
                        ui.allocate_ui_with_layout(
                            vec2(LABEL_W, 28.0),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                ui.set_min_width(LABEL_W);
                                ui.label(label);
                            },
                        );
                        add(ui);
                    });
                };
                row(ui, "Nom", &mut |ui| {
                    ui.add_sized(
                        [FIELD_W, 28.0],
                        egui::TextEdit::singleline(&mut ed.name).hint_text("Nom du jeu"),
                    );
                });
                let tx = self.manual_tx.clone();
                let ctx2 = ctx.clone();
                row(ui, "Programme", &mut |ui| {
                    ui.add_sized(
                        [FIELD_W - browse_w - ui.spacing().item_spacing.x, 28.0],
                        egui::TextEdit::singleline(&mut ed.path)
                            .hint_text("Chemin du programme (.exe, script, AppImage…)"),
                    );
                    if ui
                        .add_sized(
                            [browse_w, 28.0],
                            egui::Button::new(format!("{}  Parcourir…", icons::FOLDER)),
                        )
                        .clicked()
                    {
                        pick_file(tx.clone(), ctx2.clone(), 0);
                    }
                });
                row(ui, "Arguments", &mut |ui| {
                    ui.add_sized(
                        [FIELD_W, 28.0],
                        egui::TextEdit::singleline(&mut ed.args)
                            .hint_text("Facultatif, ex. -fullscreen \"C:\\Jeux\\rom.iso\""),
                    );
                });
                row(ui, "Dossier de travail", &mut |ui| {
                    ui.add_sized(
                        [FIELD_W - browse_w - ui.spacing().item_spacing.x, 28.0],
                        egui::TextEdit::singleline(&mut ed.cwd)
                            .hint_text("Facultatif : dossier du programme"),
                    );
                    if ui
                        .add_sized(
                            [browse_w, 28.0],
                            egui::Button::new(format!("{}  Parcourir…", icons::FOLDER)),
                        )
                        .clicked()
                    {
                        pick_file(tx.clone(), ctx2.clone(), 1);
                    }
                });
                if let Some(err) = &ed.error {
                    ui.add_space(4.0);
                    ui.label(RichText::new(err).color(p().orange));
                }
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    // Boutons alignés à droite, sous les champs.
                    let gap = ui.spacing().item_spacing.x;
                    ui.add_space((LABEL_W + FIELD_W + gap - (110.0 + 90.0 + gap)).max(0.0));
                    if ui
                        .add_sized([90.0, 30.0], egui::Button::new("Annuler"))
                        .clicked()
                    {
                        cancel = true;
                    }
                    let label = if ed.id.is_some() {
                        "Enregistrer"
                    } else {
                        "Ajouter"
                    };
                    if ui
                        .add_sized(
                            [110.0, 30.0],
                            egui::Button::new(RichText::new(label).color(p().on_accent))
                                .fill(p().accent),
                        )
                        .clicked()
                    {
                        save = true;
                    }
                });
            });
        if save {
            match self.save_manual(&ed) {
                Ok(()) => return,
                Err(e) => ed.error = Some(e),
            }
        }
        if open && !cancel {
            self.manual = Some(ed);
        }
    }

    /// Enregistre le jeu de la fenêtre « Ajouter un jeu ».
    fn save_manual(&mut self, ed: &ManualEditor) -> Result<(), String> {
        let name = ed.name.trim();
        if name.is_empty() {
            return Err("Donne un nom au jeu.".into());
        }
        let path = std::path::PathBuf::from(ed.path.trim().trim_matches('"'));
        if !path.is_file() {
            return Err("Programme introuvable : vérifie le chemin.".into());
        }
        let cwd = Some(ed.cwd.trim().trim_matches('"'))
            .filter(|c| !c.is_empty())
            .map(std::path::PathBuf::from)
            .or_else(|| path.parent().map(std::path::Path::to_path_buf));
        if cwd.as_ref().is_some_and(|c| !c.is_dir()) {
            return Err("Dossier de travail introuvable.".into());
        }
        let launch = LaunchMethod::Exe {
            path: path.clone(),
            args: scan::split_args(&ed.args),
            cwd: cwd.clone(),
        };
        let id = match &ed.id {
            Some(id) => {
                let g = self.game_mut(id).ok_or("Jeu introuvable.")?;
                g.name = name.to_string();
                g.launch = launch;
                g.install_dir = cwd;
                g.icon_source = Some(path);
                id.clone()
            }
            None => {
                let id = format!("manual:{}", model::now_unix_millis());
                let mut g = Game::new(id.clone(), name.to_string(), Source::Manual, launch);
                g.install_dir = cwd;
                g.icon_source = Some(path);
                self.games.push(g);
                self.games.sort_by_key(|g| g.name.to_lowercase());
                id
            }
        };
        config::save_library(&self.games);
        self.refresh_tray();
        if self.settings.auto_covers {
            for kind in [MediaKind::Icon, MediaKind::Cover] {
                let custom = self.game(&id).is_some_and(|g| match kind {
                    MediaKind::Icon => g.icon_custom,
                    MediaKind::Cover => g.cover_custom,
                });
                if !custom {
                    self.auto_media(&id, kind);
                }
            }
        }
        Ok(())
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

        let frame_nr = ctx.cumulative_frame_nr();
        if self.companions_opened == 0 {
            self.companions_opened = frame_nr;
        }
        let opened = self.companions_opened;
        let window = egui::Window::new(format!("Programmes associés — {}", game.name))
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
        // Clic en dehors ou Échap : on ferme (sauf pendant le choix d'un fichier).
        if let Some(w) = window
            && popup_dismissed(ctx, w.response.rect, opened)
        {
            open = false;
        }
        if !open {
            self.companions_for = None;
            self.companions_opened = 0;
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
                let hidden = self.hidden_count();
                let missing = self
                    .games
                    .iter()
                    .filter(|g| !g.installed && !self.is_hidden(&g.id))
                    .count();
                let mut text = format!("{} jeux installés", self.games.len() - hidden - missing);
                if missing > 0 {
                    text = format!("{text} · {missing} non installé(s)");
                }
                if hidden > 0 {
                    text = format!("{text} · {hidden} masqué(s)");
                }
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
        let minimized = ctx.input(|i| i.viewport().minimized.unwrap_or(false));
        if minimized && !self.window_minimized {
            // Fenêtre réduite : les images quittent la mémoire jusqu'à son retour.
            self.textures.borrow_mut().clear();
        }
        self.window_minimized = minimized;
        if self.hide_on_start > 0 {
            if self.window_hidden {
                ctx.send_viewport_cmd(ViewportCommand::Visible(false));
                ctx.request_repaint();
                self.hide_on_start -= 1;
            } else {
                self.hide_on_start = 0;
            }
        }
        self.poll_background();
        if let Some(at) = self.unpin_at {
            if Instant::now() >= at {
                ctx.send_viewport_cmd(ViewportCommand::WindowLevel(egui::WindowLevel::Normal));
                self.unpin_at = None;
            } else {
                ctx.request_repaint_after(at - Instant::now());
            }
        }

        // Thème : réappliqué si le réglage ou le mode clair/sombre du système change.
        let wanted = (
            self.settings.theme_color,
            theme::resolve_dark(ctx, self.settings.theme_mode),
            self.settings.custom_color32(),
        );
        if self.applied_theme != Some(wanted) {
            theme::apply(ctx, wanted.0, wanted.1, wanted.2);
            self.applied_theme = Some(wanted);
        }
        // L'icône de la fenêtre, de la barre des tâches et de la zone de notification suit
        // le thème.
        let (bg, fg) = icon_colors(&self.settings);
        if self.applied_icon != Some(bg) {
            self.applied_icon = Some(bg);
            // Grande icône de la barre des tâches (Windows) : egui ne change que la petite.
            crate::taskbar::set(
                &crate::icon::rgba(64, bg, fg),
                64,
                &crate::icon::rgba(32, bg, fg),
                32,
            );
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

        // Rafraîchit les chronomètres sans dépendre de la souris (inutile si rien n'est
        // affiché : les parties sont suivies par leurs propres threads).
        let shown = !self.window_hidden && !self.window_minimized;
        if shown && !self.sessions.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(500));
        } else if shown && (self.scan_rx.is_some() || !self.auto_pending.is_empty()) {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();

        // Premier démarrage : page d'accueil pour choisir les intégrations.
        if !self.settings.setup_done {
            egui::CentralPanel::default()
                .frame(
                    egui::Frame::new()
                        .fill(p().bg)
                        .inner_margin(egui::Margin::symmetric(32, 24)),
                )
                .show(ui, |ui| self.welcome(ui));
            self.on_settings_changed();
            return;
        }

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
        // Un programme glissé sur la bibliothèque : on propose de l'ajouter.
        if self.view == View::Library
            && self.media.is_none()
            && self.manual.is_none()
            && self.settings.integration(Source::Manual).enabled
            && let Some(path) =
                ctx.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_path_buf()))
            && path.is_file()
        {
            self.manual = Some(ManualEditor::new_game(Some(path)));
        }
        self.media_window(&ctx);
        self.companions_window(&ctx);
        self.manual_window(&ctx);
        self.on_settings_changed();
    }
}

// ---------------------------------------------------------------- menu d'un jeu

/// Menu du clic droit (grille et liste).
fn game_menu(
    ui: &mut egui::Ui,
    game: &Game,
    running: bool,
    hidden: bool,
    actions: &mut Vec<Action>,
) {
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
    } else if !game.installed {
        item(
            ui,
            icons::DOWNLOAD,
            &format!("Installer avec {}", game.source.label()),
            Action::Launch(id.clone()),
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
            Action::OpenFolder(id.clone()),
        );
    }
    ui.separator();
    if hidden {
        item(
            ui,
            icons::EYE,
            "Afficher à nouveau",
            Action::Unhide(id.clone()),
        );
    } else {
        item(ui, icons::EYE_OFF, "Masquer", Action::Hide(id.clone()));
    }
    if game.source == Source::Manual {
        ui.separator();
        item(
            ui,
            icons::SLIDERS,
            "Modifier…",
            Action::EditManual(id.clone()),
        );
        item(
            ui,
            icons::TRASH,
            "Retirer de la bibliothèque",
            Action::RemoveManual(id),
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
/// Couleurs de l'icône de l'application : l'accent du thème, symbole blanc (comme DualVoice).
fn icon_colors(settings: &Settings) -> (Color32, Color32) {
    (
        theme::icon_color(
            settings.theme_color,
            settings.theme_mode,
            settings.custom_color32(),
        ),
        Color32::WHITE,
    )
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
    let text = format!("Temps de jeu : {played} · Dernière partie : {last}");
    if g.installed {
        text
    } else {
        format!("Non installé (possédé sur {}) · {text}", g.source.label())
    }
}

/// Bouton rond « Installer » (flèche vers le bas), pendant de `play_button`.
fn install_button(painter: &egui::Painter, c: Pos2, r: f32) {
    painter.circle_filled(c, r, p().accent);
    paint_icon(painter, c, icons::DOWNLOAD, r * 1.05, p().on_accent);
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

/// Ligne de la barre latérale pour une intégration, avec son icône.
fn sidebar_source(
    ui: &mut egui::Ui,
    selected: bool,
    source: Source,
    count: Option<usize>,
    enabled: bool,
    icons: &HashMap<Source, TextureHandle>,
) -> egui::Response {
    let resp = sidebar_item(
        ui,
        selected,
        None,
        source.label(),
        count,
        Color32::TRANSPARENT,
    );
    let r = Rect::from_center_size(
        Pos2::new(resp.rect.left() + 16.0, resp.rect.center().y),
        vec2(18.0, 18.0),
    );
    source_icon(ui, r, source, icons);
    if !enabled {
        // Intégration désactivée : icône estompée.
        ui.painter().rect_filled(
            r.expand(1.0),
            CornerRadius::same(4),
            p().panel.gamma_multiply(0.6),
        );
    }
    resp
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

/// Ligne de la barre de gauche avec un interrupteur (toute la ligne est cliquable).
fn sidebar_switch(
    ui: &mut egui::Ui,
    icon: &str,
    label: &str,
    count: usize,
    on: &mut bool,
) -> egui::Response {
    let (rect, mut resp) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let painter = ui.painter();
    if resp.hovered() {
        painter.rect_filled(
            rect,
            CornerRadius::same(p().radius.min(8)),
            p().button.gamma_multiply(0.7),
        );
    }
    let y = rect.center().y;
    paint_icon(
        painter,
        Pos2::new(rect.left() + 16.0, y),
        icon,
        16.0,
        if *on { p().accent } else { p().muted },
    );
    painter.text(
        Pos2::new(rect.left() + 34.0, y),
        Align2::LEFT_CENTER,
        format!("{label}  {count}"),
        FontId::proportional(14.5),
        if *on { p().text } else { p().muted },
    );
    // Interrupteur à droite.
    let t = ui.ctx().animate_bool(resp.id.with("on"), *on);
    let sw = Rect::from_center_size(Pos2::new(rect.right() - 24.0, y), vec2(32.0, 18.0));
    let r = sw.height() / 2.0;
    painter.rect_filled(
        sw,
        CornerRadius::same(r as u8),
        if *on { p().accent } else { p().button_hover },
    );
    let x = egui::lerp((sw.left() + r)..=(sw.right() - r), t);
    painter.circle_filled(
        Pos2::new(x, y),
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

/// Élément qu'on peut glisser (comme `Ui::dnd_drag_source`), mais qui suit la souris là où
/// on l'a attrapé au lieu de se centrer dessus. Les `controls` derniers pixels à droite ne
/// servent pas à glisser : les boutons qui s'y trouvent restent cliquables.
fn drag_source<Payload: std::any::Any + Send + Sync, R>(
    ui: &mut egui::Ui,
    id: egui::Id,
    payload: Payload,
    controls: f32,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::InnerResponse<R> {
    if ui.ctx().is_being_dragged(id) {
        egui::DragAndDrop::set_payload(ui.ctx(), payload);
        let layer = egui::LayerId::new(egui::Order::Tooltip, id);
        let inner = ui.scope_builder(egui::UiBuilder::new().layer_id(layer), add_contents);
        let (pos, origin) = ui.input(|i| (i.pointer.interact_pos(), i.pointer.press_origin()));
        if let (Some(pos), Some(origin)) = (pos, origin) {
            ui.ctx().transform_layer_shapes(
                layer,
                egui::emath::TSTransform::from_translation(pos - origin),
            );
        }
        inner
    } else {
        let inner = ui.scope(add_contents);
        let rect = inner.response.rect;
        let handle = Rect::from_min_max(
            rect.min,
            Pos2::new((rect.right() - controls).max(rect.left()), rect.bottom()),
        );
        let drag = ui
            .interact(handle, id, Sense::drag())
            .on_hover_cursor(egui::CursorIcon::Grab);
        egui::InnerResponse::new(inner.inner, drag | inner.response)
    }
}

/// Icône « actualiser » dessinée en vectoriel (deux flèches en arc de cercle) : elle tourne
/// exactement autour du centre du bouton, sans décalage d'un pixel à l'autre.
fn paint_refresh(painter: &egui::Painter, center: Pos2, color: Color32, angle: f32) {
    use std::f32::consts::PI;
    let r = 6.5;
    let stroke = Stroke::new(1.9, color);
    for k in 0..2 {
        let start = angle + k as f32 * PI - PI / 2.0 + 0.45;
        let sweep = PI - 0.95;
        let steps = 16;
        let point = |t: f32| center + vec2(t.cos(), t.sin()) * r;
        let pts: Vec<Pos2> = (0..=steps)
            .map(|i| point(start + sweep * i as f32 / steps as f32))
            .collect();
        painter.add(egui::Shape::line(pts, stroke));
        // Pointe de flèche au bout de l'arc, dans le sens de rotation.
        let end = start + sweep;
        let tip_dir = vec2(-end.sin(), end.cos());
        let out = vec2(end.cos(), end.sin());
        let base = point(end);
        let tip = base + tip_dir * 3.2;
        painter.add(egui::Shape::convex_polygon(
            vec![tip, base + out * 3.0, base - out * 3.0],
            color,
            Stroke::NONE,
        ));
    }
}

/// Bouton plein (fond de bouton) avec une seule icône, centrée sur son dessin.
fn filled_icon_button(ui: &mut egui::Ui, icon: &str, size: Vec2, enabled: bool) -> egui::Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(size, sense);
    let fill = if enabled && resp.hovered() {
        p().button_hover
    } else {
        p().button
    };
    let radius = CornerRadius::same(p().radius.min(8));
    ui.painter().rect_filled(rect, radius, fill);
    let color = if enabled { p().text } else { p().muted };
    paint_icon(ui.painter(), rect.center(), icon, 15.0, color);
    if enabled {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    }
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

/// Ouvre le launcher pour installer un jeu possédé (lien d'installation ou programme du
/// launcher avec ses arguments).
fn open_install(launch: &LaunchMethod) -> Result<(), String> {
    match launch {
        LaunchMethod::Uri(uri) => open::that_detached(uri).map_err(|e| e.to_string()),
        LaunchMethod::Exe { path, args, cwd } => {
            let mut cmd = std::process::Command::new(path);
            cmd.args(args);
            if let Some(dir) = cwd {
                cmd.current_dir(dir);
            }
            cmd.spawn().map(|_| ()).map_err(|e| e.to_string())
        }
    }
}
