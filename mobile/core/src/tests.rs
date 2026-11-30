//! Tests de bout en bout du cœur : un faux hôte local et le vrai client.
#![allow(clippy::all)]
use crate::{client, crypto, frame, proto, session};
use std::net::TcpListener;
use std::io::Write;
use std::sync::{Arc, atomic::{AtomicBool, Ordering}};
use std::thread;

/// Reproduit la boucle de l'hôte (src/host.rs) sans capture d'écran.
fn host_occupe(pw: &str) -> String {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap().to_string();
    let salt = [3u8; 16];
    let v = crypto::verifier(pw, &salt).unwrap();
    let busy = Arc::new(AtomicBool::new(false));
    thread::spawn(move || for s in l.incoming() {
        let s = s.unwrap(); let busy = busy.clone();
        thread::spawn(move || match crypto::read_hello(&s) {
            Ok(crypto::Hello::Ping) => { let _ = (&s).write_all(&[b'P',b'O',b'N',b'G', busy.load(Ordering::SeqCst) as u8]); }
            Ok(crypto::Hello::Connect(cn)) => {
                if busy.swap(true, Ordering::SeqCst) { let _ = (&s).write_all(&crypto::BUSY); return; }
                if let Ok((mut tx, mut rx, _)) = crypto::accept_hello(s, cn, &salt, &v) {
                    let mut t = vec![]; frame::encode_tiles(None, &[1u32; 4], 2, 2, &mut t);
                    let mut m = vec![proto::MSG_FRAME]; m.extend(2u32.to_le_bytes()); m.extend(2u32.to_le_bytes());
                    m.extend(lz4_flex::compress_prepend_size(&t)); tx.send(&m).unwrap();
                    while rx.recv().is_ok() {}
                }
                busy.store(false, Ordering::SeqCst);
            }
            Err(_) => {}
        });
    });
    addr
}

#[test]
fn presence_et_occupe() {
    let addr = host_occupe("motdepasse1");
    assert_eq!(client::probe(&addr), client::Presence::Available);
    let s = session::connect(&addr, Some("motdepasse1"), None, None).ok().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(100));
    assert_eq!(client::probe(&addr), client::Presence::Busy, "sonde pendant une session");
    match session::connect(&addr, Some("motdepasse1"), None, None) {
        Err(session::ConnectError::Other(m)) => assert!(m.contains("déjà contrôlé"), "{m}"),
        _ => panic!("une 2e session devait être refusée"),
    }
    let saved = (s.install_salt, s.key);
    drop(s);
    std::thread::sleep(std::time::Duration::from_millis(200));
    assert_eq!(client::probe(&addr), client::Presence::Available);
    assert!(session::connect(&addr, None, Some(saved), None).is_ok(), "clé mémorisée");
    // Rien n'écoute : éteint
    assert_eq!(client::probe("127.0.0.1:1"), client::Presence::Offline);
}

#[test]
fn versions() {
    let j = r#"{"url":"x","html_url":"https://github.com/NiTnEuQs/Reemote/releases/tag/0.3.0","tag_name":"0.3.0"}"#;
    assert_eq!(client::newer_release(j, "0.2.0").map(|v| v.0), Some("0.3.0".into()));
    assert_eq!(client::newer_release(j, "0.3.0"), None);
    assert_eq!(client::newer_release(&j.replace("0.3.0", "v0.10.1"), "0.9.9").map(|v| v.0), Some("0.10.1".into()));
    assert_eq!(client::newer_release(j, "1.0.0"), None);
    let k = j.replace("0.3.0", "2026.11.30.1");
    assert_eq!(client::newer_release(&k, "2026.11.30+0").map(|v| v.0), Some("2026.11.30.1".into()));
    assert_eq!(client::newer_release(&k, "2026.11.30+1"), None);
}

/// Hôte de test : accepte N connexions, envoie une image, puis lit jusqu'à la déconnexion.
fn fake_host(n: usize, pw: &str) -> (String, thread::JoinHandle<Vec<bool>>) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap().to_string();
    let salt = [7u8; 16];
    let v = crypto::verifier(pw, &salt).unwrap();
    let h = thread::spawn(move || {
        let mut ok = vec![];
        for _ in 0..n {
            let (s, _) = l.accept().unwrap();
            match crypto::accept(s, &salt, &v) {
                Ok((mut tx, mut rx, _)) => {
                    ok.push(true);
                    let mut tiles = vec![];
                    frame::encode_tiles(None, &[0xff0000ffu32; 4], 2, 2, &mut tiles);
                    let mut m = vec![proto::MSG_FRAME];
                    m.extend(2u32.to_le_bytes()); m.extend(2u32.to_le_bytes());
                    m.extend(lz4_flex::compress_prepend_size(&tiles));
                    tx.send(&m).unwrap();
                    while rx.recv().is_ok() {}
                }
                Err(_) => ok.push(false),
            }
        }
        ok
    });
    (addr, h)
}

#[test]
fn se_souvenir_du_mot_de_passe() {
    let (addr, host) = fake_host(3, "motdepasse1");
    // 1) mot de passe → succès, on récupère la clé à mémoriser
    let s = session::connect(&addr, Some("motdepasse1"), None, None).ok().expect("connexion avec mot de passe");
    let saved = (s.install_salt, s.key);
    drop(s);
    // 2) reconnexion avec la clé mémorisée seulement
    let s2 = session::connect(&addr, None, Some(saved), None);
    assert!(s2.is_ok(), "la clé mémorisée devrait suffire");
    drop(s2);
    // 3) mauvais mot de passe → refus
    assert!(matches!(session::connect(&addr, Some("mauvais"), None, None), Err(session::ConnectError::Auth)));
    assert_eq!(host.join().unwrap(), vec![true, true, false]);
}
