//! Côté client : connexion (avec réveil éventuel) et réception des images.

use std::net::{Ipv4Addr, SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context, Result};

use crate::config::DEFAULT_PORT;
use crate::crypto::{self, Connected, Credential, Receiver};
use crate::{frame, proto, wol};

fn resolve(target: &str) -> Result<SocketAddr> {
    let target = target.trim();
    let has_port = target.rsplit_once(':').is_some_and(|(_, p)| p.parse::<u16>().is_ok());
    let s = if has_port { target.to_string() } else { format!("{target}:{DEFAULT_PORT}") };
    s.to_socket_addrs()
        .with_context(|| format!("adresse introuvable : {target}"))?
        .next()
        .ok_or_else(|| anyhow!("adresse introuvable : {target}"))
}

/// Cible d'un ordinateur : adresse locale et, facultativement, identifiant de connexion à distance,
/// sous la forme `adresse#identifiant` (l'adresse peut être vide).
pub fn spec(address: &str, remote_id: &str) -> String {
    let id = remote_id.trim();
    if id.is_empty() {
        address.trim().to_string()
    } else {
        format!("{}#{id}", address.trim())
    }
}

pub fn split_spec(spec: &str) -> (&str, Option<&str>) {
    match spec.split_once('#') {
        Some((a, id)) if !id.trim().is_empty() => (a.trim(), Some(id.trim())),
        Some((a, _)) => (a.trim(), None),
        None => (spec.trim(), None),
    }
}

/// Adresse à joindre : le réseau local d'abord (1,5 s) s'il est connu, sinon le tunnel distant.
/// Sans identifiant distant, l'adresse locale est utilisée telle quelle.
pub fn resolve_with(spec: &str, open_tunnel: impl FnOnce(&str) -> Result<SocketAddr>) -> Result<SocketAddr> {
    let (address, remote_id) = split_spec(spec);
    let Some(id) = remote_id else { return resolve(address) };
    if !address.is_empty() {
        if let Ok(addr) = resolve(address) {
            if TcpStream::connect_timeout(&addr, Duration::from_millis(1500)).is_ok() {
                return Ok(addr);
            }
        }
    }
    open_tunnel(id)
}

pub fn resolve_target(spec: &str) -> Result<SocketAddr> {
    resolve_with(spec, crate::tunnel::open_client_tunnel)
}

/// Envoie le paquet de réveil : diffusion générale, diffusion sur le sous-réseau de l'adresse,
/// puis directement à l'adresse (utile quand la diffusion est interdite, par exemple sur iOS).
/// Réussit si au moins un envoi a pu partir.
pub fn wake(mac: &[u8; 6], target: &str) -> Result<()> {
    let mut sent = wol::send_magic(mac, Ipv4Addr::BROADCAST, 9).is_ok();
    let mut last_err = None;
    if let Ok(SocketAddr::V4(a)) = resolve(target) {
        let o = a.ip().octets();
        for ip in [Ipv4Addr::new(o[0], o[1], o[2], 255), *a.ip()] {
            match wol::send_magic(mac, ip, 9) {
                Ok(()) => sent = true,
                Err(e) => last_err = Some(e),
            }
        }
    }
    if !sent {
        bail!("envoi du paquet de réveil impossible : {}", last_err.map(|e| e.to_string()).unwrap_or_default());
    }
    Ok(())
}

pub fn connect(
    target: &str,
    wake_mac: Option<[u8; 6]>,
    cred: Credential,
    cancel: &AtomicBool,
    status: &Mutex<String>,
) -> Result<Connected> {
    let set = |s: &str| *status.lock().unwrap() = s.to_string();
    set("Recherche de l'ordinateur…");
    let (address, _) = split_spec(target);
    // L'allumage ne se fait que sur le réseau local : on vise l'adresse locale, jamais le tunnel.
    let addr = match wake_mac {
        Some(_) if address.is_empty() => bail!("l'allumage demande l'adresse de l'ordinateur sur le réseau local"),
        Some(_) => resolve(address)?,
        None => resolve_target(target)?,
    };
    let stream = match wake_mac {
        None => TcpStream::connect_timeout(&addr, Duration::from_secs(8))
            .with_context(|| format!("{} ne répond pas. L'accès à distance est-il activé sur cet ordinateur ?", if address.is_empty() { "L'ordinateur" } else { address }))?,
        Some(mac) => {
            let deadline = Instant::now() + Duration::from_secs(240);
            let mut last_wake: Option<Instant> = None;
            loop {
                if cancel.load(Ordering::SeqCst) {
                    bail!("connexion annulée");
                }
                if last_wake.is_none_or(|t| t.elapsed() >= Duration::from_secs(20)) {
                    wake(&mac, address)?;
                    last_wake = Some(Instant::now());
                }
                let left = deadline.saturating_duration_since(Instant::now()).as_secs();
                set(&format!("Allumage de l'ordinateur… (encore {} min {:02} s max)", left / 60, left % 60));
                match TcpStream::connect_timeout(&addr, Duration::from_secs(3)) {
                    Ok(s) => break s,
                    Err(_) if Instant::now() < deadline => thread::sleep(Duration::from_secs(2)),
                    Err(e) => bail!("l'ordinateur ne répond toujours pas après 4 minutes ({e})"),
                }
            }
        }
    };
    if cancel.load(Ordering::SeqCst) {
        bail!("connexion annulée");
    }
    set("Vérification du mot de passe…");
    crypto::connect(stream, cred)
}

pub enum Update {
    Resize(usize, usize),
    /// Liste des écrans de l'hôte et écran actuellement partagé.
    Monitors(Vec<String>, usize),
    Rect { x: usize, y: usize, w: usize, h: usize, rgba: Vec<u8> },
}

/// Reçoit les images de l'hôte et envoie à l'interface seulement le rectangle modifié.
pub fn spawn_receiver(mut rx: Receiver, out: mpsc::Sender<Update>, repaint: impl Fn() + Send + 'static) -> Arc<AtomicBool> {
    let alive = Arc::new(AtomicBool::new(true));
    let alive2 = alive.clone();
    thread::spawn(move || {
        let mut fb: Vec<u32> = Vec::new();
        let (mut w, mut h) = (0usize, 0usize);
        let r = (|| -> Result<()> {
            loop {
                let m = rx.recv()?;
                if m.first() == Some(&proto::MSG_MONITORS) {
                    let (names, active) = proto::decode_monitors(&m).ok_or_else(|| anyhow!("liste d'écrans invalide"))?;
                    out.send(Update::Monitors(names, active)).map_err(|_| anyhow!("interface fermée"))?;
                    repaint();
                    continue;
                }
                if m.len() < 9 || m[0] != proto::MSG_FRAME {
                    bail!("message d'image invalide");
                }
                let nw = u32::from_le_bytes(m[1..5].try_into().unwrap()) as usize;
                let nh = u32::from_le_bytes(m[5..9].try_into().unwrap()) as usize;
                if nw == 0 || nh == 0 || nw > frame::MAX_DIM || nh > frame::MAX_DIM {
                    bail!("dimensions d'image invalides");
                }
                let data = lz4_flex::decompress_size_prepended(&m[9..]).map_err(|e| anyhow!("décompression : {e}"))?;
                drop(m);
                if (nw, nh) != (w, h) {
                    (w, h) = (nw, nh);
                    fb = vec![0; w * h];
                    out.send(Update::Resize(w, h)).map_err(|_| anyhow!("interface fermée"))?;
                }
                if let Some(r) = frame::apply_tiles(&mut fb, w, h, &data).map_err(anyhow::Error::msg)? {
                    let rgba = frame::extract_rgba(&fb, w, r);
                    let (x0, y0, x1, y1) = r;
                    out.send(Update::Rect { x: x0, y: y0, w: x1 - x0, h: y1 - y0, rgba })
                        .map_err(|_| anyhow!("interface fermée"))?;
                    repaint();
                }
            }
        })();
        let _ = r;
        alive2.store(false, Ordering::SeqCst);
        repaint();
    });
    alive
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Presence {
    /// Éteint, ou Reemote n'est pas lancé, ou injoignable.
    Offline,
    Available,
    /// Une session est déjà en cours.
    Busy,
}

/// Vérifie rapidement si Reemote répond sur cet ordinateur (≈ 2 s maximum).
pub fn probe(target: &str) -> Presence {
    use std::io::{Read, Write};
    let via_tunnel = split_spec(target).1.is_some();
    let Ok(addr) = resolve_target(target) else { return Presence::Offline };
    let Ok(s) = TcpStream::connect_timeout(&addr, Duration::from_millis(1500)) else {
        return Presence::Offline;
    };
    // Par le tunnel, l'établissement de la liaison peut prendre quelques secondes.
    let _ = s.set_read_timeout(Some(Duration::from_secs(if via_tunnel { 10 } else { 2 })));
    let mut hello = crate::crypto::PING.to_vec();
    hello.extend_from_slice(&[0u8; 16]);
    if (&s).write_all(&hello).is_err() {
        return Presence::Offline;
    }
    let mut r = [0u8; 5];
    match (&s).read_exact(&mut r) {
        Ok(()) if &r[..4] == b"PONG" && r[4] == 1 => Presence::Busy,
        Ok(()) if &r[..4] == b"PONG" => Presence::Available,
        // Par le tunnel, une fermeture sans réponse veut dire que l'hôte est injoignable.
        Err(_) if via_tunnel => Presence::Offline,
        // Une ancienne version de l'hôte (en local) ferme la connexion sans répondre : elle est bien là.
        _ => Presence::Available,
    }
}

/// Dernière version publiée sur GitHub, si elle est plus récente que `current`.
/// Renvoie (version, adresse de la page de la release).
pub fn newer_release(json: &str, current: &str) -> Option<(String, String)> {
    let field = |name: &str| -> Option<String> {
        let key = format!("\"{name}\"");
        let rest = &json[json.find(&key)? + key.len()..];
        let rest = &rest[rest.find('"')? + 1..];
        Some(rest[..rest.find('"')?].to_string())
    };
    let tag = field("tag_name")?;
    let url = field("html_url")?;
    (parse_version(&tag)? > parse_version(current)?).then(|| (tag.trim_start_matches('v').to_string(), url))
}

pub fn parse_version(s: &str) -> Option<(u32, u32, u32, u32)> {
    let mut it = s.trim().trim_start_matches(['v', 'V']).split(['.', '-', '+']).map(|p| p.parse::<u32>());
    let major = it.next()?.ok()?;
    let minor = it.next().and_then(Result::ok).unwrap_or(0);
    let patch = it.next().and_then(Result::ok).unwrap_or(0);
    let revision = it.next().and_then(Result::ok).unwrap_or(0);
    Some((major, minor, patch, revision))
}

pub const RELEASES_API: &str = "https://api.github.com/repos/NiTnEuQs/Reemote/releases/latest";
