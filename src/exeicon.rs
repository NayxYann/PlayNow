//! Icône officielle d'un jeu, extraite de son exécutable Windows (`.exe`).
//!
//! Les exécutables Windows contiennent leurs icônes (ressources RT_GROUP_ICON). On les lit
//! directement dans le fichier, sans passer par Windows : ça marche donc aussi sous Linux
//! (jeux Proton, Wine, Heroic, Lutris…). On garde la plus grande image de la première icône.

use std::path::{Path, PathBuf};

/// Lit l'icône principale d'un exécutable et la renvoie en image.
pub fn extract(exe: &Path) -> Option<image::DynamicImage> {
    let bytes = std::fs::read(exe).ok()?;
    let pe = pelite::PeFile::from_bytes(&bytes).ok()?;
    let resources = pe.resources().ok()?;
    for icon in resources.icons() {
        let Ok((_, group)) = icon else { continue };
        let mut ico = Vec::new();
        if group.write(&mut ico).is_err() {
            continue;
        }
        if let Ok(img) = image::load_from_memory_with_format(&ico, image::ImageFormat::Ico) {
            return Some(img);
        }
        // Icône que le décodeur ICO refuse en bloc (tailles mal déclarées, formats mêlés…) :
        // on lit ses images une à une, de la plus grande à la plus petite.
        let mut entries: Vec<_> = group.entries().iter().collect();
        entries.sort_by_key(|e| std::cmp::Reverse(e.bytes_in_resource()));
        for e in entries {
            let Ok(data) = group.image(e.nId) else {
                continue;
            };
            if let Some(img) = single_image(data) {
                return Some(img);
            }
        }
    }
    None
}

/// Une image d'icône seule : PNG, ou bitmap DIB remis dans un petit fichier ICO.
fn single_image(data: &[u8]) -> Option<image::DynamicImage> {
    if data.starts_with(b"\x89PNG") {
        return image::load_from_memory_with_format(data, image::ImageFormat::Png).ok();
    }
    if data.len() < 16 {
        return None;
    }
    let le = |o: usize| i32::from_le_bytes([data[o], data[o + 1], data[o + 2], data[o + 3]]);
    let (w, h2) = (le(4), le(8));
    let h = h2.abs() / 2;
    if !(1..=256).contains(&w) || !(1..=256).contains(&h) {
        return None;
    }
    let mut ico = Vec::with_capacity(22 + data.len());
    ico.extend_from_slice(&[0, 0, 1, 0, 1, 0]);
    ico.push((w % 256) as u8);
    ico.push((h % 256) as u8);
    ico.extend_from_slice(&[0, 0, 1, 0, 32, 0]);
    ico.extend_from_slice(&(data.len() as u32).to_le_bytes());
    ico.extend_from_slice(&22u32.to_le_bytes());
    ico.extend_from_slice(data);
    image::load_from_memory_with_format(&ico, image::ImageFormat::Ico).ok()
}

/// Mots qui désignent un exécutable annexe (installateur, rapport de plantage, anti-triche…).
const NOT_THE_GAME: &[&str] = &[
    "unins",
    "uninstall",
    "setup",
    "install",
    "redist",
    "vcredist",
    "vc_redist",
    "dxsetup",
    "dotnet",
    "crash",
    "report",
    "easyanticheat",
    "beservice",
    "battleye",
    "helper",
    "update",
    "patcher",
    "cefprocess",
    "qtwebengine",
    "unitycrashhandler",
    "touchup",
    "cleanup",
    "prereq",
];

fn simplify(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect()
}

/// Exécutables probables du jeu dans son dossier, du plus au moins probable :
/// d'abord ceux dont le nom ressemble à celui du jeu, puis les plus gros.
pub fn guess_executables(dir: &Path, game_name: &str) -> Vec<PathBuf> {
    let wanted = simplify(game_name);
    let mut found: Vec<(i64, PathBuf)> = Vec::new();
    let mut dirs = vec![(dir.to_path_buf(), 0)];
    while let Some((d, depth)) = dirs.pop() {
        let Ok(entries) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                if depth < 2 {
                    dirs.push((p, depth + 1));
                }
                continue;
            }
            let name = e.file_name().to_string_lossy().to_lowercase();
            if !name.ends_with(".exe") || NOT_THE_GAME.iter().any(|w| name.contains(w)) {
                continue;
            }
            let stem = simplify(name.trim_end_matches(".exe"));
            let size = e.metadata().map(|m| m.len()).unwrap_or(0) as i64;
            // Ressemblance avec le nom du jeu, puis taille (en Mo), puis faible profondeur.
            let mut score = size / 1_000_000 - depth * 5;
            if !stem.is_empty() && (wanted.contains(&stem) || stem.contains(&wanted)) {
                score += 10_000;
            }
            found.push((score, p));
        }
    }
    found.sort_by_key(|(s, _)| std::cmp::Reverse(*s));
    found.into_iter().map(|(_, p)| p).take(5).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choix_de_l_executable() {
        let root = std::env::temp_dir().join("playnow-test-exe");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("bin")).unwrap();
        std::fs::write(root.join("unins000.exe"), vec![0u8; 3_000_000]).unwrap();
        std::fs::write(root.join("UnityCrashHandler64.exe"), vec![0u8; 2_000_000]).unwrap();
        std::fs::write(root.join("Launcher.exe"), vec![0u8; 100]).unwrap();
        std::fs::write(root.join("bin/HollowKnight.exe"), vec![0u8; 100]).unwrap();
        let r = guess_executables(&root, "Hollow Knight");
        let _ = std::fs::remove_dir_all(&root);
        assert!(r[0].ends_with("HollowKnight.exe"));
        assert!(!r.iter().any(|p| p.to_string_lossy().contains("unins")));
        assert!(!r.iter().any(|p| p.to_string_lossy().contains("Crash")));
    }

    /// Avec un vrai exécutable qui a une icône : `PLAYNOW_TEST_EXE=… cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn extraction_reelle() {
        let Ok(path) = std::env::var("PLAYNOW_TEST_EXE") else {
            return;
        };
        let img = extract(Path::new(&path)).expect("icône introuvable");
        assert!(img.width() >= 32);
    }

    #[test]
    fn image_d_icone_seule() {
        // Une image ICO 32×32 : son contenu après l'en-tête (22 octets) est l'image seule.
        let img = image::RgbaImage::from_pixel(32, 32, image::Rgba([10, 200, 30, 255]));
        let mut ico = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut ico, image::ImageFormat::Ico)
            .unwrap();
        let data = &ico.get_ref()[22..];
        let out = super::single_image(data).expect("image lue");
        assert_eq!(out.width(), 32);
    }
}
