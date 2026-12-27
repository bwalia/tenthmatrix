import Foundation
import NetworkExtension
import VPN10xKit

/// Owns the system VPN configuration and the tunnel's lifecycle.
///
/// The app does not start a tunnel directly; it installs a configuration into
/// the system's VPN preferences and asks the system to start it. That
/// indirection is the reason a tunnel can come back after a reboot without the
/// app being opened, and the reason the user sees a system prompt the first
/// time rather than the app quietly gaining the ability to see their traffic.
@MainActor
public final class TunnelController {
    public enum ControllerError: Error, LocalizedError {
        case noManager
        case unavailableOnSimulator

        public var errorDescription: String? {
            switch self {
            case .noManager:
                return "The VPN configuration has not been installed yet."
            case .unavailableOnSimulator:
                return """
                    A tunnel cannot run on a simulator: the Simulator does not \
                    implement Network Extensions. Everything up to this point \
                    is real — sign-in, device registration, policy evaluation \
                    and the session the gateway just issued. Build to a device \
                    to carry traffic.
                    """
            }
        }
    }

    /// Whether a tunnel could run here at all.
    ///
    /// Not a build flag: a packet tunnel cannot work on a simulator whichever
    /// target produced the binary, so the honest test is the environment.
    public static var isSupported: Bool {
        #if targetEnvironment(simulator)
        return false
        #else
        return true
        #endif
    }

    /// The extension embedded in this app: `io.vpn10x.zerotrust.ios.tunnel` in
    /// the iOS app, `io.vpn10x.zerotrust.mac.tunnel` in the Mac app. Derived
    /// rather than written twice, because Apple requires an extension's
    /// identifier to extend its app's, and a mismatch fails at start with
    /// nothing more helpful than "permission denied".
    private let tunnelBundleIdentifier = (Bundle.main.bundleIdentifier ?? "io.vpn10x.zerotrust.ios") + ".tunnel"
    private var manager: NETunnelProviderManager?

    public init() {}

    /// The system's view of the tunnel, which is the only view that counts.
    public var status: NEVPNStatus {
        manager?.connection.status ?? .invalid
    }

    public func load() async throws {
        guard TunnelController.isSupported else { return }
        let managers = try await NETunnelProviderManager.loadAllFromPreferences()
        manager = managers.first
    }

    /// Install or update the configuration, then start it with a session that
    /// is already open.
    ///
    /// The configuration stays installed and holds no secret, so the tunnel can
    /// also be started from Settings. The device's private key travels only in
    /// the start options, which the system hands over and does not store.
    public func start(order: TunnelOrder, first: TunnelRequest) async throws {
        guard TunnelController.isSupported else {
            throw ControllerError.unavailableOnSimulator
        }
        let manager = try await existingOrNewManager()

        let proto = NETunnelProviderProtocol()
        proto.providerBundleIdentifier = tunnelBundleIdentifier
        // Shown in Settings › VPN. It has to be non-empty or the configuration
        // is rejected without explanation.
        proto.serverAddress = order.controlPlane.host ?? "VPN10x"
        proto.providerConfiguration = [
            TunnelOrder.providerConfigurationKey: try order.encoded()
        ]

        manager.protocolConfiguration = proto
        manager.localizedDescription = "VPN10x"
        manager.isEnabled = true
        // Deliberately not enabling on-demand. A VPN that reconnects itself
        // whenever the phone sees a network is a decision for an administrator
        // pushing a profile, not a default this app should take on a user's
        // behalf.
        manager.isOnDemandEnabled = false

        try await manager.saveToPreferences()
        // Reload after saving: the saved object is stale and starting from it
        // fails with a permission error that reads like an entitlement problem.
        try await manager.loadFromPreferences()

        guard let session = manager.connection as? NETunnelProviderSession else {
            throw ControllerError.noManager
        }
        try session.startTunnel(options: [TunnelRequest.startOption: try first.encoded() as NSData])
        self.manager = manager
    }

    /// Stop the tunnel and wait for it to finish, because the extension ends
    /// the session on the control plane on its way out.
    public func stop() async {
        guard let manager, status != .disconnected, status != .invalid else { return }
        manager.connection.stopVPNTunnel()
        for _ in 0..<50 where status != .disconnected && status != .invalid {
            try? await Task.sleep(for: .milliseconds(100))
        }
    }

    /// After signing out there is nobody for the tunnel to connect as.
    public func forget() async {
        try? await manager?.removeFromPreferences()
        manager = nil
    }

    /// Why the tunnel last stopped, when it was not asked to.
    public func lastError() async -> Error? {
        guard let connection = manager?.connection else { return nil }
        return await withCheckedContinuation { done in
            connection.fetchLastDisconnectError { done.resume(returning: $0) }
        }
    }

    private func existingOrNewManager() async throws -> NETunnelProviderManager {
        if let manager { return manager }
        let managers = try await NETunnelProviderManager.loadAllFromPreferences()
        return managers.first ?? NETunnelProviderManager()
    }
}

extension NEVPNStatus {
    public var label: String {
        switch self {
        case .invalid: return "Not installed"
        case .disconnected: return "Disconnected"
        case .connecting: return "Connecting"
        case .connected: return "Connected"
        case .reasserting: return "Reconnecting"
        case .disconnecting: return "Disconnecting"
        @unknown default: return "Unknown"
        }
    }

    public var isBusy: Bool {
        self == .connecting || self == .disconnecting || self == .reasserting
    }
}
