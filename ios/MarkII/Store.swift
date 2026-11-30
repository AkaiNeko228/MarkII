import Foundation
import SwiftUI

@MainActor
final class Store: ObservableObject {
    @Published var address: String = UserDefaults.standard.string(forKey: "address") ?? ""
    @Published var token: String? = Keychain.get("token")
    @Published var snap: Snap?
    /// Message for the pairing screen.
    @Published var error: String?
    @Published var busy = false
    /// "ao vivo", "reconectando…" or "sem conexão…", shown in the panel header.
    @Published var live = "conectando…"
    /// Last CPU loads, oldest first (30 samples).
    @Published var hist: [Double] = []
    /// What this iPhone last told the PC about itself.
    @Published var device: [String: Any] = [:]
    @Published var themeKey: String = UserDefaults.standard.string(forKey: "theme") ?? "grafite" {
        didSet { UserDefaults.standard.set(themeKey, forKey: "theme") }
    }
    @Published var shareDevice: Bool = UserDefaults.standard.object(forKey: "share_device") as? Bool ?? true {
        didSet { UserDefaults.standard.set(shareDevice, forKey: "share_device") }
    }
    private var task: Task<Void, Never>?

    var paired: Bool { token != nil }
    var pal: Palette { Themes.get(themeKey) }

    func pair(pin: String) async {
        busy = true
        error = nil
        defer { busy = false }
        do {
            _ = try await Api.hello(address)
            let t = try await Api.pair(address, pin: pin, device: DeviceInfo.name())
            Keychain.set("token", t)
            UserDefaults.standard.set(address, forKey: "address")
            token = t
            live = "conectando…"
            start()
        } catch {
            self.error = Self.text(error)
        }
    }

    func forget() {
        stop()
        Keychain.remove("token")
        token = nil
        snap = nil
        hist = []
        error = nil
    }

    /// Polls about once a second while the app is in front.
    func start() {
        guard task == nil, let token else { return }
        task = Task { [weak self] in
            var fails = 0
            while !Task.isCancelled {
                guard let self else { return }
                let me = DeviceInfo.collect()
                do {
                    let s = try await Api.snapshot(self.address, token: token, device: self.shareDevice ? DeviceInfo.payload(me) : nil)
                    self.snap = s
                    self.hist.append(s.cpuLoad)
                    if self.hist.count > 30 { self.hist.removeFirst(self.hist.count - 30) }
                    self.live = "ao vivo"
                    fails = 0
                } catch {
                    if let f = error as? Api.Failure, f.code == 401 || f.code == 403 {
                        self.forget()
                        self.error = "O PC removeu este aparelho. Pareie de novo com o PIN."
                        return
                    }
                    fails += 1
                    self.live = fails > 2 ? "sem conexão com o PC (o Mark II está aberto?)" : "reconectando…"
                }
                self.device = me
                try? await Task.sleep(nanoseconds: 1_000_000_000)
            }
        }
    }

    func stop() {
        task?.cancel()
        task = nil
    }

    private static func text(_ e: Error) -> String {
        if let f = e as? Api.Failure { return f.message }
        if (e as? URLError)?.code == .timedOut { return "Não achei o Mark II nesse endereço. Ele está aberto, com a opção ligada, na mesma rede?" }
        return e.localizedDescription
    }
}
