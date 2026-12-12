import SheprdRemoteCore
import SwiftUI

/// One paired computer's page: where the phone reaches it, its alerts, push
/// delivery and test push, its certificate, and pairing again or forgetting it. Settings' rows and the
/// Workspaces header menu open it.
struct ComputerScreen: View {
    @Environment(AppModel.self) private var model
    @Environment(WindowState.self) private var window: WindowState?
    @Environment(\.dismiss) private var dismiss
    let device: String
    @State private var forgetting: Computer?
    @State private var agentsController = ComputerAgentsController()
    @AppStorage(PushRelaySetting.key, store: PushRelaySetting.store) private var pushRelay = true

    var body: some View {
        if let computer = model.shownComputers.first(where: { $0.device == device }) {
            page(computer)
        } else {
            ContentUnavailableView("Forgotten", systemImage: "laptopcomputer.slash",
                                   description: Text("This computer is no longer paired with this phone."))
        }
    }

    private func page(_ computer: Computer) -> some View {
        let name = model.displayName(computer)
        let machine = model.fleet.machines.first { $0.id == device }
        let status = machine?.status
        let addresses = Self.addresses(computer)
        let connected: String? = if case let .online(origin) = status, addresses.contains(where: { $0.origin == origin }) { origin } else { nil }
        let relayed = model.fleet.throughRelay(device)
        let attempts = model.fleet.attempts[device] ?? AddressAttempts()
        let relayAttempt = model.fleet.relayOrigin(device).flatMap { attempts[$0] }
        return List {
            Section {
                VStack(spacing: 6) {
                    Image(systemName: computer.via == nil ? "laptopcomputer" : "server.rack")
                        .font(.system(size: 44, weight: .thin)).foregroundStyle(.tint)
                    Text(name).font(.title2.bold())
                    if let shown = machine?.presentedStatus { ComputerStatusLine(status: shown).font(.subheadline) }
                }
                .frame(maxWidth: .infinity)
                .listRowBackground(Color.clear)
            }
            ComputerTagsSection(computer: computer)
            // The sizes do not change, so a cached home still tells them
            // while the computer is offline.
            if let load = machine?.home?.load, load.cores != nil || load.memoryTotal != nil {
                Section("Hardware") {
                    if let cores = load.cores {
                        LabeledContent("Cores", value: cores.formatted())
                    }
                    if let memory = load.memoryTotal {
                        LabeledContent("Memory", value: memory)
                    }
                }
            }
            Section {
                NavigationLink { BotsView(device: device) } label: { Label("Bots", systemImage: "person.2") }
            }
            ComputerAgentsSection(device: device, name: name, controller: agentsController)
            ComputerLoadHistorySection(device: device)
            Section {
                ForEach(addresses, id: \.origin) { address in
                    LabeledContent {
                        Text(address.host).textSelection(.enabled)
                    } label: {
                        if address.origin == connected {
                            Label(address.kind.label, systemImage: "checkmark.circle.fill")
                                .labelStyle(.titleAndIcon).foregroundStyle(.green)
                                .accessibilityLabel("\(address.kind.label), connected")
                        } else {
                            VStack(alignment: .leading, spacing: 2) {
                                Text(address.kind.label)
                                if let attempt = attempts[address.origin] { AddressAttemptLine(attempt: attempt) }
                            }
                        }
                    }
                }
            } header: {
                Text("Addresses")
            } footer: {
                if connected != nil {
                    Text("Connected through the checked address. When it stops answering, this phone tries the others.")
                } else if !attempts.byOrigin.isEmpty {
                    Text("This \(UIDevice.current.model) tries these in order, then the relay, and keeps retrying on its own.")
                }
            }
            if !computer.relayHosts.isEmpty {
                Section {
                    // Which relay carries the connection is the proxy's to
                    // know, so the section says it once, not on every row.
                    if relayed {
                        Label("Connected through a relay", systemImage: "checkmark.circle.fill")
                            .foregroundStyle(.green)
                    } else if connected == nil, let relayAttempt {
                        LabeledContent("Through a relay") { AddressAttemptLine(attempt: relayAttempt) }
                    }
                    if let record = computer.relay {
                        // By position: a list written by hand may name a
                        // relay twice.
                        ForEach(Array(record.relays.enumerated()), id: \.offset) { _, relay in
                            RelayLabelView(relay: relay, label: record.label(for: relay))
                                .padding(.vertical, 2)
                                .accessibilityElement(children: .combine)
                        }
                    }
                } header: {
                    Text("Relays")
                } footer: {
                    Text("When none of the addresses answers, such as with Tailscale off, this \(UIDevice.current.model) reaches \(name) through a relay, end to end encrypted.")
                }
            }
            if let vouching = model.vouching(computer) {
                Section {
                    LabeledContent("Paired through", value: model.displayName(vouching))
                }
            }
            Section {
                Toggle("Hold Alerts at the Desk", isOn: Binding(
                    get: { computer.presence },
                    set: { model.setPresence($0, for: computer) }
                ))
                ActivityGroupingPicker(computer: computer, label: "Live Activities")
                LabeledContent("Push", value: PushRelaySection.label(
                    model.tokens.delivery[computer.fingerprint],
                    reached: !model.tokens.unreached.contains(computer.fingerprint),
                    pushRelay: pushRelay
                ))
                VStack(alignment: .leading, spacing: 4) {
                    Button("Send Test Push") {
                        Task { await model.pushTests.send(to: computer) }
                    }
                    if let status = model.pushTests.status[computer.fingerprint] {
                        Text(PushTests.text(status)).font(.footnote).foregroundStyle(.secondary)
                    }
                }
            } header: {
                Text("Notifications")
            } footer: {
                Text("Over Bluetooth, \(name) knows when you are near it and holds phone alerts while you use it.")
            }
            Section {
                Toggle("Let agents open screens", isOn: Binding(
                    get: { model.agents.allows(computer) },
                    set: { model.agents.set($0, for: computer, fleet: model.fleet) }
                ))
            } footer: {
                Text("Agents on \(name) can open chats, terminals, and other screens in this app, say which one is in front, show you notes, and see how this \(UIDevice.current.model) connects to each computer: only \(name)'s own addresses, the others' just by kind. While the app is open and unlocked; a retry also works locked. Nothing else.")
            }
            ComputerUpdateSection(device: device, name: name)
            Section("Certificate") {
                Text(Self.grouped(computer.fingerprint.hex))
                    .font(.caption.monospaced()).foregroundStyle(.secondary).textSelection(.enabled)
            }
            Section {
                if status == .revoked {
                    Button("Pair Again") { window?.pairing = true }
                }
                Button("Forget This Computer", role: .destructive) { forgetting = computer }
            } footer: {
                Text(ForgetCopy.consequence(name))
            }
        }
        .navigationTitle(name)
        .navigationBarTitleDisplayMode(.inline)
        .forgetConfirmation($forgetting) { dismiss() }
        .computerAgentsAuthSheet(controller: agentsController, device: device, name: name)
    }

    /// The addresses a phone can use, labelled, in the order its link
    /// tries them; loopback ones are the computer's own and are left out.
    private static func addresses(_ computer: Computer) -> [(origin: String, kind: OriginKind, host: String)] {
        AddressOrder.preferred(computer.origins).compactMap { origin in
            let kind = OriginKind(origin: origin)
            guard kind != .loopback, let url = URL(string: origin), let host = url.host(percentEncoded: false) else { return nil }
            return (origin, kind, host)
        }
    }

    /// The fingerprint in groups of four, the way the desktop shows it.
    static func grouped(_ hex: String) -> String {
        let characters = Array(hex)
        return stride(from: 0, to: characters.count, by: 4)
            .map { String(characters[$0..<min($0 + 4, characters.count)]) }
            .joined(separator: " ")
    }
}

/// How the phone's latest try at one address went.
struct AddressAttemptLine: View {
    var attempt: AddressAttempt

    var body: some View {
        switch attempt {
        case .trying:
            HStack(spacing: 4) {
                ProgressView().controlSize(.mini)
                Text("Trying…")
            }
            .font(.caption).foregroundStyle(.secondary)
        case .answered:
            Label("Answered", systemImage: "checkmark").font(.caption).foregroundStyle(.secondary)
        case let .failed(reason):
            Label(reason, systemImage: "xmark.circle").font(.caption).foregroundStyle(.orange)
        }
    }
}

/// A computer's link state in words, for its page and Settings' rows.
struct ComputerStatusLine: View {
    var status: LinkStatus

    var body: some View {
        switch status {
        case .online: Label("Connected", systemImage: "circle.fill").foregroundStyle(.green)
        case .connecting: Label("Connecting…", systemImage: "circle.dotted").foregroundStyle(.secondary)
        case let .relayBanned(relay): Label("\(relay.host) banned your network address", systemImage: "nosign").foregroundStyle(.red)
        case .offline: Label("Offline", systemImage: "wifi.slash").foregroundStyle(.secondary)
        case .revoked: Label("Unpaired this \(UIDevice.current.model)", systemImage: "exclamationmark.triangle.fill").foregroundStyle(.red)
        case .outdated: Label("Needs a newer Sheprd", systemImage: "arrow.up.circle").foregroundStyle(.orange)
        }
    }
}
