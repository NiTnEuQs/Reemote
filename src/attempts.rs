//! Limite d'essais de mot de passe de l'hôte : 5 échecs d'affilée bloquent les connexions 60 s.
//! La limite est globale (et non par adresse) : via le tunnel, tous les clients arrivent de 127.0.0.1.

use std::time::{Duration, Instant};

const MAX_FAILS: u32 = 5;
const BLOCK: Duration = Duration::from_secs(60);

#[derive(Default)]
pub struct Limiter {
    fails: u32,
    blocked_until: Option<Instant>,
}

impl Limiter {
    /// Une nouvelle tentative est-elle permise à cet instant ?
    pub fn allow(&self, now: Instant) -> bool {
        self.blocked_until.is_none_or(|t| now >= t)
    }

    pub fn fail(&mut self, now: Instant) {
        self.fails += 1;
        if self.fails >= MAX_FAILS {
            self.blocked_until = Some(now + BLOCK);
            self.fails = 0;
        }
    }

    pub fn success(&mut self) {
        self.fails = 0;
        self.blocked_until = None;
    }
}
