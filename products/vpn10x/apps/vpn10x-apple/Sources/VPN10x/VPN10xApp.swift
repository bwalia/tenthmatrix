import SwiftUI
import VPN10xKit

@main
struct VPN10xApp: App {
    @State private var model = AppModel()
    @Environment(\.scenePhase) private var scenePhase

    var body: some Scene {
        #if os(macOS)
        // One window: a second copy of the same tunnel controls helps no one.
        Window("VPN10x", id: "main") {
            ContentView()
                .environment(model)
                .task { await model.start() }
                .frame(minWidth: 380, minHeight: 520)
        }
        .defaultSize(width: 420, height: 640)
        .onChange(of: scenePhase) { _, now in
            if now == .active { Task { await model.resume() } }
        }
        #else
        WindowGroup {
            ContentView()
                .environment(model)
                .task { await model.start() }
        }
        .onChange(of: scenePhase) { _, now in
            if now == .active { Task { await model.resume() } }
        }
        #endif

        #if os(macOS)
        // A VPN on a Mac lives in the menu bar: status at a glance, and
        // connect or disconnect without opening the window.
        MenuBarExtra {
            MenuBarContent()
                .environment(model)
        } label: {
            Image(systemName: model.tunnelStatus == .connected ? "lock.shield.fill" : "lock.shield")
        }
        #endif
    }
}

#if os(macOS)
struct MenuBarContent: View {
    @Environment(AppModel.self) private var model
    @Environment(\.openWindow) private var openWindow

    var body: some View {
        Text("VPN10x: \(model.tunnelStatus.label)")
        if let state = model.sessionState, model.tunnelStatus == .connected {
            Text("\(state.networkName) · \(state.assignedIp)")
        }
        Divider()
        if model.phase == .signedIn {
            if model.tunnelStatus == .connected || model.tunnelStatus.isBusy {
                Button("Disconnect") { Task { await model.disconnect() } }
            } else {
                Button("Connect\(model.selectedNetwork.map { " to \($0.name)" } ?? "")") {
                    Task { await model.connect() }
                }
                .disabled(model.busy || model.selectedNetwork == nil)
            }
        }
        Button("Open VPN10x") {
            openWindow(id: "main")
            NSApplication.shared.activate()
        }
        Divider()
        Button("Quit") { NSApplication.shared.terminate(nil) }
            .keyboardShortcut("q")
    }
}
#endif
