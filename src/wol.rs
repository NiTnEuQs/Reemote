//! Wake-on-LAN : envoi du « paquet magique » qui allume un ordinateur éteint.

use std::net::{Ipv4Addr, SocketAddrV4, UdpSocket};

/// Accepte `AA:BB:CC:DD:EE:FF`, `AA-BB-CC-DD-EE-FF` ou `AABBCCDDEEFF`.
pub fn parse_mac(s: &str) -> Result<[u8; 6], String> {
    let hex: String = s.chars().filter(|c| !matches!(c, ':' | '-' | '.')).collect();
    if hex.len() != 12 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(format!("adresse MAC invalide : {s}"));
    }
    let mut mac = [0u8; 6];
    for (i, b) in mac.iter_mut().enumerate() {
        *b = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).map_err(|e| e.to_string())?;
    }
    Ok(mac)
}

/// 6 octets 0xFF suivis de 16 répétitions de l'adresse MAC.
pub fn magic_packet(mac: &[u8; 6]) -> [u8; 102] {
    let mut p = [0xFFu8; 102];
    for i in 0..16 {
        p[6 + i * 6..12 + i * 6].copy_from_slice(mac);
    }
    p
}

pub fn send_magic(mac: &[u8; 6], broadcast: Ipv4Addr, port: u16) -> std::io::Result<()> {
    let sock = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
    sock.set_broadcast(true)?;
    let packet = magic_packet(mac);
    // Envoyé plusieurs fois (UDP ne garantit pas la livraison), sur les ports 9 et 7.
    for _ in 0..3 {
        sock.send_to(&packet, SocketAddrV4::new(broadcast, port))?;
        if port != 7 {
            let _ = sock.send_to(&packet, SocketAddrV4::new(broadcast, 7));
        }
    }
    Ok(())
}
