import SheprdRemoteCore
import SwiftUI

/// The two rows under the agent grid. The switch stays reachable while
/// the less frequently changed choices share a sheet.
struct WorkspaceAgentSettings: View {
    let defaults: WorkspaceAgentStart
    @State private var editing = false
    @State private var edited: ChatStart?

    private var agent: AgentChoice { defaults.agent }
    private var picks: Binding<ChatStart> {
        Binding {
            edited ?? defaults.selection()
        } set: { value in
            edited = value
            defaults.save(value)
        }
    }

    var body: some View {
        if !agent.models.isEmpty || !agent.thoughtLevels.isEmpty || !agent.modes.isEmpty {
            Button { editing = true } label: {
                summary(picks.wrappedValue)
            }
            .buttonStyle(.plain)
            .accessibilityHint("Change defaults for new \(agent.name) workspaces")
            .accessibilityIdentifier("workspaceAgentDefaults")
            .sheet(isPresented: $editing) { editor }
        }
        Toggle(isOn: picks.autoAccept) {
            Label {
                Text("Auto-accept")
            } icon: {
                SettingsIcon(symbol: "bolt.fill", color: picks.wrappedValue.autoAccept ? .red : .gray)
            }
        }
        .accessibilityHint("Allow tool calls without asking in new \(agent.name) workspaces on this computer")
        .accessibilityIdentifier("workspaceAutoAccept")
    }

    private func summary(_ value: ChatStart) -> some View {
        let model = agent.models.first { $0.id == (value.model ?? agent.defaultModel) }
        let thinking = agent.thoughtLevels.first { $0.id == (value.thoughtLevel ?? agent.defaultThought) }
        let mode = agent.modes.first { $0.id == (value.mode ?? agent.defaultMode) }
        let bypasses = mode.map { OfferedMode(id: $0.id, name: $0.name).bypasses } ?? false
        let details = [
            thinking.map { "\($0.name) thinking" },
            mode.map { $0.name.localizedCaseInsensitiveContains("mode") ? $0.name : "\($0.name) mode" },
        ].compactMap { $0 }.joined(separator: " · ")
        return HStack(spacing: Tokens.Space.l) {
            SettingsIcon(symbol: bypasses ? "bolt.shield.fill" : "slider.horizontal.3", color: bypasses ? .red : .blue)
            VStack(alignment: .leading, spacing: Tokens.Space.xxs) {
                Text(model?.name ?? "\(agent.name) defaults").font(.body.weight(.medium))
                Text(details.isEmpty ? "Agent defaults" : details)
                    .font(.subheadline)
                    .foregroundStyle(bypasses ? AnyShapeStyle(.red) : AnyShapeStyle(.secondary))
            }
            Spacer(minLength: 0)
            Image(systemName: "chevron.right").font(.footnote.weight(.semibold)).foregroundStyle(.tertiary)
        }
        .contentShape(.rect)
    }

    private var editor: some View {
        NavigationStack {
            Form {
                Section {
                    menu("Model", symbol: "sparkles", choices: agent.models, fallback: agent.defaultModel, selection: picks.model)
                    menu("Thinking", symbol: "brain", choices: agent.thoughtLevels, fallback: agent.defaultThought, selection: picks.thoughtLevel)
                    menu("Mode", symbol: "slider.horizontal.3", choices: agent.modes, fallback: agent.defaultMode, selection: picks.mode)
                } footer: {
                    Text("Applies to new \(agent.name) workspaces on this computer.")
                }
            }
            .navigationTitle("\(agent.name) defaults")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done") { editing = false }
                }
            }
        }
        .presentationDetents([.medium, .large])
        .presentationDragIndicator(.visible)
    }

    @ViewBuilder
    private func menu(
        _ title: LocalizedStringKey, symbol: String, choices: [OptionChoice], fallback: String?, selection: Binding<String?>
    ) -> some View {
        if !choices.isEmpty {
            Picker(selection: selection) {
                if let name = choices.first(where: { $0.id == fallback })?.name {
                    Text("Default (\(name))").tag(String?.none)
                } else {
                    Text("Agent default").tag(String?.none)
                }
                ForEach(choices) { Text($0.name).tag(Optional($0.id)) }
            } label: {
                Label(title, systemImage: symbol)
            }
            .pickerStyle(.menu)
        }
    }
}
