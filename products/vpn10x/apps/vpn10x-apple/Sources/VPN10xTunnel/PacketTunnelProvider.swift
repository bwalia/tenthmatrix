import Foundation
import NetworkExtension
import VPN10xKit
import WireGuardKit
import os

/// The packet tunnel, and keeping it up.
///
/// This runs in its own process, started by the system — sometimes while the
/// screen is locked, sometimes long after the app was last open. The app is
/// suspended most of the time, so what has to happen later happens here:
/// renewing a session before it expires, and moving to another gateway when
/// this one stops answering.
final class PacketTunnelProvider: NEPacketTunnelProvider {
    private lazy var adapter = WireGuardAdapter(with: self) { [log] level, message in
        log.log(level: level == .verbose ? .debug : .info, "\(message, privacy: .public)")
    }
    private let log = Logger(
        subsystem: Bundle.main.bundleIdentifier ?? "io.vpn10x.zerotrust.tunnel", category: "tunnel"
    )
    private let shared = SharedStore()
    private var sessions: SessionService?
    private var current: TunnelRequest?
    private var keeper: Task<Void, Never>?

    override func startTunnel(options: [String: NSObject]?) async throws {
        do {
            guard let proto = protocolConfiguration as? NETunnelProviderProtocol,
                  let encoded = proto.providerConfiguration?[TunnelOrder.providerConfigurationKey] as? Data
            else { throw TunnelError.noConfiguration }
            let order = try TunnelOrder.decode(from: encoded)
            let sessions = SessionService(order: order, keychain: Keychain(accessGroup: "io.vpn10x.zerotrust"))
            self.sessions = sessions

            // The app opens the first session when someone presses Connect.
            // Started any other way, there is only this process to do it.
            let request: TunnelRequest
            if let first = options?[TunnelRequest.startOption] as? Data {
                request = try TunnelRequest.decode(from: first)
            } else {
                request = try await sessions.open()
            }
            try await start(request)
            remember(request)
            keeper = Task { [weak self] in await self?.keep(request) }
        } catch {
            log.error("could not start: \(error.localizedDescription, privacy: .public)")
            throw AccessError.make(error)
        }
    }

    override func stopTunnel(with reason: NEProviderStopReason) async {
        log.info("stopping: \(reason.rawValue)")
        keeper?.cancel()
        await keeper?.value
        await withCheckedContinuation { done in adapter.stop { _ in done.resume() } }
        shared.tunnelState = nil
        if let current, let sessions {
            // The system allows a few seconds here and no more.
            await withTaskGroup(of: Void.self) { group in
                group.addTask { await sessions.end(current) }
                group.addTask { try? await Task.sleep(for: .seconds(3)) }
                _ = await group.next()
                group.cancelAll()
            }
        }
        current = nil
    }

    /// Runs for as long as the tunnel does.
    private func keep(_ first: TunnelRequest) async {
        var request = first
        var connectedAt = Date()
        var attempt = 0
        var stall = Stall()
        while !Task.isCancelled {
            let statistics = await statistics()
            let handshake = statistics.lastHandshake
            // Shown as "Reconnecting" until the gateway has answered.
            if handshake != nil {
                attempt = 0
                if reasserting { reasserting = false }
            }
            var next = TunnelHealth.next(
                now: Date(), connectedAt: connectedAt, lastHandshake: handshake, expiresAt: request.expiresAt
            )
            if next == .keep, handshake != nil,
               stall.check(now: Date(), received: statistics.received, sent: statistics.sent) {
                next = .reconnect
            }
            if next == .keep {
                try? await Task.sleep(for: .seconds(handshake == nil ? 1 : 10))
                continue
            }

            log.info("replacing the session: \(String(describing: next), privacy: .public)")
            if next == .reconnect { reasserting = true }
            var settled = false
            do {
                guard let sessions else { return }
                let replacement = try await sessions.open(
                    avoiding: next == .reconnect ? request.config.peerPublicKey : nil
                )
                try await update(replacement)
                remember(replacement)
                request = replacement
                connectedAt = Date()
                stall = Stall()
                settled = next == .renew
            } catch {
                if Task.isCancelled { return }
                guard AccessError.isTemporary(error) else {
                    log.error("access ended: \(error.localizedDescription, privacy: .public)")
                    cancelTunnelWithError(AccessError.make(error))
                    return
                }
            }
            // After a failure, or when replacing a silent gateway, later tries
            // are further apart.
            if !settled {
                try? await Task.sleep(for: .seconds(TunnelHealth.backoff(attempt: attempt)))
                attempt += 1
            }
        }
    }

    private func remember(_ request: TunnelRequest) {
        current = request
        shared.tunnelState = TunnelState(
            networkName: request.networkName,
            assignedIp: request.config.interfaceAddress,
            expiresAt: request.expiresAt
        )
    }

    private func start(_ request: TunnelRequest) async throws {
        let configuration = try request.wireGuardConfiguration()
        try await withCheckedThrowingContinuation { (done: CheckedContinuation<Void, Error>) in
            adapter.start(tunnelConfiguration: configuration) { error in
                if let error { done.resume(throwing: TunnelError.wireGuard(String(describing: error))) } else { done.resume() }
            }
        }
    }

    private func update(_ request: TunnelRequest) async throws {
        let configuration = try request.wireGuardConfiguration()
        try await withCheckedThrowingContinuation { (done: CheckedContinuation<Void, Error>) in
            adapter.update(tunnelConfiguration: configuration) { error in
                if let error { done.resume(throwing: TunnelError.wireGuard(String(describing: error))) } else { done.resume() }
            }
        }
    }

    private func statistics() async -> TunnelStatistics {
        await withCheckedContinuation { done in
            adapter.getRuntimeConfiguration { done.resume(returning: TunnelStatistics(runtimeConfiguration: $0 ?? "")) }
        }
    }

    enum TunnelError: Error, LocalizedError {
        case noConfiguration
        case wireGuard(String)

        var errorDescription: String? {
            switch self {
            case .noConfiguration: return "Open VPN10x and connect once to finish setting up."
            case .wireGuard(let detail): return "The tunnel could not start: \(detail)"
            }
        }
    }
}
