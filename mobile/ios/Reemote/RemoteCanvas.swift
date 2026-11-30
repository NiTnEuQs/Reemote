import SwiftUI
import UIKit

/// Modificateurs « collants » de la barre de touches (Ctrl, Alt, Maj).
final class KeyState: ObservableObject {
    @Published var mods: UInt8 = 0
    func toggle(_ m: UInt8) { mods ^= m }
    func consume() -> UInt8 { let m = mods; if m != 0 { mods = 0 }; return m }
}

/// Affiche l'écran distant et le pilote comme un pavé tactile :
/// glisser = pointeur, toucher = clic, deux doigts = clic droit, appui long + glisser = glisser-déposer,
/// glisser à deux doigts = défilement, pincer = zoom (la vue suit le pointeur).
final class RemoteCanvas: UIView, UIKeyInput, UIGestureRecognizerDelegate {
    let session: RemoteSession
    let keys: KeyState
    var onLost: () -> Void = {}

    private let imageLayer = CALayer()
    private let cursorLayer = CAShapeLayer()
    private var link: CADisplayLink?
    private var buffer: UnsafeMutableRawPointer?
    private var rw = 0, rh = 0
    private var cursor = CGPoint.zero
    private var zoom: CGFloat = 1
    private var scrollAcc: CGFloat = 0
    private var lastPan = CGPoint.zero
    private var lastDrag = CGPoint.zero
    private var lost = false

    // Clavier logiciel : pas de correction ni de majuscule automatique.
    var autocorrectionType: UITextAutocorrectionType = .no
    var autocapitalizationType: UITextAutocapitalizationType = .none
    var spellCheckingType: UITextSpellCheckingType = .no
    var smartQuotesType: UITextSmartQuotesType = .no
    var smartDashesType: UITextSmartDashesType = .no
    var smartInsertDeleteType: UITextSmartInsertDeleteType = .no
    var keyboardType: UIKeyboardType = .asciiCapable
    var keyboardAppearance: UIKeyboardAppearance = .dark

    init(session: RemoteSession, keys: KeyState) {
        self.session = session
        self.keys = keys
        super.init(frame: .zero)
        backgroundColor = .black
        imageLayer.magnificationFilter = .linear
        imageLayer.minificationFilter = .trilinear
        layer.addSublayer(imageLayer)

        let u: CGFloat = 1.1
        let p = UIBezierPath()
        p.move(to: .zero)
        p.addLine(to: CGPoint(x: 0, y: 17 * u))
        p.addLine(to: CGPoint(x: 4.5 * u, y: 13 * u))
        p.addLine(to: CGPoint(x: 8 * u, y: 20 * u))
        p.addLine(to: CGPoint(x: 10.5 * u, y: 19 * u))
        p.addLine(to: CGPoint(x: 7 * u, y: 12 * u))
        p.addLine(to: CGPoint(x: 12 * u, y: 12 * u))
        p.close()
        cursorLayer.path = p.cgPath
        cursorLayer.fillColor = UIColor.white.cgColor
        cursorLayer.strokeColor = UIColor.black.cgColor
        cursorLayer.lineWidth = 1.5
        layer.addSublayer(cursorLayer)

        let pan = UIPanGestureRecognizer(target: self, action: #selector(onPan(_:)))
        pan.minimumNumberOfTouches = 1
        pan.maximumNumberOfTouches = 1
        let tap = UITapGestureRecognizer(target: self, action: #selector(onTap))
        let tap2 = UITapGestureRecognizer(target: self, action: #selector(onTwoFingerTap))
        tap2.numberOfTouchesRequired = 2
        let scroll = UIPanGestureRecognizer(target: self, action: #selector(onScroll(_:)))
        scroll.minimumNumberOfTouches = 2
        scroll.maximumNumberOfTouches = 2
        let pinch = UIPinchGestureRecognizer(target: self, action: #selector(onPinch(_:)))
        let long = UILongPressGestureRecognizer(target: self, action: #selector(onLongPress(_:)))
        long.minimumPressDuration = 0.4
        for g in [pan, tap, tap2, scroll, pinch, long] as [UIGestureRecognizer] {
            g.delegate = self
            addGestureRecognizer(g)
        }
    }

    required init?(coder: NSCoder) { fatalError("non utilisé") }

    deinit { buffer?.deallocate() }

    override func didMoveToWindow() {
        super.didMoveToWindow()
        if window != nil && link == nil {
            let l = CADisplayLink(target: self, selector: #selector(tick))
            l.preferredFramesPerSecond = 30
            l.add(to: .main, forMode: .common)
            link = l
        } else if window == nil {
            link?.invalidate()
            link = nil
        }
    }

    // MARK: image

    private func lose() {
        guard !lost else { return }
        lost = true
        link?.invalidate()
        link = nil
        onLost()
    }

    @objc private func tick() {
        guard let size = session.frameSize() else { return lose() }
        let (w, h) = size
        guard w > 0, h > 0 else { return }
        if w != rw || h != rh || buffer == nil {
            buffer?.deallocate()
            buffer = UnsafeMutableRawPointer.allocate(byteCount: w * h * 4, alignment: 16)
            rw = w; rh = h
            cursor = CGPoint(x: CGFloat(w) / 2, y: CGFloat(h) / 2)
        }
        guard let buffer else { return }
        let r = session.copyFrame(into: buffer, length: w * h * 4)
        if r == -1 { return lose() }
        guard r == 1 else { return }
        let data = Data(bytes: buffer, count: w * h * 4)
        guard let provider = CGDataProvider(data: data as CFData),
              let img = CGImage(width: w, height: h, bitsPerComponent: 8, bitsPerPixel: 32, bytesPerRow: w * 4,
                                space: CGColorSpaceCreateDeviceRGB(),
                                bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.noneSkipLast.rawValue),
                                provider: provider, decode: nil, shouldInterpolate: true, intent: .defaultIntent)
        else { return }
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        imageLayer.contents = img
        CATransaction.commit()
        relayout()
    }

    private var scale: CGFloat {
        guard rw > 0, rh > 0 else { return 1 }
        return min(bounds.width / CGFloat(rw), bounds.height / CGFloat(rh)) * zoom
    }

    private func relayout() {
        guard rw > 0 else { return }
        let s = scale
        let iw = CGFloat(rw) * s, ih = CGFloat(rh) * s
        let tx = iw <= bounds.width ? (bounds.width - iw) / 2 : min(0, max(bounds.width - iw, bounds.width / 2 - cursor.x * s))
        let ty = ih <= bounds.height ? (bounds.height - ih) / 2 : min(0, max(bounds.height - ih, bounds.height / 2 - cursor.y * s))
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        imageLayer.frame = CGRect(x: tx, y: ty, width: iw, height: ih)
        cursorLayer.position = CGPoint(x: tx + cursor.x * s, y: ty + cursor.y * s)
        CATransaction.commit()
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        relayout()
    }

    // MARK: gestes

    func gestureRecognizer(_ g: UIGestureRecognizer, shouldRecognizeSimultaneouslyWith other: UIGestureRecognizer) -> Bool {
        // Défilement et zoom à deux doigts peuvent cohabiter.
        (g is UIPinchGestureRecognizer && other is UIPanGestureRecognizer) ||
            (g is UIPanGestureRecognizer && other is UIPinchGestureRecognizer)
    }

    private func moveCursor(by d: CGPoint) {
        guard rw > 0 else { return }
        let k = 1.6 / scale
        cursor.x = min(CGFloat(rw - 1), max(0, cursor.x + d.x * k))
        cursor.y = min(CGFloat(rh - 1), max(0, cursor.y + d.y * k))
        session.move(Int(cursor.x), Int(cursor.y))
        relayout()
    }

    @objc private func onPan(_ g: UIPanGestureRecognizer) {
        let t = g.translation(in: self)
        if g.state == .began { lastPan = .zero }
        moveCursor(by: CGPoint(x: t.x - lastPan.x, y: t.y - lastPan.y))
        lastPan = t
    }

    @objc private func onTap() {
        session.move(Int(cursor.x), Int(cursor.y))
        session.click(0)
    }

    @objc private func onTwoFingerTap() { session.click(1) }

    private var pinching = false

    @objc private func onScroll(_ g: UIPanGestureRecognizer) {
        if g.state == .began { scrollAcc = 0; lastPan = .zero }
        let t = g.translation(in: self)
        defer { lastPan = t }
        if pinching { return }
        // Doigts vers le haut = contenu vers le bas (comme sur iPhone).
        scrollAcc += lastPan.y - t.y
        let step: CGFloat = 28
        while abs(scrollAcc) >= step {
            let dir: Int32 = scrollAcc > 0 ? 1 : -1
            session.scroll(dir)
            scrollAcc -= CGFloat(dir) * step
        }
    }

    @objc private func onPinch(_ g: UIPinchGestureRecognizer) {
        switch g.state {
        case .changed:
            if abs(g.scale - 1) > 0.04 { pinching = true }
            if pinching {
                zoom = min(5, max(1, zoom * g.scale))
                g.scale = 1
                relayout()
            }
        case .ended, .cancelled, .failed:
            pinching = false
        default: break
        }
    }

    @objc private func onLongPress(_ g: UILongPressGestureRecognizer) {
        let p = g.location(in: self)
        switch g.state {
        case .began:
            lastDrag = p
            UIImpactFeedbackGenerator(style: .medium).impactOccurred()
            session.button(0, down: true)
        case .changed:
            moveCursor(by: CGPoint(x: p.x - lastDrag.x, y: p.y - lastDrag.y))
            lastDrag = p
        default:
            session.button(0, down: false)
        }
    }

    // MARK: clavier

    override var canBecomeFirstResponder: Bool { true }
    var hasText: Bool { true }

    func setKeyboard(_ visible: Bool) {
        if visible { becomeFirstResponder() } else { resignFirstResponder() }
    }

    func special(_ code: UInt32) {
        session.key(mods: keys.consume(), special: code)
    }

    func insertText(_ text: String) {
        var pending = ""
        func flush() { if !pending.isEmpty { session.text(pending); pending = "" } }
        for c in text {
            if c == "\n" {
                flush(); special(Core.enter)
            } else if keys.mods != 0, let u = c.unicodeScalars.first?.value {
                flush(); session.key(mods: keys.consume(), special: 0, char: u)
            } else {
                pending.append(c)
            }
        }
        flush()
    }

    func deleteBackward() { special(Core.backspace) }
}

/// Intègre le canevas UIKit dans SwiftUI.
struct RemoteCanvasView: UIViewRepresentable {
    let session: RemoteSession
    let keys: KeyState
    let controller: CanvasController
    let onLost: () -> Void

    func makeUIView(context: Context) -> RemoteCanvas {
        let v = RemoteCanvas(session: session, keys: keys)
        v.onLost = onLost
        controller.canvas = v
        return v
    }

    func updateUIView(_ uiView: RemoteCanvas, context: Context) {}
}

/// Permet aux boutons SwiftUI d'agir sur le canevas (clavier, touches spéciales).
final class CanvasController: ObservableObject {
    weak var canvas: RemoteCanvas?
}
