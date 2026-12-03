import SwiftUI

struct LiveSession: Identifiable {
    let id = UUID()
    let session: RemoteSession
    let name: String
}

struct PasswordAsk: Identifiable {
    let id = UUID()
    let machine: Machine
    let wake: Bool
    var error = ""
}

struct ContentView: View {
    @EnvironmentObject var store: Store
    @State private var editing: Machine?
    @State private var deleting: Machine?
    @State private var asking: PasswordAsk?
    @State private var connecting: Machine?
    @State private var connectToken = UUID()
    @State private var status = ""
    @State private var live: LiveSession?
    @State private var toast: String?
    /// Mot de passe déjà tapé, réutilisé tant que l'app est ouverte : la clé ne peut être
    /// mémorisée qu'après une connexion réussie.
    @State private var typed: (id: UUID, password: String, remember: Bool)?
    @State private var failure: (title: String, message: String)?
    /// État des ordinateurs, sondés toutes les 5 secondes.
    @State private var presence: [String: Core.Presence] = [:]
    @State private var update: String?
    @Environment(\.openURL) private var openURL
    private let version = Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String ?? "?"

    private let ticker = Timer.publish(every: 0.3, on: .main, in: .common).autoconnect()

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 14) {
                    header
                    if store.machines.isEmpty { emptyState }
                    ForEach(store.machines) { m in
                        MachineCard(
                            machine: m,
                            presence: presence[m.target],
                            remembered: store.saved(for: m.id) != nil,
                            onConnect: { connectClicked(m, wake: false) },
                            onWakeConnect: { connectClicked(m, wake: true) },
                            onWake: { wake(m) },
                            onEdit: { editing = m },
                            onDelete: { deleting = m }
                        )
                    }
                }
                .padding(20)
                VStack(spacing: 4) {
                    Text("Reemote · version \(version)").font(.caption).foregroundStyle(Theme.muted)
                    if let update {
                        Button {
                            openURL(URL(string: "https://github.com/NiTnEuQs/Reemote/releases/latest")!)
                        } label: {
                            Label("Mettre à jour vers la version \(update)", systemImage: "arrow.down.circle.fill")
                                .font(.footnote.weight(.semibold))
                        }
                    }
                }
                .frame(maxWidth: .infinity)
                .padding(.bottom, 24)
            }
            .background(Theme.bg.ignoresSafeArea())
            .toolbar {
                ToolbarItem(placement: .primaryAction) {
                    Button { editing = Machine() } label: { Label("Ajouter", systemImage: "plus.circle.fill") }
                }
            }
        }
        .sheet(item: $editing) { m in
            EditSheet(machine: m) { saved in
                store.upsert(saved)
                editing = nil
            }
        }
        .sheet(item: $asking) { a in
            PasswordSheet(ask: a) { pw, remember in
                asking = nil
                connect(a.machine, wake: a.wake, password: pw, remember: remember)
            }
            .presentationDetents([.medium])
        }
        .confirmationDialog("Supprimer « \(deleting?.name ?? "") » ?", isPresented: Binding(
            get: { deleting != nil }, set: { if !$0 { deleting = nil } }
        ), titleVisibility: .visible) {
            Button("Supprimer", role: .destructive) {
                if let d = deleting {
                    store.remove(d)
                    if typed?.id == d.id { typed = nil }
                }
                deleting = nil
            }
        }
        .overlay { if let c = connecting { connectingOverlay(c) } }
        .overlay(alignment: .bottom) {
            if let toast {
                Text(toast)
                    .padding(.horizontal, 18).padding(.vertical, 12)
                    .background(Theme.card, in: RoundedRectangle(cornerRadius: 14))
                    .overlay(RoundedRectangle(cornerRadius: 14).stroke(Theme.border))
                    .padding(.bottom, 30)
                    .transition(.move(edge: .bottom).combined(with: .opacity))
            }
        }
        .fullScreenCover(item: $live) { l in
            RemoteScreen(live: l) { lost in
                live = nil
                show(lost ? "La connexion a été perdue." : "Déconnecté.")
            }
        }
        .alert(failure?.title ?? "", isPresented: Binding(
            get: { failure != nil }, set: { if !$0 { failure = nil } }
        )) {
            Button("OK", role: .cancel) { failure = nil }
        } message: {
            Text((failure?.message ?? "") + "\n\nVérifiez que l'accès à distance est activé sur l'ordinateur, que l'iPhone est sur le même réseau Wi-Fi et que Reemote a accès au réseau local (Réglages → Confidentialité → Réseau local).")
        }
        .task(id: store.machines.map(\.target)) {
            let addresses = Array(Set(store.machines.map(\.target)))
            while !Task.isCancelled {
                let results = await withTaskGroup(of: (String, Core.Presence).self) { group in
                    for a in addresses { group.addTask { (a, Core.probe(a)) } }
                    var out: [String: Core.Presence] = [:]
                    for await (a, p) in group { out[a] = p }
                    return out
                }
                presence = results
                try? await Task.sleep(nanoseconds: 5_000_000_000)
            }
        }
        .task { update = await newerRelease(than: version) }
        .onReceive(ticker) { _ in if connecting != nil { status = Core.status() } }
    }

    private var header: some View {
        HStack(spacing: 14) {
            RoundedRectangle(cornerRadius: 14)
                .fill(LinearGradient(colors: [Theme.accent, Theme.violet], startPoint: .topLeading, endPoint: .bottomTrailing))
                .frame(width: 52, height: 52)
                .overlay(Image(systemName: "power").font(.system(size: 24, weight: .bold)).foregroundStyle(.white))
            VStack(alignment: .leading, spacing: 2) {
                Text("Reemote").font(.system(size: 28, weight: .bold))
                Text("Allumez et contrôlez vos ordinateurs").foregroundStyle(Theme.muted)
            }
        }
        .padding(.bottom, 6)
    }

    private var emptyState: some View {
        VStack(spacing: 10) {
            Image(systemName: "desktopcomputer").font(.system(size: 44)).foregroundStyle(Theme.muted)
            Text("Aucun ordinateur pour l'instant").font(.headline)
            Text("Installez Reemote sur votre PC ou Mac, activez « Accès à distance » dans « Cet ordinateur », puis ajoutez-le ici avec son adresse IP.")
                .multilineTextAlignment(.center).foregroundStyle(Theme.muted).font(.subheadline)
            Button("Ajouter un ordinateur") { editing = Machine() }.buttonStyle(.borderedProminent).padding(.top, 6)
        }
        .frame(maxWidth: .infinity).padding(28)
        .background(Theme.card, in: RoundedRectangle(cornerRadius: 18))
    }

    private func connectingOverlay(_ m: Machine) -> some View {
        ZStack {
            Color.black.opacity(0.55).ignoresSafeArea()
            VStack(spacing: 16) {
                Text("Connexion à « \(m.name) »").font(.headline)
                HStack(spacing: 12) {
                    ProgressView()
                    Text(status.isEmpty ? "Connexion…" : status).foregroundStyle(Theme.muted)
                }
                Button("Annuler", role: .cancel) {
                    Core.cancelConnect()
                    connecting = nil
                }
            }
            .padding(24)
            .background(Theme.panel, in: RoundedRectangle(cornerRadius: 18))
            .padding(30)
        }
    }

    private func show(_ msg: String) {
        withAnimation { toast = msg }
        DispatchQueue.main.asyncAfter(deadline: .now() + 4) {
            if toast == msg { withAnimation { toast = nil } }
        }
    }

    private func connectClicked(_ m: Machine, wake: Bool) {
        if store.saved(for: m.id) != nil {
            connect(m, wake: wake, password: nil, remember: true)
        } else if let t = typed, t.id == m.id {
            connect(m, wake: wake, password: t.password, remember: t.remember)
        } else {
            asking = PasswordAsk(machine: m, wake: wake)
        }
    }

    private func connect(_ m: Machine, wake: Bool, password: String?, remember: Bool) {
        let token = UUID()
        connectToken = token
        status = ""
        connecting = m
        let saved = password == nil ? store.saved(for: m.id) : nil
        DispatchQueue.global(qos: .userInitiated).async {
            let r = Core.connect(address: m.target, password: password, saved: saved, wakeMac: wake ? m.mac : nil)
            DispatchQueue.main.async {
                guard connectToken == token, connecting != nil else { return } // annulé
                connecting = nil
                switch r {
                case .ok(let s):
                    typed = nil
                    store.setSaved(remember ? s.credential : nil, for: m.id)
                    live = LiveSession(session: s, name: m.name)
                case .authFailed:
                    typed = nil
                    store.setSaved(nil, for: m.id)
                    asking = PasswordAsk(machine: m, wake: wake, error: "Mot de passe incorrect.")
                case .failure(let e):
                    if let password { typed = (m.id, password, remember) }
                    failure = ("Connexion à « \(m.name) » impossible", e)
                }
            }
        }
    }

    private func wake(_ m: Machine) {
        DispatchQueue.global().async {
            let err = Core.wake(mac: m.mac, address: m.address)
            DispatchQueue.main.async {
                show(err.map { "Allumage impossible : \($0)" } ?? "Signal d'allumage envoyé à « \(m.name) ».")
            }
        }
    }
}

/// Numéro de la dernière release GitHub si elle est plus récente que `current`.
func newerRelease(than current: String) async -> String? {
    var req = URLRequest(url: URL(string: "https://api.github.com/repos/NiTnEuQs/Reemote/releases/latest")!)
    req.setValue("application/vnd.github+json", forHTTPHeaderField: "Accept")
    guard let (data, _) = try? await URLSession.shared.data(for: req),
          let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
          let tag = obj["tag_name"] as? String else { return nil }
    let latest = tag.trimmingCharacters(in: CharacterSet(charactersIn: "vV"))
    func parts(_ v: String) -> [Int] {
        let p = v.split(whereSeparator: { ".-+".contains($0) }).map { Int($0) ?? 0 }
        return Array((p + [0, 0, 0]).prefix(3))
    }
    return parts(latest).lexicographicallyPrecedes(parts(current)) || parts(latest) == parts(current) ? nil : latest
}

struct MachineCard: View {
    let machine: Machine
    let presence: Core.Presence?
    let remembered: Bool
    let onConnect: () -> Void
    let onWakeConnect: () -> Void
    let onWake: () -> Void
    let onEdit: () -> Void
    let onDelete: () -> Void

    private var stateColor: Color {
        switch presence {
        case .available: return Theme.success
        case .busy: return Theme.warning
        default: return Theme.muted
        }
    }

    private var stateLabel: String {
        switch presence {
        case .available: return "Allumé"
        case .busy: return "Allumé · déjà contrôlé"
        case .offline: return "Éteint ou injoignable"
        case nil: return "Recherche…"
        }
    }

    /// Icône : dégradé bleu si allumé, orange si déjà contrôlé, grise si éteint.
    private var powerBadge: some View {
        let colors: [Color] = switch presence {
        case .available: [Theme.accent, Theme.violet]
        case .busy: [Theme.warning, Color.orange]
        default: [Theme.border, Theme.border]
        }
        return RoundedRectangle(cornerRadius: 13)
            .fill(LinearGradient(colors: colors, startPoint: .topLeading, endPoint: .bottomTrailing))
            .frame(width: 46, height: 46)
            .overlay(Image(systemName: "power").font(.system(size: 20, weight: .bold))
                .foregroundStyle(presence == .available || presence == .busy ? .white : Theme.muted))
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack(spacing: 12) {
                powerBadge
                VStack(alignment: .leading, spacing: 2) {
                    Text(machine.name).font(.system(size: 18, weight: .semibold))
                    HStack(spacing: 6) {
                        Circle().fill(stateColor).frame(width: 8, height: 8)
                        Text(stateLabel).font(.caption).foregroundStyle(stateColor)
                    }
                    Text(machine.address.isEmpty ? "À distance" : machine.address).foregroundStyle(Theme.muted).font(.subheadline)
                    if remembered {
                        Label("Mot de passe mémorisé", systemImage: "lock.fill").font(.caption).foregroundStyle(Theme.muted)
                    }
                }
                Spacer()
                Menu {
                    Button { onEdit() } label: { Label("Modifier", systemImage: "pencil") }
                    Button(role: .destructive) { onDelete() } label: { Label("Supprimer", systemImage: "trash") }
                } label: {
                    Image(systemName: "ellipsis.circle").font(.system(size: 22)).foregroundStyle(Theme.muted)
                }
            }
            HStack(spacing: 10) {
                Button(action: onConnect) {
                    Text("Se connecter").frame(maxWidth: .infinity)
                }
                .buttonStyle(.borderedProminent)
                if machine.hasMac {
                    Button(action: onWakeConnect) {
                        Label("Allumer + connecter", systemImage: "bolt.fill").frame(maxWidth: .infinity).lineLimit(1)
                    }
                    .buttonStyle(.bordered)
                }
            }
            .controlSize(.large)
            if machine.hasMac {
                Button("Allumer seulement", action: onWake).font(.subheadline)
            }
        }
        .padding(18)
        .background(Theme.card, in: RoundedRectangle(cornerRadius: 18))
        .overlay(RoundedRectangle(cornerRadius: 18).stroke(Theme.border))
    }
}

struct EditSheet: View {
    @State var machine: Machine
    let onSave: (Machine) -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var error = ""

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    TextField("Nom (ex. PC du bureau)", text: $machine.name)
                    TextField("Adresse IP du réseau local (ex. 192.168.1.42)", text: $machine.address)
                        .keyboardType(.numbersAndPunctuation).textInputAutocapitalization(.never).autocorrectionDisabled()
                    TextField("Identifiant à distance (facultatif)", text: $machine.remoteId)
                        .textInputAutocapitalization(.never).autocorrectionDisabled()
                } footer: {
                    Text("Ces informations s'affichent dans « Cet ordinateur » sur le PC ou Mac.")
                }
                Section {
                    TextField("AA:BB:CC:DD:EE:FF", text: $machine.mac)
                        .textInputAutocapitalization(.characters).autocorrectionDisabled()
                } header: {
                    Text("Adresse MAC (pour l'allumer)")
                }
                if !error.isEmpty {
                    Text(error).foregroundStyle(Theme.danger)
                }
            }
            .navigationTitle(machine.name.isEmpty ? "Ajouter" : "Modifier")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Annuler") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Enregistrer") {
                        var m = machine
                        m.name = m.name.trimmingCharacters(in: .whitespaces)
                        m.address = m.address.trimmingCharacters(in: .whitespaces)
                        m.remoteId = m.remoteId.trimmingCharacters(in: .whitespaces)
                        m.mac = m.mac.trimmingCharacters(in: .whitespaces).uppercased()
                        if m.name.isEmpty || (m.address.isEmpty && m.remoteId.isEmpty) {
                            error = "Le nom et l'adresse (ou l'identifiant à distance) sont obligatoires."
                        } else if !m.mac.isEmpty && !isValidMac(m.mac) {
                            error = "Adresse MAC invalide."
                        } else {
                            onSave(m)
                        }
                    }
                }
            }
        }
    }
}

struct PasswordSheet: View {
    let ask: PasswordAsk
    let onConnect: (String, Bool) -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var password = ""
    @State private var remember = true
    @FocusState private var focused: Bool

    var body: some View {
        NavigationStack {
            Form {
                SecureField("Mot de passe", text: $password)
                    .focused($focused)
                    .submitLabel(.go)
                    .onSubmit { if !password.isEmpty { onConnect(password, remember) } }
                Toggle("Se souvenir du mot de passe", isOn: $remember)
                if !ask.error.isEmpty { Text(ask.error).foregroundStyle(Theme.danger) }
            }
            .navigationTitle(ask.machine.name)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Annuler") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Se connecter") { onConnect(password, remember) }.disabled(password.isEmpty)
                }
            }
            .onAppear { focused = true }
        }
    }
}

// MARK: - Session

struct RemoteScreen: View {
    let live: LiveSession
    let onClose: (Bool) -> Void
    @StateObject private var keys = KeyState()
    @StateObject private var ctl = CanvasController()
    @State private var keyboard = false
    @State private var showKeys = true
    @State private var closed = false
    @State private var monitors: [String] = []
    @State private var activeMonitor = 0

    private func close(_ lost: Bool) {
        guard !closed else { return }
        closed = true
        ctl.canvas?.setKeyboard(false)
        onClose(lost)
    }

    var body: some View {
        ZStack(alignment: .top) {
            RemoteCanvasView(session: live.session, keys: keys, controller: ctl, onLost: { close(true) })
                .ignoresSafeArea(edges: [.horizontal, .bottom])
            VStack(spacing: 0) {
                HStack(spacing: 10) {
                    Circle().fill(Theme.success).frame(width: 9, height: 9)
                    Text(live.name).font(.headline).lineLimit(1)
                    Spacer()
                    if monitors.count > 1 {
                        Menu {
                            ForEach(Array(monitors.enumerated()), id: \.offset) { i, name in
                                Button {
                                    activeMonitor = i
                                    live.session.selectMonitor(i)
                                } label: {
                                    if i == activeMonitor { Label(name, systemImage: "checkmark") } else { Text(name) }
                                }
                            }
                        } label: { Image(systemName: "display.2") }
                    }
                    Button { showKeys.toggle() } label: { Image(systemName: showKeys ? "chevron.up" : "command") }
                    Button {
                        keyboard.toggle()
                        ctl.canvas?.setKeyboard(keyboard)
                    } label: { Image(systemName: "keyboard") }
                    Button("Quitter") { close(false) }
                        .buttonStyle(.borderedProminent).tint(Theme.danger).controlSize(.small)
                }
                .padding(.horizontal, 14).padding(.vertical, 8)
                .background(Theme.panel.opacity(0.92))
                if showKeys {
                    ScrollView(.horizontal, showsIndicators: false) {
                        HStack(spacing: 6) {
                            modKey("Ctrl", Core.modCtrl)
                            modKey("Alt", Core.modAlt)
                            modKey("Maj", Core.modShift)
                            key("Échap", Core.escape)
                            key("Tab", Core.tab)
                            key("←", Core.left)
                            key("↑", Core.up)
                            key("↓", Core.down)
                            key("→", Core.right)
                            key("Suppr", Core.delete)
                            key("⏎", Core.enter)
                        }
                        .padding(.horizontal, 10).padding(.vertical, 6)
                    }
                    .background(Theme.panel.opacity(0.85))
                }
            }
        }
        .background(Color.black)
        .task {
            // Liste des écrans envoyée par l'ordinateur (relue deux fois par seconde).
            while !Task.isCancelled {
                let m = live.session.monitors()
                if m.version > 0 {
                    monitors = m.names
                    activeMonitor = m.active
                }
                try? await Task.sleep(nanoseconds: 500_000_000)
            }
        }
        .statusBarHidden(true)
        .persistentSystemOverlays(.hidden)
    }

    private func modKey(_ label: String, _ bit: UInt8) -> some View {
        let on = keys.mods & bit != 0
        return Button(label) { keys.toggle(bit) }
            .font(.system(size: 14, weight: .medium))
            .padding(.horizontal, 12).padding(.vertical, 7)
            .background(on ? Theme.accent : Theme.card, in: Capsule())
            .foregroundStyle(.white)
    }

    private func key(_ label: String, _ code: UInt32) -> some View {
        Button(label) { ctl.canvas?.special(code) }
            .font(.system(size: 14, weight: .medium))
            .padding(.horizontal, 12).padding(.vertical, 7)
            .background(Theme.card, in: Capsule())
            .foregroundStyle(.white)
    }
}
