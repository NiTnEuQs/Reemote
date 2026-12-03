import Foundation
import Security

struct Machine: Identifiable, Codable, Equatable {
    var id = UUID()
    var name = ""
    var address = ""
    var mac = ""
    /// Identifiant pour la connexion à distance (facultatif).
    var remoteId = ""

    init() {}

    // Les anciennes données n'ont pas « remoteId » : on tolère son absence.
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(UUID.self, forKey: .id)
        name = try c.decode(String.self, forKey: .name)
        address = try c.decode(String.self, forKey: .address)
        mac = try c.decode(String.self, forKey: .mac)
        remoteId = try c.decodeIfPresent(String.self, forKey: .remoteId) ?? ""
    }

    /// Cible transmise au cœur Rust : « adresse » ou « adresse#identifiant » (réseau local d'abord, puis distant).
    var target: String {
        let r = remoteId.trimmingCharacters(in: .whitespaces)
        return r.isEmpty ? address : "\(address.trimmingCharacters(in: .whitespaces))#\(r)"
    }

    var hasMac: Bool { !mac.trimmingCharacters(in: .whitespaces).isEmpty }
}

func isValidMac(_ s: String) -> Bool {
    let hex = s.filter { $0 != ":" && $0 != "-" && $0 != "." }
    return hex.count == 12 && hex.allSatisfy { $0.isHexDigit }
}

/// Liste des ordinateurs (UserDefaults) ; les clés mémorisées vont dans le trousseau iOS.
final class Store: ObservableObject {
    @Published private(set) var machines: [Machine] = []
    private let defaultsKey = "ordinateurs"

    init() {
        if let data = UserDefaults.standard.data(forKey: defaultsKey),
           let list = try? JSONDecoder().decode([Machine].self, from: data) {
            machines = list
        }
    }

    private func persist() {
        if let data = try? JSONEncoder().encode(machines) {
            UserDefaults.standard.set(data, forKey: defaultsKey)
        }
    }

    func upsert(_ m: Machine) {
        if let i = machines.firstIndex(where: { $0.id == m.id }) {
            if machines[i].address != m.address || machines[i].remoteId != m.remoteId { setSaved(nil, for: m.id) }
            machines[i] = m
        } else {
            machines.append(m)
        }
        persist()
    }

    func remove(_ m: Machine) {
        setSaved(nil, for: m.id)
        machines.removeAll { $0.id == m.id }
        persist()
    }

    // MARK: trousseau

    private func query(_ id: UUID) -> [String: Any] {
        [kSecClass as String: kSecClassGenericPassword,
         kSecAttrService as String: "fr.reemote.cle",
         kSecAttrAccount as String: id.uuidString]
    }

    func saved(for id: UUID) -> Data? {
        var q = query(id)
        q[kSecReturnData as String] = true
        q[kSecMatchLimit as String] = kSecMatchLimitOne
        var out: CFTypeRef?
        guard SecItemCopyMatching(q as CFDictionary, &out) == errSecSuccess else { return nil }
        return out as? Data
    }

    func setSaved(_ data: Data?, for id: UUID) {
        SecItemDelete(query(id) as CFDictionary)
        if let data {
            var q = query(id)
            q[kSecValueData as String] = data
            q[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
            SecItemAdd(q as CFDictionary, nil)
        }
        objectWillChange.send()
    }
}
