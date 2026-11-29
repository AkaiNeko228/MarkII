import SwiftUI

/// The Mark II palettes, the same as android/.../Theme.kt and crates/markii-gpui/src/theme.rs.
struct Palette {
    let key: String
    let name: String
    let bg, panel, panel2, line, line2, dim, muted, text: Color
    let amber, indigo, green, cyan, red, pink, yellow, orange: Color
    /// Red tinted towards the background, for the alert strip.
    let alertBg: Color

    init(_ key: String, _ name: String, _ g: [UInt32], _ a: [UInt32]) {
        self.key = key
        self.name = name
        bg = Color(hex: g[0]); panel = Color(hex: g[1]); panel2 = Color(hex: g[2]); line = Color(hex: g[3])
        line2 = Color(hex: g[4]); dim = Color(hex: g[5]); muted = Color(hex: g[6]); text = Color(hex: g[7])
        amber = Color(hex: a[0]); indigo = Color(hex: a[1]); green = Color(hex: a[2]); cyan = Color(hex: a[3])
        red = Color(hex: a[4]); pink = Color(hex: a[5]); yellow = Color(hex: a[6]); orange = Color(hex: a[7])
        alertBg = Color(hex: Palette.mix(a[4], g[0], 0.22))
    }

    static func mix(_ a: UInt32, _ b: UInt32, _ k: Double) -> UInt32 {
        func m(_ s: UInt32) -> UInt32 {
            let v = Double((a >> s) & 0xff) * k + Double((b >> s) & 0xff) * (1 - k)
            return UInt32(min(max(v, 0), 255))
        }
        return (m(16) << 16) | (m(8) << 8) | m(0)
    }

    func tempCol(_ t: Double?) -> Color {
        guard let t else { return muted }
        if t >= 85 { return red }
        if t >= 72 { return amber }
        return green
    }
}

enum Themes {
    static let all: [Palette] = [
        Palette("grafite", "Grafite",
                [0x0a0d11, 0x11151b, 0x171c24, 0x222a35, 0x2c3542, 0x556070, 0x8592a3, 0xe8edf3],
                [0xffb020, 0x7b7ff5, 0x3fd17a, 0x44c7e0, 0xff5a52, 0xff5c8a, 0xf2cc3d, 0xff8a3d]),
        Palette("roxo", "Roxo",
                [0x07060b, 0x0e0c15, 0x15121f, 0x221d33, 0x2d2643, 0x5e5577, 0x9a90b5, 0xece8f6],
                [0xb57cff, 0x8f6bff, 0x5fd49a, 0x7aa8ff, 0xff5f7a, 0xe06bff, 0xf0c75e, 0xff8f6b]),
        Palette("carmesim", "Carmesim",
                [0x0b0708, 0x130c0e, 0x1b1114, 0x2a181c, 0x372026, 0x6e5157, 0xa88d92, 0xf2e6e8],
                [0xe0284f, 0xff6b81, 0x5fd49a, 0x6fb8e8, 0xff3b3b, 0xff7aa8, 0xf2c14e, 0xff7a45]),
        Palette("azul", "Azul profundo",
                [0x050a14, 0x0a1220, 0x0f1a2c, 0x17263f, 0x1f3150, 0x4d6385, 0x8ea3c4, 0xe6eefb],
                [0x3d8bff, 0x6c8cff, 0x4fd6a0, 0x4cc9f0, 0xff5a6a, 0xb48cff, 0xf2d06b, 0xff9a5a]),
        Palette("lavanda", "Lavanda",
                [0x14121d, 0x1b1927, 0x232031, 0x2f2b40, 0x3a354e, 0x6b6585, 0xa39cbc, 0xeeeaf8],
                [0xf6c98e, 0xb6a9f6, 0x9fdfb9, 0xa0d6ee, 0xf4a0a0, 0xf3abcb, 0xf1df9c, 0xf5b58f]),
        Palette("menta", "Menta",
                [0x0e1818, 0x142121, 0x1a2a2a, 0x243736, 0x2e4443, 0x5c7672, 0x93afaa, 0xe6f3f0],
                [0xf1d19c, 0xabb9f1, 0x9fe5c2, 0x91dbe0, 0xf1a3a3, 0xefb2d1, 0xede2a1, 0xf2be96]),
        Palette("pistache", "Pistache",
                [0x0f140e, 0x151c13, 0x1b2418, 0x263220, 0x303f29, 0x5f7356, 0x9bb091, 0xeaf3e4],
                [0xb8d97c, 0xa9b8ef, 0x93de9f, 0x8fd5d8, 0xf0a19a, 0xe9aecb, 0xe8dc96, 0xf0bb8a]),
        Palette("vicecity", "Vice City",
                [0x0d0716, 0x150c22, 0x1d1130, 0x2b1a45, 0x382356, 0x6b5590, 0xa894cc, 0xf6eaff],
                [0xff3fa4, 0xa66bff, 0x3dfcb0, 0x22e3ff, 0xff4d5e, 0xff71ce, 0xffd34f, 0xff8c42]),
    ]

    static func get(_ key: String) -> Palette {
        all.first { $0.key == key } ?? all[0]
    }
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
