import SwiftUI

struct ContentView: View {
    @EnvironmentObject var store: Store

    var body: some View {
        ZStack {
            T.bg.ignoresSafeArea()
            if store.paired { Dashboard() } else { PairView() }
        }
    }
}

// MARK: - pairing

struct PairView: View {
    @EnvironmentObject var store: Store
    @State private var pin = ""

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                Text("Mark II").font(.system(size: 34, weight: .bold)).foregroundColor(T.text)
                Text("Veja o seu PC pelo iPhone, na mesma rede Wi-Fi.").foregroundColor(T.muted)

                card {
                    Text("1. No PC, abra Configurações do Mark II e ligue \"Permitir o app Mark II na rede local\".")
                    Text("2. Digite o endereço que ele mostra e o PIN de 6 dígitos.")
                }

                field("Endereço do PC", text: $store.address, placeholder: "192.168.0.10", keyboard: .numbersAndPunctuation)
                field("PIN", text: $pin, placeholder: "123456", keyboard: .numberPad)

                if let e = store.error {
                    Text(e).foregroundColor(T.red).font(.callout)
                }

                Button {
                    Task { await store.pair(pin: pin) }
                } label: {
                    HStack {
                        if store.busy { ProgressView().tint(T.bg) }
                        Text(store.busy ? "Conectando…" : "Parear").fontWeight(.semibold)
                    }
                    .frame(maxWidth: .infinity)
                    .padding(.vertical, 14)
                    .background(T.amber)
                    .foregroundColor(T.bg)
                    .cornerRadius(10)
                }
                .disabled(store.busy || store.address.isEmpty || pin.count != 6)
                .opacity(store.busy || store.address.isEmpty || pin.count != 6 ? 0.5 : 1)
            }
            .padding(20)
        }
    }

    private func card<C: View>(@ViewBuilder _ c: () -> C) -> some View {
        VStack(alignment: .leading, spacing: 8) { c() }
            .font(.callout)
            .foregroundColor(T.muted)
            .padding(14)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(T.panel)
            .overlay(RoundedRectangle(cornerRadius: 10).stroke(T.line))
            .cornerRadius(10)
    }

    private func field(_ title: String, text: Binding<String>, placeholder: String, keyboard: UIKeyboardType) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(title).font(.footnote).foregroundColor(T.muted)
            TextField(placeholder, text: text)
                .keyboardType(keyboard)
                .autocorrectionDisabled()
                .textInputAutocapitalization(.never)
                .padding(12)
                .background(T.panel2)
                .overlay(RoundedRectangle(cornerRadius: 8).stroke(T.line))
                .cornerRadius(8)
                .foregroundColor(T.text)
        }
    }
}

// MARK: - dashboard

struct Dashboard: View {
    @EnvironmentObject var store: Store

    var body: some View {
        ScrollView {
            VStack(spacing: 12) {
                header
                if let s = store.snap {
                    ForEach(s.alerts, id: \.self) { a in
                        Text("⚠ \(a)")
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .padding(12)
                            .background(T.red.opacity(0.12))
                            .overlay(RoundedRectangle(cornerRadius: 10).stroke(T.red.opacity(0.5)))
                            .cornerRadius(10)
                            .foregroundColor(T.red)
                    }
                    cpu(s)
                    gpu(s)
                    ram(s)
                    if !s.fans.isEmpty { fans(s) }
                    if !s.disks.isEmpty { disks(s) }
                } else {
                    ProgressView().tint(T.amber).padding(.top, 40)
                }
                if let e = store.error {
                    Text(e).font(.footnote).foregroundColor(T.orange)
                }
            }
            .padding(16)
        }
    }

    private var header: some View {
        HStack {
            VStack(alignment: .leading, spacing: 2) {
                Text(store.snap?.host.isEmpty == false ? store.snap!.host : "Mark II")
                    .font(.title2.weight(.bold)).foregroundColor(T.text)
                Text(store.error == nil ? "● ao vivo" : "○ sem conexão")
                    .font(.footnote).foregroundColor(store.error == nil ? T.green : T.orange)
            }
            Spacer()
            Button("Desparear") { store.forget() }
                .font(.footnote).foregroundColor(T.muted)
        }
    }

    private func cpu(_ s: Snap) -> some View {
        Panel(title: "CPU", subtitle: s.cpuName, accent: T.indigo) {
            Meter(label: "Carga", pct: s.cpuLoad, text: String(format: "%.0f%%", s.cpuLoad), color: T.indigo)
            Stats([
                ("Temperatura", s.cpuTemp.map { String(format: "%.0f °C", $0) }),
                ("Potência", s.cpuPower.map { String(format: "%.0f W", $0) }),
                ("Clock", s.cpuMhz > 0 ? "\(s.cpuMhz) MHz" : nil),
            ])
            if !s.cores.isEmpty {
                HStack(alignment: .bottom, spacing: 3) {
                    ForEach(Array(s.cores.enumerated()), id: \.offset) { _, v in
                        RoundedRectangle(cornerRadius: 2).fill(T.indigo)
                            .frame(height: max(3, 40 * v / 100)).frame(maxWidth: .infinity)
                    }
                }
                .frame(height: 40, alignment: .bottom)
            }
        }
    }

    private func gpu(_ s: Snap) -> some View {
        Panel(title: "GPU", subtitle: s.gpuName, accent: T.green) {
            if let l = s.gpuLoad {
                Meter(label: "Carga", pct: l, text: String(format: "%.0f%%", l), color: T.green)
            }
            Stats([
                ("Temperatura", s.gpuTemp.map { String(format: "%.0f °C", $0) }),
                ("Hot spot", s.gpuHotspot.map { String(format: "%.0f °C", $0) }),
                ("Potência", s.gpuPower.map { String(format: "%.0f W", $0) }),
                ("Clock", s.gpuClock.map { String(format: "%.0f MHz", $0) }),
                ("Ventoinha", s.gpuFan.map { String(format: "%.0f%%", $0) }),
            ])
            if let u = s.vramUsed, let t = s.vramTotal, t > 0 {
                Meter(label: "VRAM", pct: u * 100 / t, text: "\(bytes(u)) / \(bytes(t))", color: T.green)
            }
        }
    }

    private func ram(_ s: Snap) -> some View {
        Panel(title: "Memória", subtitle: "", accent: T.cyan) {
            Meter(label: "Em uso", pct: s.ramPct, text: "\(bytes(s.ramUsed)) / \(bytes(s.ramTotal))", color: T.cyan)
            Stats([("Rede ↓", rate(s.netRx)), ("Rede ↑", rate(s.netTx))])
        }
    }

    private func fans(_ s: Snap) -> some View {
        Panel(title: "Ventoinhas", subtitle: "", accent: T.amber) {
            Stats(s.fans.map { ($0.name, String(format: "%.0f rpm", $0.rpm)) })
        }
    }

    private func disks(_ s: Snap) -> some View {
        Panel(title: "Discos", subtitle: "", accent: T.orange) {
            ForEach(s.disks) { d in
                Meter(label: d.name, pct: d.total > 0 ? d.used * 100 / d.total : 0, text: "\(bytes(d.used)) / \(bytes(d.total))", color: T.orange)
            }
        }
    }

    private func bytes(_ v: Double) -> String {
        ByteCountFormatter.string(fromByteCount: Int64(v), countStyle: .binary)
    }

    private func rate(_ v: Double) -> String {
        ByteCountFormatter.string(fromByteCount: Int64(v), countStyle: .binary) + "/s"
    }
}

// MARK: - pieces

struct Panel<C: View>: View {
    let title: String
    let subtitle: String
    let accent: Color
    @ViewBuilder let content: () -> C

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 8) {
                RoundedRectangle(cornerRadius: 2).fill(accent).frame(width: 4, height: 16)
                Text(title).font(.headline).foregroundColor(T.text)
                Spacer()
            }
            if !subtitle.isEmpty {
                Text(subtitle).font(.caption).foregroundColor(T.muted).lineLimit(2)
            }
            content()
        }
        .padding(14)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(T.panel)
        .overlay(RoundedRectangle(cornerRadius: 12).stroke(T.line))
        .cornerRadius(12)
    }
}

struct Meter: View {
    let label: String
    let pct: Double
    let text: String
    let color: Color

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack {
                Text(label).font(.footnote).foregroundColor(T.muted)
                Spacer()
                Text(text).font(.footnote.monospacedDigit()).foregroundColor(T.text)
            }
            GeometryReader { g in
                ZStack(alignment: .leading) {
                    Capsule().fill(T.panel2)
                    Capsule().fill(color).frame(width: g.size.width * min(max(pct, 0), 100) / 100)
                }
            }
            .frame(height: 6)
        }
    }
}

struct Stats: View {
    let rows: [(String, String?)]
    init(_ rows: [(String, String?)]) { self.rows = rows }

    var body: some View {
        VStack(spacing: 6) {
            ForEach(Array(rows.enumerated()), id: \.offset) { _, r in
                if let v = r.1 {
                    HStack {
                        Text(r.0).font(.footnote).foregroundColor(T.muted)
                        Spacer()
                        Text(v).font(.footnote.monospacedDigit()).foregroundColor(T.text)
                    }
                }
            }
        }
    }
}
