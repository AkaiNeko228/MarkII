import SwiftUI

@main
struct MarkIIApp: App {
    @StateObject private var store = Store()
    @Environment(\.scenePhase) private var phase

    var body: some Scene {
        WindowGroup {
            ContentView()
                .environmentObject(store)
                .preferredColorScheme(.dark)
                .onChange(of: phase) { p in
                    // nothing keeps running once the app leaves the screen
                    if p == .active { store.start() } else { store.stop() }
                }
                .onAppear { store.start() }
        }
    }
}
