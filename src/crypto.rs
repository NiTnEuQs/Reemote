//! Canal chiffré et authentifié par mot de passe.
//!
//! L'hôte ne garde pas le mot de passe, seulement V = Argon2id(mot de passe, sel d'installation).
//!
//! Poignée de main :
//!   client → hôte : "TLC2" + nonce client (16 o)
//!   hôte → client : sel d'installation (16) + sel de session (16) + nonce hôte (16)
//!   client : V = Argon2id(mot de passe, sel d'installation)   (ou V mémorisé)
//!   les deux : 2 clés de session (une par sens) = Argon2id léger(V, sel‖nonces)
//!   client → hôte : "HI" + OS (chiffré)  → prouve la connaissance du mot de passe
//!   hôte → client : "OK" (chiffré)
//! Ensuite chaque message = longueur u32 + ChaCha20-Poly1305 (nonce = compteur).

use std::fmt;
use std::io::{Read, Write};
use std::net::{Shutdown, TcpStream};
use std::thread;
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};

use crate::proto;

const MAGIC: &[u8; 4] = b"TLC2";
/// Sonde de présence : « PING » + 16 octets (même longueur qu'une demande de connexion,
/// pour que les anciennes versions de l'hôte la rejettent tout de suite au lieu d'attendre).
pub const PING: &[u8; 4] = b"PING";
/// Réponse de l'hôte quand une session est déjà en cours.
pub const BUSY: [u8; 48] = {
    let mut b = [0u8; 48];
    b[0] = b'B';
    b[1] = b'U';
    b[2] = b'S';
    b[3] = b'Y';
    b
};

/// Erreur renvoyée quand l'ordinateur est déjà contrôlé par quelqu'un d'autre.
#[derive(Debug)]
pub struct Busy;

impl fmt::Display for Busy {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("cet ordinateur est déjà contrôlé par quelqu'un d'autre")
    }
}

impl std::error::Error for Busy {}

/// Premier message reçu par l'hôte.
pub enum Hello {
    Ping,
    Connect([u8; 16]),
}

/// Lit le premier message (20 octets) d'une connexion entrante.
pub fn read_hello(stream: &TcpStream) -> Result<Hello> {
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    let mut first = [0u8; 20];
    (&*stream).read_exact(&mut first)?;
    let cn: [u8; 16] = first[4..].try_into().unwrap();
    match &first[..4] {
        m if m == PING => Ok(Hello::Ping),
        m if m == MAGIC => Ok(Hello::Connect(cn)),
        _ => bail!("protocole inconnu"),
    }
}
const MAX_MSG: usize = 256 * 1024 * 1024;

/// Erreur renvoyée quand le mot de passe (ou la clé mémorisée) est refusé.
#[derive(Debug)]
pub struct AuthFailed;

impl fmt::Display for AuthFailed {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("mot de passe incorrect")
    }
}

impl std::error::Error for AuthFailed {}

pub enum Credential {
    Password(String),
    Stored { install_salt: [u8; 16], key: [u8; 32] },
}

pub fn random16() -> Result<[u8; 16]> {
    let mut b = [0u8; 16];
    getrandom::getrandom(&mut b).map_err(|e| anyhow!("générateur aléatoire : {e}"))?;
    Ok(b)
}

/// Clé dérivée du mot de passe (lente exprès : protège contre les essais en masse).
pub fn verifier(password: &str, install_salt: &[u8; 16]) -> Result<[u8; 32]> {
    let mut out = [0u8; 32];
    Argon2::default()
        .hash_password_into(password.as_bytes(), install_salt, &mut out)
        .map_err(|e| anyhow!("dérivation de clé : {e}"))?;
    Ok(out)
}

fn session_keys(v: &[u8; 32], salt: &[u8], cn: &[u8], hn: &[u8]) -> Result<([u8; 32], [u8; 32])> {
    let mut s = Vec::with_capacity(48);
    s.extend_from_slice(salt);
    s.extend_from_slice(cn);
    s.extend_from_slice(hn);
    let params = Params::new(1024, 1, 1, Some(64)).map_err(|e| anyhow!("{e}"))?;
    let mut out = [0u8; 64];
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(v, &s, &mut out)
        .map_err(|e| anyhow!("dérivation de clé : {e}"))?;
    let (mut c2h, mut h2c) = ([0u8; 32], [0u8; 32]);
    c2h.copy_from_slice(&out[..32]);
    h2c.copy_from_slice(&out[32..]);
    Ok((c2h, h2c))
}

fn nonce(counter: u64) -> [u8; 12] {
    let mut n = [0u8; 12];
    n[..8].copy_from_slice(&counter.to_le_bytes());
    n
}

pub struct Sender {
    cipher: ChaCha20Poly1305,
    counter: u64,
    stream: TcpStream,
}

impl Sender {
    fn new(key: &[u8; 32], stream: TcpStream) -> Self {
        Self { cipher: ChaCha20Poly1305::new(Key::from_slice(key)), counter: 0, stream }
    }

    pub fn send(&mut self, plaintext: &[u8]) -> Result<()> {
        let n = nonce(self.counter);
        self.counter += 1;
        let ct = self
            .cipher
            .encrypt(Nonce::from_slice(&n), plaintext)
            .map_err(|_| anyhow!("chiffrement impossible"))?;
        self.stream.write_all(&(ct.len() as u32).to_le_bytes())?;
        self.stream.write_all(&ct)?;
        Ok(())
    }

    pub fn shutdown(&self) {
        let _ = self.stream.shutdown(Shutdown::Both);
    }
}

pub struct Receiver {
    cipher: ChaCha20Poly1305,
    counter: u64,
    stream: TcpStream,
}

impl Receiver {
    fn new(key: &[u8; 32], stream: TcpStream) -> Self {
        Self { cipher: ChaCha20Poly1305::new(Key::from_slice(key)), counter: 0, stream }
    }

    pub fn recv(&mut self) -> Result<Vec<u8>> {
        let mut len = [0u8; 4];
        self.stream.read_exact(&mut len)?;
        let len = u32::from_le_bytes(len) as usize;
        if !(16..=MAX_MSG).contains(&len) {
            bail!("message de taille invalide");
        }
        let mut ct = vec![0u8; len];
        self.stream.read_exact(&mut ct)?;
        let n = nonce(self.counter);
        self.counter += 1;
        self.cipher
            .decrypt(Nonce::from_slice(&n), ct.as_slice())
            .map_err(|_| anyhow!("message non authentifié"))
    }
}

pub struct Connected {
    pub tx: Sender,
    pub rx: Receiver,
    /// À mémoriser pour se reconnecter sans retaper le mot de passe.
    pub install_salt: [u8; 16],
    pub key: [u8; 32],
}

/// Côté client (celui qui prend le contrôle).
pub fn connect(stream: TcpStream, cred: Credential) -> Result<Connected> {
    stream.set_nodelay(true)?;
    stream.set_read_timeout(Some(Duration::from_secs(20)))?;
    let cn = random16()?;
    let mut first = MAGIC.to_vec();
    first.extend_from_slice(&cn);
    (&stream).write_all(&first)?;

    let mut resp = [0u8; 48];
    (&stream).read_exact(&mut resp).context("l'ordinateur distant ne répond pas correctement")?;
    if resp == BUSY {
        return Err(Busy.into());
    }
    let install_salt: [u8; 16] = resp[..16].try_into().unwrap();
    let key = match cred {
        Credential::Password(p) => verifier(&p, &install_salt)?,
        Credential::Stored { install_salt: s, key } if s == install_salt => key,
        // L'hôte a été réinstallé : la clé mémorisée n'est plus valable.
        Credential::Stored { .. } => return Err(AuthFailed.into()),
    };
    let (c2h, h2c) = session_keys(&key, &resp[16..32], &cn, &resp[32..])?;

    let mut tx = Sender::new(&c2h, stream.try_clone()?);
    let mut rx = Receiver::new(&h2c, stream);
    tx.send(&[b'H', b'I', proto::local_os()])?;
    match rx.recv() {
        Ok(m) if m == b"OK" => {}
        _ => return Err(AuthFailed.into()),
    }
    rx.stream.set_read_timeout(None)?;
    Ok(Connected { tx, rx, install_salt, key })
}

/// Côté hôte (l'ordinateur contrôlé). Renvoie aussi l'OS du client.
pub fn accept(stream: TcpStream, install_salt: &[u8; 16], verifier: &[u8; 32]) -> Result<(Sender, Receiver, u8)> {
    match read_hello(&stream)? {
        Hello::Connect(cn) => accept_hello(stream, cn, install_salt, verifier),
        Hello::Ping => bail!("sonde de présence inattendue"),
    }
}

/// Suite de la poignée de main, une fois le nonce client `cn` lu par `read_hello`.
pub fn accept_hello(
    stream: TcpStream,
    cn: [u8; 16],
    install_salt: &[u8; 16],
    verifier: &[u8; 32],
) -> Result<(Sender, Receiver, u8)> {
    stream.set_nodelay(true)?;
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    let (salt, hn) = (random16()?, random16()?);
    let mut resp = install_salt.to_vec();
    resp.extend_from_slice(&salt);
    resp.extend_from_slice(&hn);
    (&stream).write_all(&resp)?;

    let (c2h, h2c) = session_keys(verifier, &salt, &cn, &hn)?;
    let mut tx = Sender::new(&h2c, stream.try_clone()?);
    let mut rx = Receiver::new(&c2h, stream);
    let hi = match rx.recv() {
        Ok(m) if m.len() == 3 && &m[..2] == b"HI" => m,
        _ => {
            // Ralentit les essais de mots de passe à la chaîne.
            thread::sleep(Duration::from_secs(2));
            bail!("mot de passe incorrect");
        }
    };
    tx.send(b"OK")?;
    rx.stream.set_read_timeout(None)?;
    Ok((tx, rx, hi[2]))
}

/// Vrai si l'erreur correspond simplement à une déconnexion de l'autre côté.
pub fn is_disconnect(e: &anyhow::Error) -> bool {
    use std::io::ErrorKind::*;
    e.chain().any(|c| {
        c.downcast_ref::<std::io::Error>().is_some_and(|io| {
            matches!(io.kind(), UnexpectedEof | ConnectionReset | ConnectionAborted | BrokenPipe | NotConnected)
        })
    })
}
