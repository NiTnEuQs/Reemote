use crate::config::{Config, Machine};
use crate::proto::*;
use crate::{frame, wol};

#[test]
fn proto_roundtrip() {
    let msgs = vec![
        ClientMsg::MouseMove { x: 1920, y: 7 },
        ClientMsg::MouseButton { button: 1, down: true },
        ClientMsg::Scroll { dy: -3 },
        ClientMsg::Text("éà@€ ok".into()),
        ClientMsg::Combo { mods: MOD_CTRL | MOD_SHIFT, key: KeyRef::Char('t') },
        ClientMsg::Combo { mods: 0, key: KeyRef::Special(Special::F(12)) },
        ClientMsg::Combo { mods: MOD_SHIFT, key: KeyRef::Special(Special::Left) },
        ClientMsg::SelectMonitor(2),
    ];
    for m in msgs {
        assert_eq!(ClientMsg::decode(&m.encode()).unwrap(), m);
    }
    assert!(ClientMsg::decode(&[10, 1]).is_err());
    assert!(ClientMsg::decode(&[]).is_err());
}

#[test]
fn frame_diff_and_dirty_rect() {
    let (w, h) = (150, 70);
    let mut rgba = vec![0u8; w * h * 4];
    for (i, b) in rgba.iter_mut().enumerate() {
        *b = (i * 7 % 251) as u8;
    }
    let mut a = Vec::new();
    assert_eq!(frame::rgba_to_px(&rgba, w, h, 1, &mut a), (w, h));
    // Les octets d'un pixel sont R, G, B, 255.
    assert_eq!(a[0].to_le_bytes(), [rgba[0], rgba[1], rgba[2], 255]);

    let mut out = Vec::new();
    assert_eq!(frame::encode_tiles(None, &a, w, h, &mut out), 6);
    let mut fb = vec![0u32; w * h];
    assert_eq!(frame::apply_tiles(&mut fb, w, h, &out).unwrap(), Some((0, 0, w, h)));
    assert_eq!(fb, a);

    let mut b = a.clone();
    b[69 * w + 149] = 0x123456;
    assert_eq!(frame::encode_tiles(Some(&a), &b, w, h, &mut out), 1);
    assert_eq!(frame::apply_tiles(&mut fb, w, h, &out).unwrap(), Some((128, 64, 150, 70)));
    assert_eq!(fb, b);
    let rect = frame::extract_rgba(&fb, w, (128, 64, 150, 70));
    assert_eq!(rect.len(), 22 * 6 * 4);
    assert_eq!(&rect[rect.len() - 4..], &0x123456u32.to_le_bytes());

    assert_eq!(frame::encode_tiles(Some(&b), &b, w, h, &mut out), 0);
    let mut s = Vec::new();
    assert_eq!(frame::rgba_to_px(&rgba, w, h, 2, &mut s), (75, 35));
    assert!(frame::apply_tiles(&mut fb, w, h, &[1, 0, 0, 0]).is_err());
}

#[test]
fn wol_packet() {
    let m = wol::parse_mac("aa:BB-cc:dd:ee:01").unwrap();
    assert_eq!(m, [0xaa, 0xbb, 0xcc, 0xdd, 0xee, 1]);
    assert!(wol::parse_mac("zz:00:00:00:00:00").is_err());
    let p = wol::magic_packet(&m);
    assert_eq!(&p[..6], &[0xff; 6]);
    assert_eq!(&p[96..], &m);
}

#[test]
fn config_roundtrip() {
    let mut c = Config::parse("");
    c.verifier = Some([7; 32]);
    c.fps = 20;
    c.machines.push(Machine { name: "PC\tdu bureau".into(), address: "192.168.1.42".into(), mac: "AA:BB:CC:DD:EE:FF".into(), remote_id: "abc123".into(), saved_key: Some(([1; 16], [2; 32])) });
    c.machines.push(Machine { name: "Mac".into(), address: "mac.local".into(), mac: String::new(), remote_id: String::new(), saved_key: None });
    let back = Config::parse(&c.serialize());
    assert_eq!(back.install_salt, c.install_salt);
    assert_eq!(back.verifier, c.verifier);
    assert_eq!(back.fps, 20);
    assert_eq!(back.machines[0].name, "PC du bureau");
    assert_eq!(back.machines[0].saved_key, Some(([1; 16], [2; 32])));
    assert_eq!(back.machines[1], c.machines[1]);
}

#[test]
fn monitors_roundtrip() {
    let names = vec!["Écran 1 (principal) · 1920×1080".to_string(), "Écran 2".to_string()];
    let m = encode_monitors(&names, 1);
    assert_eq!(decode_monitors(&m), Some((names, 1)));
    assert!(decode_monitors(&[MSG_MONITORS, 3, 0, 5]).is_none());
}

#[test]
fn tunnel_relaie_octets_en_boucle() {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::time::Duration;

    // Petit serveur d'écho local, derrière le tunnel de l'hôte.
    let echo = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = echo.local_addr().unwrap().port();
    std::thread::spawn(move || {
        if let Ok((mut s, _)) = echo.accept() {
            let mut buf = [0u8; 5];
            if s.read_exact(&mut buf).is_ok() {
                let _ = s.write_all(&buf);
            }
        }
    });

    let host = crate::tunnel::start_host_tunnel(crate::tunnel::new_secret(), port).unwrap();
    let local = crate::tunnel::open_client_tunnel_addr(host.addr()).unwrap();

    let mut c = std::net::TcpStream::connect_timeout(&local, Duration::from_secs(5)).unwrap();
    c.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
    c.write_all(b"salut").unwrap();
    let mut got = [0u8; 5];
    c.read_exact(&mut got).unwrap();
    assert_eq!(&got, b"salut");
}

#[test]
fn identifiant_invalide_renvoie_erreur() {
    assert!(crate::tunnel::open_client_tunnel("pas-un-id").is_err());
    assert!(crate::tunnel::open_client_tunnel("").is_err());
}

#[test]
fn identifiant_hote_stable_pour_une_cle() {
    let s = crate::tunnel::new_secret();
    assert_eq!(crate::tunnel::id_from_secret(s), crate::tunnel::id_from_secret(s));
    assert_ne!(crate::tunnel::id_from_secret(s), crate::tunnel::id_from_secret(crate::tunnel::new_secret()));
}

#[test]
fn reglages_conservent_la_cle_du_tunnel() {
    let mut c = Config::parse("");
    assert_eq!(c.tunnel_secret, None);
    c.tunnel_secret = Some([7u8; 32]);
    assert_eq!(Config::parse(&c.serialize()).tunnel_secret, Some([7u8; 32]));
}

#[test]
fn echecs_repetes_bloquent_temporairement() {
    use crate::attempts::Limiter;
    use std::time::{Duration, Instant};
    let t0 = Instant::now();
    let mut l = Limiter::default();
    for _ in 0..4 {
        l.fail(t0);
        assert!(l.allow(t0), "pas encore bloqué");
    }
    l.fail(t0); // 5e échec
    assert!(!l.allow(t0 + Duration::from_secs(1)));
    assert!(!l.allow(t0 + Duration::from_secs(59)));
    assert!(l.allow(t0 + Duration::from_secs(61)));
}

#[test]
fn connexion_reussie_remet_le_compteur_a_zero() {
    use crate::attempts::Limiter;
    use std::time::Instant;
    let t0 = Instant::now();
    let mut l = Limiter::default();
    for _ in 0..4 {
        l.fail(t0);
    }
    l.success();
    l.fail(t0);
    assert!(l.allow(t0));
}

#[test]
fn spec_assemble_et_separe_adresse_et_identifiant() {
    use crate::client::{spec, split_spec};
    assert_eq!(spec("192.168.1.42", ""), "192.168.1.42");
    assert_eq!(spec("192.168.1.42", " abc "), "192.168.1.42#abc");
    assert_eq!(spec("", "abc"), "#abc");
    assert_eq!(split_spec("192.168.1.42"), ("192.168.1.42", None));
    assert_eq!(split_spec("192.168.1.42#abc"), ("192.168.1.42", Some("abc")));
    assert_eq!(split_spec("#abc"), ("", Some("abc")));
}

#[test]
fn resolve_prefere_le_local() {
    use std::net::TcpListener;
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let local = l.local_addr().unwrap();
    let r = crate::client::resolve_with(&format!("{local}#abc"), |_| panic!("le tunnel ne doit pas être ouvert"));
    assert_eq!(r.unwrap(), local);
}

#[test]
fn resolve_bascule_sur_distant() {
    // Port local fermé : on libère un port puis on y vise.
    let closed = {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap()
    };
    let tunnel: std::net::SocketAddr = "127.0.0.1:9".parse().unwrap();
    let r = crate::client::resolve_with(&format!("{closed}#abc"), |id| {
        assert_eq!(id, "abc");
        Ok(tunnel)
    });
    assert_eq!(r.unwrap(), tunnel);
    // Sans identifiant, l'adresse locale est renvoyée telle quelle, même injoignable.
    assert_eq!(crate::client::resolve_with(&closed.to_string(), |_| panic!("pas de tunnel")).unwrap(), closed);
    // Identifiant seul : directement le tunnel.
    assert_eq!(crate::client::resolve_with("#abc", |_| Ok(tunnel)).unwrap(), tunnel);
}
