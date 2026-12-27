import Foundation

/// The control plane's assistant, for administrators. It proposes; a change is
/// made only when a person confirms it, and the control plane carries out what
/// it stored, not anything sent from here.
public struct Administrator: Codable, Sendable {
    public let email: String
    public let assistant: Bool
}

public struct AssistantReply: Codable, Sendable {
    public let conversationId: UUID
    public let text: String
    public let proposals: [Proposal]
}

public struct Proposal: Codable, Sendable, Identifiable, Equatable {
    public struct Change: Codable, Sendable, Equatable {
        public let kind: String?
        public let emails: [String]?
        public let groups: [String]?
        public let add: [String]?
        public let remove: [String]?

        /// Everyone and everything the change names, so that nobody confirms
        /// a number.
        public var lines: [String] {
            var lines = emails ?? []
            for (label, names) in [("Groups", groups), ("Add to", add), ("Remove from", remove)] {
                if let names, !names.isEmpty { lines.append("\(label): \(names.joined(separator: ", "))") }
            }
            return lines
        }

        public var isDestructive: Bool {
            ["offboard", "disconnect", "revoke_device"].contains(kind ?? "")
        }
    }

    public struct Outcome: Codable, Sendable, Equatable {
        public let subject: String
        public let ok: Bool
        public let message: String
    }

    public let id: UUID
    public let summary: String
    public let status: String
    public let change: Change
    public let result: [Outcome]?

    public var isPending: Bool { status == "pending" }
}
