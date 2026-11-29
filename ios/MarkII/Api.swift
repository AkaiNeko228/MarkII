import Foundation

/// The calls of the Mark II server (crates/markii-core/src/remote.rs).
enum Api {
    static let defaultPort = 47820

    struct Failure: LocalizedError {
        let message: String
        var code = 0
        var errorDescription: String? { message }
    }

    private static func url(_ address: String, _ path: String) throws -> URL {
        var a = address.trimmingCharacters(in: .whitespacesAndNewlines)
        if a.hasPrefix("http://") { a.removeFirst(7) }
        while a.hasSuffix("/") { a.removeLast() }
        if a.isEmpty { throw Failure(message: "Digite o endereço do PC") }
        if !a.contains(":") { a += ":\(defaultPort)" }
        guard let u = URL(string: "http://\(a)\(path)") else { throw Failure(message: "Endereço inválido") }
        return u
    }

    private static func call(_ address: String, _ path: String, token: String? = nil, body: Data? = nil) async throws -> Data {
        var req = URLRequest(url: try url(address, path), cachePolicy: .reloadIgnoringLocalCacheData, timeoutInterval: 3)
        if let token { req.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization") }
        if let body {
            req.httpMethod = "POST"
            req.setValue("application/json", forHTTPHeaderField: "Content-Type")
            req.httpBody = body
        }
        let (data, resp) = try await URLSession.shared.data(for: req)
        let code = (resp as? HTTPURLResponse)?.statusCode ?? 0
        guard (200..<300).contains(code) else {
            let msg = (try? JSONSerialization.jsonObject(with: data) as? [String: Any])?["error"] as? String
            throw Failure(message: msg ?? "erro \(code)", code: code)
        }
        return data
    }

    /// "Is it Mark II?" check. Returns the PC name.
    static func hello(_ address: String) async throws -> String {
        let d = try await call(address, "/v1/hello")
        let j = try JSONSerialization.jsonObject(with: d) as? [String: Any]
        guard j?["app"] as? String == "markii" else { throw Failure(message: "Esse endereço não é um Mark II") }
        return j?["host"] as? String ?? ""
    }

    /// Pairs with the PIN shown in Mark II; returns the token to keep.
    static func pair(_ address: String, pin: String, device: String) async throws -> String {
        let body = try JSONSerialization.data(withJSONObject: ["pin": pin.trimmingCharacters(in: .whitespaces), "device": device])
        let d = try await call(address, "/v1/pair", body: body)
        guard let t = (try JSONSerialization.jsonObject(with: d) as? [String: Any])?["token"] as? String else {
            throw Failure(message: "Resposta inesperada do PC")
        }
        return t
    }

    /// Reads the PC; when `device` is given, also tells the PC this device's status.
    static func snapshot(_ address: String, token: String, device: [String: Any]? = nil) async throws -> Snap {
        let body = device.flatMap { try? JSONSerialization.data(withJSONObject: $0) }
        let d = try await call(address, "/v1/snapshot", token: token, body: body)
        return try JSONDecoder().decode(Snap.self, from: d)
    }
}

/// Mirror of markii_core::snapshot::Snapshot.
struct Snap: Decodable {
    var host = ""
    var uptime: Int64 = 0
    var cpuName = ""
    var cpuLoad = 0.0
    var cpuTemp: Double?
    var cpuPower: Double?
    var cpuMhz: Int64 = 0
    var gpuName = ""
    var gpuLoad: Double?
    var gpuTemp: Double?
    var gpuHotspot: Double?
    var gpuPower: Double?
    var gpuClock: Double?
    var gpuFan: Double?
    var vramUsed: Double?
    var vramTotal: Double?
    var ramUsed = 0.0
    var ramTotal = 0.0
    var netRx = 0.0
    var netTx = 0.0
    var fans: [Fan] = []
    var alerts: [String] = []
    var cores: [Double] = []
    var disks: [Disk] = []
    var vrBatteries: [VrBattery] = []

    struct VrBattery: Decodable, Identifiable {
        let name: String
        let pct: Double
        let charging: Bool
        var id: String { name }
    }

    struct Fan: Identifiable {
        let name: String
        let rpm: Double
        var id: String { name }
    }

    struct Disk: Identifiable {
        let name: String
        let used: Double
        let total: Double
        var id: String { name }
    }

    var ramPct: Double { ramTotal > 0 ? ramUsed * 100 / ramTotal : 0 }

    enum K: String, CodingKey {
        case host, uptime, alerts, cores, disks, fans
        case vrBatteries = "vr_batteries"
        case cpuName = "cpu_name", cpuLoad = "cpu_load", cpuTemp = "cpu_temp", cpuPower = "cpu_power", cpuMhz = "cpu_mhz"
        case gpuName = "gpu_name", gpuLoad = "gpu_load", gpuTemp = "gpu_temp", gpuHotspot = "gpu_hotspot"
        case gpuPower = "gpu_power", gpuClock = "gpu_clock", gpuFan = "gpu_fan"
        case vramUsed = "vram_used", vramTotal = "vram_total", ramUsed = "ram_used", ramTotal = "ram_total"
        case netRx = "net_rx", netTx = "net_tx"
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: K.self)
        host = (try? c.decode(String.self, forKey: .host)) ?? ""
        uptime = (try? c.decode(Int64.self, forKey: .uptime)) ?? 0
        cpuName = (try? c.decode(String.self, forKey: .cpuName)) ?? ""
        cpuLoad = (try? c.decode(Double.self, forKey: .cpuLoad)) ?? 0
        cpuTemp = try? c.decode(Double.self, forKey: .cpuTemp)
        cpuPower = try? c.decode(Double.self, forKey: .cpuPower)
        cpuMhz = (try? c.decode(Int64.self, forKey: .cpuMhz)) ?? 0
        gpuName = (try? c.decode(String.self, forKey: .gpuName)) ?? ""
        gpuLoad = try? c.decode(Double.self, forKey: .gpuLoad)
        gpuTemp = try? c.decode(Double.self, forKey: .gpuTemp)
        gpuHotspot = try? c.decode(Double.self, forKey: .gpuHotspot)
        gpuPower = try? c.decode(Double.self, forKey: .gpuPower)
        gpuClock = try? c.decode(Double.self, forKey: .gpuClock)
        gpuFan = try? c.decode(Double.self, forKey: .gpuFan)
        vramUsed = try? c.decode(Double.self, forKey: .vramUsed)
        vramTotal = try? c.decode(Double.self, forKey: .vramTotal)
        ramUsed = (try? c.decode(Double.self, forKey: .ramUsed)) ?? 0
        ramTotal = (try? c.decode(Double.self, forKey: .ramTotal)) ?? 0
        netRx = (try? c.decode(Double.self, forKey: .netRx)) ?? 0
        netTx = (try? c.decode(Double.self, forKey: .netTx)) ?? 0
        alerts = (try? c.decode([String].self, forKey: .alerts)) ?? []
        cores = (try? c.decode([Double].self, forKey: .cores)) ?? []
        vrBatteries = (try? c.decode([VrBattery].self, forKey: .vrBatteries)) ?? []
        if var a = try? c.nestedUnkeyedContainer(forKey: .fans) {
            while !a.isAtEnd {
                guard var f = try? a.nestedUnkeyedContainer(), let n = try? f.decode(String.self), let r = try? f.decode(Double.self) else { break }
                fans.append(Fan(name: n, rpm: r))
            }
        }
        if var a = try? c.nestedUnkeyedContainer(forKey: .disks) {
            while !a.isAtEnd {
                guard var d = try? a.nestedUnkeyedContainer(), let n = try? d.decode(String.self),
                      let u = try? d.decode(Double.self), let t = try? d.decode(Double.self) else { break }
                disks.append(Disk(name: n, used: u, total: t))
            }
        }
    }
}
