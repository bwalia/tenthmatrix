import AuthenticationServices
import Foundation
import NetworkExtension
import Observation
import SwiftUI
import VPN10xKit

/// Everything the UI reads, and the only place that decides what is true.
///
/// The connected/disconnected state is read from `NEVPNStatus` — the system's
/// view — rather than from whether a session was created. Holding a session is
/// not the same as having a tunnel, and the desktop client learned that the
/// expensive way.
@MainActor
@Observable
public final class AppModel {
    public enum Phase: Equatable {
        case loading
        case signedOut
        case signedIn
    }

    public var phase: Phase = .loading
    public var email: String?
    public var networks: [Network] = []
    public var selectedNetwork: Network?
    public var posture: [PostureSignal] = []
    public var tunnelStatus: NEVPNStatus = .invalid
    public var sessionState: TunnelState?
    public var errorMessage: String?
    public var busy = false

    /// Set when this person may use the assistant.
    var assistant: AssistantModel?

    /// What the configured control plane offers; nil until it has answered.
    public var signInMethods: SignInMethods?
    /// Set while OpsAPI waits for the code it emailed.
    public var pendingOpsAPICode: PendingCode?

    public struct PendingCode: Equatable {
        public let challenge: String
        public let email: String
        let opsapiURL: String
    }

    /// The control plane's address as typed. Persisted under the key an MDM's
    /// managed configuration or Settings writes, so either can preset it.
    public var controlPlaneAddress: String {
        didSet {
            UserDefaults.standard.set(controlPlaneAddress, forKey: "control_plane_url")
            signInMethods = nil
        }
    }

    public var postureSummary: String { Posture.summarise(posture) }

    private let keychain = Keychain(accessGroup: AppModel.keychainAccessGroup)
    private let shared = SharedStore()
    private let tunnel = TunnelController()
    private var client: ControlPlaneClient?
    /// True from pressing Disconnect or Sign out, so that the tunnel ending is
    /// not then reported as a failure.
    private var stopping = false
    private var statusObserver: NSObjectProtocol?

    /// Matches the entitlement on both targets. A mismatch shows up as the
    /// extension being unable to read the private key, which is confusing, so
    /// it is written once and shared.
    static let keychainAccessGroup = "io.vpn10x.zerotrust"

    /// Whether the configured control plane is on this machine.
    ///
    /// Mirrors the rule the control plane enforces on itself: it refuses to
    /// serve `/auth/dev/login` unless its own public URL is loopback. Checking
    /// the same thing here means the app never offers a sign-in that cannot
    /// work, and never offers one against a real deployment.
    public var controlPlaneIsLocal: Bool {
        guard let host = controlPlaneURL.host else { return false }
        return ["127.0.0.1", "::1", "localhost"].contains(host)
    }

    public var controlPlaneURL: URL {
        // The default is the loopback address a developer runs the control
        // plane on. A trailing slash keeps relative paths under any prefix.
        let typed = controlPlaneAddress.trimmingCharacters(in: .whitespaces)
        guard !typed.isEmpty, var url = URL(string: typed), url.host != nil else {
            return URL(string: "http://127.0.0.1:8080/")!
        }
        if !url.absoluteString.hasSuffix("/") { url = URL(string: url.absoluteString + "/") ?? url }
        return url
    }

    public init() {
        controlPlaneAddress = UserDefaults.standard.string(forKey: "control_plane_url") ?? ""
        observeTunnelStatus()
    }

    // No deinit removing the observer: the model lives as long as the app, and
    // reaching a main-actor property from a nonisolated deinit is not something
    // to work around for an object that is never torn down.

    // MARK: - Lifecycle

    public func start() async {
        posture = Posture.collect()
        sessionState = shared.tunnelState
        try? await tunnel.load()
        tunnelStatus = tunnel.status

        email = UserDefaults.standard.string(forKey: Self.emailKey)
        guard let token = keychain.get(.accessToken), email != nil else {
            phase = .signedOut
            await refreshSignInMethods()
            return
        }
        client = ControlPlaneClient(baseURL: controlPlaneURL, accessToken: token)
        phase = .signedIn
        await refreshNetworks()
        await refreshAssistant()
    }

    /// Back in the foreground: the extension may have renewed the session, or
    /// lost it, while the app was suspended.
    public func resume() async {
        guard phase == .signedIn else { return }
        tunnelStatus = tunnel.status
        sessionState = shared.tunnelState
        await refreshNetworks()
    }

    private static let emailKey = "signed_in_email"

    /// Ask the control plane which sign-in methods to show.
    public func refreshSignInMethods() async {
        let client = ControlPlaneClient(baseURL: controlPlaneURL)
        do {
            signInMethods = try await client.signInMethods()
        } catch {
            signInMethods = nil
            // Nothing typed yet is a first launch, not a failure worth a red line.
            guard !controlPlaneAddress.isEmpty else { return }
            errorMessage = "Could not reach the control plane at \(controlPlaneURL.absoluteString): \(error.localizedDescription)"
        }
    }

    public func signIn(anchor: ASPresentationAnchor) async {
        await perform {
            let client = ControlPlaneClient(baseURL: self.controlPlaneURL)
            let token = try await BrowserLogin(anchor: anchor)
                .signIn(controlPlane: self.controlPlaneURL, client: client)
            try await self.completeSignIn(token, client: client)
        }
    }

    /// Sign in with an OpsAPI email and password.
    ///
    /// The password goes to the OpsAPI address the control plane advertised,
    /// never to the control plane. If the workspace requires a code, this stops
    /// at `pendingOpsAPICode` and `verifyOpsAPICode` finishes.
    public func signInWithOpsAPI(email: String, password: String) async {
        guard let method = signInMethods?.opsapi else { return }
        await perform {
            let login = try OpsAPILogin(url: method.url)
            switch try await login.begin(email: email, password: password) {
            case .token(let token):
                try await self.exchange(opsapiToken: token)
            case .codeRequired(let challenge, let shownEmail):
                self.pendingOpsAPICode = PendingCode(
                    challenge: challenge, email: shownEmail, opsapiURL: method.url
                )
            }
        }
    }

    public func verifyOpsAPICode(_ code: String) async {
        guard let pending = pendingOpsAPICode else { return }
        await perform {
            let login = try OpsAPILogin(url: pending.opsapiURL)
            let token = try await login.verify(challenge: pending.challenge, code: code)
            try await self.exchange(opsapiToken: token)
            self.pendingOpsAPICode = nil
        }
    }

    public func cancelOpsAPICode() {
        pendingOpsAPICode = nil
        errorMessage = nil
    }

    /// The control plane asks OpsAPI about the token — session, workspace
    /// membership, role, directory status — and issues its own. The OpsAPI
    /// token is not kept.
    private func exchange(opsapiToken: String) async throws {
        let client = ControlPlaneClient(baseURL: controlPlaneURL)
        let token = try await client.exchangeOpsAPI(token: opsapiToken)
        try await completeSignIn(token, client: client)
    }

    private func completeSignIn(_ token: TokenResponse, client: ControlPlaneClient) async throws {
        try keychain.set(token.accessToken, for: .accessToken)
        await client.setAccessToken(token.accessToken)
        self.client = client
        email = token.email
        UserDefaults.standard.set(token.email, forKey: Self.emailKey)
        phase = .signedIn
        await refreshNetworks()
        await refreshAssistant()
    }

    /// Sign in against a local development control plane.
    ///
    /// The identity provider in the Compose stack is reachable only from inside
    /// the docker network, so the browser flow cannot complete from a simulator.
    /// This is the same door the CLI's `--dev` opens, and the control plane
    /// guards it the same way: it answers only when bound to loopback.
    public func signInWithDevLogin(email: String) async {
        guard controlPlaneIsLocal else { return }
        await perform {
            let client = ControlPlaneClient(baseURL: self.controlPlaneURL)
            let token = try await client.devLogin(email: email)
            try await self.completeSignIn(token, client: client)
        }
    }

    public func signOut() async {
        busy = true
        stopping = true
        // The tunnel first: ending its session needs the sign-in.
        await tunnel.stop()
        await tunnel.forget()
        try? await client?.signOut()
        forgetSignIn()
        errorMessage = nil
        stopping = false
        busy = false
        await refreshSignInMethods()
    }

    /// The WireGuard key stays: it is this person's device to the gateway, and
    /// signing in again should not make a new one.
    private func forgetSignIn() {
        keychain.remove(.accessToken)
        UserDefaults.standard.removeObject(forKey: Self.emailKey)
        shared.tunnelState = nil
        client = nil
        email = nil
        networks = []
        selectedNetwork = nil
        sessionState = nil
        assistant = nil
        phase = .signedOut
    }

    // MARK: - Networks and sessions

    public func refreshNetworks() async {
        guard let client else { return }
        do {
            networks = try await client.networks()
            // Keep the choice while it is still allowed.
            selectedNetwork = networks.first { $0.id == selectedNetwork?.id } ?? networks.first
        } catch {
            await report(error)
        }
    }

    private func refreshAssistant() async {
        guard let client else { return }
        let administrator = try? await client.administrator()
        assistant = administrator?.assistant == true ? AssistantModel(client: client) : nil
    }

    public func connect() async {
        // Returning silently here is how a button press becomes nothing at all.
        guard client != nil, let email else {
            errorMessage = ControlPlaneClient.ClientError.notSignedIn.localizedDescription
            return
        }
        guard let network = selectedNetwork else {
            errorMessage = "No network selected yet. Refresh if the list is empty."
            return
        }
        posture = Posture.collect()
        let order = TunnelOrder(
            controlPlane: controlPlaneURL, email: email, networkId: network.id, networkName: network.name
        )
        let sessions = SessionService(order: order, keychain: keychain)
        await perform {
            let first = try await sessions.open()
            do {
                try await self.tunnel.start(order: order, first: first)
            } catch {
                await sessions.end(first)
                throw error
            }
        }
    }

    public func disconnect() async {
        busy = true
        stopping = true
        await tunnel.stop()
        tunnelStatus = tunnel.status
        sessionState = nil
        errorMessage = nil
        stopping = false
        busy = false
    }

    // MARK: - Plumbing

    private func observeTunnelStatus() {
        statusObserver = NotificationCenter.default.addObserver(
            forName: .NEVPNStatusDidChange,
            object: nil,
            queue: .main
        ) { [weak self] _ in
            MainActor.assumeIsolated {
                guard let self else { return }
                self.tunnelStatus = self.tunnel.status
                self.sessionState = self.shared.tunnelState
                if self.tunnelStatus == .disconnected, !self.stopping {
                    Task { await self.explainDisconnect() }
                }
            }
        }
    }

    /// A tunnel that ends by itself says why; otherwise the person only finds
    /// out that something stopped working.
    private func explainDisconnect() async {
        guard phase == .signedIn, let error = await tunnel.lastError() else { return }
        await report(error)
    }

    /// Show an error, and return to sign-in when it means the sign-in is over.
    private func report(_ error: Error) async {
        let access = (error as NSError).domain == AccessError.domain
            ? error as NSError : AccessError.make(error)
        if access.code == 401, phase == .signedIn {
            stopping = true
            await tunnel.stop()
            await tunnel.forget()
            forgetSignIn()
            stopping = false
            await refreshSignInMethods()
        }
        errorMessage = access.localizedDescription
    }

    private func perform(_ work: @escaping () async throws -> Void) async {
        busy = true
        errorMessage = nil
        do {
            try await work()
        } catch {
            // Refused while signing in is about the details given, not about a
            // sign-in that ended.
            if phase == .signedIn { await report(error) } else { errorMessage = error.localizedDescription }
        }
        tunnelStatus = tunnel.status
        busy = false
    }
}
