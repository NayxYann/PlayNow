//! Xbox / Microsoft Store (Windows) : jeux PC Xbox et Game Pass.
//!
//! Les jeux sont des paquets d'application Windows. PowerShell (`Get-AppxPackage`) donne leur
//! dossier ; un jeu y a un fichier `MicrosoftGame.config` (nom affiché, exécutable, logo). Le
//! lancement passe par `shell:AppsFolder\<famille du paquet>!<application>`, comme le menu
//! Démarrer.

use crate::model::{Game, LaunchMethod, Source};
use std::path::Path;

/// Valeur de l'attribut `name="…"` dans la première balise `<tag …>`.
fn attr(xml: &str, tag: &str, name: &str) -> Option<String> {
    let start = xml.find(&format!("<{tag} "))?;
    let element = &xml[start..start + xml[start..].find('>')?];
    let key = format!(" {name}=\"");
    let pos = element.find(&key)? + key.len();
    let end = element[pos..].find('"')?;
    let v = element[pos..pos + end].trim().to_string();
    (!v.is_empty()).then_some(v)
}

/// Texte de la balise `<tag>…</tag>`.
fn text_of(xml: &str, tag: &str) -> Option<String> {
    let start = xml.find(&format!("<{tag}>"))? + tag.len() + 2;
    let end = xml[start..].find(&format!("</{tag}>"))?;
    let v = xml[start..start + end].trim().to_string();
    (!v.is_empty()).then_some(v)
}

/// Jeu décrit par le MicrosoftGame.config de ce dossier.
pub fn game_in(dir: &Path, family: &str) -> Option<Game> {
    let config = std::fs::read_to_string(dir.join("MicrosoftGame.config")).ok()?;
    let name = attr(&config, "ShellVisuals", "DefaultDisplayName")
        .filter(|n| !n.starts_with("ms-resource:"))
        .or_else(|| attr(&config, "Identity", "Name"))?;
    let app = attr(&config, "Executable", "Id").unwrap_or_else(|| "Game".into());
    let mut g = Game::new(
        format!("xbox:{family}"),
        name,
        Source::Xbox,
        LaunchMethod::Uri(format!(r"shell:AppsFolder\{family}!{app}")),
    );
    // Icône : le logo carré du jeu, sinon son exécutable.
    g.icon_source = ["Square150x150Logo", "StoreLogo", "Square44x44Logo"]
        .iter()
        .filter_map(|k| attr(&config, "ShellVisuals", k))
        .map(|rel| dir.join(rel.replace('\\', std::path::MAIN_SEPARATOR_STR)))
        .find(|p| p.is_file())
        .or_else(|| {
            attr(&config, "Executable", "Name")
                .map(|exe| dir.join(exe.replace('\\', std::path::MAIN_SEPARATOR_STR)))
                .filter(|p| p.is_file())
        });
    // Jaquette officielle de la boutique Microsoft (StoreId du jeu).
    g.cover_url = text_of(&config, "StoreId").map(|id| format!("msstore:{id}"));
    g.install_dir = Some(dir.to_path_buf());
    Some(g)
}

#[cfg(windows)]
pub fn scan() -> Vec<Game> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let script = "Get-AppxPackage | Where-Object { -not $_.IsFramework -and $_.InstallLocation -and \
                  (Test-Path (Join-Path $_.InstallLocation 'MicrosoftGame.config')) } | \
                  ForEach-Object { $_.PackageFamilyName + '|' + $_.InstallLocation }";
    let mut cmd = std::process::Command::new("powershell");
    cmd.args(["-NoProfile", "-NonInteractive", "-Command", script])
        .creation_flags(CREATE_NO_WINDOW);
    let Some((_, stdout)) = super::output_timeout(cmd, std::time::Duration::from_secs(60)) else {
        return Vec::new();
    };
    let mut games: Vec<Game> = Vec::new();
    for line in String::from_utf8_lossy(&stdout).lines() {
        let Some((family, dir)) = line.trim().split_once('|') else {
            continue;
        };
        if let Some(g) = game_in(&std::path::PathBuf::from(dir), family)
            && !games.iter().any(|x| x.id == g.id)
        {
            games.push(g);
        }
    }
    games
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jeu_xbox() {
        let dir = std::env::temp_dir().join("playnow-xbox-fh5");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("StoreLogo.png"), b"png").unwrap();
        std::fs::write(
            dir.join("MicrosoftGame.config"),
            r#"<?xml version="1.0"?><Game configVersion="1">
            <Identity Name="Microsoft.624F8B84B80" Publisher="CN=x" Version="1.0.0.0"/>
            <ExecutableList><Executable Name="ForzaHorizon5.exe" Id="ForzaHorizon5" TargetDeviceFamily="PC"/></ExecutableList>
            <StoreId>9NKX70BBCDRN</StoreId>
            <ShellVisuals DefaultDisplayName="Forza Horizon 5" PublisherDisplayName="Xbox" StoreLogo="StoreLogo.png"/>
            </Game>"#,
        )
        .unwrap();
        let g = game_in(&dir, "Microsoft.624F8B84B80_8wekyb3d8bbwe").expect("jeu");
        assert_eq!(g.name, "Forza Horizon 5");
        assert!(matches!(&g.launch, LaunchMethod::Uri(u)
            if u == r"shell:AppsFolder\Microsoft.624F8B84B80_8wekyb3d8bbwe!ForzaHorizon5"));
        assert!(g.icon_source.is_some_and(|p| p.ends_with("StoreLogo.png")));
        assert_eq!(g.cover_url.as_deref(), Some("msstore:9NKX70BBCDRN"));
    }
}
