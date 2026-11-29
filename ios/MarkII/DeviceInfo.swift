import UIKit

/// What this iPhone tells the PC about itself (shown in Mark II on the PC).
/// Only status numbers: no files, apps, location or anything personal.
/// iOS does not let apps read the Wi-Fi signal or the CPU temperature, so those are left out.
@MainActor
enum DeviceInfo {
    static func name() -> String {
        UIDevice.current.name
    }

    static func collect() -> [String: Any] {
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
        return j
    }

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
}
