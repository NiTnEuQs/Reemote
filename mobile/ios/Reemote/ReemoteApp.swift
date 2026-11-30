import SwiftUI

@main
struct ReemoteApp: App {
    @StateObject private var store = Store()

    var body: some Scene {
        WindowGroup {
            ContentView()
                .environmentObject(store)
                .preferredColorScheme(.dark)
                .tint(Theme.accent)
        }
    }
}

enum Theme {
    static let bg = Color(red: 0x0E / 255, green: 0x11 / 255, blue: 0x18 / 255)
    static let panel = Color(red: 0x14 / 255, green: 0x18 / 255, blue: 0x22 / 255)
    static let card = Color(red: 0x1B / 255, green: 0x20 / 255, blue: 0x2D / 255)
    static let border = Color(red: 0x2A / 255, green: 0x31 / 255, blue: 0x42 / 255)
    static let muted = Color(red: 0x8C / 255, green: 0x95 / 255, blue: 0xA8 / 255)
    static let accent = Color(red: 0x5B / 255, green: 0x8C / 255, blue: 0xFF / 255)
    static let violet = Color(red: 0x7C / 255, green: 0x4D / 255, blue: 0xFF / 255)
    static let warning = Color(red: 0xFF / 255, green: 0xB4 / 255, blue: 0x4D / 255)
    static let success = Color(red: 0x34 / 255, green: 0xD3 / 255, blue: 0x99 / 255)
    static let danger = Color(red: 0xF8 / 255, green: 0x5E / 255, blue: 0x5E / 255)
}
