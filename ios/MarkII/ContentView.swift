import SwiftUI

struct ContentView: View {
    @EnvironmentObject var store: Store

    var body: some View {
        ZStack {
            store.pal.bg.ignoresSafeArea()
            if store.paired { Dashboard() } else { PairView() }
        }
    }
}

// MARK: - formatting (same as PanelView.kt)

enum Fmt {
    static func gb(_ b: Double) -> String {
        let g = b / 1_073_741_824
        return g >= 10 ? String(format: "%.0f", g) : String(format: "%.1f", g)
    }

    static func rate(_ bps: Double) -> String {
        var v = bps
        let u = ["B/s", "KB/s", "MB/s", "GB/s"]
        var i = 0
        while v >= 1000 && i < u.count - 1 { v /= 1024; i += 1 }
        return (v >= 100 || i == 0 ? String(format: "%.0f", v) : String(format: "%.1f", v)) + " " + u[i]
    }

    static func opt(_ v: Double?, _ unit: String) -> String {
        v.map { String(format: "%.0f", $0) + unit } ?? "—"
    }

    static func pct(_ v: Double) -> String { String(format: "%.0f%%", v) }

    static func uptime(_ s: Int64) -> String {
        let h = s / 3600
        return h >= 24 ? "\(h / 24)d \(h % 24)h" : "\(h)h \(s % 3600 / 60)m"
    }

    static func gpuShort(_ s: Snap) -> String {
        let t = s.gpuName.replacingOccurrences(of: "NVIDIA ", with: "").replacingOccurrences(of: "AMD ", with: "")
            .replacingOccurrences(of: "GeForce ", with: "")
        return t.isEmpty ? "GPU" : t
    }

    static func cpuShort(_ s: Snap) -> String {
        var t = s.cpuName.replacingOccurrences(of: "(R)", with: "").replacingOccurrences(of: "(TM)", with: "")
            .replacingOccurrences(of: "CPU", with: "")
        t = String(t.split(separator: "@", maxSplits: 1, omittingEmptySubsequences: false).first ?? "")
        t = t.split(whereSeparator: { $0 == " " }).joined(separator: " ").replacingOccurrences(of: " Processor", with: "")
        t = t.trimmingCharacters(in: .whitespaces)
        return t.isEmpty ? "CPU" : t
    }
}

// MARK: - pairing

struct PairView: View {
    @EnvironmentObject var store: Store
    @State private var pin = ""
    @State private var themes = false
    private var p: Palette { store.pal }

    private var ready: Bool { !store.busy && !store.address.isEmpty && pin.count == 6 }

    var body: some View {
        ScrollView {
            VStack(spacing: 14) {
                Text("MARK II").font(.system(size: 28, weight: .bold)).foregroundColor(p.amber)
                Text("No PC, abra o Mark II > Configurações > Celular e óculos, ligue a opção e use o endereço e o PIN mostrados.")
                    .font(.system(size: 15)).foregroundColor(p.muted).multilineTextAlignment(.center)
                    .padding(.bottom, 4)

                field("endereço (ex.: 192.168.0.10:47820)", text: $store.address, keyboard: .URL)
                field("PIN (6 dígitos)", text: $pin, keyboard: .numberPad)

                Button {
                    Task { await store.pair(pin: pin) }
                } label: {
                    Text(store.busy ? "conectando…" : "Conectar")
                        .fontWeight(.semibold)
                        .frame(maxWidth: .infinity).padding(.vertical, 13)
                        .background(p.amber).foregroundColor(p.bg).cornerRadius(24)
                }
                .disabled(!ready).opacity(ready ? 1 : 0.5)
                .padding(.top, 6)

                if let e = store.error {
                    Text(e).font(.system(size: 15)).foregroundColor(p.red).multilineTextAlignment(.center)
                }

                Toggle("Mostrar a bateria e o status deste aparelho no Mark II do PC", isOn: $store.shareDevice)
                    .font(.system(size: 15)).foregroundColor(p.muted).tint(p.amber)
                    .padding(.top, 8)

                Button { themes = true } label: {
                    Text("Tema").foregroundColor(p.text).padding(.horizontal, 24).padding(.vertical, 10)
                        .background(p.panel2).cornerRadius(20)
                }
                .padding(.top, 8)
            }
            .padding(28)
        }
        .confirmationDialog("Tema", isPresented: $themes) { themeButtons(store) }
    }

    private func field(_ placeholder: String, text: Binding<String>, keyboard: UIKeyboardType) -> some View {
        VStack(spacing: 0) {
            TextField("", text: text, prompt: Text(placeholder).foregroundColor(p.muted))
                .keyboardType(keyboard)
                .autocorrectionDisabled()
                .textInputAutocapitalization(.never)
                .foregroundColor(p.text)
                .padding(.vertical, 8)
            Rectangle().fill(p.amber).frame(height: 1.5)
        }
    }
}

@MainActor @ViewBuilder
func themeButtons(_ store: Store) -> some View {
    ForEach(Themes.all, id: \.key) { t in
        Button((t.key == store.themeKey ? "✓ " : "") + t.name) { store.themeKey = t.key }
    }
    Button("Fechar", role: .cancel) {}
}

// MARK: - tabs

struct Dashboard: View {
    @EnvironmentObject var store: Store
    @State private var tab = 0
    private var p: Palette { store.pal }

    private let names = [("◉", "Painel"), ("▤", "Detalhes"), ("▯", "Este aparelho"), ("⚙", "Ajustes")]

    var body: some View {
        VStack(spacing: 0) {
            Group {
                switch tab {
                case 0: PanelTab()
                case 1: ListTab { DetailsList() }
                case 2: ListTab { DeviceList() }
                default: ListTab { SettingsList() }
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)

            HStack(spacing: 0) {
                ForEach(names.indices, id: \.self) { i in
                    Button { tab = i } label: {
                        VStack(spacing: 2) {
                            Text(names[i].0).font(.system(size: 17))
                            Text(names[i].1).font(.system(size: 12))
                        }
                        .frame(maxWidth: .infinity)
                        .foregroundColor(tab == i ? p.amber : p.muted)
                    }
                }
            }
            .padding(.top, 8).padding(.bottom, 4)
            .background(p.panel.ignoresSafeArea(edges: .bottom))
        }
    }
}

struct ListTab<C: View>: View {
    @ViewBuilder let content: () -> C

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) { content() }
                .padding(.horizontal, 18).padding(.top, 8).padding(.bottom, 18)
                .frame(maxWidth: .infinity, alignment: .leading)
        }
    }
}

// MARK: - "Painel" tab

struct PanelTab: View {
    @EnvironmentObject var store: Store
    private var p: Palette { store.pal }

    var body: some View {
        GeometryReader { g in
            ScrollView {
                VStack(alignment: .leading, spacing: 14) {
                    header
                    if let s = store.snap {
                        if g.size.height > g.size.width * 1.1 { portrait(s) } else { lying(s) }
                    } else {
                        Text(store.live).font(.system(size: 17)).foregroundColor(p.muted).padding(.top, 20)
                    }
                }
                .padding(.horizontal, 16).padding(.top, 8).padding(.bottom, 16)
            }
        }
    }

    private var header: some View {
        let live = store.live == "ao vivo"
        return VStack(alignment: .leading, spacing: 2) {
            HStack(alignment: .firstTextBaseline) {
                (Text("MARK ").foregroundColor(p.text) + Text("II").foregroundColor(p.amber))
                    .font(.system(size: 24, weight: .bold))
                Spacer()
                Text((live ? "● " : "") + store.live)
                    .font(.system(size: 12)).foregroundColor(live ? p.green : p.muted)
                    .lineLimit(1).minimumScaleFactor(0.6)
            }
            if let s = store.snap {
                Text("\(s.host) · ligado há \(Fmt.uptime(s.uptime))")
                    .font(.system(size: 13)).foregroundColor(p.muted).lineLimit(1)
            }
        }
    }

    private var deviceLine: String {
        var parts: [String] = []
        if let n = store.device["name"] as? String, !n.isEmpty { parts.append(n) }
        if let b = store.device["battery"] as? Double { parts.append("bateria " + Fmt.pct(b)) }
        return parts.joined(separator: " · ")
    }

    // standing phone: three rings and cards
    @ViewBuilder
    private func portrait(_ s: Snap) -> some View {
        let gpu = s.gpuLoad ?? 0
        HStack {
            Ring(pct: s.cpuLoad, color: p.indigo, label: "CPU", p: p).frame(maxWidth: .infinity)
            Ring(pct: gpu, color: p.green, label: "GPU", p: p).frame(maxWidth: .infinity)
            Ring(pct: s.ramPct, color: p.amber, label: "RAM", p: p).frame(maxWidth: .infinity)
        }
        .padding(.vertical, 6)

        Card(p: p) {
            HStack {
                Text("CPU · \(Fmt.cpuShort(s))").font(.system(size: 13)).foregroundColor(p.muted).lineLimit(1)
                Spacer(minLength: 8)
                Text(Fmt.opt(s.cpuTemp, " °C")).font(.system(size: 14, weight: .bold)).foregroundColor(p.tempCol(s.cpuTemp))
            }
            Text("\(Fmt.opt(s.cpuPower, " W"))  ·  " + String(format: "%.1f GHz", Double(s.cpuMhz) / 1000))
                .font(.system(size: 13)).foregroundColor(p.text)
            Spark(data: store.hist, color: p.indigo).frame(height: 30)
        }

        Card(p: p) {
            HStack {
                Text("GPU · \(Fmt.gpuShort(s))").font(.system(size: 13)).foregroundColor(p.muted).lineLimit(1)
                Spacer(minLength: 8)
                Text(Fmt.opt(s.gpuTemp, " °C")).font(.system(size: 14, weight: .bold)).foregroundColor(p.tempCol(s.gpuTemp))
            }
            Text(Fmt.opt(s.gpuPower, " W") + vram(s, "  ·  VRAM ", " / "))
                .font(.system(size: 13)).foregroundColor(p.text).lineLimit(1).minimumScaleFactor(0.7)
            Bar(pct: gpu, color: p.green, track: p.line, height: 8)
        }

        Card(p: p) {
            HStack {
                Text("↓ \(Fmt.rate(s.netRx))   ↑ \(Fmt.rate(s.netTx))").font(.system(size: 13)).foregroundColor(p.cyan)
                Spacer()
                if let f = s.fans.first {
                    Text(String(format: "fan %.0f rpm", f.rpm)).font(.system(size: 13)).foregroundColor(p.muted)
                }
            }
        }

        // memory
        Card(p: p) {
            HStack {
                Text("RAM").font(.system(size: 13)).foregroundColor(p.muted)
                Spacer()
                Text("\(Fmt.gb(s.ramUsed)) / \(Fmt.gb(s.ramTotal)) GB").font(.system(size: 13)).foregroundColor(p.text)
            }
            Bar(pct: s.ramPct, color: p.amber, track: p.line, height: 8)
        }

        // every thread of the CPU
        if !s.cores.isEmpty {
            Card(p: p) {
                HStack {
                    Text("Threads (\(s.cores.count))").font(.system(size: 13)).foregroundColor(p.muted)
                    Spacer()
                    Text(String(format: "pico %.0f%%", s.cores.max() ?? 0)).font(.system(size: 13)).foregroundColor(p.text)
                }
                HStack(alignment: .bottom, spacing: 3) {
                    ForEach(s.cores.indices, id: \.self) { i in
                        ZStack(alignment: .bottom) {
                            RoundedRectangle(cornerRadius: 2).fill(p.line)
                            RoundedRectangle(cornerRadius: 2).fill(p.indigo)
                                .frame(height: 40 * CGFloat(min(max(s.cores[i], 3), 100) / 100))
                        }
                    }
                }
                .frame(height: 40)
            }
        }

        // GPU extras
        if s.gpuClock != nil || s.gpuHotspot != nil || s.gpuFan != nil {
            Card(p: p) {
                HStack {
                    if let h = s.gpuHotspot { miniStat("Hotspot", Fmt.opt(h, " °C"), p.tempCol(h)) }
                    if let c = s.gpuClock { miniStat("Clock GPU", String(format: "%.0f MHz", c), p.text) }
                    if let f = s.gpuFan { miniStat("Fan GPU", String(format: "%.0f%%", f), p.text) }
                }
            }
        }

        // disks
        if !s.disks.isEmpty {
            Card(p: p) {
                Text("Discos").font(.system(size: 13)).foregroundColor(p.muted)
                ForEach(s.disks) { d in
                    let pct = d.total > 0 ? d.used * 100 / d.total : 0
                    VStack(spacing: 4) {
                        HStack {
                            Text(d.name).font(.system(size: 13)).foregroundColor(p.text)
                            Spacer()
                            Text("\(Fmt.gb(d.used)) / \(Fmt.gb(d.total)) GB").font(.system(size: 13)).foregroundColor(p.muted)
                        }
                        Bar(pct: pct, color: pct >= 90 ? p.red : p.cyan, track: p.line, height: 6)
                    }
                }
            }
        }

        // fans
        if !s.fans.isEmpty {
            Card(p: p) {
                Text("Ventoinhas").font(.system(size: 13)).foregroundColor(p.muted)
                ForEach(s.fans) { f in
                    HStack {
                        Text(f.name).font(.system(size: 13)).foregroundColor(p.text).lineLimit(1)
                        Spacer()
                        Text(String(format: "%.0f rpm", f.rpm)).font(.system(size: 13)).foregroundColor(p.text)
                    }
                }
            }
        }

        // this iPhone
        if !deviceLine.isEmpty {
            Card(p: p) {
                HStack {
                    Text("Este aparelho").font(.system(size: 13)).foregroundColor(p.muted)
                    Spacer()
                    Text(deviceLine).font(.system(size: 13)).foregroundColor(p.text).lineLimit(1)
                }
            }
        }

        alertStrip(s)
    }

    private func miniStat(_ k: String, _ v: String, _ col: Color) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(k).font(.system(size: 11)).foregroundColor(p.muted)
            Text(v).font(.system(size: 14, weight: .bold)).foregroundColor(col)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    // lying (landscape): three big columns
    @ViewBuilder
    private func lying(_ s: Snap) -> some View {
        HStack(alignment: .top, spacing: 12) {
            column("CPU", s.cpuLoad, p.indigo, "\(Fmt.opt(s.cpuTemp, " °C")) · \(Fmt.opt(s.cpuPower, " W"))", p.tempCol(s.cpuTemp))
            column("GPU", s.gpuLoad ?? 0, p.green,
                   "\(Fmt.opt(s.gpuTemp, " °C")) · \(Fmt.opt(s.gpuPower, " W"))" + vram(s, " · ", "/"), p.tempCol(s.gpuTemp))
            column("RAM", s.ramPct, p.amber, "\(Fmt.gb(s.ramUsed)) / \(Fmt.gb(s.ramTotal)) GB", p.muted)
        }
        HStack(spacing: 12) {
            Card(p: p) {
                Text("↓ \(Fmt.rate(s.netRx))   ↑ \(Fmt.rate(s.netTx))").font(.system(size: 14)).foregroundColor(p.cyan)
            }
            Card(p: p) {
                Text(deviceLine.isEmpty ? s.fans.prefix(2).map { "\($0.name.split(separator: " ").first ?? "") " + String(format: "%.0f rpm", $0.rpm) }.joined(separator: "  ") : deviceLine)
                    .font(.system(size: 14)).foregroundColor(p.muted).lineLimit(1)
            }
        }
        alertStrip(s)
    }

    private func column(_ name: String, _ pct: Double, _ color: Color, _ detail: String, _ dcol: Color) -> some View {
        Card(p: p) {
            Text(name).font(.system(size: 14)).foregroundColor(p.muted)
            Text(Fmt.pct(pct)).font(.system(size: 36, weight: .bold)).foregroundColor(p.text)
            Bar(pct: pct, color: color, track: p.line, height: 8)
            Text(detail).font(.system(size: 13)).foregroundColor(dcol).lineLimit(1).minimumScaleFactor(0.6)
        }
    }

    private func vram(_ s: Snap, _ pre: String, _ mid: String) -> String {
        if let u = s.vramUsed, let t = s.vramTotal, t > 0 {
            return pre + Fmt.gb(u) + mid + Fmt.gb(t) + " GB"
        }
        return ""
    }

    @ViewBuilder
    private func alertStrip(_ s: Snap) -> some View {
        if !s.alerts.isEmpty {
            Text("⚠ " + s.alerts.joined(separator: " · "))
                .font(.system(size: 13)).foregroundColor(p.red)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(14).background(p.alertBg).cornerRadius(14)
        }
    }
}

// MARK: - drawing pieces

struct Card<C: View>: View {
    let p: Palette
    @ViewBuilder let content: () -> C

    var body: some View {
        VStack(alignment: .leading, spacing: 8) { content() }
            .padding(14)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(p.panel)
            .cornerRadius(14)
    }
}

struct Ring: View {
    let pct: Double
    let color: Color
    let label: String
    let p: Palette

    var body: some View {
        VStack(spacing: 6) {
            ZStack {
                Circle().stroke(p.line, style: StrokeStyle(lineWidth: 10, lineCap: .round))
                Circle().trim(from: 0, to: CGFloat(min(max(pct, 0), 100) / 100))
                    .stroke(color, style: StrokeStyle(lineWidth: 10, lineCap: .round))
                    .rotationEffect(.degrees(-90))
                Text(Fmt.pct(pct)).font(.system(size: 19, weight: .bold)).foregroundColor(p.text)
            }
            .frame(width: 84, height: 84)
            Text(label).font(.system(size: 13)).foregroundColor(p.muted)
        }
    }
}

struct Bar: View {
    let pct: Double
    let color: Color
    let track: Color
    var height: CGFloat = 8

    var body: some View {
        GeometryReader { g in
            ZStack(alignment: .leading) {
                Capsule().fill(track)
                Capsule().fill(color).frame(width: g.size.width * CGFloat(min(max(pct, 0), 100) / 100))
            }
        }
        .frame(height: height)
    }
}

/// The last 30 CPU loads as thin bars.
struct Spark: View {
    let data: [Double]
    let color: Color

    var body: some View {
        let d = Array(data.suffix(30))
        GeometryReader { g in
            HStack(alignment: .bottom, spacing: 2) {
                ForEach(0..<30, id: \.self) { i in
                    let k = i - (30 - d.count)
                    Rectangle()
                        .fill(k >= 0 ? color : Color.clear)
                        .frame(height: k >= 0 ? g.size.height * CGFloat(min(max(d[k], 2), 100) / 100) : 0)
                }
            }
            .frame(maxHeight: .infinity, alignment: .bottom)
        }
    }
}

// MARK: - list building blocks (the "Detalhes", "Este aparelho" and "Ajustes" tabs)

struct Section_: View {
    @EnvironmentObject var store: Store
    let title: String
    var body: some View {
        Text(title.uppercased())
            .font(.system(size: 12, weight: .bold)).tracking(1)
            .foregroundColor(store.pal.amber)
            .padding(.top, 18).padding(.bottom, 6)
    }
}

struct KV: View {
    @EnvironmentObject var store: Store
    let k: String
    let v: String
    var color: Color?

    var body: some View {
        HStack(alignment: .firstTextBaseline) {
            Text(k).foregroundColor(store.pal.muted)
            Spacer(minLength: 8)
            Text(v).foregroundColor(color ?? store.pal.text).multilineTextAlignment(.trailing)
        }
        .font(.system(size: 15))
        .padding(.vertical, 5)
    }
}

struct BarRow: View {
    @EnvironmentObject var store: Store
    let k: String
    let pct: Double
    let color: Color
    let right: String

    var body: some View {
        VStack(spacing: 0) {
            KV(k: k, v: right)
            Bar(pct: pct, color: color, track: store.pal.line, height: 8).padding(.bottom, 4)
        }
    }
}

struct Note: View {
    @EnvironmentObject var store: Store
    let t: String
    var color: Color?

    var body: some View {
        Text(t).font(.system(size: 14)).foregroundColor(color ?? store.pal.muted)
            .padding(.vertical, 6).frame(maxWidth: .infinity, alignment: .leading)
    }
}

struct DetailsList: View {
    @EnvironmentObject var store: Store
    private var p: Palette { store.pal }

    var body: some View {
        if let s = store.snap {
            Section_(title: "Processador")
            Note(t: s.cpuName.trimmingCharacters(in: .whitespaces), color: p.text)
            BarRow(k: "Uso", pct: s.cpuLoad, color: p.indigo, right: Fmt.pct(s.cpuLoad))
            KV(k: "Temperatura", v: Fmt.opt(s.cpuTemp, " °C"), color: p.tempCol(s.cpuTemp))
            KV(k: "Consumo", v: Fmt.opt(s.cpuPower, " W"))
            KV(k: "Clock médio", v: String(format: "%.2f GHz", Double(s.cpuMhz) / 1000))

            if !s.cores.isEmpty {
                Section_(title: "Threads (\(s.cores.count))")
                let rows = stride(from: 0, to: s.cores.count, by: 2).map { Array(s.cores[$0..<min($0 + 2, s.cores.count)]) }
                ForEach(rows.indices, id: \.self) { r in
                    HStack(alignment: .top, spacing: 16) {
                        ForEach(rows[r].indices, id: \.self) { k in
                            BarRow(k: "T\(r * 2 + k)", pct: rows[r][k], color: p.indigo, right: Fmt.pct(rows[r][k]))
                        }
                        if rows[r].count == 1 { Color.clear.frame(maxWidth: .infinity) }
                    }
                }
            }

            Section_(title: "Placa de vídeo")
            Note(t: s.gpuName.trimmingCharacters(in: .whitespaces).isEmpty ? "GPU" : s.gpuName.trimmingCharacters(in: .whitespaces), color: p.text)
            BarRow(k: "Uso", pct: s.gpuLoad ?? 0, color: p.green, right: Fmt.opt(s.gpuLoad, "%"))
            KV(k: "Temperatura", v: Fmt.opt(s.gpuTemp, " °C"), color: p.tempCol(s.gpuTemp))
            if let h = s.gpuHotspot { KV(k: "Hotspot", v: Fmt.opt(h, " °C"), color: p.tempCol(h)) }
            KV(k: "Consumo", v: Fmt.opt(s.gpuPower, " W"))
            if let c = s.gpuClock { KV(k: "Clock", v: String(format: "%.0f MHz", c)) }
            if let f = s.gpuFan { KV(k: "Ventoinha", v: String(format: "%.0f%%", f)) }
            if let u = s.vramUsed, let t = s.vramTotal, t > 0 {
                BarRow(k: "VRAM", pct: u * 100 / t, color: p.green, right: "\(Fmt.gb(u)) / \(Fmt.gb(t)) GB")
            }

            if !s.vrBatteries.isEmpty {
                Section_(title: "SteamVR")
                ForEach(s.vrBatteries) { b in
                    BarRow(k: b.charging ? "\(b.name) · carregando" : b.name, pct: b.pct,
                           color: b.pct <= 15 ? p.red : (b.pct <= 30 ? p.amber : p.green), right: Fmt.pct(b.pct))
                }
            }

            Section_(title: "Memória")
            BarRow(k: "RAM", pct: s.ramPct, color: p.amber, right: "\(Fmt.gb(s.ramUsed)) / \(Fmt.gb(s.ramTotal)) GB")

            if !s.disks.isEmpty {
                Section_(title: "Discos")
                ForEach(s.disks) { d in
                    let pct = d.total > 0 ? d.used * 100 / d.total : 0
                    BarRow(k: d.name, pct: pct, color: pct >= 90 ? p.red : p.cyan, right: "\(Fmt.gb(d.used)) / \(Fmt.gb(d.total)) GB")
                }
            }

            if !s.fans.isEmpty {
                Section_(title: "Ventoinhas")
                ForEach(s.fans) { f in KV(k: f.name, v: String(format: "%.0f rpm", f.rpm)) }
            }

            Section_(title: "Rede e sistema")
            KV(k: "Download", v: Fmt.rate(s.netRx), color: p.cyan)
            KV(k: "Upload", v: Fmt.rate(s.netTx), color: p.cyan)
            KV(k: "Ligado há", v: Fmt.uptime(s.uptime))

            if !s.alerts.isEmpty {
                Section_(title: "Alertas")
                ForEach(s.alerts, id: \.self) { Note(t: "⚠ \($0)", color: p.red) }
            }
        } else {
            Note(t: store.live)
        }
    }
}

struct DeviceList: View {
    @EnvironmentObject var store: Store
    private var p: Palette { store.pal }

    var body: some View {
        let d = store.device
        let num: (String) -> Double? = { (d[$0] as? NSNumber)?.doubleValue }

        Section_(title: (d["name"] as? String) ?? DeviceInfo.name())
        if let m = d["x_model"] as? String { KV(k: "Modelo", v: m) }
        if let o = d["x_os"] as? String { KV(k: "Sistema", v: o) }
        if let u = num("uptime") { KV(k: "Ligado há", v: Fmt.uptime(Int64(u))) }

        Section_(title: "Energia")
        if let b = num("battery") {
            let charging = d["charging"] as? Bool ?? false
            BarRow(k: "Bateria", pct: b, color: b <= 15 ? p.red : (b <= 30 ? p.orange : p.green),
                   right: Fmt.pct(b) + (charging ? " · carregando" : ""))
        } else {
            KV(k: "Bateria", v: "indisponível")
        }
        if let lp = d["x_low_power"] as? Bool { KV(k: "Economia de energia", v: lp ? "ligada" : "desligada", color: lp ? p.yellow : nil) }
        if let t = num("thermal") {
            let (txt, col): (String, Color) = {
                switch Int(t) {
                case 0: return ("normal", p.green)
                case 1: return ("morno", p.green)
                case 2: return ("quente", p.yellow)
                case 3: return ("muito quente", p.orange)
                default: return ("crítico", p.red)
                }
            }()
            KV(k: "Aquecimento", v: txt, color: col)
        }

        Section_(title: "Processador")
        if let c = num("x_cores") { KV(k: "Núcleos ativos", v: "\(Int(c))") }
        if let l = num("x_cpu_load") { BarRow(k: "Uso", pct: l, color: p.indigo, right: Fmt.pct(l)) }

        Section_(title: "Memória e armazenamento")
        if let t = num("ram_total"), let u = num("ram_used") {
            BarRow(k: "Memória", pct: t > 0 ? u * 100 / t : 0, color: p.amber, right: "\(Fmt.gb(u)) / \(Fmt.gb(t)) GB")
        }
        if let t = num("storage_total"), let f = num("storage_free") {
            BarRow(k: "Armazenamento", pct: t > 0 ? (t - f) * 100 / t : 0, color: p.cyan,
                   right: "\(Fmt.gb(f)) GB livres de \(Fmt.gb(t))")
        }

        Section_(title: "Rede")
        if let n = d["x_net_type"] as? String {
            KV(k: "Conexão", v: n + ((d["x_net_expensive"] as? Bool ?? false) ? " · limitada" : ""))
        }
        if let rx = num("x_net_rx"), let tx = num("x_net_tx") {
            KV(k: "Download", v: Fmt.rate(rx), color: p.cyan)
            KV(k: "Upload", v: Fmt.rate(tx), color: p.cyan)
        }

        Section_(title: "Tela")
        if let b = num("x_brightness") { BarRow(k: "Brilho", pct: b, color: p.yellow, right: Fmt.pct(b)) }

        Note(t: store.shareDevice
             ? "Nome, bateria, aquecimento, memória e armazenamento também aparecem no Mark II do PC (dá para desligar em Ajustes). O resto fica só neste aparelho."
             : "Nada está sendo enviado ao PC (ligue em Ajustes).")
        Note(t: "O iOS não deixa apps ler o sinal do Wi-Fi nem a temperatura do processador.", color: p.dim)
    }
}

struct SettingsList: View {
    @EnvironmentObject var store: Store
    @State private var themes = false
    private var p: Palette { store.pal }

    var body: some View {
        Section_(title: "Conexão")
        KV(k: "PC", v: store.snap?.host ?? "—")
        KV(k: "Endereço", v: store.address)
        KV(k: "Situação", v: store.live, color: store.live == "ao vivo" ? p.green : p.muted)

        Section_(title: "Aparência")
        KV(k: "Tema", v: p.name)
        pill("Trocar tema", p.text) { themes = true }

        Section_(title: "Privacidade")
        Toggle("Mostrar a bateria e o status deste aparelho no Mark II do PC", isOn: $store.shareDevice)
            .font(.system(size: 15)).foregroundColor(p.text).tint(p.amber)
        Note(t: "O app só lê os números do PC; nunca envia comandos.")

        Section_(title: "Sair")
        pill("Desconectar deste PC", p.red) { store.forget() }
        let v = Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "?"
        Note(t: "Mark II para iPhone v\(v)", color: p.dim).confirmationDialog("Tema", isPresented: $themes) { themeButtons(store) }
    }

    private func pill(_ title: String, _ color: Color, _ action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Text(title).foregroundColor(color).padding(.horizontal, 22).padding(.vertical, 10)
                .background(p.panel2).cornerRadius(20)
        }
        .padding(.vertical, 4)
    }
}
