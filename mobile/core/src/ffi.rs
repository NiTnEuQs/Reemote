//! Interface C (utilisée par l'app iOS). Voir `include/reemote_core.h`.
//! Toutes les fonctions sont sans panique côté appelant : erreurs = codes de retour.

use std::ffi::{c_char, CStr};
use std::ptr;

use crate::session::{self, ConnectError, CopyResult, Session};

unsafe fn opt_str(p: *const c_char) -> Option<String> {
    if p.is_null() {
        None
    } else {
        Some(CStr::from_ptr(p).to_string_lossy().into_owned())
    }
}

unsafe fn write_str(s: &str, buf: *mut c_char, len: usize) {
    if buf.is_null() || len == 0 {
        return;
    }
    let bytes = s.as_bytes();
    // Coupe proprement sur une frontière de caractère UTF-8.
    let mut n = bytes.len().min(len - 1);
    while n > 0 && !s.is_char_boundary(n) {
        n -= 1;
    }
    ptr::copy_nonoverlapping(bytes.as_ptr(), buf as *mut u8, n);
    *buf.add(n) = 0;
}

unsafe fn session<'a>(s: *const Session) -> Option<&'a Session> {
    s.as_ref()
}

/// Connexion bloquante. `password` ou (`salt` 16 o + `key` 32 o) ; `wake_mac` facultatif.
/// En cas d'échec renvoie NULL et `*err_kind` = 1 (mot de passe refusé) ou 2 (autre).
#[no_mangle]
pub unsafe extern "C" fn tc_connect(
    address: *const c_char,
    password: *const c_char,
    salt: *const u8,
    key: *const u8,
    wake_mac: *const c_char,
    err_kind: *mut i32,
    err_buf: *mut c_char,
    err_len: usize,
) -> *mut Session {
    let set_err = |kind: i32, msg: &str| {
        if !err_kind.is_null() {
            *err_kind = kind;
        }
        write_str(msg, err_buf, err_len);
    };
    set_err(0, "");
    let Some(address) = opt_str(address) else {
        set_err(2, "adresse manquante");
        return ptr::null_mut();
    };
    let stored = if salt.is_null() || key.is_null() {
        None
    } else {
        let mut s = [0u8; 16];
        let mut k = [0u8; 32];
        ptr::copy_nonoverlapping(salt, s.as_mut_ptr(), 16);
        ptr::copy_nonoverlapping(key, k.as_mut_ptr(), 32);
        Some((s, k))
    };
    let password = opt_str(password);
    let wake = opt_str(wake_mac);
    match session::connect(&address, password.as_deref(), stored, wake.as_deref()) {
        Ok(s) => Box::into_raw(Box::new(s)),
        Err(ConnectError::Auth) => {
            set_err(1, "mot de passe incorrect");
            ptr::null_mut()
        }
        Err(ConnectError::Other(m)) => {
            set_err(2, &m);
            ptr::null_mut()
        }
    }
}

#[no_mangle]
pub extern "C" fn tc_cancel_connect() {
    session::cancel_connect();
}

#[no_mangle]
pub unsafe extern "C" fn tc_status(buf: *mut c_char, len: usize) {
    write_str(&session::status(), buf, len);
}

/// Copie dans `out` (48 o) le sel et la clé à mémoriser pour ne plus redemander le mot de passe.
#[no_mangle]
pub unsafe extern "C" fn tc_credential(s: *const Session, out: *mut u8) {
    if let (Some(s), false) = (session(s), out.is_null()) {
        ptr::copy_nonoverlapping(s.install_salt.as_ptr(), out, 16);
        ptr::copy_nonoverlapping(s.key.as_ptr(), out.add(16), 32);
    }
}

/// 1 si une image est disponible (taille écrite dans w/h), 0 sinon, -1 si déconnecté.
#[no_mangle]
pub unsafe extern "C" fn tc_frame_size(s: *const Session, w: *mut i32, h: *mut i32) -> i32 {
    let Some(s) = session(s) else { return -1 };
    if !s.alive() {
        return -1;
    }
    let (fw, fh) = s.size();
    if !w.is_null() {
        *w = fw as i32;
    }
    if !h.is_null() {
        *h = fh as i32;
    }
    (fw > 0) as i32
}

/// 1 = image copiée, 0 = pas de changement, -2 = mauvaise taille de tampon, -1 = déconnecté.
#[no_mangle]
pub unsafe extern "C" fn tc_copy_frame(s: *const Session, buf: *mut u8, len: usize) -> i32 {
    let Some(s) = session(s) else { return -1 };
    if buf.is_null() {
        return -2;
    }
    match s.copy_frame(std::slice::from_raw_parts_mut(buf, len)) {
        CopyResult::Copied => 1,
        CopyResult::Unchanged => 0,
        CopyResult::WrongSize => -2,
        CopyResult::Disconnected => -1,
    }
}

fn ok(b: bool) -> i32 {
    if b {
        0
    } else {
        -1
    }
}

/// Écrit dans `buf` « version\nactif\nnom1\nnom2… » (voir `Session::monitors`). 0 = ok, -1 = erreur.
#[no_mangle]
pub unsafe extern "C" fn tc_monitors(s: *const Session, buf: *mut c_char, len: usize) -> i32 {
    let Some(s) = session(s) else { return -1 };
    let (version, active, names) = s.monitors();
    let mut out = format!("{version}\n{active}");
    for n in names {
        out.push('\n');
        out.push_str(&n.replace('\n', " "));
    }
    write_str(&out, buf, len);
    0
}

#[no_mangle]
pub unsafe extern "C" fn tc_select_monitor(s: *const Session, index: u8) -> i32 {
    session(s).map_or(-1, |s| ok(s.select_monitor(index)))
}

#[no_mangle]
pub unsafe extern "C" fn tc_mouse_move(s: *const Session, x: u32, y: u32) -> i32 {
    session(s).map_or(-1, |s| ok(s.mouse_move(x, y)))
}

#[no_mangle]
pub unsafe extern "C" fn tc_mouse_button(s: *const Session, button: u8, down: bool) -> i32 {
    session(s).map_or(-1, |s| ok(s.mouse_button(button, down)))
}

#[no_mangle]
pub unsafe extern "C" fn tc_click(s: *const Session, button: u8) -> i32 {
    session(s).map_or(-1, |s| ok(s.click(button)))
}

#[no_mangle]
pub unsafe extern "C" fn tc_scroll(s: *const Session, dy: i32) -> i32 {
    session(s).map_or(-1, |s| ok(s.scroll(dy)))
}

#[no_mangle]
pub unsafe extern "C" fn tc_text(s: *const Session, text: *const c_char) -> i32 {
    match (session(s), opt_str(text)) {
        (Some(s), Some(t)) => ok(s.text(&t)),
        _ => -1,
    }
}

#[no_mangle]
pub unsafe extern "C" fn tc_key(s: *const Session, mods: u8, special: u32, ch: u32) -> i32 {
    session(s).map_or(-1, |s| ok(s.key(mods, special, ch)))
}

/// Ferme la connexion et libère la session.
#[no_mangle]
pub unsafe extern "C" fn tc_close(s: *mut Session) {
    if !s.is_null() {
        drop(Box::from_raw(s));
    }
}

/// Envoie le signal d'allumage. 0 = envoyé, sinon message d'erreur dans `err_buf`.
#[no_mangle]
pub unsafe extern "C" fn tc_wake(mac: *const c_char, address: *const c_char, err_buf: *mut c_char, err_len: usize) -> i32 {
    let (Some(mac), Some(addr)) = (opt_str(mac), opt_str(address)) else { return -1 };
    match session::wake(&mac, &addr) {
        Ok(()) => 0,
        Err(e) => {
            write_str(&e, err_buf, err_len);
            -1
        }
    }
}

/// 0 = éteint ou injoignable, 1 = allumé, 2 = allumé mais déjà contrôlé. Bloquant (≈ 2 s max).
#[no_mangle]
pub unsafe extern "C" fn tc_probe(address: *const c_char) -> i32 {
    opt_str(address).map_or(0, |a| session::probe(&a))
}
