//! Démarrage automatique à l'ouverture de la session.
//!
//! - Windows : valeur « PlayNow » dans HKCU\Software\Microsoft\Windows\CurrentVersion\Run
//! - Linux   : fichier ~/.config/autostart/playnow.desktop (norme freedesktop)

/// Argument ajouté au lancement automatique : PlayNow démarre caché si le réglage le demande.
pub const AUTOSTART_ARG: &str = "--autostart";

fn exe() -> Result<std::path::PathBuf, String> {
    std::env::current_exe().map_err(|e| format!("chemin de PlayNow introuvable : {e}"))
}

#[cfg(windows)]
pub fn set(enabled: bool) -> Result<(), String> {
    use winreg::RegKey;
    use winreg::enums::{HKEY_CURRENT_USER, KEY_SET_VALUE};
    let run = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(
            r"Software\Microsoft\Windows\CurrentVersion\Run",
            KEY_SET_VALUE,
        )
        .map_err(|e| format!("registre inaccessible : {e}"))?;
    if enabled {
        let cmd = format!("\"{}\" {AUTOSTART_ARG}", exe()?.display());
        run.set_value("PlayNow", &cmd)
            .map_err(|e| format!("écriture dans le registre impossible : {e}"))
    } else {
        match run.delete_value("PlayNow") {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(format!("suppression impossible : {e}")),
        }
    }
}

#[cfg(not(windows))]
pub fn set(enabled: bool) -> Result<(), String> {
    let dir = dirs::config_dir()
        .ok_or("dossier de configuration introuvable")?
        .join("autostart");
    let file = dir.join("playnow.desktop");
    if enabled {
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let content = format!(
            "[Desktop Entry]\nType=Application\nName=PlayNow\nComment=Lanceur de jeux\n\
             Exec=\"{}\" {AUTOSTART_ARG}\nTerminal=false\nX-GNOME-Autostart-enabled=true\n",
            exe()?.display()
        );
        std::fs::write(&file, content).map_err(|e| format!("écriture impossible : {e}"))
    } else {
        match std::fs::remove_file(&file) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(format!("suppression impossible : {e}")),
        }
    }
}
