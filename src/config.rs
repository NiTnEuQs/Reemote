//! Réglages enregistrés sur le disque (fichier texte simple, lisible par l'utilisateur seul).
//!
//! Le mot de passe de l'hôte n'est jamais stocké en clair : on garde seulement une clé
//! dérivée par Argon2id (« vérificateur »), propre à cet ordinateur.

use std::fs;
use std::io::Write;
use std::path::PathBuf;

use anyhow::{Context, Result};

pub const DEFAULT_PORT: u16 = 7878;

pub fn data_dir() -> PathBuf {
    let home = || PathBuf::from(std::env::var_os("HOME").unwrap_or_else(|| ".".into()));
    let dir = if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(home).join("Reemote")
    } else if cfg!(target_os = "macos") {
        home().join("Library/Application Support/Reemote")
    } else {
        home().join(".config/reemote")
    };
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn to_hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub fn from_hex<const N: usize>(s: &str) -> Option<[u8; N]> {
    if s.len() != N * 2 || !s.is_ascii() {
        return None;
    }
    let mut out = [0u8; N];
    for (i, o) in out.iter_mut().enumerate() {
        *o = u8::from_str_radix(&s[2 * i..2 * i + 2], 16).ok()?;
    }
    Some(out)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Machine {
    pub name: String,
    pub address: String,
    pub mac: String,
    /// Identifiant pour la connexion à distance (facultatif ; vide = réseau local seulement).
    pub remote_id: String,
    /// Clé mémorisée après une connexion réussie (« se souvenir du mot de passe »).
    pub saved_key: Option<([u8; 16], [u8; 32])>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub install_salt: [u8; 16],
    pub verifier: Option<[u8; 32]>,
    /// Clé secrète du tunnel de connexion à distance (identité de l'hôte), créée au premier démarrage.
    pub tunnel_secret: Option<[u8; 32]>,
    pub port: u16,
    pub fps: u32,
    pub scale: u32,
    pub machines: Vec<Machine>,
}

fn clean(s: &str) -> String {
    s.replace(['\t', '\n', '\r'], " ").trim().to_string()
}

impl Config {
    fn path() -> PathBuf {
        data_dir().join("reglages.txt")
    }

    pub fn parse(text: &str) -> Self {
        let mut c = Config { install_salt: [0; 16], verifier: None, tunnel_secret: None, port: DEFAULT_PORT, fps: 15, scale: 1, machines: vec![] };
        let mut has_salt = false;
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            match k {
                "install_salt" => {
                    if let Some(s) = from_hex(v) {
                        c.install_salt = s;
                        has_salt = true;
                    }
                }
                "verifier" => c.verifier = from_hex(v),
                "tunnel_secret" => c.tunnel_secret = from_hex(v),
                "port" => c.port = v.parse().unwrap_or(DEFAULT_PORT),
                "fps" => c.fps = v.parse().unwrap_or(15),
                "scale" => c.scale = v.parse().unwrap_or(1),
                "machine" => {
                    let f: Vec<&str> = v.split('\t').collect();
                    if f.len() >= 3 {
                        let saved_key = match (f.get(3).and_then(|s| from_hex(s)), f.get(4).and_then(|s| from_hex(s))) {
                            (Some(s), Some(k)) => Some((s, k)),
                            _ => None,
                        };
                        c.machines.push(Machine {
                            name: f[0].into(),
                            address: f[1].into(),
                            mac: f[2].into(),
                            remote_id: f.get(5).map(|s| s.trim().to_string()).unwrap_or_default(),
                            saved_key,
                        });
                    }
                }
                _ => {}
            }
        }
        if !has_salt {
            let _ = getrandom::getrandom(&mut c.install_salt);
        }
        c
    }

    pub fn serialize(&self) -> String {
        let mut s = format!("install_salt={}\n", to_hex(&self.install_salt));
        if let Some(v) = &self.verifier {
            s += &format!("verifier={}\n", to_hex(v));
        }
        if let Some(k) = &self.tunnel_secret {
            s += &format!("tunnel_secret={}\n", to_hex(k));
        }
        s += &format!("port={}\nfps={}\nscale={}\n", self.port, self.fps, self.scale);
        for m in &self.machines {
            let (salt, key) = m.saved_key.map(|(a, b)| (to_hex(&a), to_hex(&b))).unwrap_or_default();
            s += &format!("machine={}\t{}\t{}\t{salt}\t{key}\t{}\n", clean(&m.name), clean(&m.address), clean(&m.mac), clean(&m.remote_id));
        }
        s
    }

    pub fn load() -> Self {
        let path = Self::path();
        let c = Self::parse(&fs::read_to_string(&path).unwrap_or_default());
        if !path.exists() {
            let _ = c.save();
        }
        c
    }

    pub fn save(&self) -> Result<()> {
        let path = Self::path();
        let tmp = path.with_extension("tmp");
        let mut opts = fs::OpenOptions::new();
        opts.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut f = opts.open(&tmp).context("écriture des réglages")?;
        f.write_all(self.serialize().as_bytes())?;
        drop(f);
        fs::rename(&tmp, &path).context("enregistrement des réglages")?;
        Ok(())
    }
}
