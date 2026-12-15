//! Icône de la barre des tâches Windows aux couleurs du thème.
//!
//! egui ne change que la petite icône de la fenêtre ; la grande, celle de la barre des
//! tâches, reste celle du démarrage. On la remplace donc directement (message WM_SETICON).
//! Un raccourci épinglé garde l'icône de l'exécutable : Windows ne permet pas de la changer.

#[cfg(windows)]
mod imp {
    use std::sync::atomic::{AtomicIsize, Ordering};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateIcon, DestroyIcon, ICON_BIG, ICON_SMALL, SendMessageW, WM_SETICON,
    };

    /// Fenêtre principale (HWND) et dernière icône créée (à libérer au changement suivant).
    static WINDOW: AtomicIsize = AtomicIsize::new(0);
    static ICONS: [AtomicIsize; 2] = [AtomicIsize::new(0), AtomicIsize::new(0)];

    pub fn attach(cc: &eframe::CreationContext<'_>) {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        if let Ok(handle) = cc.window_handle()
            && let RawWindowHandle::Win32(h) = handle.as_raw()
        {
            WINDOW.store(h.hwnd.get(), Ordering::Relaxed);
        }
    }

    /// Icône Windows à partir de pixels RGBA (carrés de `size` pixels).
    fn make_icon(rgba: &[u8], size: u32) -> isize {
        let n = size as usize;
        // Pixels BGRA, lignes de haut en bas ; masque ET vide (la transparence vient de l'alpha).
        let mut bgra = Vec::with_capacity(n * n * 4);
        for px in rgba.chunks_exact(4) {
            bgra.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
        }
        let row = n.div_ceil(16) * 2;
        let mask = vec![0u8; row * n];
        // SAFETY : tampons valides de la bonne taille pendant l'appel.
        let icon = unsafe {
            CreateIcon(
                std::ptr::null_mut(),
                size as i32,
                size as i32,
                1,
                32,
                mask.as_ptr(),
                bgra.as_ptr(),
            )
        };
        icon as isize
    }

    pub fn set(big: &[u8], big_size: u32, small: &[u8], small_size: u32) {
        let hwnd = WINDOW.load(Ordering::Relaxed);
        if hwnd == 0 {
            return;
        }
        for (i, (kind, px, size)) in [(ICON_BIG, big, big_size), (ICON_SMALL, small, small_size)]
            .into_iter()
            .enumerate()
        {
            let icon = make_icon(px, size);
            if icon == 0 {
                continue;
            }
            // SAFETY : fenêtre de l'application, icône valide ; l'ancienne icône est libérée
            // une fois remplacée.
            unsafe {
                SendMessageW(hwnd as _, WM_SETICON, kind as usize, icon);
                let old = ICONS[i].swap(icon, Ordering::Relaxed);
                if old != 0 {
                    DestroyIcon(old as _);
                }
            }
        }
    }
}

#[cfg(windows)]
pub use imp::{attach, set};

#[cfg(not(windows))]
pub fn attach(_cc: &eframe::CreationContext<'_>) {}

#[cfg(not(windows))]
pub fn set(_big: &[u8], _big_size: u32, _small: &[u8], _small_size: u32) {}
