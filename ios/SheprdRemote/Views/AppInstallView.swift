import SheprdRemoteCore
import SwiftUI
import UIKit

struct AppInstallView: View {
    let file: SharedFileLink
    let device: String
    @Environment(AppModel.self) private var model
    @State private var link: InstallLink?
    @State private var problem: String?
    @State private var attempt = 0
    @State private var opening: Action?
    @State private var requestedHere = false

    private enum Action: String {
        case install = "Requesting installation…"
        case safari = "Opening Safari…"
        case tempo = "Opening Tempo…"
    }

    var body: some View {
        Group {
            if let link {
                let target = InstallTarget(page: link.page, version: link.version, filename: file.filename)
                let status: InstallTarget.Status = target.build == nil
                    ? (requestedHere ? .requested : .ready) : model.installVerification.status(for: target)
                ScrollView {
                    VStack(spacing: Tokens.Space.xxxl) {
                        header(link, target)
                        notice(status, target)
                        if let problem {
                            BannerCard(symbol: "exclamationmark.triangle", tint: Tokens.Tone.held,
                                       title: "Couldn’t open", message: problem, dismiss: { self.problem = nil })
                        }
                        actions(link, target, status)
                    }
                    .padding(Tokens.Space.xxl)
                    .frame(maxWidth: 480)
                    .frame(maxWidth: .infinity)
                }
            } else if let problem {
                ContentUnavailableView {
                    Label("Can’t Install", systemImage: "app.badge")
                } description: {
                    Text(problem)
                } actions: {
                    Button("Try Again") { attempt += 1 }
                }
            } else {
                ProgressView("Opening install link…")
            }
        }
        .task(id: attempt) {
            problem = nil
            do { link = try await refresh() }
            catch { if !Task.isCancelled { problem = error.localizedDescription } }
        }
    }

    private func header(_ link: InstallLink, _ target: InstallTarget) -> some View {
        VStack(spacing: Tokens.Space.s) {
            let side = Tokens.Size.agentIconLarge * 2
            if target.bundle == InstallTarget.tempo || target.bundle == InstallTarget.sheprd {
                Image(target.bundle == InstallTarget.tempo ? "TempoIcon" : "sheprd-github-app-200.png")
                    .resizable().scaledToFit().frame(width: side, height: side)
                    .clipShape(.rect(cornerRadius: side * Tokens.Ratio.tileRadius))
                    .accessibilityHidden(true)
            } else {
                GlyphTile(symbol: "app", color: .accentColor, side: side)
            }
            Text(link.title).font(.title.bold()).padding(.top, Tokens.Space.m)
            Text("Version \(link.version)" + (target.build.map { " · Build \($0)" } ?? ""))
                .font(.subheadline.monospacedDigit()).foregroundStyle(.secondary).textSelection(.enabled)
        }
        .multilineTextAlignment(.center)
        .padding(.top, Tokens.Space.xxxl)
    }

    @ViewBuilder private func notice(_ status: InstallTarget.Status, _ target: InstallTarget) -> some View {
        switch status {
        case .ready:
            BannerCard(symbol: "arrow.down.app", title: "Ready to install",
                       message: target.bundle == InstallTarget.sheprd
                        ? "Use Install to update an OTA copy. Switching from TestFlight? Open the page in Safari before removing Sheprd. Pairings stay in Keychain."
                        : "Tap Install, then confirm in the iOS alert. You can follow the download on your Home Screen.")
        case .requested:
            BannerCard(symbol: "clock", tint: Tokens.Status.working, title: "Install requested",
                       message: target.canVerifyTempo
                        ? "After you confirm Install, wait for the Home Screen download to finish. Open Tempo and tap Verify in Sheprd."
                        : "Confirm Install and check the download on your Home Screen. Open the app to check its version.")
        case .checking:
            BannerCard(symbol: "arrow.up.forward.app", title: "Waiting for verification",
                       message: "In Tempo, tap Verify in Sheprd to compare the running build with this one.")
        case .different(let version, let build):
            BannerCard(symbol: "exclamationmark.triangle", tint: Tokens.Tone.held, title: "Different build running",
                       message: "Tempo opened version \(version), build \(build). Check the download on your Home Screen, then open Tempo again.")
        case .verified:
            BannerCard(symbol: "checkmark", tint: Tokens.Status.done, title: "Installation verified",
                       message: "This device opened the matching version and build.")
        }
    }

    @ViewBuilder private func actions(_ link: InstallLink, _ target: InstallTarget, _ status: InstallTarget.Status) -> some View {
        let canCheck = target.canVerifyTempo
        VStack(spacing: Tokens.Space.l) {
            if let opening {
                ProgressView(opening.rawValue)
            }
            if status == .ready || (!canCheck && status != .verified) {
                Button { Task { await openLink(.install, target: target) } } label: {
                    Label(status == .ready ? "Install" : "Retry Install", systemImage: "arrow.down.app")
                        .frame(maxWidth: .infinity)
                }
                .buttonKind(.prominent)
            }
            if canCheck {
                Button { Task { await openTempo(target, verified: status == .verified) } } label: {
                    Label("Open Tempo", systemImage: "arrow.up.forward.app").frame(maxWidth: .infinity)
                }
                .buttonKind(status == .ready ? .secondary : .prominent)
            }
            if canCheck && status != .ready && status != .verified {
                Button {
                    Task { await openLink(.install, target: target) }
                } label: {
                    Text("Retry Install").frame(minHeight: Tokens.Size.tapTargetIOS)
                }
                .buttonKind(.quiet)
            }
            if let page = URL(string: link.page) {
                Button { Task { await openLink(.safari, target: target) } } label: {
                    Label("Open in Safari", systemImage: "safari").frame(maxWidth: .infinity)
                }
                .buttonKind(.secondary)
                ShareLink(item: page) {
                    Label("Share Install Page", systemImage: "square.and.arrow.up")
                        .frame(minHeight: Tokens.Size.tapTargetIOS)
                }
                .buttonKind(.quiet)
            }
        }
        .controlSize(.large)
        .disabled(opening != nil)
    }

    private func openTempo(_ target: InstallTarget, verified: Bool) async {
        guard opening == nil else { return }
        opening = .tempo
        defer { opening = nil }
        problem = nil
        let url = verified ? URL(string: "so.pen.tempo://open") : model.installVerification.openTempo(for: target)
        guard let url, await UIApplication.shared.open(url) else {
            if let url { model.installVerification.failedToOpen(url) }
            problem = "Tempo may still be downloading. Older versions can be checked in Tempo → Settings → About Tempo."
            return
        }
    }

    private func refresh() async throws -> InstallLink {
        let fresh = try await model.fleet.call(device) { [file] client, token in
            try await client.installLink(file, bearer: token)
        }
        try Task.checkCancellation()
        return fresh
    }

    private func openLink(_ action: Action, target: InstallTarget) async {
        guard opening == nil else { return }
        opening = action
        defer { opening = nil }
        problem = nil
        do {
            let fresh = try await refresh()
            link = fresh
            guard target == InstallTarget(page: fresh.page, version: fresh.version, filename: file.filename) else {
                problem = "The app changed. Review the new version and try again."
                return
            }
            guard let url = URL(string: action == .install ? fresh.install : fresh.page),
                  url.scheme == (action == .install ? "itms-services" : "https"),
                  await UIApplication.shared.open(url) else {
                problem = "iOS couldn’t open the link. Try again or share the install page."
                return
            }
            if action == .install {
                requestedHere = true
                if target.build != nil { model.installVerification.requested(target) }
            }
        } catch {
            if !Task.isCancelled { problem = error.localizedDescription }
        }
    }
}
