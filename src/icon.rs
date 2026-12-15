//! Icône de PlayNow, dessinée par le code : une manette blanche dans un carré arrondi de
//! couleur unie (violet pour l'icône de base, couleur du thème dans l'application). Même
//! gabarit que l'icône de DualVoice (marge de 4 %, coins arrondis, symbole blanc), pour la
//! fenêtre, la barre des tâches, la zone de notification, l'exécutable et l'AppImage.

use eframe::egui::Color32;

/// Violet de l'icône de base : exécutable, installeur, AppImage, raccourci épinglé. Dans
/// l'application, l'icône prend la couleur du thème.
pub const BRAND: Color32 = Color32::from_rgb(124, 77, 255);

/// Pixels RGBA (non prémultipliés) d'une icône carrée de `size` pixels.
///
/// Le symbole est toujours blanc, comme pour DualVoice ; `_foreground` est ignoré.
pub fn rgba(size: u32, background: Color32, _foreground: Color32) -> Vec<u8> {
    let n = size as f32;
    let accent = [
        background.r() as f32,
        background.g() as f32,
        background.b() as f32,
    ];
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            // Coordonnées dans [-1, 1].
            let px = (x as f32 + 0.5) / n * 2.0 - 1.0;
            let py = (y as f32 + 0.5) / n * 2.0 - 1.0;
            let mut color = [0.0f32; 4];
            let badge = coverage(sdf_round_box(px, py, 0.92, 0.32), n);
            blend(&mut color, accent, badge);
            // Manette blanche, croix et boutons découpés.
            let pad = pad_coverage(px, py, n);
            blend(&mut color, [255.0, 255.0, 255.0], pad * badge);
            out.extend_from_slice(&[
                color[0].round() as u8,
                color[1].round() as u8,
                color[2].round() as u8,
                (color[3] * 255.0).round() as u8,
            ]);
        }
    }
    out
}

fn blend(color: &mut [f32; 4], source: [f32; 3], alpha: f32) {
    let out_alpha = alpha + color[3] * (1.0 - alpha);
    if out_alpha <= 0.0 {
        return;
    }
    let backdrop = color[3];
    for (channel, value) in color.iter_mut().take(3).zip(source) {
        *channel = (value * alpha + *channel * backdrop * (1.0 - alpha)) / out_alpha;
    }
    color[3] = out_alpha;
}

/// Couverture anticrénelée d'après une distance signée (espace [-1, 1]).
fn coverage(distance: f32, size: f32) -> f32 {
    let pixel = 2.0 / size;
    (0.5 - distance / pixel).clamp(0.0, 1.0)
}

fn sdf_round_box(x: f32, y: f32, half: f32, radius: f32) -> f32 {
    let qx = x.abs() - half + radius;
    let qy = y.abs() - half + radius;
    let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
    outside + qx.max(qy).min(0.0) - radius
}

fn sdf_rect(x: f32, y: f32, hx: f32, hy: f32, r: f32) -> f32 {
    let qx = x.abs() - hx + r;
    let qy = y.abs() - hy + r;
    (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - r
}

fn sdf_circle(x: f32, y: f32, cx: f32, cy: f32, r: f32) -> f32 {
    ((x - cx).powi(2) + (y - cy).powi(2)).sqrt() - r
}

/// Union douce (raccord arrondi entre deux formes).
fn smooth_min(a: f32, b: f32, k: f32) -> f32 {
    let h = (0.5 + 0.5 * (b - a) / k).clamp(0.0, 1.0);
    b + (a - b) * h - k * h * (1.0 - h)
}

/// Couverture (0 à 1) de la manette au point (x, y) de [-1, 1] : corps arrondi avec deux
/// poignées, croix directionnelle à gauche et deux boutons à droite découpés dedans.
fn pad_coverage(x: f32, y: f32, n: f32) -> f32 {
    let top = sdf_rect(x, y + 0.06, 0.64, 0.25, 0.22);
    let left = sdf_circle(x, y, -0.40, 0.18, 0.27);
    let right = sdf_circle(x, y, 0.40, 0.18, 0.27);
    let body = smooth_min(smooth_min(top, left, 0.12), right, 0.12);
    let (dx, dy) = (x + 0.36, y + 0.04);
    let dpad = sdf_rect(dx, dy, 0.15, 0.05, 0.02).min(sdf_rect(dx, dy, 0.05, 0.15, 0.02));
    let buttons = sdf_circle(x, y, 0.29, -0.10, 0.075).min(sdf_circle(x, y, 0.45, 0.02, 0.075));
    coverage(body, n) * (1.0 - coverage(dpad, n).max(coverage(buttons, n)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn taille_et_transparence() {
        let px = super::rgba(32, Color32::from_rgb(88, 166, 255), Color32::WHITE);
        assert_eq!(px.len(), 32 * 32 * 4);
        assert_eq!(px[3], 0, "coin transparent");
        let centre = ((16 * 32 + 16) * 4) as usize;
        assert_eq!(px[centre + 3], 255, "centre opaque");
        assert_eq!(&px[centre..centre + 3], &[255, 255, 255], "symbole blanc");
        let bord = ((16 * 32 + 2) * 4) as usize;
        assert_eq!(&px[bord..bord + 4], &[88, 166, 255, 255], "fond uni");
    }
}
