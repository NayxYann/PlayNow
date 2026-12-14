//! Icône de PlayNow, dessinée par le code : un carré arrondi (bleu de DualVoice pour l'icône de
//! base, couleur du thème dans l'application) avec un
//! triangle « lecture » blanc. Même gabarit que l'icône de DualVoice (marge de 4 %, coins
//! arrondis, couleur unie, symbole blanc), pour la fenêtre, la zone de notification,
//! l'exécutable Windows et l'AppImage.

use eframe::egui::Color32;

/// Bleu de l'icône de base, le même que celui de DualVoice : exécutable, installeur,
/// AppImage. Dans l'application, l'icône prend la couleur du thème.
pub const BRAND: Color32 = Color32::from_rgb(59, 130, 246);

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
            // Triangle « lecture » aux coins arrondis, décalé à droite pour paraître centré.
            let play = coverage(
                sdf_triangle(px, py, (-0.27, -0.46), (0.53, 0.0), (-0.27, 0.46)) - 0.07,
                n,
            );
            blend(&mut color, [255.0, 255.0, 255.0], play * badge);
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

/// Distance signée à un triangle (négative à l'intérieur).
fn sdf_triangle(x: f32, y: f32, a: (f32, f32), b: (f32, f32), c: (f32, f32)) -> f32 {
    let seg = |p: (f32, f32), q: (f32, f32)| {
        let (ex, ey) = (q.0 - p.0, q.1 - p.1);
        let (wx, wy) = (x - p.0, y - p.1);
        let h = ((wx * ex + wy * ey) / (ex * ex + ey * ey)).clamp(0.0, 1.0);
        let (dx, dy) = (wx - ex * h, wy - ey * h);
        (dx * dx + dy * dy, ex * wy - ey * wx)
    };
    let (d1, s1) = seg(a, b);
    let (d2, s2) = seg(b, c);
    let (d3, s3) = seg(c, a);
    let d = d1.min(d2).min(d3).sqrt();
    let inside = (s1 >= 0.0 && s2 >= 0.0 && s3 >= 0.0) || (s1 <= 0.0 && s2 <= 0.0 && s3 <= 0.0);
    if inside { -d } else { d }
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
