import Foundation

/// Pont Swift vers le cœur Rust (mobile/core, en-tête reemote_core.h).
enum Core {
    static let modShift: UInt8 = 1, modCtrl: UInt8 = 2, modAlt: UInt8 = 4, modMeta: UInt8 = 8
    static let enter: UInt32 = 1, backspace: UInt32 = 2, tab: UInt32 = 3, escape: UInt32 = 4, delete: UInt32 = 5
    static let left: UInt32 = 10, right: UInt32 = 11, up: UInt32 = 12, down: UInt32 = 13

    enum ConnectResult {
        case ok(RemoteSession)
        case authFailed
        case failure(String)
    }

    private static func withOptCString<R>(_ s: String?, _ body: (UnsafePointer<CChar>?) -> R) -> R {
        guard let s, !s.isEmpty else { return body(nil) }
        return s.withCString { body($0) }
    }

    /// Bloquant : à appeler hors du fil principal.
    static func connect(address: String, password: String?, saved: Data?, wakeMac: String?) -> ConnectResult {
        var kind: Int32 = 0
        var err = [CChar](repeating: 0, count: 512)
        let savedBytes = (saved?.count == 48) ? [UInt8](saved!) : nil
        let ptr: OpaquePointer? = withOptCString(address) { a in
            withOptCString(password) { p in
                withOptCString(wakeMac) { w in
                    if let sb = savedBytes {
                        return sb.withUnsafeBufferPointer { b in
                            tc_connect(a, p, b.baseAddress, b.baseAddress! + 16, w, &kind, &err, 512)
                        }
                    }
                    return tc_connect(a, p, nil, nil, w, &kind, &err, 512)
                }
            }
        }
        if let ptr { return .ok(RemoteSession(ptr)) }
        if kind == 1 { return .authFailed }
        return .failure(String(cString: err))
    }

    static func cancelConnect() { tc_cancel_connect() }

    static func status() -> String {
        var buf = [CChar](repeating: 0, count: 256)
        tc_status(&buf, 256)
        return String(cString: buf)
    }

    enum Presence { case offline, available, busy }

    /// Bloquant (≈ 2 s) : à appeler hors du fil principal.
    static func probe(_ address: String) -> Presence {
        switch address.withCString({ tc_probe($0) }) {
        case 1: return .available
        case 2: return .busy
        default: return .offline
        }
    }

    /// nil = signal envoyé, sinon message d'erreur.
    static func wake(mac: String, address: String) -> String? {
        var err = [CChar](repeating: 0, count: 256)
        let r = mac.withCString { m in address.withCString { a in tc_wake(m, a, &err, 256) } }
        return r == 0 ? nil : String(cString: err)
    }
}

/// Session ouverte avec un ordinateur. Fermée automatiquement à la libération.
final class RemoteSession {
    let ptr: OpaquePointer
    init(_ ptr: OpaquePointer) { self.ptr = ptr }
    deinit { tc_close(ptr) }

    var credential: Data {
        var out = [UInt8](repeating: 0, count: 48)
        tc_credential(ptr, &out)
        return Data(out)
    }

    /// nil = déconnecté ; (0, 0) = pas encore d'image.
    func frameSize() -> (Int, Int)? {
        var w: Int32 = 0, h: Int32 = 0
        let r = tc_frame_size(ptr, &w, &h)
        if r < 0 { return nil }
        return (Int(w), Int(h))
    }

    /// 1 = copiée, 0 = inchangée, -2 = mauvaise taille, -1 = déconnecté.
    func copyFrame(into buf: UnsafeMutableRawPointer, length: Int) -> Int32 {
        tc_copy_frame(ptr, buf.assumingMemoryBound(to: UInt8.self), length)
    }

    /// Écrans de l'hôte et écran actif ; `version` vaut 0 tant que la liste n'est pas arrivée.
    func monitors() -> (version: Int, active: Int, names: [String]) {
        var buf = [CChar](repeating: 0, count: 4096)
        guard tc_monitors(ptr, &buf, 4096) == 0 else { return (0, 0, []) }
        let parts = String(cString: buf).components(separatedBy: "\n")
        guard parts.count >= 2 else { return (0, 0, []) }
        return (Int(parts[0]) ?? 0, Int(parts[1]) ?? 0, Array(parts.dropFirst(2)))
    }

    func selectMonitor(_ i: Int) { _ = tc_select_monitor(ptr, UInt8(clamping: max(0, i))) }

    func move(_ x: Int, _ y: Int) { _ = tc_mouse_move(ptr, UInt32(max(0, x)), UInt32(max(0, y))) }
    func button(_ b: UInt8, down: Bool) { _ = tc_mouse_button(ptr, b, down) }
    func click(_ b: UInt8) { _ = tc_click(ptr, b) }
    func scroll(_ dy: Int32) { _ = tc_scroll(ptr, dy) }
    func text(_ s: String) { _ = s.withCString { tc_text(ptr, $0) } }
    func key(mods: UInt8, special: UInt32, char: UInt32 = 0) { _ = tc_key(ptr, mods, special, char) }
}
