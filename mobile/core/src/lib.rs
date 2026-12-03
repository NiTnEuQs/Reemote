//! Cœur des apps mobiles. Le protocole, le chiffrement et le traitement d'image sont
//! exactement les mêmes fichiers que l'application de bureau (inclus ci-dessous).

#![allow(dead_code)]

#[path = "../../../src/client.rs"]
mod client;
#[path = "../../../src/config.rs"]
mod config;
#[path = "../../../src/crypto.rs"]
mod crypto;
#[path = "../../../src/frame.rs"]
mod frame;
#[path = "../../../src/proto.rs"]
mod proto;
#[path = "../../../src/tunnel.rs"]
mod tunnel;
#[path = "../../../src/wol.rs"]
mod wol;

pub mod session;

#[cfg(test)]
mod tests;

/// Fonctions C pour iOS (voir `include/reemote_core.h`).
pub mod ffi;

/// Fonctions JNI pour Android (classe Kotlin `fr.reemote.mobile.Core`).
#[cfg(target_os = "android")]
mod android;
