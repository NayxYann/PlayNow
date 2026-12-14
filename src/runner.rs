//! Lancement d'un jeu, suivi de son processus et fermeture automatique du launcher.
//!
//! Déroulement d'une session (chaque étape est envoyée à l'interface) :
//! 1. On note si le launcher tournait déjà, puis on démarre le jeu.
//! 2. `Waiting` : on attend qu'un processus du dossier d'installation apparaisse
//!    (le launcher peut faire une mise à jour, se connecter…).
//! 3. `Playing` : le jeu tourne ; on mesure le temps de jeu.
//! 4. `Ended` : le jeu est fermé (avec une marge : certains jeux redémarrent).
//! 5. `Closing` : compte à rebours avant de fermer le launcher (annulable).
//! 6. `Finished` : toujours envoyé en dernier, avec le résultat.
//!
//! L'utilisateur peut à tout moment arrêter le suivi ou garder le launcher ouvert.

use crate::model::{Game, LaunchMethod, Source};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};
use sysinfo::{ProcessRefreshKind, ProcessStatus, ProcessesToUpdate, System, UpdateKind};

/// Temps laissé au launcher pour démarrer le jeu (mises à jour, connexion…).
const DETECT_TIMEOUT: Duration = Duration::from_secs(300);
const POLL: Duration = Duration::from_secs(2);
/// Nombre de relevés consécutifs sans processus avant de considérer la partie finie.
const GONE_POLLS: u32 = 3;

/// Commandes de l'interface vers une session en cours.
#[derive(Default)]
pub struct Control {
    /// Arrêter de suivre le jeu (sans fermer le launcher).
    pub stop: AtomicBool,
    /// Ne pas fermer le launcher à la fin.
    pub keep_launcher: AtomicBool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Partie terminée, launcher fermé.
    LauncherClosed,
    /// Partie terminée, launcher laissé ouvert (réglage, choix de l'utilisateur, ou déjà ouvert).
    LauncherKept,
    /// Le jeu n'a pas été repéré : on n'a pas touché au launcher.
    NotDetected,
    /// L'utilisateur a arrêté le suivi.
    Stopped,
    /// Le lancement a échoué.
    Failed,
}

#[derive(Debug)]
pub enum RunEvent {
    Waiting(String),
    Playing(String),
    Ended {
        id: String,
        seconds: u64,
    },
    Closing {
        id: String,
        delay: u32,
    },
    Finished {
        id: String,
        outcome: Outcome,
        message: Option<String>,
    },
}

pub struct RunOptions {
    pub close_launcher: bool,
    pub close_delay_secs: u32,
    pub only_if_started_by_us: bool,
}

/// Démarre le jeu dans un thread et envoie les événements à l'interface.
pub fn launch(
    game: Game,
    opts: RunOptions,
    control: Arc<Control>,
    tx: Sender<RunEvent>,
    ctx: eframe::egui::Context,
) {
    std::thread::spawn(move || {
        let id = game.id.clone();
        let send = |e: RunEvent| {
            let _ = tx.send(e);
            ctx.request_repaint();
        };
        let finish = |outcome: Outcome, message: Option<String>| {
            send(RunEvent::Finished {
                id: id.clone(),
                outcome,
                message,
            });
        };
        let stopped = || control.stop.load(Ordering::Relaxed);

        let mut sys = match System::new() {
            Ok(sys) => sys,
            Err(e) => {
                // Sans suivi des processus, on peut quand même lancer le jeu.
                let r = start(&game.launch);
                return finish(
                    if r.is_ok() {
                        Outcome::NotDetected
                    } else {
                        Outcome::Failed
                    },
                    Some(r.err().unwrap_or(format!("suivi impossible : {e}"))),
                );
            }
        };
        refresh(&mut sys);
        let launcher_was_running = launcher_running(&sys, game.source);

        if let Err(message) = start(&game.launch) {
            return finish(Outcome::Failed, Some(message));
        }
        send(RunEvent::Waiting(id.clone()));

        let Some(dir) = game.install_dir.clone().filter(|d| d.is_dir()) else {
            return finish(
                Outcome::NotDetected,
                Some("dossier d'installation inconnu".into()),
            );
        };

        // Attente de l'apparition du jeu.
        let begin = Instant::now();
        loop {
            sleep_unless(POLL, &stopped);
            if stopped() {
                return finish(Outcome::Stopped, None);
            }
            refresh(&mut sys);
            if game_running(&sys, &dir, game.source) {
                break;
            }
            if begin.elapsed() > DETECT_TIMEOUT {
                return finish(Outcome::NotDetected, None);
            }
        }
        send(RunEvent::Playing(id.clone()));
        let started = Instant::now();

        // Attente de la fin de partie.
        let mut gone = 0;
        while gone < GONE_POLLS {
            sleep_unless(POLL, &stopped);
            if stopped() {
                let seconds = started.elapsed().as_secs();
                send(RunEvent::Ended {
                    id: id.clone(),
                    seconds,
                });
                return finish(Outcome::Stopped, None);
            }
            refresh(&mut sys);
            if game_running(&sys, &dir, game.source) {
                gone = 0;
            } else {
                gone += 1;
            }
        }
        // On retire la marge de détection de fin.
        let seconds = started
            .elapsed()
            .saturating_sub(POLL * GONE_POLLS)
            .as_secs();
        send(RunEvent::Ended {
            id: id.clone(),
            seconds,
        });

        // Fermeture du launcher.
        refresh(&mut sys);
        let still_open = launcher_running(&sys, game.source) || game.source == Source::Steam;
        let allowed = !(opts.only_if_started_by_us && launcher_was_running);
        if !opts.close_launcher || !allowed || !still_open {
            return finish(Outcome::LauncherKept, None);
        }
        send(RunEvent::Closing {
            id: id.clone(),
            delay: opts.close_delay_secs,
        });
        let keep = || control.keep_launcher.load(Ordering::Relaxed) || stopped();
        sleep_unless(Duration::from_secs(opts.close_delay_secs as u64), &keep);
        if keep() {
            return finish(Outcome::LauncherKept, None);
        }
        close_launcher(game.source);
        finish(Outcome::LauncherClosed, None);
    });
}

/// Attend `total`, en se réveillant tôt si `cancel` devient vrai.
fn sleep_unless(total: Duration, cancel: &dyn Fn() -> bool) {
    let step = Duration::from_millis(200);
    let end = Instant::now() + total;
    while Instant::now() < end {
        if cancel() {
            return;
        }
        std::thread::sleep(step.min(end.saturating_duration_since(Instant::now())));
    }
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

    #[cfg(unix)]
    fn faux_jeu(nom: &str, duree: u32) -> Game {
        use crate::model::LaunchMethod;
        let dir = std::env::temp_dir().join(format!("playnow-{nom}"));
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("jeu.sh");
        std::fs::write(&script, format!("#!/bin/sh\nsleep {duree}\n")).unwrap();
        Game {
            id: format!("test:{nom}"),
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
            playtime_secs: 0,
        }
    }

    #[cfg(unix)]
    fn faux_launcher() -> std::process::Child {
        // Une copie de `sleep` nommée « lutris ».
        let fake = std::env::temp_dir().join("playnow-faux-launcher");
        std::fs::create_dir_all(&fake).unwrap();
        let fake_bin = fake.join("lutris");
        let _ = std::fs::copy("/bin/sleep", &fake_bin);
        std::process::Command::new(&fake_bin)
            .arg("300")
            .spawn()
            .unwrap()
    }

    #[cfg(unix)]
    fn noms(rx: std::sync::mpsc::Receiver<RunEvent>) -> Vec<String> {
        rx.iter()
            .map(|e| {
                let s = format!("{e:?}");
                s.split([' ', '(']).next().unwrap().to_string()
                    + &match e {
                        RunEvent::Finished { outcome, .. } => format!(":{outcome:?}"),
                        _ => String::new(),
                    }
            })
            .collect()
    }

    /// Partie complète puis fermeture du launcher après le délai : `cargo test -- --ignored`.
    #[test]
    #[ignore]
    #[cfg(unix)]
    fn partie_puis_fermeture_du_launcher() {
        let mut launcher = faux_launcher();
        let (tx, rx) = std::sync::mpsc::channel();
        let opts = RunOptions {
            close_launcher: true,
            close_delay_secs: 2,
            only_if_started_by_us: false,
        };
        let control = Arc::new(Control::default());
        launch(
            faux_jeu("partie", 5),
            opts,
            control,
            tx,
            eframe::egui::Context::default(),
        );
        let ev = noms(rx);
        println!("{ev:?}");
        assert_eq!(
            ev,
            [
                "Waiting",
                "Playing",
                "Ended",
                "Closing",
                "Finished:LauncherClosed"
            ]
        );
        assert!(launcher.wait().map(|s| !s.success()).unwrap_or(false));
    }

    /// « Garder le launcher ouvert » pendant le compte à rebours.
    #[test]
    #[ignore]
    #[cfg(unix)]
    fn garder_le_launcher_ouvert() {
        let mut launcher = faux_launcher();
        let (tx, rx) = std::sync::mpsc::channel();
        let opts = RunOptions {
            close_launcher: true,
            close_delay_secs: 30,
            only_if_started_by_us: false,
        };
        let control = Arc::new(Control::default());
        launch(
            faux_jeu("garder", 3),
            opts,
            control.clone(),
            tx,
            eframe::egui::Context::default(),
        );
        let mut ev = Vec::new();
        for e in rx.iter() {
            if matches!(e, RunEvent::Closing { .. }) {
                control.keep_launcher.store(true, Ordering::Relaxed);
            }
            ev.push(format!("{e:?}"));
        }
        assert!(ev.last().unwrap().contains("LauncherKept"));
        // Le faux launcher tourne toujours.
        assert!(launcher.try_wait().unwrap().is_none());
        let _ = launcher.kill();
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
