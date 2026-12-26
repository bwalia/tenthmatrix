import Foundation
import Testing
@testable import VPN10xKit

/// The keychain is where the access token and the device private key live, so a
/// failure to write one is a failure to sign in. It is worth testing directly:
/// the symptom otherwise is a sign-in that returns 200 and then stops, with
/// nothing in the network log to explain it.
@Suite struct KeychainTests {
    private func keychain(accessGroup: String?) -> Keychain {
        Keychain(service: "io.vpn10x.zerotrust.tests.\(UUID().uuidString)", accessGroup: accessGroup)
    }

    @Test func aValueSurvivesBeingWrittenAndReadBack() throws {
        let store = keychain(accessGroup: nil)
        try store.set("a-token", for: .accessToken)
        #expect(store.get(.accessToken) == "a-token")
        store.remove(.accessToken)
        #expect(store.get(.accessToken) == nil)
    }

    @Test func writingTwiceReplacesRatherThanFailing() throws {
        let store = keychain(accessGroup: nil)
        try store.set("first", for: .accessToken)
        try store.set("second", for: .accessToken)
        #expect(store.get(.accessToken) == "second")
        store.remove(.accessToken)
    }

    /// A build without the shared-access-group entitlement — a simulator
    /// preview, a unit test bundle — must still be able to store a token. This
    /// is the case that silently broke sign-in.
    @Test func anUnentitledAccessGroupFallsBackRatherThanThrowing() throws {
        let store = keychain(accessGroup: "io.vpn10x.zerotrust")
        try store.set("a-token", for: .accessToken)
        #expect(store.get(.accessToken) == "a-token")
        store.remove(.accessToken)
    }

    @Test func aKeypairIsGeneratedOnceAndThenReused() throws {
        let store = keychain(accessGroup: nil)
        let first = try store.wireguardKeypair(owner: "asha@example.com")
        let second = try store.wireguardKeypair(owner: "Asha@Example.com")
        #expect(first.privateKey == second.privateKey)
        #expect(first.publicKey == second.publicKey)
    }

    /// The control plane refuses a key registered to somebody else.
    @Test func twoPeopleOnOneDeviceHaveDifferentKeys() throws {
        let store = keychain(accessGroup: nil)
        let asha = try store.wireguardKeypair(owner: "asha@example.com")
        let ben = try store.wireguardKeypair(owner: "ben@example.com")
        #expect(asha.publicKey != ben.publicKey)
    }

    @Test func theKeyFromAnEarlierVersionIsKeptByOnePerson() throws {
        let store = keychain(accessGroup: nil)
        let earlier = WireGuardKeypair()
        try store.set(earlier.privateKey, for: .wireguardPrivateKey)
        #expect(try store.wireguardKeypair(owner: "asha@example.com").publicKey == earlier.publicKey)
        #expect(try store.wireguardKeypair(owner: "ben@example.com").publicKey != earlier.publicKey)
        #expect(store.get(.wireguardPrivateKey) == nil)
    }
}
