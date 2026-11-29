import Foundation
import SwiftUI

@MainActor
final class Store: ObservableObject {
    @Published var address: String = UserDefaults.standard.string(forKey: "address") ?? ""
    @Published var token: String? = Keychain.get("token")
    @Published var snap: Snap?
    @Published var error: String?
    @Published var busy = false
    private var task: Task<Void, Never>?

    var paired: Bool { token != nil }

    func pair(pin: String) async {
        busy = true
        error = nil
        defer { busy = false }
        do {
            _ = try await Api.hello(address)
            let t = try await Api.pair(address, pin: pin, device: "iPhone")
            Keychain.set("token", t)
            UserDefaults.standard.set(address, forKey: "address")
            token = t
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
        error = nil
    }

    /// Polls about once a second while the app is in front.
    func start() {
        guard task == nil, let token else { return }
        task = Task { [weak self] in
            while !Task.isCancelled {
                guard let self else { return }
                do {
                    let s = try await Api.snapshot(self.address, token: token)
                    self.snap = s
                    self.error = nil
                } catch {
                    if let f = error as? Api.Failure, f.code == 401 || f.code == 403 {
                        self.forget()
                        self.error = "O PC não reconhece mais este iPhone. Pareie de novo."
                        return
                    }
                    self.error = Self.text(error)
                }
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
        if (e as? URLError)?.code == .timedOut { return "O PC não respondeu. Confira o endereço, o Wi-Fi e se o Mark II está aberto." }
        return e.localizedDescription
    }
}
