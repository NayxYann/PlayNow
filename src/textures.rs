//! Cache des jaquettes affichées.
//!
//! Les images sont décodées dans un thread puis envoyées à la carte graphique par l'interface.
//! On n'utilise pas les adresses `file://` d'egui : sous Windows, `file://C:\…` est pris pour
//! un chemin réseau et l'image n'est jamais trouvée.

use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};

enum Slot {
    Loading,
    Ready(TextureHandle),
    Failed,
}

pub struct CoverTextures {
    slots: HashMap<PathBuf, Slot>,
    jobs: Sender<PathBuf>,
    done: Receiver<(PathBuf, Option<ColorImage>)>,
    ctx: egui::Context,
}

impl CoverTextures {
    pub fn new(ctx: egui::Context) -> Self {
        let (jobs, job_rx) = channel::<PathBuf>();
        let (done_tx, done) = channel();
        let repaint = ctx.clone();
        std::thread::spawn(move || {
            let agent = crate::covers::make_agent();
            for path in job_rx {
                let img = decode(&agent, &path);
                if done_tx.send((path, img)).is_err() {
                    break;
                }
                repaint.request_repaint();
            }
        });
        Self {
            slots: HashMap::new(),
            jobs,
            done,
            ctx,
        }
    }

    /// Récupère les images décodées et crée les textures (à appeler une fois par image).
    pub fn poll(&mut self) {
        while let Ok((path, img)) = self.done.try_recv() {
            let slot = match img {
                Some(img) => {
                    let name = path.to_string_lossy().to_string();
                    Slot::Ready(self.ctx.load_texture(name, img, TextureOptions::LINEAR))
                }
                None => Slot::Failed,
            };
            self.slots.insert(path, slot);
        }
    }

    /// Texture de la jaquette si elle est prête ; lance le chargement sinon.
    pub fn get(&mut self, path: &Path) -> Option<&TextureHandle> {
        if !self.slots.contains_key(path) {
            self.slots.insert(path.to_path_buf(), Slot::Loading);
            let _ = self.jobs.send(path.to_path_buf());
            return None;
        }
        match self.slots.get(path) {
            Some(Slot::Ready(t)) => Some(t),
            _ => None,
        }
    }

    pub fn is_loading(&self, path: &Path) -> bool {
        matches!(self.slots.get(path), Some(Slot::Loading))
    }

    /// Libère toutes les images (fenêtre cachée) : elles sont rechargées à l'affichage.
    pub fn clear(&mut self) {
        self.slots.clear();
    }

    /// Libère la mémoire d'une jaquette remplacée.
    pub fn forget(&mut self, path: &Path) {
        self.slots.remove(path);
    }
}

/// Taille maximale gardée en mémoire : de quoi rester net sur les plus grandes cartes, même
/// sur un écran haute densité, sans garder les images en pleine résolution.
const MAX_COVER: (u32, u32) = (420, 630);
const MAX_ICON: u32 = 160;

/// Image locale, ou miniature web (`https://…`, galerie SteamGridDB).
fn decode(agent: &ureq::Agent, path: &Path) -> Option<ColorImage> {
    let text = path.to_string_lossy();
    let bytes = if text.starts_with("https://") || text.starts_with("http://") {
        agent
            .get(text.as_ref())
            .call()
            .ok()?
            .body_mut()
            .with_config()
            .limit(8_000_000)
            .read_to_vec()
            .ok()?
    } else {
        std::fs::read(path).ok()?
    };
    let mut img = image::load_from_memory(&bytes).ok()?;
    let icon = path
        .file_name()
        .is_some_and(|n| n.to_string_lossy().starts_with("icone-"));
    let (max_w, max_h) = if icon {
        (MAX_ICON, MAX_ICON)
    } else {
        MAX_COVER
    };
    if img.width() > max_w || img.height() > max_h {
        img = img.resize(max_w, max_h, image::imageops::FilterType::Triangle);
    }
    let img = img.into_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    Some(ColorImage::from_rgba_unmultiplied(size, img.as_raw()))
}
