//! Lancement d'un jeu, suivi de son processus et fermeture automatique du launcher.
//!
//! Déroulement d'une session (chaque étape est envoyée à l'interface et notée dans le journal) :
//! 1. On note si le launcher tournait déjà, puis on démarre le jeu.
//! 2. `Waiting` : on attend que le jeu apparaisse (le launcher peut faire une mise à jour…).
//! 3. `Playing` : le jeu tourne ; on mesure le temps de jeu.
//! 4. `Ended` : le jeu est fermé (avec une marge : certains jeux redémarrent).
//! 5. `Closing` : compte à rebours avant de fermer le launcher (annulable).
//! 6. `Finished` : toujours envoyé en dernier, avec le résultat et sa raison.
//!
//! Le jeu est repéré de deux façons, la première qui répond suffit :
//! - un processus dont l'exécutable, le dossier ou la ligne de commande est dans le dossier
//!   d'installation (fonctionne aussi avec Wine / Proton) ;
//! - pour Steam, l'identifiant du jeu en cours que Steam publie lui-même (`RunningAppID`).

use crate::config;
use crate::model::{Game, LaunchMethod, Source};
use std::path::Path;
use std::sync::Arc;
use std::sync::Mutex;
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
    /// Fermer le launcher tout de suite, sans attendre la fin du compte à rebours.
    pub close_now: AtomicBool,
}

/// Pourquoi le launcher est resté ouvert.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeepReason {
    /// Fermeture automatique désactivée pour ce launcher.
    Disabled,
    /// Il était déjà ouvert avant le lancement (et le réglage demande de ne pas y toucher).
    AlreadyOpen,
    /// Il n'est plus ouvert (ou ne s'est jamais ouvert).
    NotRunning,
    /// L'utilisateur a cliqué sur « Garder ouvert ».
    UserChoice,
    /// Un autre jeu du même launcher est lancé ou en cours.
    OtherGame,
}

/// Nombre de jeux lancés ou en cours, par launcher, toutes sessions confondues.
/// Tant qu'il n'est pas à zéro, aucune session ne ferme ce launcher.
static ACTIVE: Mutex<Vec<(Source, u32)>> = Mutex::new(Vec::new());

/// Jeux du launcher `source` actuellement lancés ou en cours.
pub fn active_games(source: Source) -> u32 {
    ACTIVE
        .lock()
        .map(|a| a.iter().find(|(s, _)| *s == source).map_or(0, |(_, n)| *n))
        .unwrap_or(0)
}

/// Compte un jeu comme « actif » de sa création à sa destruction (fin de partie).
struct ActiveGuard(Source);

impl ActiveGuard {
    fn new(source: Source) -> Self {
        if let Ok(mut a) = ACTIVE.lock() {
            match a.iter_mut().find(|(s, _)| *s == source) {
                Some((_, n)) => *n += 1,
                None => a.push((source, 1)),
            }
        }
        Self(source)
    }
}

impl Drop for ActiveGuard {
    fn drop(&mut self) {
        if let Ok(mut a) = ACTIVE.lock()
            && let Some((_, n)) = a.iter_mut().find(|(s, _)| *s == self.0)
        {
            *n = n.saturating_sub(1);
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Partie terminée, launcher fermé.
    LauncherClosed,
    /// Partie terminée, launcher laissé ouvert.
    LauncherKept(KeepReason),
    /// Partie terminée, mais le launcher a refusé de se fermer.
    CloseFailed,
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
    /// Dossiers des autres jeux du même launcher.
    pub siblings: Vec<std::path::PathBuf>,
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
        // Filet de sécurité : si le suivi plante, la session se termine quand même (sinon
        // elle resterait « en cours » pour toujours dans l'interface).
        let (fail_tx, fail_id, fail_ctx) = (tx.clone(), game.id.clone(), ctx.clone());
        let run = std::panic::AssertUnwindSafe(move || {
            let id = game.id.clone();
            let log = |msg: String| config::log(format!("[{}] {msg}", game.name));
            let send = |e: RunEvent| {
                let _ = tx.send(e);
                ctx.request_repaint();
            };
            let finish = |outcome: Outcome, message: Option<String>| {
                log(format!(
                    "fin : {outcome:?}{}",
                    message
                        .as_ref()
                        .map(|m| format!(" ({m})"))
                        .unwrap_or_default()
                ));
                send(RunEvent::Finished {
                    id: id.clone(),
                    outcome,
                    message,
                });
            };
            let stopped = || control.stop.load(Ordering::Relaxed);

            // Ce jeu compte comme actif jusqu'à sa fermeture : pendant ce temps, aucune autre
            // session ne fermera son launcher.
            let active = ActiveGuard::new(game.source);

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
            log(format!(
                "lancement ({:?}), dossier {:?}, {} déjà ouvert : {launcher_was_running}",
                game.launch,
                game.install_dir,
                game.source.label()
            ));

            // Battle.net démarré « à froid » ignore souvent la demande de lancement (il ouvre
            // juste la page du jeu) : on l'ouvre d'abord, on attend qu'il soit prêt, puis on
            // demande le jeu.
            if game.source == Source::BattleNet
                && !launcher_was_running
                && let LaunchMethod::Exe { path, args, .. } = &game.launch
                && args.iter().any(|a| a.starts_with("--exec="))
            {
                log("Battle.net fermé : ouverture avant le lancement du jeu".into());
                let client = LaunchMethod::Exe {
                    path: path.clone(),
                    args: Vec::new(),
                    cwd: path.parent().map(Path::to_path_buf),
                };
                if let Err(message) = start(&client) {
                    return finish(Outcome::Failed, Some(message));
                }
                send(RunEvent::Waiting(id.clone()));
                let begin = Instant::now();
                while begin.elapsed() < Duration::from_secs(60) && !stopped() {
                    sleep_unless(Duration::from_secs(1), &stopped);
                    refresh(&mut sys);
                    if launcher_running(&sys, Source::BattleNet) {
                        break;
                    }
                }
                // Le temps que Battle.net se connecte au compte.
                sleep_unless(Duration::from_secs(8), &stopped);
                if stopped() {
                    return finish(Outcome::Stopped, None);
                }
            }

            if let Err(message) = start(&game.launch) {
                return finish(Outcome::Failed, Some(message));
            }
            send(RunEvent::Waiting(id.clone()));
            // Programmes associés (ex. Porofessor avec League of Legends).
            let to_close = start_companions(&game, &sys);

            let dir = game.install_dir.clone().filter(|d| d.is_dir());
            if dir.is_none() && game.steam_appid.is_none() {
                return finish(
                    Outcome::NotDetected,
                    Some("dossier d'installation inconnu".into()),
                );
            }
            // Les programmes associés ne comptent pas comme « le jeu », même s'ils sont dans son dossier.
            let ignored: Vec<String> = game
                .companions
                .iter()
                .filter_map(|c| c.path.file_name())
                .map(|n| n.to_string_lossy().to_string())
                .collect();
            let is_running = |sys: &System| -> Option<&'static str> {
                if let Some(dir) = &dir
                    && game_running(sys, dir, game.source, &ignored)
                {
                    return Some("processus");
                }
                // On ne croit Steam que s'il tourne (sa valeur peut rester après un plantage).
                if game.steam_appid.is_some()
                    && steam_running_appid() == game.steam_appid
                    && launcher_running(sys, Source::Steam)
                {
                    return Some("Steam");
                }
                None
            };

            // Attente de l'apparition du jeu.
            let begin = Instant::now();
            loop {
                sleep_unless(POLL, &stopped);
                if stopped() {
                    return finish(Outcome::Stopped, None);
                }
                refresh(&mut sys);
                if let Some(how) = is_running(&sys) {
                    log(format!(
                        "jeu repéré ({how}) après {} s",
                        begin.elapsed().as_secs()
                    ));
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
                if is_running(&sys).is_some() {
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
            log(format!("jeu fermé après {seconds} s de jeu"));
            drop(active);
            send(RunEvent::Ended {
                id: id.clone(),
                seconds,
            });
            if !to_close.is_empty() {
                log(format!("fermeture des programmes associés : {to_close:?}"));
                let names: Vec<&str> = to_close.iter().map(String::as_str).collect();
                kill_processes(&names);
            }

            // Fermeture du launcher.
            if !opts.close_launcher {
                return finish(Outcome::LauncherKept(KeepReason::Disabled), None);
            }
            if opts.only_if_started_by_us && launcher_was_running {
                return finish(Outcome::LauncherKept(KeepReason::AlreadyOpen), None);
            }
            let other_game = || active_games(game.source) > 0;
            if other_game() {
                return finish(Outcome::LauncherKept(KeepReason::OtherGame), None);
            }
            refresh(&mut sys);
            if let Some(why) = other_game_running(&sys, &game, &opts.siblings) {
                log(format!("launcher gardé : {why}"));
                return finish(Outcome::LauncherKept(KeepReason::OtherGame), None);
            }
            if !launcher_running(&sys, game.source) {
                return finish(Outcome::LauncherKept(KeepReason::NotRunning), None);
            }
            send(RunEvent::Closing {
                id: id.clone(),
                delay: opts.close_delay_secs,
            });
            let keep = || control.keep_launcher.load(Ordering::Relaxed) || stopped();
            let now = || control.close_now.load(Ordering::Relaxed);
            sleep_unless(Duration::from_secs(opts.close_delay_secs as u64), &|| {
                keep() || now() || other_game()
            });
            // Un autre jeu du même launcher a été lancé pendant le compte à rebours.
            if other_game() {
                return finish(Outcome::LauncherKept(KeepReason::OtherGame), None);
            }
            if keep() {
                return finish(Outcome::LauncherKept(KeepReason::UserChoice), None);
            }
            refresh(&mut sys);
            if let Some(why) = other_game_running(&sys, &game, &opts.siblings) {
                log(format!("launcher gardé : {why}"));
                return finish(Outcome::LauncherKept(KeepReason::OtherGame), None);
            }
            if close_launcher(game.source) {
                finish(Outcome::LauncherClosed, None)
            } else {
                finish(Outcome::CloseFailed, None)
            }
        });
        if std::panic::catch_unwind(run).is_err() {
            config::log(format!(
                "[{fail_id}] erreur interne pendant le suivi du jeu"
            ));
            let _ = fail_tx.send(RunEvent::Finished {
                id: fail_id,
                outcome: Outcome::Failed,
                message: Some("erreur interne pendant le suivi (voir le journal)".into()),
            });
            fail_ctx.request_repaint();
        }
    });
}

/// Un autre jeu du même launcher tourne-t-il (lancé ou non par PlayNow) ? Le fermer
/// interromprait cette partie.
fn other_game_running(
    sys: &System,
    game: &Game,
    siblings: &[std::path::PathBuf],
) -> Option<String> {
    if game.source == Source::Steam
        && let Some(app) = steam_running_appid()
        && Some(app) != game.steam_appid
    {
        return Some(format!("un autre jeu Steam est en cours ({app})"));
    }
    siblings
        .iter()
        .filter(|d| d.is_dir())
        .find(|d| game_running(sys, d, game.source, &[]))
        .map(|d| format!("un autre jeu tourne ({})", d.display()))
}

/// Lance les programmes associés au jeu qui ne tournent pas déjà.
/// Renvoie les noms de processus à fermer à la fin de la partie (seulement ceux lancés ici).
fn start_companions(game: &Game, sys: &System) -> Vec<String> {
    let mut to_close = Vec::new();
    for c in &game.companions {
        let Some(name) = c.path.file_name().map(|n| n.to_string_lossy().to_string()) else {
            continue;
        };
        let lower = name.to_lowercase();
        // Raccourci Windows (.lnk / .url) : ouvert par le système, on ne peut ni vérifier
        // s'il tourne déjà ni le fermer.
        if lower.ends_with(".lnk") || lower.ends_with(".url") {
            match open::that_detached(&c.path) {
                Ok(()) => config::log(format!("[{}] {name} ouvert", game.name)),
                Err(e) => config::log(format!("[{}] impossible d'ouvrir {name} : {e}", game.name)),
            }
            continue;
        }
        // Le lanceur Overwolf gère lui-même une application déjà ouverte.
        let is_overwolf = lower == "overwolflauncher.exe";
        let running = !is_overwolf
            && sys
                .processes()
                .values()
                .any(|p| p.name().to_string_lossy().eq_ignore_ascii_case(&name));
        if running {
            config::log(format!("[{}] {name} déjà ouvert", game.name));
            continue;
        }
        let mut cmd = std::process::Command::new(&c.path);
        cmd.args(&c.args);
        if let Some(dir) = c.path.parent() {
            cmd.current_dir(dir);
        }
        match cmd.spawn() {
            Ok(mut child) => {
                config::log(format!("[{}] {name} lancé", game.name));
                std::thread::spawn(move || child.wait());
                if c.close_on_exit && !is_overwolf {
                    to_close.push(name);
                }
            }
            Err(e) => config::log(format!("[{}] impossible de lancer {name} : {e}", game.name)),
        }
    }
    to_close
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
            add_args(&mut cmd, args);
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

/// Ajoute les arguments. Sous Windows, `--exec=launch X` est passé exactement sous la forme
/// `--exec="launch X"` attendue par Battle.net (la mise entre guillemets automatique
/// donnerait `"--exec=launch X"`).
fn add_args(cmd: &mut std::process::Command, args: &[String]) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        for a in args {
            match a.strip_prefix("--exec=") {
                Some(v) if !v.contains('"') => {
                    cmd.raw_arg(format!("--exec=\"{v}\""));
                }
                _ => {
                    cmd.arg(a);
                }
            }
        }
    }
    #[cfg(not(windows))]
    cmd.args(args);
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

fn is_launcher_process(p: &sysinfo::Process, source: Source) -> bool {
    matches_process(p, source.launcher_processes())
}

/// Le processus porte-t-il l'un de ces noms ? `dossier/nom.exe` : le nom doit correspondre
/// et le chemin du programme contenir ce dossier (noms trop courants comme `Launcher.exe`).
fn matches_process(p: &sysinfo::Process, names: &[&str]) -> bool {
    let name = p.name().to_string_lossy();
    names.iter().any(|entry| match entry.rsplit_once('/') {
        Some((folder, file)) => {
            file.eq_ignore_ascii_case(&name)
                && p.exe().is_some_and(|exe| {
                    norm(&exe.to_string_lossy())
                        .to_lowercase()
                        .contains(&folder.to_lowercase())
                })
        }
        None => entry.eq_ignore_ascii_case(&name),
    })
}

fn launcher_running(sys: &System, source: Source) -> bool {
    sys.processes().values().any(|p| {
        !matches!(p.status(), ProcessStatus::Zombie | ProcessStatus::Dead)
            && is_launcher_process(p, source)
    })
}

/// Un processus « appartient » au jeu si son exécutable, son dossier de travail
/// ou sa ligne de commande pointe dans le dossier d'installation (utile pour Wine/Proton).
fn game_running(sys: &System, dir: &Path, source: Source, ignored: &[String]) -> bool {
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
            || is_launcher_process(p, source)
            || ignored
                .iter()
                .any(|n| n.eq_ignore_ascii_case(&p.name().to_string_lossy()))
        {
            return false;
        }
        p.exe().is_some_and(|e| inside(&e.to_string_lossy()))
            || p.cwd().is_some_and(|c| inside(&c.to_string_lossy()))
            || p.cmd().iter().any(|a| inside(&a.to_string_lossy()))
    })
}

// ------------------------------------------------------------------ Steam

/// Jeu Steam en cours selon Steam lui-même (0 ou absent = aucun).
#[cfg(windows)]
fn steam_running_appid() -> Option<u32> {
    use winreg::RegKey;
    use winreg::enums::HKEY_CURRENT_USER;
    let key = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"Software\Valve\Steam")
        .ok()?;
    let id: u32 = key.get_value("RunningAppID").ok()?;
    (id != 0).then_some(id)
}

/// Sous Linux, Steam écrit son « registre » dans ~/.steam/registry.vdf.
#[cfg(not(windows))]
fn steam_running_appid() -> Option<u32> {
    let home = dirs::home_dir()?;
    for f in [
        home.join(".steam/registry.vdf"),
        home.join(".var/app/com.valvesoftware.Steam/.steam/registry.vdf"),
    ] {
        let Ok(text) = std::fs::read_to_string(&f) else {
            continue;
        };
        let v = crate::scan::vdf::parse(&text);
        let id = ["Registry", "HKCU", "Software", "Valve", "Steam"]
            .iter()
            .try_fold(&v, |node, key| node.get(key))
            .and_then(|steam| steam.str("RunningAppID"))
            .and_then(|s| s.parse::<u32>().ok());
        if let Some(id) = id.filter(|id| *id != 0) {
            return Some(id);
        }
    }
    None
}

/// Commande « steam -shutdown » (fermeture propre).
fn steam_shutdown_command() -> std::process::Command {
    #[cfg(windows)]
    {
        use winreg::RegKey;
        use winreg::enums::HKEY_CURRENT_USER;
        let exe = RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey(r"Software\Valve\Steam")
            .and_then(|k| k.get_value::<String, _>("SteamExe"))
            .unwrap_or_else(|_| r"C:\Program Files (x86)\Steam\steam.exe".into());
        let mut c = std::process::Command::new(exe);
        c.arg("-shutdown");
        c
    }
    #[cfg(not(windows))]
    {
        let mut c = std::process::Command::new("steam");
        c.arg("-shutdown");
        c
    }
}

/// Attend jusqu'à `timeout` que le launcher disparaisse.
fn wait_launcher_gone(source: Source, timeout: Duration) -> bool {
    let Ok(mut sys) = System::new() else {
        return false;
    };
    let end = Instant::now() + timeout;
    loop {
        refresh(&mut sys);
        if !launcher_running(&sys, source) {
            return true;
        }
        if Instant::now() > end {
            return false;
        }
        std::thread::sleep(Duration::from_millis(700));
    }
}

fn kill_processes(names: &[&str]) {
    let Ok(mut sys) = System::new() else { return };
    refresh(&mut sys);
    for p in sys.processes().values() {
        if matches_process(p, names) {
            p.kill();
        }
    }
}

/// Ferme le launcher et vérifie qu'il est bien fermé.
/// Steam : d'abord une fermeture propre (synchro cloud), puis plus ferme si besoin.
pub fn close_launcher(source: Source) -> bool {
    let log = |m: &str| config::log(format!("fermeture de {} : {m}", source.label()));
    if source == Source::Steam {
        let _ = open::that_detached("steam://exit");
        if wait_launcher_gone(source, Duration::from_secs(20)) {
            log("ok (steam://exit)");
            return true;
        }
        log("steam://exit sans effet, essai de « steam -shutdown »");
        if let Ok(mut child) = steam_shutdown_command().spawn() {
            std::thread::spawn(move || child.wait());
        }
        if wait_launcher_gone(source, Duration::from_secs(20)) {
            log("ok (-shutdown)");
            return true;
        }
        log("toujours ouvert, arrêt forcé");
        kill_processes(&["steam.exe", "steam", "steamwebhelper.exe", "steamwebhelper"]);
    } else {
        kill_processes(source.launcher_processes());
    }
    let ok = wait_launcher_gone(source, Duration::from_secs(8));
    log(if ok { "ok" } else { "échec" });
    ok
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
            companions: Vec::new(),
            icon: None,
            icon_custom: false,
            icon_source: None,
            cover_source: None,
            cover_url: None,
            cover_saved: None,
            installed: true,
            icon_saved: None,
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

    #[cfg(unix)]
    fn lancer(nom: &str, duree: u32, opts: RunOptions) -> Vec<String> {
        let (tx, rx) = std::sync::mpsc::channel();
        launch(
            faux_jeu(nom, duree),
            opts,
            Arc::new(Control::default()),
            tx,
            eframe::egui::Context::default(),
        );
        noms(rx)
    }

    /// Un autre jeu du même launcher tourne encore : le launcher n'est pas fermé.
    #[test]
    #[ignore]
    #[cfg(unix)]
    fn launcher_garde_si_un_autre_jeu_tourne() {
        let mut launcher = faux_launcher();
        let other = faux_jeu("autre-jeu", 30);
        let other_dir = other.install_dir.clone().unwrap();
        let mut other_proc = std::process::Command::new("/bin/sh")
            .arg(other_dir.join("jeu.sh"))
            .spawn()
            .unwrap();
        let ev = lancer(
            "jeu-principal",
            4,
            RunOptions {
                close_launcher: true,
                close_delay_secs: 1,
                only_if_started_by_us: false,
                siblings: vec![other_dir],
            },
        );
        assert_eq!(
            ev.last().map(String::as_str),
            Some("Finished:LauncherKept(OtherGame)")
        );
        let _ = other_proc.kill();
        let _ = launcher.kill();
        let _ = launcher.wait();
        let _ = other_proc.wait();
    }

    /// Partie complète puis fermeture du launcher (déjà ouvert) : `cargo test -- --ignored`.
    #[test]
    #[ignore]
    #[cfg(unix)]
    fn partie_puis_fermeture_du_launcher() {
        let mut launcher = faux_launcher();
        let ev = lancer(
            "partie",
            5,
            RunOptions {
                close_launcher: true,
                close_delay_secs: 2,
                only_if_started_by_us: false,
                siblings: Vec::new(),
            },
        );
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

    /// Les raisons de garder le launcher ouvert sont bien distinguées.
    #[test]
    #[ignore]
    #[cfg(unix)]
    fn raisons_de_garder_le_launcher() {
        let opts = |close, only| RunOptions {
            close_launcher: close,
            close_delay_secs: 1,
            only_if_started_by_us: only,
            siblings: Vec::new(),
        };
        let mut launcher = faux_launcher();
        let ev = lancer("desactive", 3, opts(false, false));
        assert_eq!(ev.last().unwrap(), "Finished:LauncherKept(Disabled)");
        let ev = lancer("deja", 3, opts(true, true));
        assert_eq!(ev.last().unwrap(), "Finished:LauncherKept(AlreadyOpen)");
        let _ = launcher.kill();
        let _ = launcher.wait();
        let ev = lancer("absent", 3, opts(true, false));
        assert_eq!(ev.last().unwrap(), "Finished:LauncherKept(NotRunning)");
    }

    /// « Garder le launcher ouvert » pendant le compte à rebours.
    #[test]
    #[ignore]
    #[cfg(unix)]
    fn garder_le_launcher_ouvert() {
        let mut launcher = faux_launcher();
        let (tx, rx) = std::sync::mpsc::channel();
        let control = Arc::new(Control::default());
        launch(
            faux_jeu("garder", 3),
            RunOptions {
                close_launcher: true,
                close_delay_secs: 30,
                only_if_started_by_us: false,
                siblings: Vec::new(),
            },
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
        assert!(ev.last().unwrap().contains("UserChoice"));
        assert!(launcher.try_wait().unwrap().is_none());
        let _ = launcher.kill();
    }

    /// Steam qui ignore steam://exit et -shutdown : on finit par l'arrêter de force.
    #[test]
    #[ignore]
    #[cfg(target_os = "linux")]
    fn fermeture_steam_forcee() {
        let fake = std::env::temp_dir().join("playnow-faux-steam");
        std::fs::create_dir_all(&fake).unwrap();
        let bin = fake.join("steam");
        let _ = std::fs::copy("/bin/sleep", &bin);
        let mut steam = std::process::Command::new(&bin).arg("300").spawn().unwrap();
        assert!(close_launcher(Source::Steam));
        assert!(steam.wait().map(|s| !s.success()).unwrap_or(false));
    }

    /// Un autre jeu du même launcher lancé pendant le compte à rebours annule la fermeture.
    #[test]
    #[ignore]
    #[cfg(unix)]
    fn autre_jeu_pendant_le_compte_a_rebours() {
        let mut launcher = faux_launcher();
        let opts = || RunOptions {
            close_launcher: true,
            close_delay_secs: 20,
            only_if_started_by_us: false,
            siblings: Vec::new(),
        };
        let (tx_a, rx_a) = std::sync::mpsc::channel();
        launch(
            faux_jeu("premier", 3),
            opts(),
            Arc::new(Control::default()),
            tx_a,
            eframe::egui::Context::default(),
        );
        let mut fin_a = String::new();
        let mut rx_b = None;
        for e in rx_a.iter() {
            if matches!(e, RunEvent::Closing { .. }) {
                // Pendant le compte à rebours, on lance un deuxième jeu du même launcher.
                let (tx_b, r) = std::sync::mpsc::channel();
                launch(
                    faux_jeu("second", 6),
                    opts(),
                    Arc::new(Control::default()),
                    tx_b,
                    eframe::egui::Context::default(),
                );
                rx_b = Some(r);
            }
            fin_a = format!("{e:?}");
        }
        assert!(fin_a.contains("OtherGame"), "{fin_a}");
        assert!(
            launcher.try_wait().unwrap().is_none(),
            "le launcher doit rester ouvert"
        );
        // Quand le deuxième jeu se termine, c'est lui qui ferme le launcher.
        let fin_b = rx_b
            .unwrap()
            .iter()
            .map(|e| format!("{e:?}"))
            .last()
            .unwrap();
        assert!(fin_b.contains("LauncherClosed"), "{fin_b}");
        assert!(launcher.wait().map(|s| !s.success()).unwrap_or(false));
    }

    /// « Fermer maintenant » n'attend pas la fin d'un long compte à rebours.
    #[test]
    #[ignore]
    #[cfg(unix)]
    fn fermer_maintenant() {
        let mut launcher = faux_launcher();
        let (tx, rx) = std::sync::mpsc::channel();
        let control = Arc::new(Control::default());
        launch(
            faux_jeu("maintenant", 3),
            RunOptions {
                close_launcher: true,
                close_delay_secs: 600,
                only_if_started_by_us: false,
                siblings: Vec::new(),
            },
            control.clone(),
            tx,
            eframe::egui::Context::default(),
        );
        let debut = Instant::now();
        let mut fin = String::new();
        for e in rx.iter() {
            if matches!(e, RunEvent::Closing { .. }) {
                control.close_now.store(true, Ordering::Relaxed);
            }
            fin = format!("{e:?}");
        }
        assert!(fin.contains("LauncherClosed"));
        assert!(debut.elapsed() < Duration::from_secs(60));
        assert!(launcher.wait().map(|s| !s.success()).unwrap_or(false));
    }

    /// Un programme associé démarre avec le jeu et se ferme à la fin.
    #[test]
    #[ignore]
    #[cfg(unix)]
    fn programme_associe() {
        let dir = std::env::temp_dir().join("playnow-associe");
        std::fs::create_dir_all(&dir).unwrap();
        // Copie de sleep : nom de processus reconnaissable.
        let bin = dir.join("compagnon");
        let _ = std::fs::copy("/bin/sleep", &bin);
        let mut game = faux_jeu("associe", 4);
        game.companions = vec![crate::model::Companion {
            path: bin.clone(),
            args: vec!["300".into()],
            close_on_exit: true,
        }];
        let (tx, rx) = std::sync::mpsc::channel();
        launch(
            game,
            RunOptions {
                close_launcher: false,
                close_delay_secs: 1,
                only_if_started_by_us: false,
                siblings: Vec::new(),
            },
            Arc::new(Control::default()),
            tx,
            eframe::egui::Context::default(),
        );
        // Pendant la partie, le programme associé tourne…
        let mut vu_pendant = false;
        for e in rx.iter() {
            if matches!(e, RunEvent::Playing(_)) {
                let mut sys = System::new().unwrap();
                refresh(&mut sys);
                vu_pendant = sys
                    .processes()
                    .values()
                    .any(|p| p.name().to_string_lossy() == "compagnon");
            }
        }
        assert!(vu_pendant, "le programme associé aurait dû démarrer");
        // … et il est fermé à la fin.
        std::thread::sleep(Duration::from_millis(500));
        let mut sys = System::new().unwrap();
        refresh(&mut sys);
        assert!(
            !sys.processes()
                .values()
                .any(|p| p.name().to_string_lossy() == "compagnon"
                    && !matches!(p.status(), ProcessStatus::Zombie))
        );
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
