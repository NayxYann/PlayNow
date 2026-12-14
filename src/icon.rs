//! Icône de PlayNow, dessinée par le code (carré arrondi + triangle « lecture »).
//! Elle prend les couleurs du thème (fond = accent, triangle = texte sur l'accent) et sert
//! pour la fenêtre et la zone de notification, sans fichier image à embarquer.

use eframe::egui::Color32;

/// Pixels RGBA (non prémultipliés) d'une icône carrée de `size` pixels.
pub fn rgba(size: u32, background: Color32, foreground: Color32) -> Vec<u8> {
    let s = size as f32;
    let radius = s * 0.22;
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    // Triangle de lecture, légèrement décalé à droite pour paraître centré.
    let (ax, ay) = (s * 0.38, s * 0.27);
    let (bx, by) = (s * 0.75, s * 0.5);
    let (cx, cy) = (s * 0.38, s * 0.73);

    for y in 0..size {
        for x in 0..size {
            // Suréchantillonnage 4×4 pour des bords lisses.
            let (mut bg, mut tri) = (0.0f32, 0.0f32);
            for sy in 0..4 {
                for sx in 0..4 {
                    let px = x as f32 + (sx as f32 + 0.5) / 4.0;
                    let py = y as f32 + (sy as f32 + 0.5) / 4.0;
                    if in_rounded_square(px, py, s, radius) {
                        bg += 1.0 / 16.0;
                        if in_triangle(px, py, (ax, ay), (bx, by), (cx, cy)) {
                            tri += 1.0 / 16.0;
                        }
                    }
                }
            }
            // Léger dégradé vertical : un peu plus clair en haut, un peu plus sombre en bas.
            let t = y as f32 / s;
            let shade = |c: u8| {
                let c = c as f32;
                if t < 0.5 {
                    lerp(c + (255.0 - c) * 0.18, c, t * 2.0)
                } else {
                    lerp(c, c * 0.82, (t - 0.5) * 2.0)
                }
            };
            let base = [
                shade(background.r()),
                shade(background.g()),
                shade(background.b()),
            ];
            let fg = [
                foreground.r() as f32,
                foreground.g() as f32,
                foreground.b() as f32,
            ];
            let k = tri / bg.max(1e-6);
            let px = |i: usize| (base[i] + (fg[i] - base[i]) * k).round() as u8;
            out.extend_from_slice(&[px(0), px(1), px(2), (bg * 255.0) as u8]);
        }
    }
    out
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn in_rounded_square(x: f32, y: f32, s: f32, r: f32) -> bool {
    let cx = x.clamp(r, s - r);
    let cy = y.clamp(r, s - r);
    (x - cx).powi(2) + (y - cy).powi(2) <= r * r
}

fn in_triangle(x: f32, y: f32, a: (f32, f32), b: (f32, f32), c: (f32, f32)) -> bool {
    let sign = |p: (f32, f32), q: (f32, f32), r: (f32, f32)| {
        (p.0 - r.0) * (q.1 - r.1) - (q.0 - r.0) * (p.1 - r.1)
    };
    let p = (x, y);
    let d1 = sign(p, a, b);
    let d2 = sign(p, b, c);
    let d3 = sign(p, c, a);
    let neg = d1 < 0.0 || d2 < 0.0 || d3 < 0.0;
    let pos = d1 > 0.0 || d2 > 0.0 || d3 > 0.0;
    !(neg && pos)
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
    }
}
