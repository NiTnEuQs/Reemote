//! Icône de la barre des tâches (Windows) / de la barre de menus (macOS) de l'hôte.
//! Elle permet d'ouvrir l'interface et d'arrêter complètement Reemote (accès à distance compris).

use std::time::{Duration, Instant};

use anyhow::{anyhow, Result};
use tao::event::{Event, StartCause};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder, TrayIconEvent};

use crate::{gui, host, system};

fn status_text() -> String {
    match system::session_peer() {
        Some(peer) => format!("Contrôlé par {peer}"),
        None => "Accès à distance activé".to_string(),
    }
}

/// Boucle principale de l'hôte : ne rend jamais la main (quitter arrête le processus).
pub fn run() -> Result<()> {
    let icon = Icon::from_rgba(gui::theme::icon_rgba(), 64, 64).map_err(|e| anyhow!("icône : {e}"))?;

    let status = MenuItem::new(status_text(), false, None);
    let open = MenuItem::new("Ouvrir Reemote", true, None);
    let quit = MenuItem::new("Quitter Reemote (arrête l'accès à distance)", true, None);
    let menu = Menu::new();
    menu.append_items(&[&status, &PredefinedMenuItem::separator(), &open, &quit])
        .map_err(|e| anyhow!("menu : {e}"))?;
    let (open_id, quit_id) = (open.id().clone(), quit.id().clone());

    #[cfg_attr(not(target_os = "macos"), allow(unused_mut))]
    let mut event_loop = EventLoopBuilder::new().build();
    // macOS : pas d'icône dans le Dock, seulement la barre de menus.
    #[cfg(target_os = "macos")]
    {
        use tao::platform::macos::{ActivationPolicy, EventLoopExtMacOS};
        event_loop.set_activation_policy(ActivationPolicy::Accessory);
    }

    let mut tray: Option<TrayIcon> = None;
    let mut last_status = Instant::now();

    event_loop.run(move |event, _, flow| {
        *flow = ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(250));

        // Sous macOS l'icône doit être créée une fois la boucle démarrée.
        if let Event::NewEvents(StartCause::Init) = event {
            let built = TrayIconBuilder::new()
                .with_icon(icon.clone())
                .with_tooltip("Reemote")
                .with_menu(Box::new(menu.clone()))
                // Windows : clic gauche = ouvrir, clic droit = menu. macOS : le menu s'ouvre au clic.
                .with_menu_on_left_click(cfg!(target_os = "macos"))
                .build();
            match built {
                Ok(t) => tray = Some(t),
                Err(e) => host::log(&format!("Icône de la barre système impossible : {e}")),
            }
        }

        while let Ok(ev) = MenuEvent::receiver().try_recv() {
            if ev.id == quit_id {
                host::quit();
            } else if ev.id == open_id {
                system::open_gui();
            }
        }
        // Double-clic (ou clic) sur l'icône Windows : ouvre la fenêtre.
        while let Ok(ev) = TrayIconEvent::receiver().try_recv() {
            if cfg!(windows) {
                if let TrayIconEvent::DoubleClick { .. } = ev {
                    system::open_gui();
                }
            }
        }
        if last_status.elapsed() >= Duration::from_secs(1) {
            last_status = Instant::now();
            status.set_text(status_text());
            if let Some(t) = &tray {
                let _ = t.set_tooltip(Some(format!("Reemote · {}", status_text())));
            }
        }
    });
}
