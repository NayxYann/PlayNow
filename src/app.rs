//! Interface PlayNow (egui).
//!
//! Disposition :
//! ┌────────────────────────────────────────────────────────────┐
//! │ PlayNow   [ Rechercher… ]            Tri  Taille  ⟳  ⚙      │
//! ├──────────────┬─────────────────────────────────────────────┤
//! │ Tous les jeux│  ┌────┐ ┌────┐ ┌────┐ ┌────┐                 │
//! │ Steam     42 │  │    │ │    │ │    │ │    │  clic = jouer   │
//! │ Epic      12 │  └────┘ └────┘ └────┘ └────┘  clic droit =   │
//! │ GOG        5 │   Nom    Nom    Nom    Nom     jaquette…      │
//! ├──────────────┴─────────────────────────────────────────────┤
//! │ État : partie en cours / launcher fermé…                   │
//! └────────────────────────────────────────────────────────────┘

use crate::config::{self, CoverFormat, Settings};
use crate::covers::{self, Candidate, CoverJob, CoverResult, SearchParams};
use crate::model::{Game, Source, now_unix};
use crate::runner::{self, RunEvent, RunOptions};
use crate::scan;
use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, RichText, Sense, Stroke, StrokeKind,
    Vec2, epaint::RectShape, load::SizeHint, load::TexturePoll, text::LayoutJob,
    text::TextWrapping, vec2,
};
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{Receiver, Sender, channel};

// Palette
const BG: Color32 = Color32::from_rgb(16, 18, 24);
const PANEL: Color32 = Color32::from_rgb(22, 25, 33);
const CARD: Color32 = Color32::from_rgb(32, 36, 47);
const ACCENT: Color32 = Color32::from_rgb(88, 166, 255);
const TEXT: Color32 = Color32::from_rgb(230, 233, 240);
const MUTED: Color32 = Color32::from_rgb(140, 147, 163);
const RADIUS: u8 = 10;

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
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RunState {
    Starting,
    Running,
}

enum Action {
    Launch(String),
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
    error: Option<String>,
    custom: String,
}

pub struct PlayNowApp {
    games: Vec<Game>,
    settings: Settings,
    filter: Filter,
    sort: Sort,
    search: String,

    scan_rx: Option<Receiver<Vec<Game>>>,
    run_tx: Sender<RunEvent>,
    run_rx: Receiver<RunEvent>,
    running: HashMap<String, RunState>,

    cover_tx: Sender<CoverJob>,
    cover_rx: Receiver<CoverResult>,
    /// Jeux pour lesquels une recherche automatique a déjà été tentée pendant cette session.
    auto_tried: HashSet<String>,

    picker: Option<Picker>,
    show_settings: bool,
    status: String,
    ctx: egui::Context,
}

impl PlayNowApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        egui_extras::install_image_loaders(&cc.egui_ctx);
        apply_theme(&cc.egui_ctx);

        let (run_tx, run_rx) = channel();
        let (cover_res_tx, cover_rx) = channel();
        let cover_tx = covers::start_worker(cover_res_tx, cc.egui_ctx.clone());

        let mut app = Self {
            games: config::load_library(),
            settings: config::load_settings(),
            filter: Filter::All,
            sort: Sort::Name,
            search: String::new(),
            scan_rx: None,
            run_tx,
            run_rx,
            running: HashMap::new(),
            cover_tx,
            cover_rx,
            auto_tried: HashSet::new(),
            picker: None,
            show_settings: false,
            status: String::new(),
            ctx: cc.egui_ctx.clone(),
        };
        // Les jaquettes supprimées à la main ne doivent pas laisser d'image cassée.
        for g in &mut app.games {
            if g.cover.as_ref().is_some_and(|p| !p.exists()) {
                g.cover = None;
                g.cover_custom = false;
            }
        }
        app.start_scan();
        app
    }

    // ------------------------------------------------------------ logique

    fn start_scan(&mut self) {
        if self.scan_rx.is_some() {
            return;
        }
        let (tx, rx) = channel();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(scan::scan_all());
            ctx.request_repaint();
        });
        self.scan_rx = Some(rx);
        self.status = "Recherche des jeux installés…".into();
    }

    fn game(&self, id: &str) -> Option<&Game> {
        self.games.iter().find(|g| g.id == id)
    }

    fn game_mut(&mut self, id: &str) -> Option<&mut Game> {
        self.games.iter_mut().find(|g| g.id == id)
    }

    fn search_params(&self, game: &Game, query: Option<String>) -> SearchParams {
        SearchParams {
            query: query.unwrap_or_else(|| game.name.clone()),
            steam_appid: game.steam_appid,
            format: self.settings.cover_format,
            sgdb_key: self.settings.sgdb_key.trim().to_string(),
        }
    }

    /// Lance la recherche automatique de jaquette pour les jeux qui n'en ont pas.
    fn queue_auto_covers(&mut self) {
        if !self.settings.auto_covers {
            return;
        }
        let has_key = !self.settings.sgdb_key.trim().is_empty();
        let todo: Vec<Game> = self
            .games
            .iter()
            .filter(|g| g.cover.is_none() && !self.auto_tried.contains(&g.id))
            .filter(|g| g.steam_appid.is_some() || has_key)
            .cloned()
            .collect();
        for g in todo {
            self.auto_tried.insert(g.id.clone());
            let params = self.search_params(&g, None);
            let _ = self.cover_tx.send(CoverJob::Auto {
                game_id: g.id,
                params,
            });
        }
    }

    fn poll_background(&mut self) {
        // Résultat du scan.
        if let Some(rx) = &self.scan_rx
            && let Ok(fresh) = rx.try_recv()
        {
            self.scan_rx = None;
            let n = fresh.len();
            self.games = scan::merge(&self.games, fresh);
            config::save_library(&self.games);
            self.status = format!("{n} jeux trouvés.");
            self.queue_auto_covers();
        }

        // Événements de partie.
        while let Ok(ev) = self.run_rx.try_recv() {
            match ev {
                RunEvent::Starting(id) => {
                    self.running.insert(id.clone(), RunState::Starting);
                    self.status = format!("Démarrage de {}…", self.name_of(&id));
                }
                RunEvent::Running(id) => {
                    self.running.insert(id.clone(), RunState::Running);
                    self.status = format!("{} est en cours.", self.name_of(&id));
                }
                RunEvent::Ended { id, seconds } => {
                    self.running.remove(&id);
                    self.status = format!(
                        "Partie terminée : {} ({}).",
                        self.name_of(&id),
                        duration(seconds)
                    );
                }
                RunEvent::NotDetected(id) => {
                    self.running.remove(&id);
                    self.status = format!(
                        "{} a été lancé (processus non suivi : le launcher reste ouvert).",
                        self.name_of(&id)
                    );
                }
                RunEvent::LauncherClosed(source) => {
                    self.status.push_str(&format!(" {} fermé.", source.label()));
                }
                RunEvent::Error { id, message } => {
                    self.running.remove(&id);
                    self.status = format!("Erreur : {message}");
                }
            }
        }

        // Résultats des jaquettes.
        while let Ok(res) = self.cover_rx.try_recv() {
            match res {
                CoverResult::Applied {
                    game_id,
                    path,
                    custom,
                } => {
                    let close_picker = self.picker.as_ref().is_some_and(|p| p.game_id == game_id);
                    if let Some(g) = self.game_mut(&game_id) {
                        // Une jaquette choisie à la main n'est jamais écrasée par l'automatique.
                        if !custom && g.cover_custom {
                            covers::remove_cached(&path);
                            continue;
                        }
                        if let Some(old) = g.cover.replace(path) {
                            covers::remove_cached(&old);
                        }
                        g.cover_custom = custom;
                    }
                    if close_picker && custom {
                        self.picker = None;
                    }
                    config::save_library(&self.games);
                }
                CoverResult::Candidates { game_id, list } => {
                    if let Some(p) = self.picker.as_mut().filter(|p| p.game_id == game_id) {
                        p.loading = false;
                        p.error = None;
                        p.candidates = list;
                    }
                }
                CoverResult::NotFound => {}
                CoverResult::Error { game_id, message } => {
                    if let Some(p) = self.picker.as_mut().filter(|p| p.game_id == game_id) {
                        p.loading = false;
                        p.error = Some(message);
                    } else {
                        self.status = format!("Jaquette : {message}");
                    }
                }
            }
        }
    }

    fn name_of(&self, id: &str) -> String {
        self.game(id)
            .map(|g| g.name.clone())
            .unwrap_or_else(|| id.to_string())
    }

    fn apply(&mut self, action: Action) {
        match action {
            Action::Launch(id) => {
                if self.running.contains_key(&id) {
                    return;
                }
                let Some(game) = self.game_mut(&id) else {
                    return;
                };
                game.last_played = Some(now_unix());
                let game = game.clone();
                config::save_library(&self.games);
                let opts = RunOptions {
                    close_launcher: self.settings.closes(game.source),
                    only_if_started_by_us: self.settings.close_only_if_started_by_us,
                };
                self.running.insert(id, RunState::Starting);
                self.status = format!("Lancement de {}…", game.name);
                runner::launch(game, opts, self.run_tx.clone(), self.ctx.clone());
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
                let _ = self.cover_tx.send(CoverJob::Auto {
                    game_id: id,
                    params,
                });
                self.status = format!("Recherche d'une jaquette pour {}…", game.name);
            }
            Action::RemoveCover(id) => {
                if let Some(g) = self.game_mut(&id) {
                    if let Some(old) = g.cover.take() {
                        covers::remove_cached(&old);
                    }
                    // On la marque « personnalisée » pour que l'automatique ne la remette pas.
                    g.cover_custom = true;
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
        }
        if filter == Filter::Recent {
            idx.truncate(24);
        }
        idx
    }

    // ------------------------------------------------------------ interface

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_centered(|ui| {
            ui.add_space(6.0);
            ui.label(RichText::new("▶ PlayNow").size(22.0).strong().color(ACCENT));
            ui.add_space(24.0);
            ui.add(
                egui::TextEdit::singleline(&mut self.search)
                    .hint_text("Rechercher un jeu…")
                    .desired_width(300.0)
                    .margin(vec2(10.0, 7.0)),
            );
            if !self.search.is_empty() && ui.small_button("✕").clicked() {
                self.search.clear();
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(6.0);
                if ui.button(RichText::new("⚙ Réglages").size(15.0)).clicked() {
                    self.show_settings = !self.show_settings;
                }
                let scanning = self.scan_rx.is_some();
                if ui
                    .add_enabled(
                        !scanning,
                        egui::Button::new(RichText::new("⟳ Actualiser").size(15.0)),
                    )
                    .clicked()
                {
                    self.start_scan();
                }
                if scanning {
                    ui.spinner();
                }
                ui.add_space(12.0);
                let before = self.settings.card_width;
                ui.add(
                    egui::Slider::new(&mut self.settings.card_width, 110.0..=260.0)
                        .show_value(false),
                );
                ui.label(RichText::new("Taille").color(MUTED));
                if before != self.settings.card_width {
                    config::save_settings(&self.settings);
                }
                ui.add_space(12.0);
                egui::ComboBox::from_id_salt("sort")
                    .selected_text(match self.sort {
                        Sort::Name => "Nom",
                        Sort::LastPlayed => "Dernière partie",
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.sort, Sort::Name, "Nom");
                        ui.selectable_value(&mut self.sort, Sort::LastPlayed, "Dernière partie");
                    });
                ui.label(RichText::new("Tri").color(MUTED));
            });
        });
    }

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        ui.add_space(14.0);
        ui.label(
            RichText::new("BIBLIOTHÈQUE")
                .size(11.0)
                .color(MUTED)
                .strong(),
        );
        ui.add_space(6.0);

        let total = self.games.len();
        let recent = self
            .games
            .iter()
            .filter(|g| g.last_played.is_some())
            .count();
        let mut entries: Vec<(Filter, String, usize, Color32)> = vec![
            (Filter::All, "Tous les jeux".into(), total, ACCENT),
            (Filter::Recent, "Récents".into(), recent.min(24), MUTED),
        ];
        for s in Source::ALL {
            let n = self.games.iter().filter(|g| g.source == s).count();
            if n > 0 {
                entries.push((Filter::Source(s), s.label().into(), n, s.color()));
            }
        }

        for (i, (filter, label, count, color)) in entries.into_iter().enumerate() {
            if i == 2 {
                ui.add_space(14.0);
                ui.label(RichText::new("SOURCES").size(11.0).color(MUTED).strong());
                ui.add_space(6.0);
            }
            if sidebar_item(ui, self.filter == filter, &label, count, color).clicked() {
                self.filter = filter;
            }
        }
    }

    fn library(&mut self, ui: &mut egui::Ui) -> Vec<Action> {
        let mut actions = Vec::new();
        if self.games.is_empty() {
            ui.centered_and_justified(|ui| {
                let msg = if self.scan_rx.is_some() {
                    "Recherche des jeux installés…"
                } else {
                    "Aucun jeu trouvé.\nInstalle des jeux avec Steam, Epic, GOG, Heroic ou Lutris, puis clique sur « Actualiser »."
                };
                ui.label(RichText::new(msg).size(16.0).color(MUTED));
            });
            return actions;
        }

        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_space(8.0);
                match self.filter {
                    // Vue « Tous » : rangée par source.
                    Filter::All if self.search.trim().is_empty() => {
                        for s in Source::ALL {
                            let list = self.visible(Filter::Source(s));
                            if list.is_empty() {
                                continue;
                            }
                            section_title(ui, s.label(), list.len(), s.color());
                            self.grid(ui, &list, &mut actions);
                            ui.add_space(18.0);
                        }
                    }
                    f => {
                        let list = self.visible(f);
                        let title = match f {
                            Filter::All => "Résultats".to_string(),
                            Filter::Recent => "Joués récemment".to_string(),
                            Filter::Source(s) => s.label().to_string(),
                        };
                        let color = match f {
                            Filter::Source(s) => s.color(),
                            _ => ACCENT,
                        };
                        section_title(ui, &title, list.len(), color);
                        if list.is_empty() {
                            ui.label(RichText::new("Aucun jeu.").color(MUTED));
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
        let hovered = resp.hovered();
        let anim = ui.ctx().animate_bool(resp.id, hovered);
        let lift = 4.0 * anim;
        let cover = Rect::from_min_size(rect.min - vec2(0.0, lift), vec2(w, h));
        let painter = ui.painter();

        // Ombre légère.
        painter.rect_filled(
            cover.translate(vec2(0.0, 4.0 + lift)),
            CornerRadius::same(RADIUS),
            Color32::from_black_alpha((60.0 + 60.0 * anim) as u8),
        );

        let drawn = game
            .cover
            .as_ref()
            .is_some_and(|p| paint_cover(ui, cover, p));
        if !drawn {
            placeholder(ui, cover, game);
        }

        let state = self.running.get(&game.id).copied();
        if hovered || state.is_some() {
            painter.rect_filled(
                cover,
                CornerRadius::same(RADIUS),
                Color32::from_black_alpha((110.0 * anim.max(0.6)) as u8),
            );
        }
        if hovered && state.is_none() {
            play_button(painter, cover.center(), 28.0);
        }
        if let Some(state) = state {
            let txt = match state {
                RunState::Starting => "DÉMARRAGE…",
                RunState::Running => "EN COURS",
            };
            badge(
                painter,
                cover.left_top() + vec2(8.0, 8.0),
                txt,
                Color32::from_rgb(60, 200, 120),
            );
        }
        painter.rect_stroke(
            cover,
            CornerRadius::same(RADIUS),
            if hovered {
                Stroke::new(2.0, ACCENT)
            } else {
                Stroke::new(1.0, Color32::from_white_alpha(14))
            },
            StrokeKind::Inside,
        );

        // Nom + source.
        let mut job =
            LayoutJob::simple_singleline(game.name.clone(), FontId::proportional(14.0), TEXT);
        job.wrap = TextWrapping::truncate_at_width(w);
        let galley = painter.layout_job(job);
        painter.galley(Pos2::new(rect.left(), rect.top() + h + 8.0), galley, TEXT);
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
            MUTED,
        );

        if resp.clicked() {
            actions.push(Action::Launch(game.id.clone()));
        }
        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
        resp.context_menu(|ui| {
            ui.set_min_width(220.0);
            ui.label(RichText::new(&game.name).strong());
            ui.separator();
            if ui.button("▶  Jouer").clicked() {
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
            .default_size([760.0, 560.0])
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
                    ui.label(RichText::new(format!("Format : {}", format.label())).color(MUTED));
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
                            ui.label(RichText::new(err).color(Color32::from_rgb(255, 140, 120)));
                        } else if picker.candidates.is_empty() {
                            ui.label(RichText::new("Aucun résultat.").color(MUTED));
                        }
                        let tw = 120.0;
                        let th = (tw * format.aspect()).round();
                        ui.spacing_mut().item_spacing = vec2(12.0, 12.0);
                        ui.horizontal_wrapped(|ui| {
                            for (i, c) in picker.candidates.iter().enumerate() {
                                let (rect, resp) =
                                    ui.allocate_exact_size(vec2(tw, th), Sense::click());
                                if ui.is_rect_visible(rect) {
                                    ui.painter().rect_filled(rect, CornerRadius::same(8), CARD);
                                    let img = egui::Image::new(c.thumb.as_str())
                                        .corner_radius(CornerRadius::same(8))
                                        .maintain_aspect_ratio(false)
                                        .show_loading_spinner(true);
                                    img.paint_at(ui, rect);
                                    let stroke = if resp.hovered() {
                                        Stroke::new(2.0, ACCENT)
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
                                }
                                let resp = resp
                                    .on_hover_text(if i == 0 {
                                        format!("{} (choix par défaut)", c.origin)
                                    } else {
                                        c.origin.to_string()
                                    })
                                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                                if resp.clicked() {
                                    chosen = Some(c.url.clone());
                                }
                            }
                        });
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
                    .color(MUTED),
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

    fn settings_window(&mut self, ctx: &egui::Context) {
        if !self.show_settings {
            return;
        }
        let before = self.settings.clone();
        let mut open = true;
        let mut refetch = false;

        egui::Window::new("Réglages")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(460.0)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                ui.heading("Jaquettes");
                ui.horizontal(|ui| {
                    ui.label("Format :");
                    egui::ComboBox::from_id_salt("format")
                        .selected_text(self.settings.cover_format.label())
                        .show_ui(ui, |ui| {
                            for f in CoverFormat::ALL {
                                ui.selectable_value(&mut self.settings.cover_format, f, f.label());
                            }
                        });
                });
                ui.checkbox(
                    &mut self.settings.auto_covers,
                    "Chercher automatiquement une jaquette pour les nouveaux jeux",
                );
                ui.horizontal(|ui| {
                    ui.label("Clé API SteamGridDB :");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.settings.sgdb_key)
                            .password(true)
                            .desired_width(220.0),
                    );
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new("Gratuite, nécessaire pour les jeux non-Steam :")
                            .size(12.0)
                            .color(MUTED),
                    );
                    ui.hyperlink_to(
                        RichText::new("obtenir une clé").size(12.0),
                        "https://www.steamgriddb.com/profile/preferences/api",
                    );
                });
                if ui
                    .button("Re-télécharger les jaquettes automatiques")
                    .clicked()
                {
                    refetch = true;
                }

                ui.add_space(6.0);
                ui.separator();
                ui.heading("Après la partie");
                for s in Source::ALL {
                    let v = self.settings.close_launcher.entry(s).or_insert(false);
                    ui.checkbox(v, format!("Fermer {} automatiquement", s.label()));
                }
                ui.checkbox(
                    &mut self.settings.close_only_if_started_by_us,
                    "Seulement si le launcher n'était pas déjà ouvert avant",
                );

                ui.add_space(6.0);
                ui.separator();
                ui.label(
                    RichText::new(format!("Données : {}", config::data_dir().display()))
                        .size(11.0)
                        .color(MUTED),
                );
            });

        if before.cover_format != self.settings.cover_format || refetch {
            // Nouveau format : on remplace les jaquettes automatiques (pas les tiennes).
            for g in self.games.iter_mut().filter(|g| !g.cover_custom) {
                if let Some(old) = g.cover.take() {
                    covers::remove_cached(&old);
                }
            }
            self.auto_tried.clear();
            config::save_library(&self.games);
            self.queue_auto_covers();
        } else if before.sgdb_key != self.settings.sgdb_key && !self.settings.sgdb_key.is_empty() {
            self.auto_tried.clear();
            self.queue_auto_covers();
        }
        if before != self.settings {
            config::save_settings(&self.settings);
        }
        if !open {
            self.show_settings = false;
        }
    }
}

impl eframe::App for PlayNowApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.poll_background();
        let ctx = ui.ctx().clone();

        egui::Panel::top("top")
            .exact_size(56.0)
            .frame(
                egui::Frame::new()
                    .fill(PANEL)
                    .inner_margin(egui::Margin::symmetric(12, 8)),
            )
            .show(ui, |ui| self.top_bar(ui));

        egui::Panel::bottom("status")
            .exact_size(28.0)
            .frame(
                egui::Frame::new()
                    .fill(PANEL)
                    .inner_margin(egui::Margin::symmetric(14, 4)),
            )
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.label(RichText::new(&self.status).size(12.5).color(MUTED));
                });
            });

        egui::Panel::left("sources")
            .exact_size(210.0)
            .frame(
                egui::Frame::new()
                    .fill(PANEL)
                    .inner_margin(egui::Margin::symmetric(12, 4)),
            )
            .show(ui, |ui| self.sidebar(ui));

        let actions = egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(BG)
                    .inner_margin(egui::Margin::symmetric(24, 8)),
            )
            .show(ui, |ui| self.library(ui))
            .inner;

        for a in actions {
            self.apply(a);
        }
        self.picker_window(&ctx);
        self.settings_window(&ctx);

        // Rafraîchit l'état « en cours » sans dépendre de la souris.
        if !self.running.is_empty() || self.scan_rx.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
        }
    }
}

// ---------------------------------------------------------------- dessin

fn apply_theme(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    v.panel_fill = PANEL;
    v.window_fill = Color32::from_rgb(26, 29, 38);
    v.extreme_bg_color = Color32::from_rgb(12, 14, 19);
    v.window_corner_radius = CornerRadius::same(12);
    v.menu_corner_radius = CornerRadius::same(10);
    v.selection.bg_fill = ACCENT.gamma_multiply(0.5);
    v.hyperlink_color = ACCENT;
    for w in [
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        w.corner_radius = CornerRadius::same(8);
    }
    v.widgets.inactive.weak_bg_fill = Color32::from_rgb(36, 40, 52);
    v.widgets.hovered.weak_bg_fill = Color32::from_rgb(46, 52, 68);
    ctx.set_visuals(v);
    ctx.global_style_mut(|s| {
        s.spacing.button_padding = vec2(12.0, 6.0);
        s.spacing.item_spacing = vec2(8.0, 6.0);
    });
}

/// Peint la jaquette en mode « remplir » (recadrée au centre, coins arrondis).
/// Renvoie faux si l'image n'est pas (encore) disponible.
fn paint_cover(ui: &egui::Ui, rect: Rect, path: &std::path::Path) -> bool {
    let uri = format!("file://{}", path.display());
    match ui
        .ctx()
        .try_load_texture(&uri, egui::TextureOptions::LINEAR, SizeHint::default())
    {
        Ok(TexturePoll::Ready { texture }) => {
            let img = texture.size;
            if img.x <= 0.0 || img.y <= 0.0 {
                return false;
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
                RectShape::filled(rect, CornerRadius::same(RADIUS), Color32::WHITE)
                    .with_texture(texture.id, uv),
            );
            true
        }
        _ => false,
    }
}

/// Carte sans jaquette : fond teinté de la couleur de la source + nom du jeu.
fn placeholder(ui: &egui::Ui, rect: Rect, game: &Game) {
    let painter = ui.painter();
    let tint = game.source.color().gamma_multiply(0.18);
    painter.rect_filled(rect, CornerRadius::same(RADIUS), CARD);
    painter.rect_filled(rect, CornerRadius::same(RADIUS), tint);
    let mut job = LayoutJob::simple(
        game.name.clone(),
        FontId::proportional((rect.width() / 9.0).clamp(13.0, 20.0)),
        TEXT,
        rect.width() - 20.0,
    );
    job.halign = egui::Align::Center;
    job.wrap.max_rows = 5;
    let galley = painter.layout_job(job);
    let pos = Pos2::new(rect.center().x, rect.center().y - galley.size().y / 2.0);
    painter.galley(pos, galley, TEXT);
}

fn play_button(painter: &egui::Painter, c: Pos2, r: f32) {
    painter.circle_filled(c, r, ACCENT);
    let s = r * 0.45;
    let pts = vec![
        Pos2::new(c.x - s * 0.7, c.y - s),
        Pos2::new(c.x + s, c.y),
        Pos2::new(c.x - s * 0.7, c.y + s),
    ];
    painter.add(egui::Shape::convex_polygon(
        pts,
        Color32::WHITE,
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

fn section_title(ui: &mut egui::Ui, title: &str, count: usize, color: Color32) {
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(4.0, 20.0), Sense::hover());
        ui.painter().rect_filled(r, CornerRadius::same(2), color);
        ui.label(RichText::new(title).size(19.0).strong().color(TEXT));
        ui.label(RichText::new(count.to_string()).size(14.0).color(MUTED));
    });
    ui.add_space(8.0);
}

fn sidebar_item(
    ui: &mut egui::Ui,
    selected: bool,
    label: &str,
    count: usize,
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
        if selected {
            TEXT
        } else {
            Color32::from_rgb(200, 204, 214)
        },
    );
    painter.text(
        Pos2::new(rect.right() - 10.0, rect.center().y),
        Align2::RIGHT_CENTER,
        count.to_string(),
        FontId::proportional(13.0),
        MUTED,
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn duration(seconds: u64) -> String {
    let m = seconds / 60;
    if m < 1 {
        "moins d'une minute".into()
    } else if m < 60 {
        format!("{m} min")
    } else {
        format!("{} h {:02}", m / 60, m % 60)
    }
}
