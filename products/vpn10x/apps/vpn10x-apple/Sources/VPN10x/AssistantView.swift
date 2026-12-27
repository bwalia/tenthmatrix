import SwiftUI
import VPN10xKit

/// A conversation with the control plane's assistant.
@MainActor
@Observable
final class AssistantModel {
    enum Entry: Identifiable {
        case person(id: UUID, text: String)
        case assistant(id: UUID, text: String)
        case proposal(Proposal)
        case failure(id: UUID, text: String)

        var id: UUID {
            switch self {
            case .person(let id, _), .assistant(let id, _), .failure(let id, _): return id
            case .proposal(let proposal): return proposal.id
            }
        }
    }

    private(set) var entries: [Entry] = []
    private(set) var busy = false
    private let client: ControlPlaneClient
    private var conversation: UUID?

    init(client: ControlPlaneClient) { self.client = client }

    func ask(_ question: String) async {
        entries.append(.person(id: UUID(), text: question))
        await run {
            let reply = try await self.client.ask(question, conversation: self.conversation)
            self.conversation = reply.conversationId
            self.entries.append(.assistant(id: UUID(), text: reply.text))
            self.entries += reply.proposals.map(Entry.proposal)
        }
    }

    func confirm(_ proposal: Proposal) async {
        await run {
            let done = try await self.client.confirm(proposal.id)
            self.replace(proposal.id, with: .proposal(done))
        }
    }

    func reject(_ proposal: Proposal) async {
        await run {
            try await self.client.reject(proposal.id)
            self.replace(proposal.id, with: .assistant(id: proposal.id, text: "Not done: \(proposal.summary)"))
        }
    }

    private func replace(_ id: UUID, with entry: Entry) {
        guard let index = entries.firstIndex(where: { $0.id == id }) else { return }
        entries[index] = entry
    }

    private func run(_ work: () async throws -> Void) async {
        guard !busy else { return }
        busy = true
        defer { busy = false }
        do {
            try await work()
        } catch {
            entries.append(.failure(id: UUID(), text: AccessError.make(error).localizedDescription))
        }
    }
}

struct AssistantView: View {
    @Bindable var model: AssistantModel
    @State private var question = ""

    private static let suggestions = [
        "Who is online now?",
        "Which devices haven't been seen for 30 days?",
        "Remove access for ",
    ]

    var body: some View {
        ScrollViewReader { scroller in
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 12) {
                    if model.entries.isEmpty { introduction }
                    ForEach(model.entries) { entry in
                        row(entry).id(entry.id)
                    }
                    if model.busy { ProgressView().padding(.vertical, 4) }
                }
                .padding()
            }
            .onChange(of: model.entries.last?.id) { _, last in
                if let last { withAnimation { scroller.scrollTo(last, anchor: .bottom) } }
            }
        }
        .safeAreaInset(edge: .bottom) { composer }
        .navigationTitle("Assistant")
    }

    private var introduction: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Ask about people, devices and sessions, or ask for a change. Nothing changes until you confirm it.")
                .foregroundStyle(.secondary)
            ForEach(Self.suggestions, id: \.self) { suggestion in
                Button(suggestion.hasSuffix(" ") ? suggestion + "…" : suggestion) { question = suggestion }
                    .buttonStyle(.bordered)
            }
        }
    }

    private var composer: some View {
        HStack(alignment: .bottom) {
            TextField("Ask or request a change", text: $question, axis: .vertical)
                .lineLimit(1...5)
                .textFieldStyle(.roundedBorder)
                .onSubmit(send)
                .accessibilityIdentifier("assistant-question")
            Button(action: send) {
                Label("Send", systemImage: "arrow.up.circle.fill").labelStyle(.iconOnly).font(.title2)
            }
            .disabled(model.busy || question.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            .accessibilityIdentifier("assistant-send")
        }
        .padding()
        .background(.bar)
    }

    private func send() {
        let text = question.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty, !model.busy else { return }
        question = ""
        Task { await model.ask(text) }
    }

    @ViewBuilder
    private func row(_ entry: AssistantModel.Entry) -> some View {
        switch entry {
        case .person(_, let text):
            Text(text)
                .padding(10)
                .background(.tint.opacity(0.15), in: .rect(cornerRadius: 12))
                .frame(maxWidth: .infinity, alignment: .trailing)
        case .assistant(_, let text):
            Text(text).textSelection(.enabled)
        case .failure(_, let text):
            Label(text, systemImage: "exclamationmark.triangle").foregroundStyle(.red)
        case .proposal(let proposal):
            ProposalView(proposal: proposal, busy: model.busy) {
                await model.confirm(proposal)
            } reject: {
                await model.reject(proposal)
            }
        }
    }
}

private struct ProposalView: View {
    let proposal: Proposal
    let busy: Bool
    let confirm: () async -> Void
    let reject: () async -> Void

    var body: some View {
        GroupBox {
            VStack(alignment: .leading, spacing: 8) {
                Text(proposal.summary).font(.headline)
                if let result = proposal.result {
                    ForEach(Array(result.enumerated()), id: \.offset) { _, outcome in
                        Label("\(outcome.subject): \(outcome.message)",
                              systemImage: outcome.ok ? "checkmark.circle.fill" : "xmark.circle.fill")
                            .foregroundStyle(outcome.ok ? .green : .red)
                            .font(.callout)
                    }
                } else {
                    ForEach(proposal.change.lines, id: \.self) { Text($0).font(.callout) }
                }
                if proposal.isPending {
                    HStack {
                        Button("Don't do it") { Task { await reject() } }
                            .buttonStyle(.bordered)
                        Button("Confirm", role: proposal.change.isDestructive ? .destructive : nil) {
                            Task { await confirm() }
                        }
                        .buttonStyle(.borderedProminent)
                        .accessibilityIdentifier("assistant-confirm")
                    }
                    .disabled(busy)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }
}
