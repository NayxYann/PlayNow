//! Détection des jeux installés, launcher par launcher.

pub mod vdf;

// Les intégrations Windows sont compilées partout pour leurs tests (lecture des fichiers).
#[cfg_attr(not(windows), allow(dead_code))]
mod battlenet;
#[cfg_attr(windows, allow(dead_code))]
mod bottles;
#[cfg_attr(not(windows), allow(dead_code))]
mod ea;
mod executables;
mod itch;
#[cfg_attr(not(windows), allow(dead_code))]
mod rockstar;
#[cfg_attr(not(windows), allow(dead_code))]
mod ubisoft;
#[cfg_attr(not(windows), allow(dead_code))]
mod uninstall;

/// Programmes installés déclarés à Windows (pour trouver les icônes des launchers).
#[cfg(windows)]
pub use uninstall::Entry as UninstallEntry;
#[cfg(windows)]
pub fn uninstall_entries() -> Vec<UninstallEntry> {
    uninstall::entries()
}
#[cfg_attr(not(windows), allow(dead_code))]
mod xbox;

// Epic n'est scanné que sous Windows, mais on le compile partout pour repérer les erreurs.
#[cfg_attr(not(windows), allow(dead_code))]
mod epic;
#[cfg(windows)]
mod gog;
mod heroic;
pub mod multimc;
mod owned;
pub use owned::OwnedOptions;

/// Jeux possédés mais pas installés des intégrations demandées (voir `owned`).
pub fn scan_owned(opts: &OwnedOptions, installed: &[Game]) -> Vec<Game> {
    owned::scan(opts, installed)
}
// Riot n'existe que sous Windows ; compilé partout pour ses tests.
#[cfg(not(windows))]
mod lutris;
#[cfg_attr(not(windows), allow(dead_code))]
mod riot;
mod steam;

use crate::model::{Game, Source};
use std::path::PathBuf;

/// Sortie standard d'une commande, abandonnée au bout de `timeout` : un programme qui ne
/// répond pas (Lutris qui ouvre une fenêtre, PowerShell bloqué…) ne doit pas bloquer la
/// recherche des jeux, ni le bouton Actualiser.
pub(crate) fn output_timeout(
    mut cmd: std::process::Command,
    timeout: std::time::Duration,
) -> Option<(std::process::ExitStatus, Vec<u8>)> {
    use std::io::Read;
    use std::process::Stdio;
    let name = format!("{:?}", cmd.get_program());
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = cmd.spawn().ok()?;
    let mut out = child.stdout.take()?;
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = out.read_to_end(&mut buf);
        let _ = tx.send(buf);
    });
    let end = std::time::Instant::now() + timeout;
    let status = loop {
        if let Ok(Some(status)) = child.try_wait() {
            break status;
        }
        if std::time::Instant::now() > end {
            let _ = child.kill();
            let _ = child.wait();
            crate::config::log(format!(
                "{name} ne répond pas : abandonné après {timeout:?}"
            ));
            return None;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    };
    // Un programme lancé par la commande peut garder la sortie ouverte : on n'attend pas plus.
    let left = end.saturating_duration_since(std::time::Instant::now());
    let stdout = rx
        .recv_timeout(left.max(std::time::Duration::from_secs(2)))
        .ok()?;
    Some((status, stdout))
}

/// Dossiers Steam existants (bibliothèque locale des jaquettes, registre…).
pub fn steam_roots() -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = Vec::new();
    for r in steam::candidate_roots() {
        let key = std::fs::canonicalize(&r).unwrap_or(r.clone());
        if r.is_dir()
            && !roots
                .iter()
                .any(|x| std::fs::canonicalize(x).unwrap_or(x.clone()) == key)
        {
            roots.push(r);
        }
    }
    roots
}

/// Parcourt les launchers activés et disponibles sur ce système.
/// `minecraft_dir` : dossier de MultiMC / Prism indiqué par l'utilisateur (facultatif).
pub fn scan_all(enabled: impl Fn(Source) -> bool, minecraft_dir: Option<PathBuf>) -> Vec<Game> {
    let mut games = Vec::new();
    if enabled(Source::Steam) {
        games.extend(steam::scan());
    }
    #[cfg(windows)]
    {
        if enabled(Source::Epic) {
            games.extend(epic::scan());
        }
        if enabled(Source::Gog) {
            games.extend(gog::scan());
        }
        if enabled(Source::Riot) {
            games.extend(riot::scan());
        }
        if enabled(Source::BattleNet) {
            games.extend(battlenet::scan());
        }
        if enabled(Source::Ea) {
            games.extend(ea::scan());
        }
        if enabled(Source::Ubisoft) {
            games.extend(ubisoft::scan());
        }
        if enabled(Source::Xbox) {
            games.extend(xbox::scan());
        }
        if enabled(Source::Rockstar) {
            games.extend(rockstar::scan());
        }
    }
    if enabled(Source::Itch) {
        games.extend(itch::scan());
    }
    if enabled(Source::Heroic) {
        games.extend(heroic::scan());
    }
    #[cfg(not(windows))]
    if enabled(Source::Lutris) {
        games.extend(lutris::scan());
    }
    #[cfg(not(windows))]
    if enabled(Source::Bottles) {
        games.extend(bottles::scan());
    }
    if enabled(Source::MultiMc) {
        games.extend(multimc::scan(minecraft_dir.as_deref()));
    }

    games.sort_by_key(|g| g.name.to_lowercase());
    games
}

/// Fusionne un nouveau scan avec la bibliothèque existante :
/// garde les jaquettes et l'historique, retire les jeux désinstallés. Les jeux ajoutés à la
/// main ne viennent d'aucun scan : ils sont toujours gardés.
pub fn merge(old: &[Game], fresh: Vec<Game>) -> Vec<Game> {
    let manual = old.iter().filter(|g| g.source == Source::Manual).cloned();
    let mut games: Vec<Game> = fresh
        .into_iter()
        .map(|mut g| {
            if let Some(prev) = old.iter().find(|o| o.id == g.id) {
                g.cover = prev.cover.clone();
                g.cover_custom = prev.cover_custom;
                g.last_played = prev.last_played;
                g.playtime_secs = prev.playtime_secs;
                g.companions = prev.companions.clone();
                g.icon = prev.icon.clone();
                g.icon_custom = prev.icon_custom;
                g.cover_saved = prev.cover_saved.clone();
                g.icon_saved = prev.icon_saved.clone();
            }
            g
        })
        .collect();
    games.extend(manual);
    games.sort_by_key(|g| g.name.to_lowercase());
    games
}

/// Découpe des arguments comme une ligne de commande (`-a "deux mots"` → `-a`, `deux mots`).
pub fn split_args(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    let mut has = false;
    for c in text.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                has = true;
            }
            c if c.is_whitespace() && !quoted => {
                if has {
                    out.push(std::mem::take(&mut cur));
                    has = false;
                }
            }
            c => {
                cur.push(c);
                has = true;
            }
        }
    }
    if has {
        out.push(cur);
    }
    out
}

/// Inverse de `split_args` (pour afficher les arguments d'un jeu).
pub fn join_args(args: &[String]) -> String {
    args.iter()
        .map(|a| {
            if a.is_empty() || a.contains(char::is_whitespace) {
                format!("\"{a}\"")
            } else {
                a.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::LaunchMethod;

    #[test]
    fn arguments() {
        assert_eq!(
            split_args(r#"-a "deux mots" -b"#),
            ["-a", "deux mots", "-b"]
        );
        assert_eq!(split_args(r#"--x="" y"#), ["--x=", "y"]);
        assert!(split_args("   ").is_empty());
        let args = split_args(r#"-rom "C:\Jeux\Mon jeu.iso""#);
        assert_eq!(split_args(&join_args(&args)), args);
    }

    #[cfg(unix)]
    #[test]
    fn commande_qui_ne_repond_pas() {
        use std::time::{Duration, Instant};
        let mut cmd = std::process::Command::new("sh");
        cmd.args(["-c", "echo bonjour"]);
        let (status, out) = output_timeout(cmd, Duration::from_secs(5)).unwrap();
        assert!(status.success());
        assert_eq!(String::from_utf8_lossy(&out).trim(), "bonjour");
        let mut cmd = std::process::Command::new("sleep");
        cmd.arg("30");
        let begin = Instant::now();
        assert!(output_timeout(cmd, Duration::from_millis(500)).is_none());
        assert!(begin.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn jeux_ajoutes_a_la_main_gardes() {
        let manuel = Game::new(
            "manual:1".into(),
            "Mon jeu".into(),
            Source::Manual,
            LaunchMethod::Uri("x".into()),
        );
        let steam = Game::new(
            "steam:1".into(),
            "Zeta".into(),
            Source::Steam,
            LaunchMethod::Uri("y".into()),
        );
        let merged = merge(&[manuel, steam.clone()], vec![steam]);
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].id, "manual:1");
    }
}
