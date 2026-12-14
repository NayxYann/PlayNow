//! Porofessor (aide en jeu pour League of Legends), lancé avec les jeux Riot choisis.
//!
//! Deux versions existent :
//! - **Overwolf** : une application Overwolf, lancée par
//!   `OverwolfLauncher.exe -launchapp <identifiant> -from-desktop` ;
//! - **autonome** : un programme installé à part (`Porofessor….exe`).
//!
//! On cherche dans cet ordre : l'emplacement indiqué par l'utilisateur, la version autonome,
//! la version Overwolf, puis un raccourci « Porofessor » (Bureau, menu Démarrer).

use crate::model::Companion;
use std::path::{Path, PathBuf};

/// Identifiant de Porofessor dans Overwolf.
pub const OVERWOLF_APP_ID: &str = "pibhbkkgefgheeglaeemkkfjlhidhcedalapdggh";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Autonome,
    Overwolf,
    Raccourci,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Autonome => "version autonome",
            Kind::Overwolf => "version Overwolf",
            Kind::Raccourci => "raccourci",
        }
    }

    /// Seule la version autonome peut être fermée sans toucher à autre chose.
    pub fn can_close(self) -> bool {
        self == Kind::Autonome
    }
}

#[derive(Debug, Clone)]
pub struct Found {
    pub kind: Kind,
    pub path: PathBuf,
    pub args: Vec<String>,
}

impl Found {
    pub fn companion(&self, close_on_exit: bool) -> Companion {
        Companion {
            path: self.path.clone(),
            args: self.args.clone(),
            close_on_exit: close_on_exit && self.kind.can_close(),
        }
    }
}

fn is_porofessor_name(name: &str) -> bool {
    let n = name.to_lowercase();
    n.starts_with("porofessor") && !n.contains("uninstall")
}

fn overwolf(launcher: PathBuf) -> Found {
    Found {
        kind: Kind::Overwolf,
        path: launcher,
        args: vec![
            "-launchapp".into(),
            OVERWOLF_APP_ID.into(),
            "-from-desktop".into(),
        ],
    }
}

/// Reconnaît un fichier ou un dossier indiqué par l'utilisateur.
fn from_user(path: &Path) -> Option<Found> {
    if path.is_dir() {
        return find_exe_in(path).map(|exe| Found {
            kind: Kind::Autonome,
            path: exe,
            args: Vec::new(),
        });
    }
    if !path.is_file() {
        return None;
    }
    let name = path.file_name()?.to_string_lossy().to_lowercase();
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    Some(if name == "overwolflauncher.exe" {
        overwolf(path.to_path_buf())
    } else if ext == "lnk" || ext == "url" {
        Found {
            kind: Kind::Raccourci,
            path: path.to_path_buf(),
            args: Vec::new(),
        }
    } else {
        Found {
            kind: Kind::Autonome,
            path: path.to_path_buf(),
            args: Vec::new(),
        }
    })
}

/// Exécutable Porofessor dans un dossier (ou ses sous-dossiers directs).
fn find_exe_in(dir: &Path) -> Option<PathBuf> {
    let mut dirs = vec![dir.to_path_buf()];
    if let Ok(entries) = std::fs::read_dir(dir) {
        dirs.extend(entries.flatten().map(|e| e.path()).filter(|p| p.is_dir()));
    }
    for d in dirs {
        let Ok(entries) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in entries.flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().to_string();
            let is_exe = cfg!(not(windows)) || name.to_lowercase().ends_with(".exe");
            if p.is_file() && is_exe && is_porofessor_name(&name) {
                return Some(p);
            }
        }
    }
    None
}

/// Dossiers d'installation où chercher la version autonome.
fn install_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(local) = dirs::data_local_dir() {
        roots.push(local.join("Programs"));
        roots.push(local.clone());
    }
    for var in ["ProgramFiles", "ProgramFiles(x86)"] {
        if let Ok(p) = std::env::var(var) {
            roots.push(PathBuf::from(p));
        }
    }
    roots
}

fn find_standalone(roots: &[PathBuf]) -> Option<PathBuf> {
    for root in roots {
        let Ok(entries) = std::fs::read_dir(root) else {
            continue;
        };
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().to_lowercase();
            if name.contains("porofessor")
                && e.path().is_dir()
                && let Some(exe) = find_exe_in(&e.path())
            {
                return Some(exe);
            }
        }
    }
    None
}

fn find_overwolf() -> Option<Found> {
    // L'application doit être installée dans Overwolf…
    let installed = dirs::data_local_dir()
        .map(|d| d.join("Overwolf").join("Extensions").join(OVERWOLF_APP_ID))
        .is_some_and(|d| d.is_dir());
    if !installed {
        return None;
    }
    // … et Overwolf lui-même présent.
    ["ProgramFiles(x86)", "ProgramFiles"]
        .iter()
        .filter_map(|v| std::env::var(v).ok())
        .map(|p| {
            PathBuf::from(p)
                .join("Overwolf")
                .join("OverwolfLauncher.exe")
        })
        .find(|p| p.is_file())
        .map(overwolf)
}

fn find_shortcut() -> Option<Found> {
    let mut places = Vec::new();
    if let Some(d) = dirs::desktop_dir() {
        places.push(d);
    }
    if let Some(d) = dirs::data_dir() {
        places.push(d.join(r"Microsoft\Windows\Start Menu\Programs"));
    }
    if let Ok(p) = std::env::var("ProgramData") {
        places.push(PathBuf::from(p).join(r"Microsoft\Windows\Start Menu\Programs"));
    }
    for place in places {
        let mut dirs = vec![place.clone()];
        if let Ok(entries) = std::fs::read_dir(&place) {
            dirs.extend(entries.flatten().map(|e| e.path()).filter(|p| p.is_dir()));
        }
        for d in dirs {
            let Ok(entries) = std::fs::read_dir(&d) else {
                continue;
            };
            for e in entries.flatten() {
                let name = e.file_name().to_string_lossy().to_string();
                if is_porofessor_name(&name) && name.to_lowercase().ends_with(".lnk") {
                    return Some(Found {
                        kind: Kind::Raccourci,
                        path: e.path(),
                        args: Vec::new(),
                    });
                }
            }
        }
    }
    None
}

/// Cherche Porofessor : emplacement indiqué, sinon détection automatique (Windows).
pub fn detect(user_path: &str) -> Option<Found> {
    let user = user_path.trim().trim_matches('"');
    if !user.is_empty() {
        return from_user(Path::new(user));
    }
    if !cfg!(windows) {
        return None;
    }
    find_standalone(&install_roots())
        .map(|path| Found {
            kind: Kind::Autonome,
            path,
            args: Vec::new(),
        })
        .or_else(find_overwolf)
        .or_else(find_shortcut)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detection_version_autonome_et_chemins_manuels() {
        let root = std::env::temp_dir().join("playnow-test-poro");
        let _ = std::fs::remove_dir_all(&root);
        let app = root.join("Programs/porofessor/app-2.1.0");
        std::fs::create_dir_all(&app).unwrap();
        let exe_name = if cfg!(windows) {
            "Porofessor.exe"
        } else {
            "Porofessor"
        };
        std::fs::write(app.join(exe_name), b"").unwrap();
        std::fs::write(app.join("Uninstall Porofessor.exe"), b"").unwrap();

        // Recherche dans les dossiers d'installation.
        let found = find_standalone(&[root.join("Programs")]).unwrap();
        assert!(found.ends_with(exe_name));

        // Dossier indiqué par l'utilisateur.
        let f = detect(&root.join("Programs/porofessor").to_string_lossy()).unwrap();
        assert_eq!(f.kind, Kind::Autonome);
        assert!(f.companion(true).close_on_exit);

        // Lanceur Overwolf indiqué à la main : arguments ajoutés, jamais fermé.
        let ow = root.join("OverwolfLauncher.exe");
        std::fs::write(&ow, b"").unwrap();
        let f = detect(&ow.to_string_lossy()).unwrap();
        assert_eq!(f.kind, Kind::Overwolf);
        assert_eq!(f.args[1], OVERWOLF_APP_ID);
        assert!(!f.companion(true).close_on_exit);

        // Raccourci.
        let lnk = root.join("Porofessor.gg.lnk");
        std::fs::write(&lnk, b"").unwrap();
        assert_eq!(
            detect(&lnk.to_string_lossy()).unwrap().kind,
            Kind::Raccourci
        );

        // Chemin inexistant.
        assert!(detect(&root.join("rien").to_string_lossy()).is_none());
        let _ = std::fs::remove_dir_all(&root);
    }
}
