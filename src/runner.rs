//! Lancement d'un jeu, suivi de son processus et fermeture automatique du launcher.
//!
//! Principe :
//! 1. On note si le launcher tournait déjà.
//! 2. On démarre le jeu (lien de protocole ou exécutable).
//! 3. On attend qu'un processus situé dans le dossier d'installation apparaisse.
//! 4. On attend qu'il disparaisse (avec une petite marge, certains jeux redémarrent).
//! 5. Si c'est réglé ainsi, on ferme le launcher.

use crate::model::{Game, LaunchMethod, Source};
use std::path::Path;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};
use sysinfo::{ProcessRefreshKind, ProcessStatus, ProcessesToUpdate, System, UpdateKind};

/// Temps laissé au launcher pour démarrer le jeu (mises à jour, connexion…).
const DETECT_TIMEOUT: Duration = Duration::from_secs(180);
const POLL: Duration = Duration::from_secs(2);
/// Nombre de relevés consécutifs sans processus avant de considérer la partie finie.
const GONE_POLLS: u32 = 3;

#[derive(Debug)]
pub enum RunEvent {
    /// Le jeu a été démarré, on attend son processus.
    Starting(String),
    /// Le processus du jeu est détecté.
    Running(String),
    /// La partie est finie (durée en secondes).
    Ended {
        id: String,
        seconds: u64,
    },
    /// Processus introuvable : on ne touche pas au launcher.
    NotDetected(String),
    LauncherClosed(Source),
    Error {
        id: String,
        message: String,
    },
}

pub struct RunOptions {
    pub close_launcher: bool,
    pub only_if_started_by_us: bool,
}

/// Démarre le jeu dans un thread et envoie les événements à l'interface.
pub fn launch(game: Game, opts: RunOptions, tx: Sender<RunEvent>, ctx: eframe::egui::Context) {
    std::thread::spawn(move || {
        let send = |e: RunEvent| {
            let _ = tx.send(e);
            ctx.request_repaint();
        };

        let mut sys = match System::new() {
            Ok(sys) => sys,
            Err(e) => {
                send(RunEvent::Error {
                    id: game.id.clone(),
                    message: format!("suivi des processus impossible : {e}"),
                });
                return;
            }
        };
        refresh(&mut sys);
        let launcher_was_running = launcher_running(&sys, game.source);

        if let Err(message) = start(&game.launch) {
            send(RunEvent::Error {
                id: game.id.clone(),
                message,
            });
            return;
        }
        send(RunEvent::Starting(game.id.clone()));

        let Some(dir) = game.install_dir.clone().filter(|d| d.is_dir()) else {
            send(RunEvent::NotDetected(game.id.clone()));
            return;
        };

        // Attente de l'apparition du jeu.
        let begin = Instant::now();
        loop {
            std::thread::sleep(POLL);
            refresh(&mut sys);
            if game_running(&sys, &dir, game.source) {
                break;
            }
            if begin.elapsed() > DETECT_TIMEOUT {
                send(RunEvent::NotDetected(game.id.clone()));
                return;
            }
        }
        send(RunEvent::Running(game.id.clone()));
        let started = Instant::now();

        // Attente de la fin de partie.
        let mut gone = 0;
        while gone < GONE_POLLS {
            std::thread::sleep(POLL);
            refresh(&mut sys);
            if game_running(&sys, &dir, game.source) {
                gone = 0;
            } else {
                gone += 1;
            }
        }
        send(RunEvent::Ended {
            id: game.id.clone(),
            seconds: started.elapsed().as_secs(),
        });

        let allowed = !(opts.only_if_started_by_us && launcher_was_running);
        if opts.close_launcher && allowed {
            // Petite pause : le launcher synchronise souvent les sauvegardes cloud juste après.
            std::thread::sleep(Duration::from_secs(5));
            close_launcher(game.source);
            send(RunEvent::LauncherClosed(game.source));
        }
    });
}

fn start(method: &LaunchMethod) -> Result<(), String> {
    match method {
        LaunchMethod::Uri(uri) => {
            open::that_detached(uri).map_err(|e| format!("impossible d'ouvrir {uri} : {e}"))
        }
        LaunchMethod::Exe { path, args, cwd } => {
            let mut cmd = std::process::Command::new(path);
            cmd.args(args);
            if let Some(cwd) = cwd {
                cmd.current_dir(cwd);
            }
            let mut child = cmd
                .spawn()
                .map_err(|e| format!("impossible de lancer {} : {e}", path.display()))?;
            // On attend la fin du processus dans un thread pour qu'il ne reste pas « zombie ».
            std::thread::spawn(move || child.wait());
            Ok(())
        }
    }
}

fn refresh(sys: &mut System) {
    sys.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing()
            .with_exe(UpdateKind::OnlyIfNotSet)
            .with_cmd(UpdateKind::OnlyIfNotSet)
            .with_cwd(UpdateKind::OnlyIfNotSet),
    );
}

/// Chemin normalisé pour comparer (minuscules sous Windows, séparateurs unifiés).
fn norm(p: &str) -> String {
    let s = p.replace('\\', "/");
    let s = s.trim_end_matches('/').to_string();
    if cfg!(windows) { s.to_lowercase() } else { s }
}

fn is_launcher_process(name: &str, source: Source) -> bool {
    source
        .launcher_processes()
        .iter()
        .any(|l| l.eq_ignore_ascii_case(name))
}

fn launcher_running(sys: &System, source: Source) -> bool {
    sys.processes()
        .values()
        .any(|p| is_launcher_process(&p.name().to_string_lossy(), source))
}

/// Un processus « appartient » au jeu si son exécutable, son dossier de travail
/// ou sa ligne de commande pointe dans le dossier d'installation (utile pour Wine/Proton).
fn game_running(sys: &System, dir: &Path, source: Source) -> bool {
    let dir = norm(&dir.to_string_lossy());
    if dir.len() < 4 {
        return false;
    }
    let me = sysinfo::get_current_pid().ok();
    let inside = |p: &str| {
        let p = norm(p);
        p == dir || p.starts_with(&format!("{dir}/"))
    };

    sys.processes().iter().any(|(pid, p)| {
        if Some(*pid) == me
            || matches!(p.status(), ProcessStatus::Zombie | ProcessStatus::Dead)
            || is_launcher_process(&p.name().to_string_lossy(), source)
        {
            return false;
        }
        p.exe().is_some_and(|e| inside(&e.to_string_lossy()))
            || p.cwd().is_some_and(|c| inside(&c.to_string_lossy()))
            || p.cmd().iter().any(|a| inside(&a.to_string_lossy()))
    })
}

pub fn close_launcher(source: Source) {
    if source == Source::Steam {
        // Fermeture propre de Steam (synchronise le cloud avant de quitter).
        let _ = open::that_detached("steam://exit");
        return;
    }
    let Ok(mut sys) = System::new() else { return };
    refresh(&mut sys);
    for p in sys.processes().values() {
        if is_launcher_process(&p.name().to_string_lossy(), source) {
            p.kill();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Simule un jeu qui tourne quelques secondes : `cargo test -- --ignored`.
    #[test]
    #[ignore]
    #[cfg(unix)]
    fn suivi_d_une_partie() {
        use crate::model::LaunchMethod;
        let dir = std::env::temp_dir().join("playnow-faux-jeu");
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("jeu.sh");
        std::fs::write(&script, "#!/bin/sh\nsleep 6\n").unwrap();
        let game = Game {
            id: "test:1".into(),
            name: "Faux jeu".into(),
            source: Source::Lutris,
            launch: LaunchMethod::Exe {
                path: "/bin/sh".into(),
                args: vec![script.to_string_lossy().into()],
                cwd: None,
            },
            install_dir: Some(dir),
            steam_appid: None,
            cover: None,
            cover_custom: false,
            last_played: None,
        };
        // Faux launcher : une copie de `sleep` nommée « lutris ».
        let fake = std::env::temp_dir().join("playnow-faux-launcher");
        std::fs::create_dir_all(&fake).unwrap();
        let fake_bin = fake.join("lutris");
        std::fs::copy("/bin/sleep", &fake_bin).unwrap();
        let mut launcher = std::process::Command::new(&fake_bin)
            .arg("300")
            .spawn()
            .unwrap();

        let (tx, rx) = std::sync::mpsc::channel();
        let opts = RunOptions {
            close_launcher: true,
            only_if_started_by_us: false,
        };
        launch(game, opts, tx, eframe::egui::Context::default());
        let events: Vec<String> = rx.iter().map(|e| format!("{e:?}")).collect();
        println!("{events:#?}");
        assert!(events[0].starts_with("Starting"));
        assert!(events[1].starts_with("Running"));
        assert!(events[2].starts_with("Ended"));
        assert!(events[3].starts_with("LauncherClosed"));
        // Le faux launcher a bien été tué.
        assert!(launcher.wait().map(|s| !s.success()).unwrap_or(false));
    }

    #[test]
    fn normalisation() {
        // Sous Windows, la casse n'a pas d'importance : on compare en minuscules.
        let expected = |s: &str| {
            if cfg!(windows) {
                s.to_lowercase()
            } else {
                s.to_string()
            }
        };
        assert_eq!(norm("/home/a/Games/X/"), expected("/home/a/Games/X"));
        assert_eq!(norm(r"C:\Jeux\X"), expected("C:/Jeux/X"));
    }
}
