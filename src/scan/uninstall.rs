//! Programmes déclarés dans « Ajouter ou supprimer des programmes » de Windows (clés
//! `Uninstall` du registre). Battle.net, l'EA app, Ubisoft Connect et Rockstar y inscrivent
//! leurs jeux.

use std::path::PathBuf;

#[derive(Debug, Clone, Default)]
pub struct Entry {
    /// Nom de la clé dans le registre.
    pub key: String,
    pub name: String,
    pub install_dir: Option<PathBuf>,
    pub icon: Option<PathBuf>,
    pub uninstall: String,
    pub publisher: String,
}

/// Toutes les entrées (machine 64 et 32 bits, utilisateur).
#[cfg(windows)]
pub fn entries() -> Vec<Entry> {
    use winreg::RegKey;
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    const PATHS: [&str; 2] = [
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
        r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
    ];
    let mut out: Vec<Entry> = Vec::new();
    for hive in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
        let root = RegKey::predef(hive);
        for path in PATHS {
            let Ok(list) = root.open_subkey(path) else {
                continue;
            };
            for key_name in list.enum_keys().flatten() {
                let Ok(key) = list.open_subkey(&key_name) else {
                    continue;
                };
                let get = |n: &str| {
                    key.get_value::<String, _>(n)
                        .ok()
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                };
                let Some(name) = get("DisplayName") else {
                    continue;
                };
                if out.iter().any(|e| e.key == key_name) {
                    continue;
                }
                out.push(Entry {
                    key: key_name.clone(),
                    name,
                    install_dir: get("InstallLocation")
                        .map(|p| PathBuf::from(p.trim_matches('"')))
                        .filter(|p| p.is_dir()),
                    icon: get("DisplayIcon").and_then(|i| icon_path(&i)),
                    uninstall: get("UninstallString").unwrap_or_default(),
                    publisher: get("Publisher").unwrap_or_default(),
                });
            }
        }
    }
    out
}

/// `"C:\Jeu\jeu.exe",0` → `C:\Jeu\jeu.exe` (si le fichier existe).
pub fn icon_path(display_icon: &str) -> Option<PathBuf> {
    let s = display_icon.trim();
    let s = match s.rsplit_once(',') {
        Some((path, index)) if index.trim().trim_start_matches('-').parse::<i32>().is_ok() => path,
        _ => s,
    };
    let p = PathBuf::from(s.trim().trim_matches('"'));
    p.is_file().then_some(p)
}

/// Valeur d'une option `--cle=valeur` ou `-cle=valeur` dans une ligne de commande
/// (guillemets acceptés).
pub fn arg_value(cmd: &str, key: &str) -> Option<String> {
    let pos = cmd.find(key)?;
    let rest = &cmd[pos + key.len()..];
    let value = if let Some(quoted) = rest.strip_prefix('"') {
        &quoted[..quoted.find('"')?]
    } else {
        &rest[..rest.find(char::is_whitespace).unwrap_or(rest.len())]
    };
    let value = value.trim_matches('"');
    (!value.is_empty()).then(|| value.to_string())
}

/// Exécutable au début d'une ligne de commande (`"C:\a b\x.exe" --opt` → `C:\a b\x.exe`).
pub fn command_exe(cmd: &str) -> Option<PathBuf> {
    let cmd = cmd.trim();
    let exe = if let Some(rest) = cmd.strip_prefix('"') {
        &rest[..rest.find('"')?]
    } else {
        let lower = cmd.to_lowercase();
        &cmd[..lower.find(".exe").map(|i| i + 4).unwrap_or(cmd.len())]
    };
    Some(PathBuf::from(exe))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options() {
        let bn = r#""C:\ProgramData\Battle.net\Agent\Blizzard Uninstaller.exe" --lang=frFR --uid=prometheus --displayname="Overwatch""#;
        assert_eq!(arg_value(bn, "--uid=").as_deref(), Some("prometheus"));
        assert_eq!(
            arg_value(bn, "--displayname=").as_deref(),
            Some("Overwatch")
        );
        let rs = r#""C:\Program Files\Rockstar Games\Launcher\uninstall.exe" -uninstall=gta5"#;
        assert_eq!(arg_value(rs, "-uninstall=").as_deref(), Some("gta5"));
        assert_eq!(
            command_exe(rs),
            Some(PathBuf::from(
                r"C:\Program Files\Rockstar Games\Launcher\uninstall.exe"
            ))
        );
        assert_eq!(
            command_exe(r"C:\Jeux\x.exe /S"),
            Some(PathBuf::from(r"C:\Jeux\x.exe"))
        );
        assert_eq!(arg_value("rien", "--uid="), None);
    }
}
