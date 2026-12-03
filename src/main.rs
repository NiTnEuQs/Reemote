// Pas de fenêtre de console sous Windows : c'est une application graphique.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod attempts;
mod client;
mod config;
mod crypto;
mod frame;
mod gui;
mod host;
mod proto;
mod system;
mod tunnel;
#[cfg(any(windows, target_os = "macos"))]
mod tray;
mod wol;

#[cfg(test)]
mod tests;

use anyhow::{anyhow, bail, Result};

fn run() -> Result<()> {
    // macOS ancien peut ajouter « -psn_… » au lancement depuis le Finder.
    let args: Vec<String> = std::env::args().skip(1).filter(|a| !a.starts_with("-psn")).collect();
    match args.first().map(String::as_str) {
        // Double-clic : fenêtre principale.
        None => gui::run(),
        // Hôte en arrière-plan (lancé par l'interface ou au démarrage de l'ordinateur).
        Some("host") => host::run(),
        // Fenêtre d'avertissement affichée sur l'ordinateur contrôlé.
        Some("indicator") => gui::indicator::run(args.get(1).cloned().unwrap_or_else(|| "?".into())),
        Some("wake") => {
            let m = args.get(1).ok_or_else(|| anyhow!("usage : reemote wake AA:BB:CC:DD:EE:FF"))?;
            let mac = wol::parse_mac(m).map_err(anyhow::Error::msg)?;
            wol::send_magic(&mac, std::net::Ipv4Addr::BROADCAST, 9)?;
            Ok(())
        }
        // Appelé par le désinstallateur Windows.
        Some("uninstall-cleanup") => {
            system::stop_host();
            let _ = system::set_autostart(false);
            Ok(())
        }
        Some(other) => bail!("commande inconnue : {other}"),
    }
}

fn main() {
    if let Err(e) = run() {
        let msg = format!("Erreur : {e:#}");
        eprintln!("{msg}");
        host::log(&msg);
        std::process::exit(1);
    }
}
