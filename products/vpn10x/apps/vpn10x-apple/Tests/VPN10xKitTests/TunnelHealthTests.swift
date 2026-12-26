import Foundation
import Testing
@testable import VPN10xKit

@Suite struct TunnelHealthTests {
    private let start = Date(timeIntervalSince1970: 1_800_000_000)

    private func next(after: TimeInterval, handshake: TimeInterval?, life: TimeInterval = 28800) -> TunnelHealth.Next {
        TunnelHealth.next(
            now: start.addingTimeInterval(after), connectedAt: start,
            lastHandshake: handshake.map { start.addingTimeInterval($0) },
            expiresAt: start.addingTimeInterval(life)
        )
    }

    @Test func aWorkingTunnelIsLeftAlone() {
        #expect(next(after: 5, handshake: nil) == .keep)
        #expect(next(after: 600, handshake: 500) == .keep)
    }

    @Test func aSilentGatewayIsReplaced() {
        #expect(next(after: 30, handshake: nil) == .reconnect)
        #expect(next(after: 600, handshake: 300) == .reconnect)
    }

    @Test func aSessionIsRenewedBeforeItExpires() {
        #expect(next(after: 28800 - 299, handshake: 28400) == .renew)
        // A short one isn't renewed the moment it starts.
        #expect(next(after: 1, handshake: 1, life: 120) == .keep)
        #expect(next(after: 109, handshake: 100, life: 120) == .renew)
    }

    @Test func retriesSpreadOutAndStopGrowing() {
        #expect(TunnelHealth.backoff(attempt: 0, spread: 1) == 2)
        #expect(TunnelHealth.backoff(attempt: 3, spread: 0) == 8)
        #expect(TunnelHealth.backoff(attempt: 100, spread: 1) == 60)
    }

    @Test func theStatisticsAreReadFromWireGuard() {
        let runtime = "public_key=ab\nlast_handshake_time_sec=1800000000\nlast_handshake_time_nsec=5\nrx_bytes=70\ntx_bytes=80\n"
        let statistics = TunnelStatistics(runtimeConfiguration: runtime)
        #expect(statistics.lastHandshake == start)
        #expect(statistics.received == 70)
        #expect(statistics.sent == 80)
        #expect(TunnelStatistics(runtimeConfiguration: "last_handshake_time_sec=0\n").lastHandshake == nil)
    }

    /// What `Stall` says to each (seconds, received, sent) in turn.
    private func stalls(_ readings: [(TimeInterval, UInt64, UInt64)]) -> [Bool] {
        var stall = Stall()
        return readings.map { stall.check(now: start.addingTimeInterval($0), received: $1, sent: $2) }
    }

    @Test func dataNobodyAnswersMeansTheGatewayIsGone() {
        let seen = stalls([(0, 1000, 1000), (2, 1000, 5000), (21, 1000, 9000), (22, 1000, 9000)])
        #expect(seen == [false, false, false, true])
    }

    @Test func anIdleTunnelOrOneThatAnswersIsFine() {
        let seen = stalls([
            // Two minutes of keepalives, then the first real packets.
            (0, 1000, 1000), (25, 1000, 1032), (50, 1000, 1064), (75, 1000, 1096), (100, 1000, 1128),
            (125, 1000, 3000), (134, 1032, 3000), (200, 1032, 3100),
        ])
        #expect(!seen.contains(true))
    }
}

@Suite struct AccessErrorTests {
    @Test func onlyTheNetworkAndTheServersOwnTroublesAreRetried() {
        #expect(AccessError.isTemporary(URLError(.timedOut)))
        #expect(AccessError.isTemporary(ControlPlaneClient.ClientError.http(status: 503, body: "")))
        #expect(!AccessError.isTemporary(ControlPlaneClient.ClientError.http(status: 403, body: "")))
        #expect(!AccessError.isTemporary(ControlPlaneClient.ClientError.notSignedIn))
    }

    @Test func theReasonAndStatusReachTheApp() {
        let ended = AccessError.make(ControlPlaneClient.ClientError.http(status: 401, body: ""))
        #expect(ended.code == 401)
        #expect(ended.localizedDescription.contains("Sign in again"))
        #expect(AccessError.make(ControlPlaneClient.ClientError.notSignedIn).code == 401)
    }
}

@Suite struct AssistantTests {
    @Test func aProposalNamesEveryoneItTouches() throws {
        let json = """
            {"conversation_id":"7f1c0f3e-3f0e-4c1c-9a53-0d1f5b7f0a11","text":"Ready.","proposals":[
              {"id":"7f1c0f3e-3f0e-4c1c-9a53-0d1f5b7f0a12","summary":"Remove 2 people","status":"pending",
               "change":{"kind":"offboard","emails":["a@example.com","b@example.com"]}}]}
            """
        let reply = try Wire.decoder().decode(AssistantReply.self, from: Data(json.utf8))
        let proposal = try #require(reply.proposals.first)
        #expect(proposal.isPending)
        #expect(proposal.change.isDestructive)
        #expect(proposal.change.lines == ["a@example.com", "b@example.com"])
    }
}
