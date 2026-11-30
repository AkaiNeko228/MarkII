import UIKit
import Network

/// What this iPhone tells the PC about itself (shown in Mark II on the PC).
/// Only status numbers: no files, apps, location or anything personal.
/// iOS does not let apps read the Wi-Fi signal or the CPU temperature, so those are left out.
///
/// Keys that start with "x_" are only shown in this app ("Este aparelho" tab); they are never sent to the PC.
@MainActor
enum DeviceInfo {
    static func name() -> String {
        UIDevice.current.name
    }

    /// Everything, including the "x_" keys that stay on the phone.
    static func collect() -> [String: Any] {
        startMonitor()
        var j: [String: Any] = ["name": name()]
        let d = UIDevice.current
        d.isBatteryMonitoringEnabled = true
        if d.batteryLevel >= 0 {
            j["battery"] = Double(d.batteryLevel) * 100
            j["charging"] = d.batteryState == .charging || d.batteryState == .full
        }
        // Android scale: 0 none, 1 light, 2 moderate, 3 severe, 4 critical
        switch ProcessInfo.processInfo.thermalState {
        case .nominal: j["thermal"] = 0
        case .fair: j["thermal"] = 1
        case .serious: j["thermal"] = 3
        case .critical: j["thermal"] = 4
        @unknown default: break
        }
        let total = Double(ProcessInfo.processInfo.physicalMemory)
        if let used = usedRam() {
            j["ram_total"] = total
            j["ram_used"] = min(used, total)
        }
        if let v = try? URL(fileURLWithPath: NSHomeDirectory())
            .resourceValues(forKeys: [.volumeTotalCapacityKey, .volumeAvailableCapacityForImportantUsageKey]),
           let t = v.volumeTotalCapacity, let f = v.volumeAvailableCapacityForImportantUsage {
            j["storage_total"] = Double(t)
            j["storage_free"] = Double(f)
        }
        j["uptime"] = Int(ProcessInfo.processInfo.systemUptime)

        // local only
        j["x_model"] = modelName()
        j["x_os"] = "iOS " + d.systemVersion
        j["x_cores"] = ProcessInfo.processInfo.activeProcessorCount
        if let l = cpuLoad() { j["x_cpu_load"] = l }
        j["x_low_power"] = ProcessInfo.processInfo.isLowPowerModeEnabled
        j["x_brightness"] = Double(UIScreen.main.brightness) * 100
        j["x_net_type"] = netType
        j["x_net_expensive"] = netExpensive
        if let (rx, tx) = netRate() { j["x_net_rx"] = rx; j["x_net_tx"] = tx }
        return j
    }

    /// What goes to the PC: the report without the "x_" keys.
    static func payload(_ all: [String: Any]) -> [String: Any] {
        all.filter { !$0.key.hasPrefix("x_") }
    }

    // MARK: model

    private static func modelName() -> String {
        var id = ProcessInfo.processInfo.environment["SIMULATOR_MODEL_IDENTIFIER"] ?? ""
        if id.isEmpty {
            var u = utsname()
            uname(&u)
            id = withUnsafePointer(to: &u.machine) { $0.withMemoryRebound(to: CChar.self, capacity: 1) { String(cString: $0) } }
        }
        let names: [String: String] = [
            "iPhone8,1": "iPhone 6s", "iPhone8,2": "iPhone 6s Plus", "iPhone8,4": "iPhone SE (1ª geração)",
            "iPhone9,1": "iPhone 7", "iPhone9,3": "iPhone 7", "iPhone9,2": "iPhone 7 Plus", "iPhone9,4": "iPhone 7 Plus",
            "iPhone10,1": "iPhone 8", "iPhone10,4": "iPhone 8", "iPhone10,2": "iPhone 8 Plus", "iPhone10,5": "iPhone 8 Plus",
            "iPhone10,3": "iPhone X", "iPhone10,6": "iPhone X",
            "iPhone11,2": "iPhone XS", "iPhone11,4": "iPhone XS Max", "iPhone11,6": "iPhone XS Max", "iPhone11,8": "iPhone XR",
            "iPhone12,1": "iPhone 11", "iPhone12,3": "iPhone 11 Pro", "iPhone12,5": "iPhone 11 Pro Max", "iPhone12,8": "iPhone SE (2ª geração)",
            "iPhone13,1": "iPhone 12 mini", "iPhone13,2": "iPhone 12", "iPhone13,3": "iPhone 12 Pro", "iPhone13,4": "iPhone 12 Pro Max",
            "iPhone14,4": "iPhone 13 mini", "iPhone14,5": "iPhone 13", "iPhone14,2": "iPhone 13 Pro", "iPhone14,3": "iPhone 13 Pro Max",
            "iPhone14,6": "iPhone SE (3ª geração)", "iPhone14,7": "iPhone 14", "iPhone14,8": "iPhone 14 Plus",
            "iPhone15,2": "iPhone 14 Pro", "iPhone15,3": "iPhone 14 Pro Max", "iPhone15,4": "iPhone 15", "iPhone15,5": "iPhone 15 Plus",
            "iPhone16,1": "iPhone 15 Pro", "iPhone16,2": "iPhone 15 Pro Max",
        ]
        return names[id].map { $0 } ?? id
    }

    // MARK: memory

    private static func usedRam() -> Double? {
        var count = mach_msg_type_number_t(MemoryLayout<vm_statistics64_data_t>.size / MemoryLayout<integer_t>.size)
        var st = vm_statistics64_data_t()
        let r = withUnsafeMutablePointer(to: &st) {
            $0.withMemoryRebound(to: integer_t.self, capacity: Int(count)) {
                host_statistics64(mach_host_self(), HOST_VM_INFO64, $0, &count)
            }
        }
        guard r == KERN_SUCCESS else { return nil }
        let page = Double(sysconf(_SC_PAGESIZE))
        return Double(UInt64(st.active_count) + UInt64(st.wire_count) + UInt64(st.compressor_page_count)) * page
    }

    // MARK: CPU load (between two samples)

    private static var lastTicks: [UInt32]?

    private static func cpuLoad() -> Double? {
        var count = mach_msg_type_number_t(MemoryLayout<host_cpu_load_info_data_t>.size / MemoryLayout<integer_t>.size)
        var info = host_cpu_load_info_data_t()
        let r = withUnsafeMutablePointer(to: &info) {
            $0.withMemoryRebound(to: integer_t.self, capacity: Int(count)) {
                host_statistics(mach_host_self(), HOST_CPU_LOAD_INFO, $0, &count)
            }
        }
        guard r == KERN_SUCCESS else { return nil }
        let t = [info.cpu_ticks.0, info.cpu_ticks.1, info.cpu_ticks.2, info.cpu_ticks.3] // user, system, idle, nice
        defer { lastTicks = t }
        guard let p = lastTicks else { return nil }
        let d = zip(t, p).map { Double($0 &- $1) }
        let total = d.reduce(0, +)
        return total > 0 ? (total - d[2]) * 100 / total : nil
    }

    // MARK: network

    private static var monitor: NWPathMonitor?
    private static var netType = "—"
    private static var netExpensive = false

    private static func startMonitor() {
        guard monitor == nil else { return }
        let m = NWPathMonitor()
        m.pathUpdateHandler = { path in
            let t: String = path.status != .satisfied ? "sem rede"
                : path.usesInterfaceType(.wifi) ? "Wi-Fi"
                : path.usesInterfaceType(.cellular) ? "Dados móveis"
                : path.usesInterfaceType(.wiredEthernet) ? "Cabo" : "outra"
            let e = path.isExpensive
            Task { @MainActor in
                netType = t
                netExpensive = e
            }
        }
        m.start(queue: DispatchQueue(label: "markii.netmon"))
        monitor = m
    }

    private static var lastNet: (rx: UInt64, tx: UInt64, at: Date)?

    /// Bytes per second on Wi-Fi + mobile data since the last call.
    private static func netRate() -> (Double, Double)? {
        var ifa: UnsafeMutablePointer<ifaddrs>?
        guard getifaddrs(&ifa) == 0, let first = ifa else { return nil }
        defer { freeifaddrs(ifa) }
        var rx: UInt64 = 0, tx: UInt64 = 0
        var p: UnsafeMutablePointer<ifaddrs>? = first
        while let cur = p {
            let n = String(cString: cur.pointee.ifa_name)
            if cur.pointee.ifa_addr?.pointee.sa_family == UInt8(AF_LINK), n == "en0" || n.hasPrefix("pdp_ip"),
               let data = cur.pointee.ifa_data?.assumingMemoryBound(to: if_data.self) {
                rx += UInt64(data.pointee.ifi_ibytes)
                tx += UInt64(data.pointee.ifi_obytes)
            }
            p = cur.pointee.ifa_next
        }
        let now = Date()
        defer { lastNet = (rx, tx, now) }
        guard let l = lastNet else { return nil }
        let dt = now.timeIntervalSince(l.at)
        guard dt > 0.2, rx >= l.rx, tx >= l.tx else { return nil }
        return (Double(rx - l.rx) / dt, Double(tx - l.tx) / dt)
    }
}
