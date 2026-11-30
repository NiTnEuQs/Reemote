package fr.reemote.mobile

import java.nio.ByteBuffer

/** Pont vers le cœur Rust (libreemote_core.so). Voir mobile/core/src/android.rs. */
object Core {
    init {
        System.loadLibrary("reemote_core")
    }

    /** Bloquant. Renvoie un pointeur de session, ou 0 (voir [lastErrorKind] : 1 = mot de passe refusé). */
    @JvmStatic external fun connect(address: String, password: String?, saved: ByteArray?, wakeMac: String?): Long
    @JvmStatic external fun lastErrorKind(): Int
    @JvmStatic external fun lastError(): String
    @JvmStatic external fun status(): String
    @JvmStatic external fun cancelConnect()
    @JvmStatic external fun credential(h: Long): ByteArray?

    /** (largeur shl 32) or hauteur ; 0 = pas encore d'image ; -1 = déconnecté. */
    @JvmStatic external fun frameSize(h: Long): Long
    /** 1 = copiée, 0 = inchangée, -2 = mauvaise taille, -1 = déconnecté. */
    @JvmStatic external fun copyFrame(h: Long, buffer: ByteBuffer): Int

    /** "version\nactif\nnom1\nnom2…" ; version 0 = liste pas encore reçue ; null = déconnecté. */
    @JvmStatic external fun monitors(h: Long): String?
    @JvmStatic external fun selectMonitor(h: Long, index: Int): Int

    @JvmStatic external fun mouseMove(h: Long, x: Int, y: Int): Int
    @JvmStatic external fun mouseButton(h: Long, button: Int, down: Boolean): Int
    @JvmStatic external fun click(h: Long, button: Int): Int
    @JvmStatic external fun scroll(h: Long, dy: Int): Int
    @JvmStatic external fun text(h: Long, text: String): Int
    @JvmStatic external fun key(h: Long, mods: Int, special: Int, ch: Int): Int
    @JvmStatic external fun close(h: Long)

    /** 0 = éteint ou injoignable, 1 = allumé, 2 = déjà contrôlé. Bloquant (≈ 2 s). */
    @JvmStatic external fun probe(address: String): Int

    /** null = signal envoyé, sinon message d'erreur. */
    @JvmStatic external fun wake(mac: String, address: String): String?

    // Modificateurs et touches spéciales : mêmes codes que src/proto.rs.
    const val MOD_SHIFT = 1
    const val MOD_CTRL = 2
    const val MOD_ALT = 4
    const val MOD_META = 8

    const val ENTER = 1
    const val BACKSPACE = 2
    const val TAB = 3
    const val ESCAPE = 4
    const val DELETE = 5
    const val HOME = 6
    const val END = 7
    const val PAGE_UP = 8
    const val PAGE_DOWN = 9
    const val LEFT = 10
    const val RIGHT = 11
    const val UP = 12
    const val DOWN = 13
    const val SPACE = 14
    fun f(n: Int) = 100 + n
}
