//! Une seule instance de PlayNow.
//!
//! La première instance écoute sur un port local (127.0.0.1 seulement). Une deuxième
//! ouverture s'y connecte, demande à la première de se montrer, puis se ferme : une seule
//! fenêtre et une seule icône dans la zone de notification.

use std::io::{BufRead, BufReader, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::time::Duration;

const PORT: u16 = 47_731;
const HELLO: &str = "PLAYNOW SHOW";
const REPLY: &str = "PLAYNOW OK";

fn addr() -> SocketAddr {
    SocketAddr::from((Ipv4Addr::LOCALHOST, PORT))
}

pub enum Instance {
    /// Première instance : écoute les demandes des suivantes.
    First(TcpListener),
    /// PlayNow tourne déjà (et a été prévenu s'il fallait se montrer).
    AlreadyRunning,
}

/// `show` : demander à l'instance déjà ouverte d'afficher sa fenêtre (pas au démarrage
/// automatique de la session).
pub fn acquire(show: bool) -> Option<Instance> {
    match TcpListener::bind(addr()) {
        Ok(l) => Some(Instance::First(l)),
        // Port occupé : est-ce bien PlayNow ? Sinon (autre programme), on démarre quand même,
        // sans protection.
        Err(_) => ping(show).then_some(Instance::AlreadyRunning),
    }
}

fn ping(show: bool) -> bool {
    let Ok(mut stream) = TcpStream::connect_timeout(&addr(), Duration::from_millis(800)) else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(Duration::from_millis(1500)));
    let msg = if show { HELLO } else { "PLAYNOW PING" };
    if writeln!(stream, "{msg}").is_err() {
        return false;
    }
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line).is_ok() && line.trim() == REPLY
}

/// Écoute les autres ouvertures de PlayNow ; `on_show` est appelé quand l'une d'elles
/// demande d'afficher la fenêtre.
pub fn listen(listener: TcpListener, on_show: impl Fn() + Send + 'static) {
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let _ = stream.set_read_timeout(Some(Duration::from_millis(1500)));
            let mut line = String::new();
            let mut reader = BufReader::new(&stream);
            if reader.read_line(&mut line).is_err() {
                continue;
            }
            let line = line.trim();
            if line.starts_with("PLAYNOW") {
                let _ = writeln!(&stream, "{REPLY}");
                if line == HELLO {
                    on_show();
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lance avec `--ignored` (utilise le vrai port).
    #[test]
    #[ignore]
    fn deuxieme_ouverture() {
        let Some(Instance::First(l)) = acquire(true) else {
            panic!("port déjà pris");
        };
        let (tx, rx) = std::sync::mpsc::channel();
        listen(l, move || {
            let _ = tx.send(());
        });
        assert!(matches!(acquire(true), Some(Instance::AlreadyRunning)));
        assert!(rx.recv_timeout(Duration::from_secs(2)).is_ok());
        assert!(matches!(acquire(false), Some(Instance::AlreadyRunning)));
        assert!(rx.recv_timeout(Duration::from_millis(300)).is_err());
    }
}
