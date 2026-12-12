import SheprdRemoteCore
import SwiftUI

/// Voice mode over a chat: big waves for who is talking, a live caption,
/// and call controls. Every word stays in the chat as text.
struct TalkScreen: View {
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    let key: PaneKey
    let store: ChatStore
    let title: String
    @State private var conversation: Conversation?

    var body: some View {
        VStack(spacing: 0) {
            header
            Spacer()
            if let conversation {
                TalkStage(conversation: conversation)
            }
            Spacer()
            controls
        }
        .background(Color.black.ignoresSafeArea())
        .preferredColorScheme(.dark)
        .task {
            let conversation = Conversation { [model, key] words in
                await model.fleet.send(.prompt(text: words, spoken: true, shortcuts: model.shortcuts.hints), to: key)
            }
            self.conversation = conversation
            if let transcript = store.transcript { conversation.update(transcript) }
            await conversation.listen()
        }
        // What went wrong goes to the computers' logs too.
        .onChange(of: conversation?.notice) { _, notice in
            if let notice { model.fleet.reportVoice("voice mode: \(notice)") }
        }
        .onChange(of: conversation?.reply.problem) { _, problem in
            if let problem { model.fleet.reportVoice("voice mode speech: \(problem)") }
        }
        .onChange(of: conversation?.phase) { _, phase in
            if case let .failed(problem) = phase { model.fleet.reportVoice("voice mode: \(problem)") }
        }
        .onChange(of: store.transcript) { _, transcript in
            if let transcript { conversation?.update(transcript) }
        }
        .onDisappear {
            let conversation = conversation
            Task { await conversation?.end() }
        }
        .sensoryFeedback(.start, trigger: conversation?.phase == .listening) { _, now in now }
        .persistentSystemOverlays(.hidden)
        .onAppear { UIApplication.shared.isIdleTimerDisabled = true }
        .onDisappear { UIApplication.shared.isIdleTimerDisabled = false }
    }

    private var header: some View {
        VStack(spacing: 2) {
            Text(title).font(.headline).lineLimit(1)
            if let started = conversation?.started {
                TimelineView(.periodic(from: started, by: 1)) { context in
                    Text("Voice · \(Duration.seconds(context.date.timeIntervalSince(started)).formatted(.time(pattern: .minuteSecond)))")
                        .font(.caption.monospacedDigit()).foregroundStyle(.secondary)
                }
            }
        }
        .padding(.horizontal, 60).padding(.top, 12)
    }

    private var controls: some View {
        HStack(spacing: 22) {
            let phase = conversation?.phase
            round(phase == .muted ? "mic.slash.fill" : "mic.fill", label: phase == .muted ? "Turn the microphone on" : "Mute") {
                await conversation?.toggleMute()
            }
            .disabled(phase != .listening && phase != .muted && phase != .starting)
            switch phase {
            case .speaking:
                round("hand.raised.fill", label: "Interrupt") { await conversation?.interrupt() }
            case .working:
                round("stop.fill", label: "Stop the agent") {
                    _ = await model.fleet.send(.cancel, to: key)
                    await conversation?.interrupt()
                }
            case .failed:
                round("arrow.clockwise", label: "Try again") { await conversation?.listen() }
            default:
                round("arrow.up", label: "Send now") { await conversation?.submit() }
                    .disabled(conversation?.heard.isEmpty ?? true)
            }
            Button {
                dismiss()
            } label: {
                Image(systemName: "xmark").font(.title2.weight(.semibold)).frame(width: 64, height: 64)
            }
            .buttonStyle(.glassProminent).buttonBorderShape(.circle).tint(.red)
            .accessibilityLabel("End voice mode")
        }
        .padding(.bottom, 24)
    }

    private func round(_ symbol: String, label: String, action: @escaping @MainActor () async -> Void) -> some View {
        Button {
            Task { await action() }
        } label: {
            Image(systemName: symbol).font(.title3).frame(width: 56, height: 56)
        }
        .buttonStyle(.glass).buttonBorderShape(.circle)
        .accessibilityLabel(label)
    }
}

/// The waves, who is talking, and the caption.
private struct TalkStage: View {
    let conversation: Conversation

    private var tint: Color {
        switch conversation.phase {
        case .listening, .starting: .blue
        case .working: .orange
        case .speaking: Color(red: 0.85, green: 0.47, blue: 0.34)
        case .muted: .gray
        case .failed: .red
        }
    }

    private var label: String {
        switch conversation.phase {
        case .starting: "Starting the microphone"
        case .listening: "Listening"
        case .working: "Working"
        case .speaking: "Speaking"
        case .muted: "Muted"
        case .failed: "Something went wrong"
        }
    }

    /// How loud the waves swing, 0 to 1.
    private var amplitude: Double {
        switch conversation.phase {
        case .listening:
            let levels = conversation.listener.levels.suffix(4)
            return 0.15 + 0.85 * Double(levels.reduce(0, +)) / Double(max(levels.count, 1))
        case .speaking: return 0.9
        case .working: return 0.22
        case .starting: return 0.1
        case .muted, .failed: return 0.04
        }
    }

    var body: some View {
        VStack(spacing: 0) {
            ZStack {
                Circle().fill(tint.opacity(0.12)).frame(width: 300, height: 300).blur(radius: 30)
                TimelineView(.animation) { context in
                    TalkWaves(tint: tint, amplitude: amplitude,
                              time: context.date.timeIntervalSinceReferenceDate)
                }
                .frame(height: 220)
                .animation(.smooth(duration: 0.25), value: amplitude)
            }
            .padding(.horizontal, 20)
            .accessibilityHidden(true)
            Text(label).font(.subheadline.weight(.semibold)).foregroundStyle(tint).padding(.top, 8)
            caption
                .font(.title3).multilineTextAlignment(.center)
                .lineLimit(5)
                .padding(.horizontal, 28).padding(.top, 14)
                .frame(height: 170, alignment: .top)
                .animation(.snappy, value: conversation.phase)
            if let notice = conversation.notice {
                Text(notice).font(.footnote).foregroundStyle(.orange)
                    .multilineTextAlignment(.center).lineLimit(3)
                    .padding(.horizontal, 28)
            }
        }
    }

    @ViewBuilder
    private var caption: some View {
        switch conversation.phase {
        case .listening, .starting, .muted:
            Text(conversation.heard).foregroundStyle(.secondary)
        case .working:
            if let doing = conversation.doing {
                Label(doing, systemImage: "terminal").foregroundStyle(.secondary)
            } else {
                Text(conversation.heard).foregroundStyle(.tertiary)
            }
        case .speaking:
            // What was read fades; the piece being read stands out.
            let reply = conversation.reply
            Text("\(Text(String(reply.said.suffix(160))).foregroundStyle(.tertiary)) \(Text(reply.saying ?? "").foregroundStyle(.primary))")
        case let .failed(problem):
            Text(problem).foregroundStyle(.secondary)
        }
    }
}

/// Layered soft sine waves that drift over time.
struct TalkWaves: View {
    var tint: Color
    var amplitude: Double
    var time: Double

    var body: some View {
        Canvas { context, size in
            let layers: [(gain: Double, frequency: Double, phase: Double, speed: Double, opacity: Double)] = [
                (1.0, 1.6, 0, 2.2, 0.9), (0.75, 2.3, 1.2, -1.7, 0.55), (0.55, 3.1, 2.4, 2.9, 0.35), (0.4, 1.1, 3.3, -1.1, 0.25),
            ]
            let mid = size.height / 2
            for layer in layers {
                var path = Path()
                for step in 0...160 {
                    let t = Double(step) / 160
                    let envelope = sin(t * .pi)
                    let y = mid + sin(t * .pi * 2 * layer.frequency + layer.phase + time * layer.speed)
                        * mid * 0.85 * layer.gain * envelope * amplitude
                    let point = CGPoint(x: size.width * t, y: y)
                    if step == 0 { path.move(to: point) } else { path.addLine(to: point) }
                }
                context.stroke(path, with: .color(tint.opacity(layer.opacity)),
                               style: StrokeStyle(lineWidth: 3, lineCap: .round))
            }
        }
    }
}
