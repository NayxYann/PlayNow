//! Icône dans la zone de notification (systray).
//!
//! - Windows : `tray-icon` (API native Win32), créée sur le fil principal.
//! - Linux   : `ksni` (StatusNotifierItem via D-Bus) : KDE, XFCE, Cinnamon, et GNOME avec
//!   l'extension « AppIndicator ». Aucune dépendance GTK.
//!
//! Menu : Afficher PlayNow · jeux récents · Quitter.
//! Un clic sur l'icône affiche la fenêtre ; un second clic la cache.

#[derive(Debug, Clone)]
pub enum TrayCommand {
    Show,
    /// Clic sur l'icône : affiche la fenêtre si elle est cachée, la cache sinon.
    Toggle,
    Launch(String),
    Quit,
}

/// Jeu proposé dans le menu : (identifiant, nom).
pub type RecentGame = (String, String);

/// Couleurs de l'icône : (fond, triangle), prises dans le thème.
pub type IconColors = (eframe::egui::Color32, eframe::egui::Color32);

pub use imp::Tray;

// ------------------------------------------------------------------ Windows

#[cfg(windows)]
mod imp {
    use super::{IconColors, RecentGame, TrayCommand};
    use std::sync::mpsc::Sender;
    use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
    use tray_icon::{
        Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
    };

    pub struct Tray {
        icon: TrayIcon,
    }

    fn make_icon((bg, fg): IconColors) -> Option<Icon> {
        let size = 32;
        Icon::from_rgba(crate::icon::rgba(size, bg, fg), size, size).ok()
    }

    fn command_for(id: &str) -> TrayCommand {
        match id {
            "show" => TrayCommand::Show,
            "quit" => TrayCommand::Quit,
            other => TrayCommand::Launch(other.trim_start_matches("game:").to_string()),
        }
    }

    fn build_menu(recent: &[RecentGame]) -> Menu {
        let menu = Menu::new();
        let _ = menu.append(&MenuItem::with_id(
            MenuId("show".into()),
            "Afficher PlayNow",
            true,
            None,
        ));
        if !recent.is_empty() {
            let _ = menu.append(&PredefinedMenuItem::separator());
            for (id, name) in recent {
                let _ = menu.append(&MenuItem::with_id(
                    MenuId(format!("game:{id}")),
                    format!("▶  {name}"),
                    true,
                    None,
                ));
            }
        }
        let _ = menu.append(&PredefinedMenuItem::separator());
        let _ = menu.append(&MenuItem::with_id(
            MenuId("quit".into()),
            "Quitter",
            true,
            None,
        ));
        menu
    }

    impl Tray {
        pub fn new(
            tx: Sender<TrayCommand>,
            ctx: eframe::egui::Context,
            recent: &[RecentGame],
            colors: IconColors,
        ) -> Option<Self> {
            let icon = make_icon(colors)?;

            let (tx_menu, ctx_menu) = (tx.clone(), ctx.clone());
            MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |e: MenuEvent| {
                let _ = tx_menu.send(command_for(&e.id.0));
                ctx_menu.request_repaint();
            })));
            TrayIconEvent::set_event_handler(Some(move |e: TrayIconEvent| {
                // Un simple clic gauche (relâché) bascule l'affichage.
                // Le double-clic est ignoré : il produirait plusieurs bascules d'affilée.
                let toggle = matches!(
                    e,
                    TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    }
                );
                if toggle {
                    let _ = tx.send(TrayCommand::Toggle);
                    ctx.request_repaint();
                }
            }));

            let icon = TrayIconBuilder::new()
                .with_tooltip("PlayNow")
                .with_icon(icon)
                .with_menu(Box::new(build_menu(recent)))
                .with_menu_on_left_click(false)
                .build()
                .ok()?;
            Some(Self { icon })
        }

        pub fn set_recent(&mut self, recent: &[RecentGame]) {
            self.icon.set_menu(Some(Box::new(build_menu(recent))));
        }

        /// Recolore l'icône quand le thème change.
        pub fn set_colors(&mut self, colors: IconColors) {
            if let Some(icon) = make_icon(colors) {
                let _ = self.icon.set_icon(Some(icon));
            }
        }
    }
}

// ------------------------------------------------------------------ Linux

#[cfg(target_os = "linux")]
mod imp {
    use super::{IconColors, RecentGame, TrayCommand};
    use ksni::blocking::{Handle, TrayMethods};
    use std::sync::mpsc::Sender;

    struct Sni {
        tx: Sender<TrayCommand>,
        ctx: eframe::egui::Context,
        recent: Vec<RecentGame>,
        colors: IconColors,
    }

    impl Sni {
        fn send(&self, cmd: TrayCommand) {
            let _ = self.tx.send(cmd);
            self.ctx.request_repaint();
        }
    }

    impl ksni::Tray for Sni {
        fn id(&self) -> String {
            "playnow".into()
        }
        fn title(&self) -> String {
            "PlayNow".into()
        }
        fn icon_pixmap(&self) -> Vec<ksni::Icon> {
            [22u32, 32, 48]
                .iter()
                .map(|&size| {
                    // ksni attend de l'ARGB (octets dans l'ordre A, R, G, B).
                    let mut data = crate::icon::rgba(size, self.colors.0, self.colors.1);
                    for px in data.as_chunks_mut::<4>().0 {
                        px.rotate_right(1);
                    }
                    ksni::Icon {
                        width: size as i32,
                        height: size as i32,
                        data,
                    }
                })
                .collect()
        }
        fn activate(&mut self, _x: i32, _y: i32) {
            self.send(TrayCommand::Toggle);
        }
        fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
            use ksni::menu::StandardItem;
            let mut items: Vec<ksni::MenuItem<Self>> = vec![
                StandardItem {
                    label: "Afficher PlayNow".into(),
                    activate: Box::new(|t: &mut Self| t.send(TrayCommand::Show)),
                    ..Default::default()
                }
                .into(),
            ];
            if !self.recent.is_empty() {
                items.push(ksni::MenuItem::Separator);
                for (id, name) in &self.recent {
                    let id = id.clone();
                    items.push(
                        StandardItem {
                            label: format!("▶  {name}"),
                            activate: Box::new(move |t: &mut Self| {
                                t.send(TrayCommand::Launch(id.clone()))
                            }),
                            ..Default::default()
                        }
                        .into(),
                    );
                }
            }
            items.push(ksni::MenuItem::Separator);
            items.push(
                StandardItem {
                    label: "Quitter".into(),
                    activate: Box::new(|t: &mut Self| t.send(TrayCommand::Quit)),
                    ..Default::default()
                }
                .into(),
            );
            items
        }
    }

    pub struct Tray {
        handle: Handle<Sni>,
    }

    impl Tray {
        pub fn new(
            tx: Sender<TrayCommand>,
            ctx: eframe::egui::Context,
            recent: &[RecentGame],
            colors: IconColors,
        ) -> Option<Self> {
            let sni = Sni {
                tx,
                ctx,
                recent: recent.to_vec(),
                colors,
            };
            match sni.spawn() {
                Ok(handle) => Some(Self { handle }),
                Err(e) => {
                    eprintln!("[PlayNow] zone de notification indisponible : {e}");
                    None
                }
            }
        }

        pub fn set_recent(&mut self, recent: &[RecentGame]) {
            let recent = recent.to_vec();
            self.handle.update(move |t| t.recent = recent);
        }

        /// Recolore l'icône quand le thème change.
        pub fn set_colors(&mut self, colors: IconColors) {
            self.handle.update(move |t| t.colors = colors);
        }
    }

    impl Drop for Tray {
        fn drop(&mut self) {
            self.handle.shutdown().wait();
        }
    }
}

// ------------------------------------------------------------------ autres systèmes

#[cfg(not(any(windows, target_os = "linux")))]
mod imp {
    use super::{IconColors, RecentGame, TrayCommand};
    use std::sync::mpsc::Sender;

    pub struct Tray;

    impl Tray {
        pub fn new(
            _: Sender<TrayCommand>,
            _: eframe::egui::Context,
            _: &[RecentGame],
            _: IconColors,
        ) -> Option<Self> {
            None
        }
        pub fn set_recent(&mut self, _: &[RecentGame]) {}
        pub fn set_colors(&mut self, _: IconColors) {}
    }
}
