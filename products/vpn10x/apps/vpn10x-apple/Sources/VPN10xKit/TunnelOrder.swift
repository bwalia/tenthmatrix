import Foundation

/// What the tunnel extension needs to open sessions by itself: where, as whom
/// and to which network.
///
/// This is all that is kept in the system's VPN preferences. The secrets are in
/// the keychain, where the extension reads them.
public struct TunnelOrder: Codable, Sendable, Equatable {
    public static let providerConfigurationKey = "tunnel-order"

    public let controlPlane: URL
    public let email: String
    public let networkId: UUID
    public let networkName: String

    public init(controlPlane: URL, email: String, networkId: UUID, networkName: String) {
        self.controlPlane = controlPlane
        self.email = email
        self.networkId = networkId
        self.networkName = networkName
    }

    public func encoded() throws -> Data { try Wire.encoder().encode(self) }

    public static func decode(from data: Data) throws -> TunnelOrder {
        try Wire.decoder().decode(TunnelOrder.self, from: data)
    }
}

/// Why access ended or could not start, in a form that survives the trip from
/// the extension to the app: the system passes on an `NSError`'s own
/// description and nothing else.
public enum AccessError {
    public static let domain = "io.vpn10x.access"

    public static func make(_ error: Error) -> NSError {
        var status = 0
        if case ControlPlaneClient.ClientError.http(let code, _) = error { status = code }
        if case ControlPlaneClient.ClientError.notSignedIn = error { status = 401 }
        return NSError(
            domain: domain, code: status,
            userInfo: [NSLocalizedDescriptionKey: describe(error, status: status)]
        )
    }

    /// The network, or the server having a moment: worth trying again.
    public static func isTemporary(_ error: Error) -> Bool {
        if case ControlPlaneClient.ClientError.http(let status, _) = error {
            return status >= 500 || status == 429
        }
        return error is URLError
    }

    static func describe(_ error: Error, status: Int) -> String {
        switch status {
        case 401:
            return "Your sign-in has ended. Sign in again."
        case 403:
            // The control plane answers every refusal alike and keeps the
            // reason in its audit log, so name the possibilities.
            return """
                Access denied. Your account or role may not allow this network, or this device \
                was revoked or doesn't meet its requirements. Your administrator can see why.
                """
        default:
            return error.localizedDescription
        }
    }
}

/// Opens and ends sessions. The app and the extension both use it, so a tunnel
/// renewed in the background is made exactly as the first one was.
public struct SessionService: Sendable {
    public let order: TunnelOrder
    private let client: ControlPlaneClient
    private let keychain: Keychain

    public init(order: TunnelOrder, keychain: Keychain) {
        self.order = order
        self.keychain = keychain
        self.client = ControlPlaneClient(
            baseURL: order.controlPlane, accessToken: keychain.get(.accessToken)
        )
    }

    /// `avoiding` is the public key of a gateway that stopped answering; the
    /// control plane gives another if it can.
    public func open(avoiding gateway: String? = nil) async throws -> TunnelRequest {
        let keypair = try keychain.wireguardKeypair(owner: order.email)
        let posture = Posture.collect()
        // Registering again keeps the device's record current; it is the same
        // device for as long as its key is the same.
        let registered = try await client.registerDevice(
            RegisterDeviceRequest(
                name: await DeviceInfo.name,
                platform: DeviceInfo.platform,
                osVersion: await DeviceInfo.osVersion,
                agentVersion: Bundle.main.shortVersion,
                wireguardPublicKey: keypair.publicKey,
                posture: posture
            )
        )
        let created = try await client.createSession(
            CreateSessionRequest(networkId: order.networkId, deviceId: registered.device.id, posture: posture, avoidGateway: gateway)
        )
        return try TunnelRequest(
            config: created.wireguard,
            privateKey: keypair.privateKey,
            networkName: order.networkName,
            sessionId: created.session.id,
            expiresAt: created.session.expiresAt
        )
    }

    /// The gateway forgets this device now rather than when the session runs
    /// out. Best effort: being offline must not stop anyone disconnecting.
    public func end(_ request: TunnelRequest) async {
        guard let id = request.sessionId else { return }
        try? await client.deleteSession(id: id)
    }
}
