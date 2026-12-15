//! Choix de l'exécutable principal d'un jeu dans son dossier (itch.io).

use std::path::{Path, PathBuf};

/// L'exécutable le plus probable du jeu `name` dans `dir`.
pub fn best(dir: &Path, name: &str) -> Option<PathBuf> {
    if cfg!(windows) {
        return crate::exeicon::guess_executables(dir, name)
            .into_iter()
            .next();
    }
    let mut found = Vec::new();
    collect(dir, 0, &mut found);
    let wanted = simplify(name);
    found.into_iter().max_by_key(|p| score(p, &wanted))
}

fn simplify(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect()
}

/// Programmes Linux : fichiers exécutables (hors bibliothèques et outils annexes).
fn collect(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let path = e.path();
        let name = e.file_name().to_string_lossy().to_lowercase();
        if name.starts_with('.') {
            continue;
        }
        if path.is_dir() {
            if depth < 3 {
                collect(&path, depth + 1, out);
            }
            continue;
        }
        let skipped = [
            ".so", ".dll", ".txt", ".png", ".json", ".pck", ".dat", ".pak",
        ]
        .iter()
        .any(|ext| name.ends_with(ext) || name.contains(".so."))
            || ["crash", "unins", "setup", "config"]
                .iter()
                .any(|w| name.contains(w));
        if !skipped && is_executable(&path) {
            out.push(path);
        }
    }
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    path.metadata()
        .is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn is_executable(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
}

fn score(path: &Path, wanted: &str) -> i64 {
    let file = path
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let stem = simplify(file.split('.').next().unwrap_or(&file));
    let mut s = 0;
    if !wanted.is_empty() && (wanted.contains(&stem) || stem.contains(wanted)) && !stem.is_empty() {
        s += 100;
    }
    if file.ends_with(".x86_64") || file.ends_with(".appimage") {
        s += 40;
    } else if file.ends_with(".sh") {
        s += 20;
    } else if file.ends_with(".x86") {
        s += 10;
    }
    // Moins profond : plus probable.
    s - path.components().count() as i64
}
