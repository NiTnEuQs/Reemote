//! Hôte : tourne en arrière-plan sur l'ordinateur à contrôler (sans fenêtre).
//! Au repos il ne fait qu'attendre une connexion (quelques Mo de RAM, 0 % CPU).
//! Pendant une session, une petite fenêtre « Contrôle à distance actif » s'affiche
//! sur l'ordinateur contrôlé ; la fermer coupe immédiatement la connexion.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::net::{TcpListener, TcpStream};
use std::process::{Child, Command};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{anyhow, bail, Result};
use enigo::{Axis, Button, Coordinate, Direction, Enigo, Key, Keyboard, Mouse, Settings};
use xcap::Monitor;

use crate::config::Config;
use crate::crypto::{self, Receiver, Sender};
use crate::frame;
use crate::proto::{self, ClientMsg, KeyRef, Special, MOD_ALT, MOD_CTRL, MOD_META, MOD_SHIFT};
use crate::system::{self, tunnel_id_path};
use crate::tunnel;
use crate::attempts::Limiter;

pub fn log(msg: &str) {
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let line = format!("[{secs}] {msg}\n");
    print!("{line}");
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(system::log_path()) {
        let _ = f.write_all(line.as_bytes());
    }
}

fn set_status(s: &str) {
    let _ = fs::write(system::status_path(), s);
}

pub fn run() -> Result<()> {
    let Some(_lock) = system::acquire_host_lock()? else {
        bail!("l'hôte tourne déjà");
    };
    // Journal limité en taille.
    if fs::metadata(system::log_path()).is_ok_and(|m| m.len() > 512 * 1024) {
        let _ = fs::remove_file(system::log_path());
    }
    let _ = fs::write(system::pid_path(), std::process::id().to_string());
    set_status("attente");

    let mut cfg = Config::load();
    // Identité de l'hôte pour la connexion à distance : créée une fois, conservée dans les réglages.
    let secret = cfg.tunnel_secret.unwrap_or_else(|| {
        let k = tunnel::new_secret();
        cfg.tunnel_secret = Some(k);
        let _ = cfg.save();
        k
    });
    let listener = TcpListener::bind(("0.0.0.0", cfg.port)).map_err(|e| anyhow!("port {} indisponible : {e}", cfg.port))?;
    log(&format!("Hôte démarré, en écoute sur le port {}", cfg.port));
    // Accès à distance sans port ouvert : connexion sortante uniquement. Un échec ne bloque pas l'hôte.
    let _tunnel = match tunnel::start_host_tunnel(secret, cfg.port) {
        Ok(t) => {
            log(&format!("Accès à distance prêt (identifiant {})", t.id()));
            let _ = fs::write(tunnel_id_path(), t.id());
            Some(t)
        }
        Err(e) => {
            log(&format!("Accès à distance indisponible : {e:#}"));
            None
        }
    };

    // Windows/macOS : le serveur tourne dans un fil, et le fil principal affiche l'icône de
    // la barre des tâches / barre de menus (qui permet d'ouvrir l'interface ou de tout arrêter).
    #[cfg(any(windows, target_os = "macos"))]
    {
        thread::spawn(move || serve(listener));
        return crate::tray::run();
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        serve(listener);
        Ok(())
    }
}

/// Arrête complètement Reemote : coupe la session en cours et quitte l'hôte.
pub fn quit() -> ! {
    let pid = INDICATOR_PID.load(Ordering::SeqCst);
    if pid != 0 {
        system::kill_pid(pid);
    }
    let _ = fs::remove_file(system::status_path());
    log("Hôte arrêté depuis la barre système");
    std::process::exit(0);
}

/// Processus de la fenêtre d'avertissement en cours (0 = aucun), pour pouvoir la fermer en quittant.
static INDICATOR_PID: AtomicU32 = AtomicU32::new(0);

fn serve(listener: TcpListener) {

    // Chaque connexion est traitée à part : les sondes de présence répondent tout de suite,
    // même pendant une session. Une seule session à la fois.
    let busy = Arc::new(AtomicBool::new(false));
    for conn in listener.incoming() {
        let stream = match conn {
            Ok(s) => s,
            Err(e) => {
                log(&format!("Connexion entrante en échec : {e}"));
                continue;
            }
        };
        let busy = busy.clone();
        thread::spawn(move || handle(stream, &busy));
    }
}

/// Remet l'hôte à « libre » quand la session se termine, quoi qu'il arrive.
struct BusyGuard<'a>(&'a AtomicBool);

impl Drop for BusyGuard<'_> {
    fn drop(&mut self) {
        set_status("attente");
        self.0.store(false, Ordering::SeqCst);
    }
}

/// Limite globale d'essais de mot de passe (le tunnel masque l'adresse réelle des clients).
static LIMITER: Mutex<Option<Limiter>> = Mutex::new(None);

fn with_limiter<R>(f: impl FnOnce(&mut Limiter) -> R) -> R {
    let mut g = LIMITER.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Limiter::default))
}

fn handle(stream: TcpStream, busy: &AtomicBool) {
    let peer = stream.peer_addr().map(|a| a.ip().to_string()).unwrap_or_else(|_| "?".into());
    match crypto::read_hello(&stream) {
        Ok(crypto::Hello::Ping) => {
            let _ = (&stream).write_all(&[b'P', b'O', b'N', b'G', busy.load(Ordering::SeqCst) as u8]);
        }
        Ok(crypto::Hello::Connect(cn)) => {
            if !with_limiter(|l| l.allow(Instant::now())) {
                log(&format!("[{peer}] Refusé : trop d'échecs de mot de passe, réessayez dans une minute"));
                return;
            }
            if busy.swap(true, Ordering::SeqCst) {
                let _ = (&stream).write_all(&crypto::BUSY);
                log(&format!("[{peer}] Refusé : une session est déjà en cours"));
                return;
            }
            let _guard = BusyGuard(busy);
            // Relu à chaque connexion : un changement de mot de passe ou de qualité s'applique tout de suite.
            let cfg = Config::load();
            let Some(verifier) = cfg.verifier else {
                log("Connexion refusée : aucun mot de passe défini");
                return;
            };
            match session(stream, cn, &cfg, &verifier, &peer) {
                Ok(()) => log(&format!("[{peer}] Session terminée")),
                Err(e) => log(&format!("[{peer}] Session terminée : {e:#}")),
            }
        }
        Err(_) => {}
    }
}

struct Dims {
    w: AtomicU32,
    h: AtomicU32,
    /// Position et taille (en coordonnées système) de l'écran partagé.
    ox: AtomicI32,
    oy: AtomicI32,
    lw: AtomicU32,
    lh: AtomicU32,
    /// Écran demandé par le client.
    selected: AtomicUsize,
}

fn session(stream: TcpStream, cn: [u8; 16], cfg: &Config, verifier: &[u8; 32], peer: &str) -> Result<()> {
    let (mut tx, mut rx, client_os) = match crypto::accept_hello(stream, cn, &cfg.install_salt, verifier) {
        Ok(x) => {
            with_limiter(|l| l.success());
            x
        }
        Err(e) => {
            with_limiter(|l| l.fail(Instant::now()));
            return Err(e);
        }
    };
    log(&format!("[{peer}] Contrôle à distance ACTIF"));
    set_status(&format!("actif\t{peer}"));

    // Fenêtre visible sur cet ordinateur pendant toute la session.
    let mut indicator: Option<Child> = Command::new(system::exe()).arg("indicator").arg(peer).spawn().ok();
    INDICATOR_PID.store(indicator.as_ref().map_or(0, |c| c.id()), Ordering::SeqCst);

    // Cmd (Mac) ↔ Ctrl (Windows) : Cmd+C sur le Mac fait Ctrl+C sur le PC, et inversement.
    let swap_cmd_ctrl = (client_os == proto::OS_MACOS) != cfg!(target_os = "macos");
    let dims = Arc::new(Dims {
        w: AtomicU32::new(0),
        h: AtomicU32::new(0),
        ox: AtomicI32::new(0),
        oy: AtomicI32::new(0),
        lw: AtomicU32::new(0),
        lh: AtomicU32::new(0),
        selected: AtomicUsize::new(usize::MAX),
    });
    let running = Arc::new(AtomicBool::new(true));

    let input = {
        let (dims, running) = (dims.clone(), running.clone());
        thread::spawn(move || {
            let r = input_loop(&mut rx, &dims, swap_cmd_ctrl);
            running.store(false, Ordering::SeqCst);
            r
        })
    };

    let mut cut_by_user = false;
    let capture = capture_loop(&mut tx, cfg, &dims, &running, &mut || {
        // La personne devant l'ordinateur a fermé la fenêtre d'avertissement.
        let closed = indicator.as_mut().is_some_and(|c| !matches!(c.try_wait(), Ok(None)));
        cut_by_user |= closed;
        closed
    });
    running.store(false, Ordering::SeqCst);
    tx.shutdown();
    INDICATOR_PID.store(0, Ordering::SeqCst);
    if let Some(mut c) = indicator.take() {
        let _ = c.kill();
        let _ = c.wait();
    }
    let input = input.join().unwrap_or_else(|_| Err(anyhow!("thread clavier/souris interrompu")));
    if cut_by_user {
        log(&format!("[{peer}] Connexion coupée depuis cet ordinateur"));
    }
    for r in [capture, input] {
        if let Err(e) = r {
            if !crypto::is_disconnect(&e) {
                return Err(e);
            }
        }
    }
    Ok(())
}

fn capture_loop(
    tx: &mut Sender,
    cfg: &Config,
    dims: &Dims,
    running: &AtomicBool,
    should_stop: &mut dyn FnMut() -> bool,
) -> Result<()> {
    let mut monitors = Monitor::all().map_err(|e| anyhow!("liste des écrans : {e}"))?;
    if monitors.is_empty() {
        bail!("aucun écran détecté");
    }
    // Écran principal d'abord : c'est celui partagé par défaut.
    monitors.sort_by_key(|m| !m.is_primary().unwrap_or(false));
    let names: Vec<String> = monitors
        .iter()
        .enumerate()
        .map(|(i, m)| {
            let (w, h) = (m.width().unwrap_or(0), m.height().unwrap_or(0));
            let main = if m.is_primary().unwrap_or(false) { " (principal)" } else { "" };
            format!("Écran {}{main} · {w}×{h}", i + 1)
        })
        .collect();
    let mut current = usize::MAX;

    let period = Duration::from_secs_f64(1.0 / cfg.fps.clamp(1, 60) as f64);
    let scale = cfg.scale.clamp(1, 4) as usize;
    let (mut cur, mut prev) = (Vec::<u32>::new(), Vec::<u32>::new());
    let (mut pw, mut ph) = (0usize, 0usize);
    let (mut tiles, mut msg) = (Vec::new(), Vec::new());

    while running.load(Ordering::SeqCst) && !should_stop() {
        let t0 = Instant::now();
        let wanted = match dims.selected.load(Ordering::SeqCst) {
            i if i < monitors.len() => i,
            _ => 0,
        };
        if wanted != current {
            current = wanted;
            let m = &monitors[current];
            dims.ox.store(m.x().unwrap_or(0), Ordering::SeqCst);
            dims.oy.store(m.y().unwrap_or(0), Ordering::SeqCst);
            dims.lw.store(m.width().unwrap_or(0), Ordering::SeqCst);
            dims.lh.store(m.height().unwrap_or(0), Ordering::SeqCst);
            tx.send(&proto::encode_monitors(&names, current))?;
            // Image complète : la taille peut avoir changé.
            pw = 0;
            ph = 0;
        }
        let img = monitors[current].capture_image().map_err(|e| anyhow!("capture d'écran : {e}"))?;
        let (w, h) = frame::rgba_to_px(img.as_raw(), img.width() as usize, img.height() as usize, scale, &mut cur);
        drop(img);

        let full = w != pw || h != ph;
        if full {
            dims.w.store(w as u32, Ordering::SeqCst);
            dims.h.store(h as u32, Ordering::SeqCst);
        }
        let n = frame::encode_tiles(if full { None } else { Some(prev.as_slice()) }, &cur, w, h, &mut tiles);
        if n > 0 {
            msg.clear();
            msg.push(proto::MSG_FRAME);
            msg.extend_from_slice(&(w as u32).to_le_bytes());
            msg.extend_from_slice(&(h as u32).to_le_bytes());
            msg.extend_from_slice(&lz4_flex::compress_prepend_size(&tiles));
            tx.send(&msg)?;
        }
        std::mem::swap(&mut cur, &mut prev);
        (pw, ph) = (w, h);
        // Après une image complète, on rend la mémoire inutile.
        if full {
            tiles.shrink_to(1 << 20);
            msg.shrink_to(1 << 20);
        }
        if let Some(rest) = period.checked_sub(t0.elapsed()) {
            thread::sleep(rest);
        }
    }
    Ok(())
}

fn ie<E: std::fmt::Debug>(e: E) -> anyhow::Error {
    anyhow!("clavier/souris : {e:?}")
}

fn enigo_key(k: KeyRef) -> Option<Key> {
    Some(match k {
        KeyRef::Char(c) => Key::Unicode(c),
        KeyRef::Special(s) => match s {
            Special::Enter => Key::Return,
            Special::Backspace => Key::Backspace,
            Special::Tab => Key::Tab,
            Special::Escape => Key::Escape,
            Special::Delete => Key::Delete,
            Special::Home => Key::Home,
            Special::End => Key::End,
            Special::PageUp => Key::PageUp,
            Special::PageDown => Key::PageDown,
            Special::Left => Key::LeftArrow,
            Special::Right => Key::RightArrow,
            Special::Up => Key::UpArrow,
            Special::Down => Key::DownArrow,
            Special::Space => Key::Space,
            Special::F(n) => match n {
                1 => Key::F1,
                2 => Key::F2,
                3 => Key::F3,
                4 => Key::F4,
                5 => Key::F5,
                6 => Key::F6,
                7 => Key::F7,
                8 => Key::F8,
                9 => Key::F9,
                10 => Key::F10,
                11 => Key::F11,
                12 => Key::F12,
                _ => return None,
            },
        },
    })
}

fn input_loop(rx: &mut Receiver, dims: &Dims, swap_cmd_ctrl: bool) -> Result<()> {
    let mut enigo = Enigo::new(&Settings::default()).map_err(ie)?;
    let mut held: Vec<Button> = Vec::new();

    let result = (|| -> Result<()> {
        loop {
            let raw = rx.recv()?;
            let msg = ClientMsg::decode(&raw).map_err(anyhow::Error::msg)?;
            match msg {
                ClientMsg::MouseMove { x, y } => {
                    let (fw, fh) = (dims.w.load(Ordering::SeqCst), dims.h.load(Ordering::SeqCst));
                    if fw == 0 || fh == 0 {
                        continue;
                    }
                    let (lw, lh) = (dims.lw.load(Ordering::SeqCst), dims.lh.load(Ordering::SeqCst));
                    let (lw, lh) = if lw == 0 || lh == 0 { enigo.main_display().map_err(ie).map(|d| (d.0 as u32, d.1 as u32))? } else { (lw, lh) };
                    // Coordonnées de l'image → coordonnées système de l'écran partagé
                    // (gère Retina / mise à l'échelle et les écrans placés ailleurs que sur le principal).
                    let dx = dims.ox.load(Ordering::SeqCst) + ((x as f64 + 0.5) * lw as f64 / fw as f64) as i32;
                    let dy = dims.oy.load(Ordering::SeqCst) + ((y as f64 + 0.5) * lh as f64 / fh as f64) as i32;
                    enigo.move_mouse(dx, dy, Coordinate::Abs).map_err(ie)?;
                }
                ClientMsg::MouseButton { button, down } => {
                    let b = match button {
                        0 => Button::Left,
                        1 => Button::Right,
                        _ => Button::Middle,
                    };
                    if down {
                        enigo.button(b, Direction::Press).map_err(ie)?;
                        held.push(b);
                    } else {
                        enigo.button(b, Direction::Release).map_err(ie)?;
                        held.retain(|h| *h != b);
                    }
                }
                ClientMsg::SelectMonitor(i) => dims.selected.store(i as usize, Ordering::SeqCst),
                ClientMsg::Scroll { dy } => enigo.scroll(dy, Axis::Vertical).map_err(ie)?,
                ClientMsg::Text(s) => enigo.text(&s).map_err(ie)?,
                ClientMsg::Combo { mut mods, key } => {
                    if swap_cmd_ctrl {
                        let (c, m) = (mods & MOD_CTRL != 0, mods & MOD_META != 0);
                        mods &= !(MOD_CTRL | MOD_META);
                        if c {
                            mods |= MOD_META;
                        }
                        if m {
                            mods |= MOD_CTRL;
                        }
                    }
                    let Some(k) = enigo_key(key) else { continue };
                    let mod_keys: Vec<Key> = [
                        (MOD_CTRL, Key::Control),
                        (MOD_ALT, Key::Alt),
                        (MOD_SHIFT, Key::Shift),
                        (MOD_META, Key::Meta),
                    ]
                    .into_iter()
                    .filter(|(bit, _)| mods & bit != 0)
                    .map(|(_, k)| k)
                    .collect();
                    for m in &mod_keys {
                        enigo.key(*m, Direction::Press).map_err(ie)?;
                    }
                    let r = enigo.key(k, Direction::Click).map_err(ie);
                    for m in mod_keys.iter().rev() {
                        let _ = enigo.key(*m, Direction::Release);
                    }
                    r?;
                }
            }
        }
    })();

    // Ne jamais laisser un bouton enfoncé si la connexion coupe en plein glisser-déposer.
    for b in held {
        let _ = enigo.button(b, Direction::Release);
    }
    result
}
