import Foundation

/// Decides when a tunnel that says it is up needs replacing. The Android app
/// follows the same rule (`core/Health.kt`).
public enum TunnelHealth {
    public enum Next: Equatable, Sendable {
        case keep, renew, reconnect
    }

    /// With a 25-second keepalive WireGuard shakes hands every two minutes;
    /// past three, nobody is answering.
    static let silence: TimeInterval = 200
    static let firstHandshake: TimeInterval = 25
    static let renewBefore: TimeInterval = 300

    public static func next(now: Date, connectedAt: Date, lastHandshake: Date?, expiresAt: Date) -> Next {
        // A short session is renewed in its last tenth, not at once and for ever.
        let margin = min(renewBefore, expiresAt.timeIntervalSince(connectedAt) / 10)
        if now >= expiresAt.addingTimeInterval(-margin) { return .renew }
        guard let lastHandshake else {
            return now.timeIntervalSince(connectedAt) > firstHandshake ? .reconnect : .keep
        }
        return now.timeIntervalSince(lastHandshake) > silence ? .reconnect : .keep
    }

    /// 2, 4, 8 … 60 seconds, spread out so that a failed gateway's thousands
    /// don't come back together. `spread` is from 0 to 1.
    public static func backoff(attempt: Int, spread: Double = .random(in: 0...1)) -> TimeInterval {
        min(60, pow(2, Double(min(attempt, 5) + 1))) * (0.5 + spread / 2)
    }
}

/// What WireGuard reports about the tunnel.
public struct TunnelStatistics: Equatable, Sendable {
    public let lastHandshake: Date?
    public let received: UInt64
    public let sent: UInt64

    /// From WireGuard's own runtime configuration.
    public init(runtimeConfiguration: String) {
        func total(_ key: String) -> UInt64 {
            runtimeConfiguration.split(whereSeparator: \.isNewline)
                .filter { $0.hasPrefix(key) }
                .compactMap { UInt64($0.dropFirst(key.count)) }
                .max() ?? 0
        }
        let handshake = total("last_handshake_time_sec=")
        lastHandshake = handshake > 0 ? Date(timeIntervalSince1970: TimeInterval(handshake)) : nil
        received = total("rx_bytes=")
        sent = total("tx_bytes=")
    }
}

/// Notices a gateway that has gone while the tunnel is in use, long before the
/// handshakes run out. WireGuard answers data within ten seconds, with an empty
/// packet if there is nothing to say, so data that stays unanswered was lost.
public struct Stall: Sendable {
    /// More than the keepalives sent between two handshakes, which get no answer.
    private static let keepalives: UInt64 = 500
    private static let patience: TimeInterval = 20

    private var received: UInt64?
    private var sentThen: UInt64 = 0
    private var unansweredSince: Date?

    public init() {}

    public mutating func check(now: Date, received: UInt64, sent: UInt64) -> Bool {
        if received != self.received {
            self.received = received
            sentThen = sent
            unansweredSince = nil
        } else if unansweredSince == nil, sent > sentThen + Self.keepalives {
            unansweredSince = now
        }
        guard let unansweredSince else { return false }
        return now.timeIntervalSince(unansweredSince) >= Self.patience
    }
}
