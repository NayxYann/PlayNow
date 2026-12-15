//! Minecraft : instances de MultiMC et de Prism Launcher (même principe, deux launchers).
//!
//! Chaque instance est un dossier de `instances/` contenant `instance.cfg` (clé `name=`).
//! Lancement : `<launcher> -d <dossier de données> -l <instance>`.
//!
//! Le dossier est cherché aux emplacements habituels ; comme dans Playnite, on peut aussi
//! indiquer l'emplacement du launcher dans Intégrations → Minecraft (indispensable pour
//! MultiMC sous Windows, qui est « portable » et peut être n'importe où).

use crate::model::{Game, LaunchMethod, Source};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    MultiMc,
    Prism,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::MultiMc => "MultiMC",
            Kind::Prism => "Prism Launcher",
        }
    }
}

/// Un launcher Minecraft trouvé sur le disque.
#[derive(Debug, Clone)]
pub struct Install {
    pub kind: Kind,
    /// Dossier de données (contient `instances/`).
    pub data_dir: PathBuf,
    /// Commande de lancement : programme + arguments placés avant `-d … -l …`.
    pub program: PathBuf,
    pub program_args: Vec<String>,
}

fn exe(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    }
}

/// Programme trouvé dans le PATH.
fn in_path(name: &str) -> Option<PathBuf> {
    let paths = std::env::var_os("PATH")?;
    std::env::split_paths(&paths)
        .map(|d| d.join(exe(name)))
        .find(|p| p.is_file())
}

/// Dossier `instances` réel (clé `InstanceDir` du fichier de configuration, sinon `instances`).
fn instances_dir(data: &Path) -> PathBuf {
    for cfg in ["prismlauncher.cfg", "multimc.cfg"] {
        if let Ok(text) = std::fs::read_to_string(data.join(cfg))
            && let Some(v) = ini_value(&text, "InstanceDir")
        {
            let p = PathBuf::from(v);
            return if p.is_absolute() { p } else { data.join(p) };
        }
    }
    data.join("instances")
}

fn ini_value(text: &str, key: &str) -> Option<String> {
    text.lines().find_map(|l| {
        let (k, v) = l.split_once('=')?;
        (k.trim() == key && !v.trim().is_empty()).then(|| v.trim().to_string())
    })
}

/// Reconnaît un dossier choisi par l'utilisateur : dossier du launcher (portable) ou de données.
fn from_user_dir(dir: &Path) -> Option<Install> {
    if !dir.is_dir() {
        return None;
    }
    let candidates = [
        (Kind::Prism, exe("prismlauncher")),
        (Kind::MultiMc, exe("MultiMC")),
    ];
    for (kind, name) in &candidates {
        let program = dir.join(name);
        if program.is_file() {
            return Some(Install {
                kind: *kind,
                data_dir: dir.to_path_buf(),
                program,
                program_args: Vec::new(),
            });
        }
    }
    // Dossier de données seul : on devine le launcher d'après son fichier de configuration.
    let kind = if dir.join("multimc.cfg").is_file() {
        Kind::MultiMc
    } else {
        Kind::Prism
    };
    instances_dir(dir).is_dir().then(|| Install {
        kind,
        data_dir: dir.to_path_buf(),
        program: default_program(kind).unwrap_or_else(|| PathBuf::from(exe("prismlauncher"))),
        program_args: Vec::new(),
    })
}

fn default_program(kind: Kind) -> Option<PathBuf> {
    match kind {
        Kind::Prism => {
            #[cfg(windows)]
            if let Some(local) = dirs::data_local_dir() {
                let p = local.join(r"Programs\PrismLauncher\prismlauncher.exe");
                if p.is_file() {
                    return Some(p);
                }
            }
            in_path("prismlauncher")
        }
        Kind::MultiMc => in_path("multimc").or_else(|| in_path("MultiMC")),
    }
}

/// Tous les launchers Minecraft trouvés (le dossier choisi par l'utilisateur en premier).
pub fn detect(user_dir: Option<&Path>) -> Vec<Install> {
    let mut found: Vec<Install> = Vec::new();
    if let Some(i) = user_dir.and_then(from_user_dir) {
        found.push(i);
    }

    let data = dirs::data_dir();
    // Prism Launcher installé normalement.
    if let Some(d) = data.as_ref().map(|d| d.join("PrismLauncher"))
        && instances_dir(&d).is_dir()
        && let Some(program) = default_program(Kind::Prism)
    {
        found.push(Install {
            kind: Kind::Prism,
            data_dir: d,
            program,
            program_args: Vec::new(),
        });
    }
    #[cfg(target_os = "linux")]
    if let Some(home) = dirs::home_dir() {
        // Prism en Flatpak.
        let d = home.join(".var/app/org.prismlauncher.PrismLauncher/data/PrismLauncher");
        if instances_dir(&d).is_dir() {
            found.push(Install {
                kind: Kind::Prism,
                data_dir: d,
                program: "flatpak".into(),
                program_args: vec!["run".into(), "org.prismlauncher.PrismLauncher".into()],
            });
        }
        // MultiMC (paquet .deb : tout est dans ~/.local/share/multimc).
        let d = home.join(".local/share/multimc");
        let program = d.join("MultiMC");
        if instances_dir(&d).is_dir() && program.is_file() {
            found.push(Install {
                kind: Kind::MultiMc,
                data_dir: d,
                program,
                program_args: Vec::new(),
            });
        }
    }

    // Pas de doublon (même dossier de données).
    let mut unique: Vec<Install> = Vec::new();
    for i in found {
        let key = std::fs::canonicalize(&i.data_dir).unwrap_or(i.data_dir.clone());
        if !unique
            .iter()
            .any(|u| std::fs::canonicalize(&u.data_dir).unwrap_or(u.data_dir.clone()) == key)
        {
            unique.push(i);
        }
    }
    unique
}

pub fn scan(user_dir: Option<&Path>) -> Vec<Game> {
    detect(user_dir).iter().flat_map(scan_install).collect()
}

fn scan_install(install: &Install) -> Vec<Game> {
    let mut games = Vec::new();
    let dir = instances_dir(&install.data_dir);
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return games;
    };
    for entry in entries.flatten() {
        let folder = entry.file_name().to_string_lossy().to_string();
        // Dossiers techniques (_MMC_TEMP, _LAUNCHER_TEMP, .tmp…).
        if folder.starts_with('_') || folder.starts_with('.') {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(entry.path().join("instance.cfg")) else {
            continue;
        };
        let name = ini_value(&text, "name").unwrap_or_else(|| folder.clone());
        // Icône de l'instance (clé iconKey), si c'est un fichier ajouté par l'utilisateur.
        let icon_source = ini_value(&text, "iconKey").and_then(|key| {
            ["png", "jpg", "ico"]
                .iter()
                .map(|ext| install.data_dir.join("icons").join(format!("{key}.{ext}")))
                .find(|p| p.is_file())
        });
        let mut args = install.program_args.clone();
        args.extend([
            "-d".into(),
            install.data_dir.to_string_lossy().to_string(),
            "-l".into(),
            folder.clone(),
        ]);
        games.push(Game {
            id: format!("minecraft:{}:{folder}", install.kind.label()),
            name,
            source: Source::MultiMc,
            launch: LaunchMethod::Exe {
                path: install.program.clone(),
                args,
                cwd: None,
            },
            install_dir: Some(entry.path()),
            steam_appid: None,
            cover: None,
            cover_custom: false,
            last_played: None,
            playtime_secs: 0,
            companions: Vec::new(),
            icon: None,
            icon_custom: false,
            icon_source,
            cover_source: None,
            cover_url: None,
            cover_saved: None,
            installed: true,
            icon_saved: None,
        });
    }
    games
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instances_d_un_launcher_portable() {
        let root = std::env::temp_dir().join("playnow-test-multimc");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("instances/1.20.1 Fabric")).unwrap();
        std::fs::create_dir_all(root.join("instances/_MMC_TEMP")).unwrap();
        std::fs::write(root.join(exe("MultiMC")), b"").unwrap();
        std::fs::write(
            root.join("instances/1.20.1 Fabric/instance.cfg"),
            "[General]\nInstanceType=OneSix\nname=Survie entre amis\n",
        )
        .unwrap();
        let install = from_user_dir(&root).unwrap();
        assert_eq!(install.kind, Kind::MultiMc);
        let games = scan_install(&install);
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].name, "Survie entre amis");
        assert_eq!(games[0].cover_query(), "Minecraft");
        match &games[0].launch {
            LaunchMethod::Exe { args, .. } => {
                assert_eq!(args[args.len() - 2], "-l");
                assert_eq!(args[args.len() - 1], "1.20.1 Fabric");
            }
            _ => panic!("lancement inattendu"),
        }
    }
}
