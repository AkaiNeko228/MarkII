import SwiftUI

/// Grafite palette, the same as crates/markii-gpui/src/theme.rs.
enum T {
    static let bg = Color(hex: 0x0a0d11)
    static let panel = Color(hex: 0x11151b)
    static let panel2 = Color(hex: 0x171c24)
    static let line = Color(hex: 0x222a35)
    static let text = Color(hex: 0xe8edf3)
    static let muted = Color(hex: 0x8592a3)
    static let dim = Color(hex: 0x556070)
    static let amber = Color(hex: 0xffb020)
    static let indigo = Color(hex: 0x7b7ff5)
    static let green = Color(hex: 0x3fd17a)
    static let cyan = Color(hex: 0x44c7e0)
    static let red = Color(hex: 0xff5a52)
    static let orange = Color(hex: 0xff8a3d)
}

extension Color {
    init(hex: UInt32) {
        self.init(
            red: Double((hex >> 16) & 0xff) / 255,
            green: Double((hex >> 8) & 0xff) / 255,
            blue: Double(hex & 0xff) / 255
        )
    }
}
