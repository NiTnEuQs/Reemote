//! Session vue depuis le téléphone : connexion, dernière image reçue, envoi des entrées.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use crate::client;
use crate::crypto::{AuthFailed, Connected, Credential, Sender};
use crate::frame;
use crate::proto::{self, ClientMsg, KeyRef, Special};
use crate::wol;

static CANCEL: AtomicBool = AtomicBool::new(false);
static STATUS: Mutex<String> = Mutex::new(String::new());

pub enum ConnectError {
    /// Mot de passe (ou clé mémorisée) refusé.
    Auth,
    Other(String),
}

#[derive(Default)]
struct Fb {
    w: usize,
    h: usize,
    px: Vec<u32>,
    version: u64,
}

/// Écrans de l'hôte : noms, écran actif et compteur de modifications.
#[derive(Default)]
struct Monitors {
    names: Vec<String>,
    active: usize,
    version: u64,
}

pub struct Session {
    tx: Mutex<Sender>,
    fb: Arc<Mutex<Fb>>,
    monitors: Arc<Mutex<Monitors>>,
    alive: Arc<AtomicBool>,
    copied: AtomicU64,
    pub install_salt: [u8; 16],
    pub key: [u8; 32],
}

pub enum CopyResult {
    Copied,
    Unchanged,
    /// La taille a changé : relire `size()` et réallouer le tampon.
    WrongSize,
    Disconnected,
}

/// Bloquant (jusqu'à 4 minutes avec le réveil) : à appeler hors du fil de l'interface.
pub fn connect(
    address: &str,
    password: Option<&str>,
    stored: Option<([u8; 16], [u8; 32])>,
    wake_mac: Option<&str>,
) -> Result<Session, ConnectError> {
    CANCEL.store(false, Ordering::SeqCst);
    let cred = match (password, stored) {
        (Some(p), _) if !p.is_empty() => Credential::Password(p.to_string()),
        (_, Some((install_salt, key))) => Credential::Stored { install_salt, key },
        _ => return Err(ConnectError::Auth),
    };
    let mac = match wake_mac.map(str::trim) {
        Some(m) if !m.is_empty() => Some(wol::parse_mac(m).map_err(ConnectError::Other)?),
        _ => None,
    };
    match client::connect(address, mac, cred, &CANCEL, &STATUS) {
        Ok(c) => Ok(Session::start(c)),
        Err(e) if e.downcast_ref::<AuthFailed>().is_some() => Err(ConnectError::Auth),
        Err(e) => Err(ConnectError::Other(format!("{e:#}"))),
    }
}

pub fn cancel_connect() {
    CANCEL.store(true, Ordering::SeqCst);
}

/// Texte d'avancement de la connexion en cours (« Allumage de l'ordinateur… »).
pub fn status() -> String {
    STATUS.lock().map(|s| s.clone()).unwrap_or_default()
}

/// 0 = éteint ou injoignable, 1 = allumé, 2 = allumé mais déjà contrôlé.
pub fn probe(address: &str) -> i32 {
    match client::probe(address) {
        client::Presence::Offline => 0,
        client::Presence::Available => 1,
        client::Presence::Busy => 2,
    }
}

pub fn wake(mac: &str, address: &str) -> Result<(), String> {
    let mac = wol::parse_mac(mac.trim())?;
    client::wake(&mac, address).map_err(|e| format!("{e:#}"))
}

impl Session {
    fn start(c: Connected) -> Self {
        let Connected { tx, mut rx, install_salt, key } = c;
        let fb = Arc::new(Mutex::new(Fb::default()));
        let alive = Arc::new(AtomicBool::new(true));
        let monitors = Arc::new(Mutex::new(Monitors::default()));
        {
            let (fb, alive, monitors) = (fb.clone(), alive.clone(), monitors.clone());
            thread::spawn(move || {
                let _ = (|| -> anyhow::Result<()> {
                    loop {
                        let m = rx.recv()?;
                        if m.first() == Some(&proto::MSG_MONITORS) {
                            let (names, active) = proto::decode_monitors(&m)
                                .ok_or_else(|| anyhow::anyhow!("liste d'écrans invalide"))?;
                            let mut mo = monitors.lock().unwrap();
                            *mo = Monitors { names, active, version: mo.version + 1 };
                            continue;
                        }
                        if m.len() < 9 || m[0] != proto::MSG_FRAME {
                            anyhow::bail!("message d'image invalide");
                        }
                        let w = u32::from_le_bytes(m[1..5].try_into().unwrap()) as usize;
                        let h = u32::from_le_bytes(m[5..9].try_into().unwrap()) as usize;
                        if w == 0 || h == 0 || w > frame::MAX_DIM || h > frame::MAX_DIM {
                            anyhow::bail!("dimensions d'image invalides");
                        }
                        let data = lz4_flex::decompress_size_prepended(&m[9..])
                            .map_err(|e| anyhow::anyhow!("décompression : {e}"))?;
                        let mut fb = fb.lock().unwrap();
                        if (fb.w, fb.h) != (w, h) {
                            fb.px = vec![0; w * h];
                            (fb.w, fb.h) = (w, h);
                        }
                        let Fb { px, .. } = &mut *fb;
                        if frame::apply_tiles(px, w, h, &data).map_err(anyhow::Error::msg)?.is_some() {
                            fb.version += 1;
                        }
                    }
                })();
                alive.store(false, Ordering::SeqCst);
            });
        }
        Session { tx: Mutex::new(tx), fb, monitors, alive, copied: AtomicU64::new(0), install_salt, key }
    }

    pub fn alive(&self) -> bool {
        self.alive.load(Ordering::SeqCst)
    }

    /// (0, 0) tant qu'aucune image n'est arrivée.
    pub fn size(&self) -> (usize, usize) {
        let fb = self.fb.lock().unwrap();
        (fb.w, fb.h)
    }

    /// Copie la dernière image (octets RGBA, largeur × hauteur × 4) si elle a changé.
    pub fn copy_frame(&self, out: &mut [u8]) -> CopyResult {
        if !self.alive() {
            return CopyResult::Disconnected;
        }
        let fb = self.fb.lock().unwrap();
        if fb.version == 0 || fb.version == self.copied.load(Ordering::SeqCst) {
            return CopyResult::Unchanged;
        }
        if out.len() != fb.w * fb.h * 4 {
            return CopyResult::WrongSize;
        }
        for (dst, px) in out.chunks_exact_mut(4).zip(&fb.px) {
            dst.copy_from_slice(&px.to_le_bytes());
        }
        self.copied.store(fb.version, Ordering::SeqCst);
        CopyResult::Copied
    }

    fn send(&self, m: ClientMsg) -> bool {
        self.tx.lock().map(|mut t| t.send(&m.encode()).is_ok()).unwrap_or(false)
    }

    /// Écrans de l'hôte : compteur de modifications, écran actif, puis les noms
    /// (une ligne chacun). Le compteur est 0 tant que l'hôte n'a rien envoyé.
    pub fn monitors(&self) -> (u64, usize, Vec<String>) {
        let m = self.monitors.lock().unwrap();
        (m.version, m.active, m.names.clone())
    }

    pub fn select_monitor(&self, i: u8) -> bool {
        self.send(ClientMsg::SelectMonitor(i))
    }

    pub fn mouse_move(&self, x: u32, y: u32) -> bool {
        self.send(ClientMsg::MouseMove { x, y })
    }

    /// 0 = gauche, 1 = droit, 2 = milieu
    pub fn mouse_button(&self, button: u8, down: bool) -> bool {
        self.send(ClientMsg::MouseButton { button, down })
    }

    pub fn click(&self, button: u8) -> bool {
        self.mouse_button(button, true) && self.mouse_button(button, false)
    }

    /// Lignes ; positif = vers le bas.
    pub fn scroll(&self, dy: i32) -> bool {
        self.send(ClientMsg::Scroll { dy })
    }

    pub fn text(&self, s: &str) -> bool {
        s.is_empty() || self.send(ClientMsg::Text(s.to_string()))
    }

    /// `special` : code de touche spéciale (voir `proto::Special`), ou 0 pour envoyer `ch`.
    pub fn key(&self, mods: u8, special: u32, ch: u32) -> bool {
        let key = if special != 0 {
            match Special::from_code(special) {
                Some(s) => KeyRef::Special(s),
                None => return false,
            }
        } else {
            match char::from_u32(ch) {
                Some(c) => KeyRef::Char(c.to_ascii_lowercase()),
                None => return false,
            }
        };
        self.send(ClientMsg::Combo { mods, key })
    }

    pub fn close(&self) {
        if let Ok(t) = self.tx.lock() {
            t.shutdown();
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.close();
    }
}
