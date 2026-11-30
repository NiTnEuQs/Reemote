//! Fonctions JNI de la classe Kotlin `fr.reemote.mobile.Core`.
//! Une session est passée à Kotlin sous forme de pointeur (Long).

use std::sync::Mutex;

use jni::objects::{JByteArray, JByteBuffer, JClass, JString};
use jni::sys::{jboolean, jbyteArray, jint, jlong, jstring, JNI_TRUE};
use jni::JNIEnv;

use crate::session::{self, ConnectError, CopyResult, Session};

static LAST_ERROR: Mutex<(i32, String)> = Mutex::new((0, String::new()));

fn set_error(kind: i32, msg: String) {
    if let Ok(mut e) = LAST_ERROR.lock() {
        *e = (kind, msg);
    }
}

fn opt_string(env: &mut JNIEnv, s: &JString) -> Option<String> {
    if s.is_null() {
        return None;
    }
    env.get_string(s).ok().map(String::from)
}

fn opt_bytes(env: &mut JNIEnv, a: &JByteArray) -> Option<Vec<u8>> {
    if a.is_null() {
        return None;
    }
    env.convert_byte_array(a).ok()
}

fn sess<'a>(h: jlong) -> Option<&'a Session> {
    // SAFETY : `h` vient de `connect` et n'est utilisé qu'avant `close`.
    unsafe { (h as *const Session).as_ref() }
}

fn ok(b: bool) -> jint {
    if b {
        0
    } else {
        -1
    }
}

/// Renvoie un pointeur de session, ou 0 en cas d'échec (voir lastErrorKind / lastError).
#[no_mangle]
pub extern "system" fn Java_fr_reemote_mobile_Core_connect<'l>(
    mut env: JNIEnv<'l>,
    _c: JClass<'l>,
    address: JString<'l>,
    password: JString<'l>,
    saved: JByteArray<'l>,
    wake_mac: JString<'l>,
) -> jlong {
    set_error(0, String::new());
    let Some(address) = opt_string(&mut env, &address) else {
        set_error(2, "adresse manquante".into());
        return 0;
    };
    let password = opt_string(&mut env, &password);
    let wake = opt_string(&mut env, &wake_mac);
    let stored = opt_bytes(&mut env, &saved).filter(|b| b.len() == 48).map(|b| {
        let mut s = [0u8; 16];
        let mut k = [0u8; 32];
        s.copy_from_slice(&b[..16]);
        k.copy_from_slice(&b[16..]);
        (s, k)
    });
    match session::connect(&address, password.as_deref(), stored, wake.as_deref()) {
        Ok(s) => Box::into_raw(Box::new(s)) as jlong,
        Err(ConnectError::Auth) => {
            set_error(1, "mot de passe incorrect".into());
            0
        }
        Err(ConnectError::Other(m)) => {
            set_error(2, m);
            0
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_fr_reemote_mobile_Core_lastErrorKind<'l>(_env: JNIEnv<'l>, _c: JClass<'l>) -> jint {
    LAST_ERROR.lock().map(|e| e.0).unwrap_or(2)
}

#[no_mangle]
pub extern "system" fn Java_fr_reemote_mobile_Core_lastError<'l>(env: JNIEnv<'l>, _c: JClass<'l>) -> jstring {
    let msg = LAST_ERROR.lock().map(|e| e.1.clone()).unwrap_or_default();
    env.new_string(msg).map(|s| s.into_raw()).unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "system" fn Java_fr_reemote_mobile_Core_status<'l>(env: JNIEnv<'l>, _c: JClass<'l>) -> jstring {
    env.new_string(session::status()).map(|s| s.into_raw()).unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "system" fn Java_fr_reemote_mobile_Core_cancelConnect<'l>(_env: JNIEnv<'l>, _c: JClass<'l>) {
    session::cancel_connect();
}

/// Sel (16 o) + clé (32 o) à mémoriser.
#[no_mangle]
pub extern "system" fn Java_fr_reemote_mobile_Core_credential<'l>(env: JNIEnv<'l>, _c: JClass<'l>, h: jlong) -> jbyteArray {
    let Some(s) = sess(h) else { return std::ptr::null_mut() };
    let mut out = Vec::with_capacity(48);
    out.extend_from_slice(&s.install_salt);
    out.extend_from_slice(&s.key);
    env.byte_array_from_slice(&out).map(|a| a.into_raw()).unwrap_or(std::ptr::null_mut())
}

/// (largeur << 32) | hauteur ; 0 si pas encore d'image ; -1 si déconnecté.
#[no_mangle]
pub extern "system" fn Java_fr_reemote_mobile_Core_frameSize<'l>(_env: JNIEnv<'l>, _c: JClass<'l>, h: jlong) -> jlong {
    let Some(s) = sess(h) else { return -1 };
    if !s.alive() {
        return -1;
    }
    let (w, hh) = s.size();
    ((w as i64) << 32) | hh as i64
}

/// 1 = copiée, 0 = inchangée, -2 = mauvaise taille, -1 = déconnecté.
/// `buffer` doit être un ByteBuffer direct de largeur × hauteur × 4 octets.
#[no_mangle]
pub extern "system" fn Java_fr_reemote_mobile_Core_copyFrame<'l>(
    env: JNIEnv<'l>,
    _c: JClass<'l>,
    h: jlong,
    buffer: JByteBuffer<'l>,
) -> jint {
    let Some(s) = sess(h) else { return -1 };
    let (Ok(ptr), Ok(len)) = (env.get_direct_buffer_address(&buffer), env.get_direct_buffer_capacity(&buffer)) else {
        return -2;
    };
    // SAFETY : tampon direct alloué par Kotlin, de capacité `len`.
    let out = unsafe { std::slice::from_raw_parts_mut(ptr, len) };
    match s.copy_frame(out) {
        CopyResult::Copied => 1,
        CopyResult::Unchanged => 0,
        CopyResult::WrongSize => -2,
        CopyResult::Disconnected => -1,
    }
}

/// "version\nactif\nnom1\nnom2…" ; null si déconnecté.
#[no_mangle]
pub extern "system" fn Java_fr_reemote_mobile_Core_monitors<'l>(env: JNIEnv<'l>, _c: JClass<'l>, h: jlong) -> jstring {
    let Some(s) = sess(h) else { return std::ptr::null_mut() };
    let (version, active, names) = s.monitors();
    let mut out = format!("{version}\n{active}");
    for n in names {
        out.push('\n');
        out.push_str(&n.replace('\n', " "));
    }
    env.new_string(out).map(|s| s.into_raw()).unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "system" fn Java_fr_reemote_mobile_Core_selectMonitor<'l>(_e: JNIEnv<'l>, _c: JClass<'l>, h: jlong, i: jint) -> jint {
    sess(h).map_or(-1, |s| ok(s.select_monitor(i.clamp(0, 255) as u8)))
}

#[no_mangle]
pub extern "system" fn Java_fr_reemote_mobile_Core_mouseMove<'l>(_e: JNIEnv<'l>, _c: JClass<'l>, h: jlong, x: jint, y: jint) -> jint {
    sess(h).map_or(-1, |s| ok(s.mouse_move(x.max(0) as u32, y.max(0) as u32)))
}

#[no_mangle]
pub extern "system" fn Java_fr_reemote_mobile_Core_mouseButton<'l>(
    _e: JNIEnv<'l>,
    _c: JClass<'l>,
    h: jlong,
    button: jint,
    down: jboolean,
) -> jint {
    sess(h).map_or(-1, |s| ok(s.mouse_button(button as u8, down == JNI_TRUE)))
}

#[no_mangle]
pub extern "system" fn Java_fr_reemote_mobile_Core_click<'l>(_e: JNIEnv<'l>, _c: JClass<'l>, h: jlong, button: jint) -> jint {
    sess(h).map_or(-1, |s| ok(s.click(button as u8)))
}

#[no_mangle]
pub extern "system" fn Java_fr_reemote_mobile_Core_scroll<'l>(_e: JNIEnv<'l>, _c: JClass<'l>, h: jlong, dy: jint) -> jint {
    sess(h).map_or(-1, |s| ok(s.scroll(dy)))
}

#[no_mangle]
pub extern "system" fn Java_fr_reemote_mobile_Core_text<'l>(mut env: JNIEnv<'l>, _c: JClass<'l>, h: jlong, text: JString<'l>) -> jint {
    let t = opt_string(&mut env, &text).unwrap_or_default();
    sess(h).map_or(-1, |s| ok(s.text(&t)))
}

#[no_mangle]
pub extern "system" fn Java_fr_reemote_mobile_Core_key<'l>(
    _e: JNIEnv<'l>,
    _c: JClass<'l>,
    h: jlong,
    mods: jint,
    special: jint,
    ch: jint,
) -> jint {
    sess(h).map_or(-1, |s| ok(s.key(mods as u8, special as u32, ch as u32)))
}

#[no_mangle]
pub extern "system" fn Java_fr_reemote_mobile_Core_close<'l>(_e: JNIEnv<'l>, _c: JClass<'l>, h: jlong) {
    if h != 0 {
        // SAFETY : pointeur créé par `connect`, libéré une seule fois.
        unsafe { drop(Box::from_raw(h as *mut Session)) };
    }
}

/// null = signal envoyé, sinon message d'erreur.
#[no_mangle]
pub extern "system" fn Java_fr_reemote_mobile_Core_wake<'l>(
    mut env: JNIEnv<'l>,
    _c: JClass<'l>,
    mac: JString<'l>,
    address: JString<'l>,
) -> jstring {
    let mac = opt_string(&mut env, &mac).unwrap_or_default();
    let addr = opt_string(&mut env, &address).unwrap_or_default();
    match session::wake(&mac, &addr) {
        Ok(()) => std::ptr::null_mut(),
        Err(e) => env.new_string(e).map(|s| s.into_raw()).unwrap_or(std::ptr::null_mut()),
    }
}

/// 0 = éteint ou injoignable, 1 = allumé, 2 = allumé mais déjà contrôlé. Bloquant (≈ 2 s max).
#[no_mangle]
pub extern "system" fn Java_fr_reemote_mobile_Core_probe<'l>(mut env: JNIEnv<'l>, _c: JClass<'l>, address: JString<'l>) -> jint {
    opt_string(&mut env, &address).map_or(0, |a| session::probe(&a))
}
