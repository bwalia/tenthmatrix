import Foundation

/// Everything needed to bring an interface up: the gateway's answer, and the
/// device key that goes with it.
///
/// The app opens the first session, because it has a person in front of it to
/// tell when that fails, and passes this to the extension as a start option.
/// It holds the private key, so it is never written to the system's VPN
/// preferences; the extension opens every later session itself.
///
/// This type deliberately does not mention WireGuardKit. That package links a
/// Go static library with no simulator slice, and keeping it on the far side of
/// this boundary is what lets everything here be tested on a simulator.
public struct TunnelRequest: Codable, Sendable, Equatable {
    public let config: ClientWireGuardConfig
    public let privateKey: String
    public let networkName: String
    public let sessionId: UUID?
    public let expiresAt: Date

    /// The key under which this travels in the tunnel's start options.
    public static let startOption = "tunnel-request"

    public enum ValidationError: Error, LocalizedError, Equatable {
        case missingPrivateKey
        case emptyAllowedIPs
        case emptyEndpoint
        case emptyInterfaceAddress

        public var errorDescription: String? {
            switch self {
            case .missingPrivateKey:
                return "No WireGuard private key for this device."
            case .emptyAllowedIPs:
                // A tunnel with no allowed IPs comes up and routes nothing,
                // which to a user is indistinguishable from a VPN that has
                // broken the network.
                return "The gateway sent no allowed IPs, so the tunnel would carry no traffic."
            case .emptyEndpoint:
                return "The gateway sent no endpoint to connect to."
            case .emptyInterfaceAddress:
                return "The gateway assigned no address to this device."
            }
        }
    }

    public init(
        config: ClientWireGuardConfig,
        privateKey: String,
        networkName: String,
        sessionId: UUID? = nil,
        expiresAt: Date = .distantFuture
    ) throws {
        guard !privateKey.isEmpty else { throw ValidationError.missingPrivateKey }
        guard !config.interfaceAddress.isEmpty else { throw ValidationError.emptyInterfaceAddress }
        guard !config.allowedIps.isEmpty else { throw ValidationError.emptyAllowedIPs }
        guard !config.peerEndpoint.isEmpty else { throw ValidationError.emptyEndpoint }
        self.config = config
        self.privateKey = privateKey
        self.networkName = networkName
        self.sessionId = sessionId
        self.expiresAt = expiresAt
    }

    public func encoded() throws -> Data {
        try Wire.encoder().encode(self)
    }

    public static func decode(from data: Data) throws -> TunnelRequest {
        try Wire.decoder().decode(TunnelRequest.self, from: data)
    }
}
