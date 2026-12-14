//! Thèmes : un mode (clair, sombre, système) × une couleur (bleu, vert, rose, gris, Steam).
//!
//! La couleur ne change pas seulement l'accent : fonds, panneaux et cartes sont teintés,
//! pour que toute l'application change d'ambiance. « Steam » reprend les couleurs du client
//! Steam (dans l'esprit du thème Helium de Playnite), avec des coins plus carrés.

use eframe::egui::{self, Color32, CornerRadius, Stroke};
use serde::{Deserialize, Serialize};
use std::sync::RwLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ThemeMode {
    #[default]
    Systeme,
    Clair,
    Sombre,
}

impl ThemeMode {
    pub const ALL: [ThemeMode; 3] = [ThemeMode::Systeme, ThemeMode::Clair, ThemeMode::Sombre];

    pub fn label(self) -> &'static str {
        match self {
            ThemeMode::Systeme => "Système",
            ThemeMode::Clair => "Clair",
            ThemeMode::Sombre => "Sombre",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ThemeColor {
    #[default]
    Bleu,
    Vert,
    Rose,
    Gris,
    Steam,
}

impl ThemeColor {
    pub const ALL: [ThemeColor; 5] = [
        ThemeColor::Bleu,
        ThemeColor::Vert,
        ThemeColor::Rose,
        ThemeColor::Gris,
        ThemeColor::Steam,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ThemeColor::Bleu => "Bleu",
            ThemeColor::Vert => "Vert",
            ThemeColor::Rose => "Rose",
            ThemeColor::Gris => "Gris",
            ThemeColor::Steam => "Steam",
        }
    }
}

/// Toutes les couleurs utilisées par l'interface.
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub dark: bool,
    /// Fond de la bibliothèque.
    pub bg: Color32,
    /// Barres (haut, bas, côté).
    pub panel: Color32,
    /// Fond des cartes sans jaquette, des vignettes.
    pub card: Color32,
    /// Blocs de réglages, bandeau de partie, fenêtres.
    pub section: Color32,
    pub accent: Color32,
    /// Texte posé sur l'accent (boutons, badges).
    pub on_accent: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub green: Color32,
    pub orange: Color32,
    pub red: Color32,
    /// Champs de saisie.
    pub field: Color32,
    /// Boutons au repos / survolés.
    pub button: Color32,
    pub button_hover: Color32,
    /// Arrondi des cartes et blocs.
    pub radius: u8,
}

const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

pub fn palette(color: ThemeColor, dark: bool) -> Palette {
    // Couleurs d'état communes.
    let (green, orange, red) = if dark {
        (rgb(60, 200, 120), rgb(255, 170, 60), rgb(255, 120, 110))
    } else {
        (rgb(22, 150, 80), rgb(205, 110, 0), rgb(205, 50, 45))
    };
    let base_dark = |bg, panel, card, section, accent, button, button_hover| Palette {
        dark: true,
        bg,
        panel,
        card,
        section,
        accent,
        on_accent: Color32::WHITE,
        text: rgb(230, 233, 240),
        muted: rgb(140, 147, 163),
        green,
        orange,
        red,
        field: rgb(12, 14, 19),
        button,
        button_hover,
        radius: 10,
    };
    let base_light = |bg, panel, card, section, accent, button, button_hover| Palette {
        dark: false,
        bg,
        panel,
        card,
        section,
        accent,
        on_accent: Color32::WHITE,
        text: rgb(24, 27, 34),
        muted: rgb(98, 105, 120),
        green,
        orange,
        red,
        field: Color32::WHITE,
        button,
        button_hover,
        radius: 10,
    };

    match (color, dark) {
        (ThemeColor::Bleu, true) => base_dark(
            rgb(16, 18, 24),
            rgb(22, 25, 33),
            rgb(32, 36, 47),
            rgb(26, 29, 38),
            rgb(88, 166, 255),
            rgb(36, 40, 52),
            rgb(46, 52, 68),
        ),
        (ThemeColor::Bleu, false) => base_light(
            rgb(243, 246, 251),
            rgb(231, 236, 245),
            rgb(216, 224, 237),
            rgb(255, 255, 255),
            rgb(30, 110, 230),
            rgb(222, 229, 241),
            rgb(208, 218, 235),
        ),
        (ThemeColor::Vert, true) => Palette {
            // Vert clair : texte foncé sur l'accent pour rester lisible.
            on_accent: rgb(8, 28, 18),
            ..base_dark(
                rgb(13, 20, 17),
                rgb(18, 27, 23),
                rgb(27, 40, 34),
                rgb(22, 33, 28),
                rgb(62, 207, 142),
                rgb(30, 45, 38),
                rgb(38, 58, 48),
            )
        },
        (ThemeColor::Vert, false) => base_light(
            rgb(242, 248, 245),
            rgb(228, 240, 233),
            rgb(210, 229, 218),
            rgb(255, 255, 255),
            rgb(18, 145, 88),
            rgb(219, 235, 226),
            rgb(204, 226, 213),
        ),
        (ThemeColor::Rose, true) => base_dark(
            rgb(21, 14, 19),
            rgb(29, 19, 26),
            rgb(44, 29, 39),
            rgb(35, 23, 31),
            rgb(255, 105, 180),
            rgb(48, 32, 43),
            rgb(62, 40, 55),
        ),
        (ThemeColor::Rose, false) => base_light(
            rgb(251, 243, 247),
            rgb(244, 229, 238),
            rgb(235, 212, 226),
            rgb(255, 255, 255),
            rgb(210, 45, 125),
            rgb(240, 222, 233),
            rgb(232, 206, 222),
        ),
        (ThemeColor::Gris, true) => {
            let mut p = base_dark(
                rgb(17, 17, 17),
                rgb(25, 25, 25),
                rgb(38, 38, 38),
                rgb(30, 30, 30),
                rgb(185, 185, 185),
                rgb(40, 40, 40),
                rgb(54, 54, 54),
            );
            p.on_accent = rgb(17, 17, 17);
            p.muted = rgb(140, 140, 140);
            p.text = rgb(232, 232, 232);
            p
        }
        (ThemeColor::Gris, false) => {
            let mut p = base_light(
                rgb(245, 245, 245),
                rgb(234, 234, 234),
                rgb(220, 220, 220),
                rgb(255, 255, 255),
                rgb(80, 80, 80),
                rgb(226, 226, 226),
                rgb(212, 212, 212),
            );
            p.muted = rgb(105, 105, 105);
            p
        }
        // Couleurs du client Steam (#171a21, #1b2838, #2a475e, #66c0f4, #c7d5e0).
        (ThemeColor::Steam, true) => {
            let mut p = base_dark(
                rgb(27, 40, 56),
                rgb(23, 26, 33),
                rgb(42, 71, 94),
                rgb(32, 48, 66),
                rgb(102, 192, 244),
                rgb(42, 71, 94),
                rgb(61, 103, 136),
            );
            p.text = rgb(199, 213, 224);
            p.muted = rgb(139, 152, 164);
            p.on_accent = rgb(23, 26, 33);
            p.field = rgb(16, 22, 30);
            p.radius = 3;
            p
        }
        (ThemeColor::Steam, false) => {
            let mut p = base_light(
                rgb(228, 234, 240),
                rgb(206, 218, 229),
                rgb(190, 206, 220),
                rgb(244, 247, 250),
                rgb(26, 120, 190),
                rgb(206, 218, 229),
                rgb(188, 204, 219),
            );
            p.text = rgb(27, 40, 56);
            p.radius = 3;
            p
        }
    }
}

static CURRENT: RwLock<Option<Palette>> = RwLock::new(None);

/// Palette active.
pub fn p() -> Palette {
    CURRENT
        .read()
        .ok()
        .and_then(|g| *g)
        .unwrap_or_else(|| palette(ThemeColor::Bleu, true))
}

/// Le mode « Système » résolu en clair ou sombre.
pub fn resolve_dark(ctx: &egui::Context, mode: ThemeMode) -> bool {
    match mode {
        ThemeMode::Sombre => true,
        ThemeMode::Clair => false,
        ThemeMode::Systeme => ctx.system_theme().is_none_or(|t| t == egui::Theme::Dark),
    }
}

/// Applique le thème à egui (couleurs des widgets, fenêtres, menus…).
pub fn apply(ctx: &egui::Context, color: ThemeColor, dark: bool) {
    let pal = palette(color, dark);
    if let Ok(mut g) = CURRENT.write() {
        *g = Some(pal);
    }

    let mut v = if dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    let r = CornerRadius::same(pal.radius.min(8));
    v.panel_fill = pal.panel;
    v.window_fill = pal.section;
    v.faint_bg_color = pal.card;
    v.extreme_bg_color = pal.field;
    v.window_corner_radius = CornerRadius::same(pal.radius.saturating_add(2));
    v.menu_corner_radius = r;
    v.window_stroke = Stroke::new(1.0, pal.card);
    v.selection.bg_fill = pal.accent.gamma_multiply(if dark { 0.55 } else { 0.35 });
    v.selection.stroke = Stroke::new(1.0, pal.accent);
    v.hyperlink_color = pal.accent;
    v.override_text_color = Some(pal.text);

    for w in [
        &mut v.widgets.noninteractive,
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        w.corner_radius = r;
    }
    v.widgets.noninteractive.bg_fill = pal.section;
    v.widgets.noninteractive.weak_bg_fill = pal.section;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, pal.card);
    v.widgets.inactive.weak_bg_fill = pal.button;
    v.widgets.inactive.bg_fill = pal.button;
    v.widgets.hovered.weak_bg_fill = pal.button_hover;
    v.widgets.hovered.bg_fill = pal.button_hover;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, pal.accent.gamma_multiply(0.6));
    v.widgets.active.weak_bg_fill = pal.accent.gamma_multiply(0.8);
    v.widgets.active.bg_fill = pal.accent;
    v.widgets.open.weak_bg_fill = pal.button_hover;

    let theme = if dark {
        egui::Theme::Dark
    } else {
        egui::Theme::Light
    };
    ctx.set_theme(theme);
    ctx.set_visuals_of(theme, v);
    ctx.global_style_mut(|s| {
        s.spacing.button_padding = egui::vec2(12.0, 6.0);
        s.spacing.item_spacing = egui::vec2(8.0, 7.0);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Le texte doit rester lisible sur tous les fonds, dans tous les thèmes (seuils WCAG AA).
    #[test]
    fn contraste_suffisant() {
        fn lum(c: Color32) -> f32 {
            let f = |v: u8| {
                let v = v as f32 / 255.0;
                if v <= 0.03928 {
                    v / 12.92
                } else {
                    ((v + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
        }
        fn ratio(a: Color32, b: Color32) -> f32 {
            let (x, y) = (lum(a), lum(b));
            (x.max(y) + 0.05) / (x.min(y) + 0.05)
        }
        for c in ThemeColor::ALL {
            for dark in [true, false] {
                let p = palette(c, dark);
                for bg in [p.bg, p.panel, p.section, p.card] {
                    assert!(ratio(p.text, bg) >= 4.5, "{c:?} dark={dark} texte");
                    assert!(
                        ratio(p.muted, bg) >= 3.0,
                        "{c:?} dark={dark} texte secondaire"
                    );
                }
                assert!(
                    ratio(p.on_accent, p.accent) >= 2.5,
                    "{c:?} dark={dark} accent"
                );
            }
        }
    }
}
