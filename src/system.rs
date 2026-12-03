//! Intégration système : lancement de l'hôte en arrière-plan, démarrage automatique,
//! état de l'hôte, adresse IP et MAC.

use std::fs::{self, File, OpenOptions, TryLockError};
use std::net::UdpSocket;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use anyhow::{bail, Context, Result};

use crate::config::data_dir;

pub fn exe() -> PathBuf {
    std::env::current_exe().unwrap_or_else(|_| PathBuf::from("reemote"))
}

/// Évite l'apparition d'une fenêtre de console sous Windows.
fn no_window(cmd: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        cmd.creation_flags(CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP);
    }
    cmd
}

/// Commande sans fenêtre de console et sans entrées/sorties.
pub fn hidden(cmd: &mut Command) -> &mut Command {
    no_window(cmd).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
}

/// Téléchargement HTTPS via `curl`, présent d'office sur Windows 10+ et macOS
/// (évite d'embarquer une pile TLS dans l'application).
pub fn http_get(url: &str) -> Option<String> {
    let out = no_window(Command::new("curl").args([
        "-fsSL",
        "--max-time",
        "15",
        "-H",
        "Accept: application/vnd.github+json",
        "-H",
        "User-Agent: Reemote",
        url,
    ]))
    .stdin(Stdio::null())
    .output()
    .ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Ouvre une adresse dans le navigateur par défaut.
pub fn open_url(url: &str) {
    #[cfg(windows)]
    let _ = hidden(Command::new("cmd").args(["/C", "start", "", url])).spawn();
    #[cfg(target_os = "macos")]
    let _ = hidden(Command::new("open").arg(url)).spawn();
    #[cfg(not(any(windows, target_os = "macos")))]
    let _ = hidden(Command::new("xdg-open").arg(url)).spawn();
}

/// Lien de téléchargement direct de l'installateur de la dernière version.
pub fn latest_download_url() -> &'static str {
    if cfg!(windows) {
        "https://github.com/NiTnEuQs/Reemote/releases/latest/download/Reemote-Setup.exe"
    } else if cfg!(target_os = "macos") {
        "https://github.com/NiTnEuQs/Reemote/releases/latest/download/Reemote.dmg"
    } else {
        "https://github.com/NiTnEuQs/Reemote/releases/latest"
    }
}

pub fn lock_path() -> PathBuf {
    data_dir().join("hote.lock")
}
pub fn pid_path() -> PathBuf {
    data_dir().join("hote.pid")
}
pub fn status_path() -> PathBuf {
    data_dir().join("hote.etat")
}
/// Identifiant public de l'hôte pour la connexion à distance (écrit par l'hôte, lu par l'interface).
pub fn tunnel_id_path() -> PathBuf {
    data_dir().join("hote.id")
}
pub fn log_path() -> PathBuf {
    data_dir().join("hote.log")
}

/// L'hôte garde un verrou exclusif sur `hote.lock` tant qu'il tourne.
pub fn host_running() -> bool {
    let Ok(f) = OpenOptions::new().read(true).write(true).create(true).truncate(false).open(lock_path()) else {
        return false;
    };
    match f.try_lock() {
        Ok(()) => {
            let _ = f.unlock();
            false
        }
        Err(TryLockError::WouldBlock) => true,
        Err(_) => false,
    }
}

/// Prend le verrou de l'hôte ; `None` si un autre hôte tourne déjà.
pub fn acquire_host_lock() -> Result<Option<File>> {
    let f = OpenOptions::new().read(true).write(true).create(true).truncate(false).open(lock_path())?;
    match f.try_lock() {
        Ok(()) => Ok(Some(f)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(e)) => Err(e.into()),
    }
}

/// Adresse de la personne qui contrôle cet ordinateur en ce moment, s'il y en a une.
pub fn session_peer() -> Option<String> {
    let s = fs::read_to_string(status_path()).ok()?;
    s.strip_prefix("actif\t").map(|p| p.trim().to_string())
}

pub fn spawn_host() -> Result<()> {
    hidden(Command::new(exe()).arg("host")).spawn().context("lancement de l'hôte")?;
    Ok(())
}

pub fn kill_pid(pid: u32) {
    let pid = pid.to_string();
    #[cfg(windows)]
    let _ = hidden(Command::new("taskkill").args(["/PID", &pid, "/F"])).status();
    #[cfg(not(windows))]
    let _ = hidden(Command::new("kill").arg(&pid)).status();
}

pub fn stop_host() {
    let Ok(pid) = fs::read_to_string(pid_path()) else { return };
    let pid = pid.trim();
    if pid.is_empty() || !pid.chars().all(|c| c.is_ascii_digit()) {
        return;
    }
    kill_pid(pid.parse().unwrap_or(0));
    let _ = fs::remove_file(status_path());
}

/// Ouvre la fenêtre principale de Reemote (nouveau processus).
pub fn open_gui() {
    let _ = Command::new(exe()).spawn();
}

#[cfg(target_os = "macos")]
fn launch_agent_path() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join("Library/LaunchAgents/fr.reemote.hote.plist")
}

#[cfg(windows)]
const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";

pub fn autostart_enabled() -> bool {
    #[cfg(windows)]
    {
        hidden(Command::new("reg").args(["query", RUN_KEY, "/v", "Reemote"]))
            .status()
            .is_ok_and(|s| s.success())
    }
    #[cfg(target_os = "macos")]
    {
        launch_agent_path().exists()
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        false
    }
}

pub fn set_autostart(on: bool) -> Result<()> {
    let exe = exe();
    #[cfg(windows)]
    {
        let status = if on {
            let value = format!("\"{}\" host", exe.display());
            hidden(Command::new("reg").args(["add", RUN_KEY, "/v", "Reemote", "/t", "REG_SZ", "/d", &value, "/f"])).status()?
        } else {
            if !autostart_enabled() {
                return Ok(());
            }
            hidden(Command::new("reg").args(["delete", RUN_KEY, "/v", "Reemote", "/f"])).status()?
        };
        if !status.success() {
            bail!("modification du registre impossible");
        }
        Ok(())
    }
    #[cfg(target_os = "macos")]
    {
        let path = launch_agent_path();
        if on {
            let esc = |s: String| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
            let plist = format!(
                r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key><string>fr.reemote.hote</string>
    <key>ProgramArguments</key>
    <array><string>{}</string><string>host</string></array>
    <key>RunAtLoad</key><true/>
    <key>ProcessType</key><string>Interactive</string>
</dict>
</plist>
"#,
                esc(exe.display().to_string())
            );
            if let Some(dir) = path.parent() {
                fs::create_dir_all(dir)?;
            }
            fs::write(&path, plist).context("écriture du LaunchAgent")?;
        } else if path.exists() {
            fs::remove_file(&path)?;
        }
        Ok(())
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = (on, exe);
        bail!("démarrage automatique non pris en charge sur ce système")
    }
}

pub fn local_ip() -> Option<String> {
    // Aucun paquet n'est envoyé : on demande juste au système quelle interface il utiliserait.
    let s = UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("8.8.8.8:80").ok()?;
    Some(s.local_addr().ok()?.ip().to_string())
}

pub fn mac() -> Option<String> {
    mac_address::get_mac_address().ok().flatten().map(|m| m.to_string())
}

/// Ouvre les réglages de confidentialité macOS (enregistrement d'écran / accessibilité).
#[cfg(target_os = "macos")]
pub fn open_privacy_settings(pane: &str) {
    let url = format!("x-apple.systempreferences:com.apple.preference.security?{pane}");
    let _ = Command::new("open").arg(url).spawn();
}
