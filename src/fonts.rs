//! Polices embarquées : Inter (texte) et un sous-ensemble de Lucide (icônes au trait).
//! Environ 150 Ko au total, chargés une seule fois au démarrage.
//!
//! Les icônes sont des caractères privés (U+E000…) : on les écrit directement dans le texte
//! (`format!("{} Paramètres", icons::SETTINGS)`), la police Lucide sert de secours pour eux.
//! Les caractères absents d'Inter (japonais, emoji…) passent aux polices d'egui.

use eframe::egui::{self, FontData, FontDefinitions, FontFamily, FontId};
use std::sync::Arc;

const INTER: &[u8] = include_bytes!("../assets/fonts/Inter-Regular.ttf");
const INTER_SEMIBOLD: &[u8] = include_bytes!("../assets/fonts/Inter-SemiBold.ttf");
const LUCIDE: &[u8] = include_bytes!("../assets/fonts/lucide-subset.ttf");

/// Nom de la famille « semi-gras » (titres, noms de jeux mis en avant).
const SEMIBOLD: &str = "semibold";

pub fn install(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    fonts
        .font_data
        .insert("Inter".into(), Arc::new(FontData::from_static(INTER)));
    fonts.font_data.insert(
        "Inter-SemiBold".into(),
        Arc::new(FontData::from_static(INTER_SEMIBOLD)),
    );
    // Les icônes Lucide sont un peu petites à taille égale : on les agrandit légèrement
    // et on les descend pour qu'elles soient centrées sur la ligne de texte.
    fonts.font_data.insert(
        "Lucide".into(),
        Arc::new(FontData::from_static(LUCIDE).tweak(egui::FontTweak {
            scale: 1.1,
            y_offset_factor: 0.12,
            ..Default::default()
        })),
    );

    let defaults = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let mut regular = vec!["Inter".to_string(), "Lucide".to_string()];
    regular.extend(defaults.iter().cloned());
    let mut semibold = vec!["Inter-SemiBold".to_string(), "Lucide".to_string()];
    semibold.extend(defaults);

    fonts.families.insert(FontFamily::Proportional, regular);
    fonts
        .families
        .insert(FontFamily::Name(SEMIBOLD.into()), semibold);
    if let Some(mono) = fonts.families.get_mut(&FontFamily::Monospace) {
        mono.push("Lucide".into());
    }
    ctx.set_fonts(fonts);
}

/// Police semi-grasse à la taille donnée.
pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(SEMIBOLD.into()))
}

/// Famille semi-grasse, pour `RichText::family`.
pub fn semibold_family() -> FontFamily {
    FontFamily::Name(SEMIBOLD.into())
}
