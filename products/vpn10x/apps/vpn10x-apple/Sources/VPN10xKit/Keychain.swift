import Foundation

/// Storage for the two secrets this app holds: the control-plane access token
/// and the device's WireGuard private key.
///
/// Both live in the keychain rather than `UserDefaults`, and in a shared access
/// group, because the tunnel extension is a separate process and needs the
/// private key. The app group container would also be shared, but it is an
/// ordinary directory: readable by anything that can read the container, and
/// backed up. The keychain is neither.
///
/// `kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly` is the accessibility
/// class. The tunnel has to be able to start on demand while the screen is
/// locked, so `WhenUnlocked` is not usable; `ThisDeviceOnly` keeps the item out
/// of backups and off any other device.
public struct Keychain: Sendable {
    public enum Item: String, Sendable {
        case accessToken = "control-plane-access-token"
        case wireguardPrivateKey = "wireguard-private-key"
    }

    public enum KeychainError: Error, LocalizedError {
        case unexpectedStatus(OSStatus)

        public var errorDescription: String? {
            switch self {
            case .unexpectedStatus(let status):
                let message = SecCopyErrorMessageString(status, nil) as String?
                return "Keychain error \(status): \(message ?? "unknown")"
            }
        }
    }

    private let service: String
    private let accessGroup: String?

    public init(service: String = "io.vpn10x.zerotrust", accessGroup: String? = nil) {
        self.service = service
        self.accessGroup = accessGroup
    }

    private func query(for account: String) -> [String: Any] {
        var query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: account,
            // On macOS, access groups only exist in the data protection
            // keychain; the legacy file keychain ignores them and prompts.
            // iOS has only the one keychain and ignores the flag.
            kSecUseDataProtectionKeychain as String: true,
        ]
        if let accessGroup {
            query[kSecAttrAccessGroup as String] = accessGroup
        }
        return query
    }

    public func set(_ value: String, for item: Item) throws { try set(value, account: item.rawValue) }
    public func get(_ item: Item) -> String? { get(account: item.rawValue) }
    public func remove(_ item: Item) { remove(account: item.rawValue) }

    private func set(_ value: String, account: String) throws {
        // Delete first rather than branching on whether it exists: SecItemAdd
        // and SecItemUpdate take different attribute sets, and getting that
        // wrong fails in ways that look like the value was written.
        SecItemDelete(query(for: account) as CFDictionary)

        var attributes = query(for: account)
        attributes[kSecValueData as String] = Data(value.utf8)
        attributes[kSecAttrAccessible as String] =
            kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly

        var status = SecItemAdd(attributes as CFDictionary, nil)

        // A shared access group needs an entitlement Apple grants against a
        // real App ID. A build that does not carry one — a simulator preview —
        // is refused here rather than at install time. Falling back keeps that
        // build usable; on a device with the entitlement this branch is never
        // reached, and if it somehow were, the extension not finding the key is
        // a visible failure rather than a silent one.
        if status == errSecMissingEntitlement, accessGroup != nil {
            var fallback = attributes
            fallback.removeValue(forKey: kSecAttrAccessGroup as String)
            SecItemDelete(fallback as CFDictionary)
            status = SecItemAdd(fallback as CFDictionary, nil)
        }

        guard status == errSecSuccess else { throw KeychainError.unexpectedStatus(status) }
    }

    private func get(account: String) -> String? {
        var query = query(for: account)
        query[kSecReturnData as String] = true
        query[kSecMatchLimit as String] = kSecMatchLimitOne

        var result: CFTypeRef?
        var status = SecItemCopyMatching(query as CFDictionary, &result)
        if status == errSecMissingEntitlement, accessGroup != nil {
            query.removeValue(forKey: kSecAttrAccessGroup as String)
            status = SecItemCopyMatching(query as CFDictionary, &result)
        }
        guard status == errSecSuccess, let data = result as? Data else { return nil }
        return String(data: data, encoding: .utf8)
    }

    private func remove(account: String) {
        SecItemDelete(query(for: account) as CFDictionary)
        var withoutGroup = query(for: account)
        withoutGroup.removeValue(forKey: kSecAttrAccessGroup as String)
        SecItemDelete(withoutGroup as CFDictionary)
    }

    /// This person's WireGuard key on this device, made on first use.
    ///
    /// One per person, because a key belongs to whoever registered it: two
    /// people sharing an iPad must not present the same one. It outlives
    /// signing out, so signing in again is the same device to the gateway.
    public func wireguardKeypair(owner: String) throws -> WireGuardKeypair {
        let account = "\(Item.wireguardPrivateKey.rawValue)|\(owner.lowercased())"
        if let stored = get(account: account), let pair = WireGuardKeypair(privateKeyBase64: stored) {
            return pair
        }
        // Earlier versions kept a single key; it belongs to whoever is first here.
        let earlier = get(.wireguardPrivateKey).flatMap(WireGuardKeypair.init(privateKeyBase64:))
        let pair = earlier ?? WireGuardKeypair()
        try set(pair.privateKey, account: account)
        remove(.wireguardPrivateKey)
        return pair
    }
}
