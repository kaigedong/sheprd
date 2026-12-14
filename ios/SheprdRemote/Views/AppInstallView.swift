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
    @State private var opening: InstallAction?

    var body: some View {
        Group {
            if let link {
                InstallDetails(link: link, verification: model.installVerification, opening: opening,
                               problem: $problem) { action in
                    guard opening == nil else { return }
                    problem = nil
                    opening = action
                }
                .task(id: opening) {
                    guard let opening else { return }
                    defer { self.opening = nil }
                    await perform(opening, link: link)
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

    private func refresh() async throws -> InstallLink {
        let fresh = try await model.fleet.call(device) { [file] client, token in
            try await client.installLink(file, bearer: token)
        }
        try Task.checkCancellation()
        return fresh
    }

    private func perform(_ action: InstallAction, link: InstallLink) async {
        let state = model.installVerification
        if action == .check {
            guard let url = state.openApp(for: link.target) else { return }
            if !(await UIApplication.shared.open(url)) { state.failedToOpen(url) }
            return
        }
        do {
            let fresh = try await refresh()
            self.link = fresh
            guard fresh.target == link.target, fresh.title == link.title else {
                problem = "The app changed. Review the new details before continuing."
                return
            }
            switch action {
            case .install:
                let opened = await UIApplication.shared.open(fresh.install)
                state.handoff(fresh.target, opened: opened)
            case .safari:
                if !(await UIApplication.shared.open(fresh.page)) {
                    problem = "Couldn’t open Safari. Try sharing the install page."
                }
            case .refresh, .check: break
            }
        } catch {
            if !Task.isCancelled { problem = error.localizedDescription }
        }
    }
}

enum InstallAction: String {
    case install = "Requesting installation…"
    case safari = "Opening Safari…"
    case check = "Opening app…"
    case refresh = "Refreshing link…"
}

struct InstallDetails: View {
    let link: InstallLink
    let verification: InstallVerification
    let opening: InstallAction?
    @Binding var problem: String?
    let perform: (InstallAction) -> Void
    @State private var icon: UIImage?

    private var target: InstallTarget { link.target }

    var body: some View {
        let deadlines = verification.deadlines + [link.expires]
        TimelineView(.explicit([Date.distantPast] + deadlines.sorted())) { _ in
            let status = verification.status(for: target)
            ScrollView {
                VStack(spacing: Tokens.Space.xxxl) {
                    header
                    notice(status)
                    if let problem {
                        BannerCard(symbol: "exclamationmark.triangle", tint: Tokens.Tone.held,
                                   title: "Couldn’t open", message: problem, dismiss: { self.problem = nil })
                    }
                    actions(status, now: .now)
                }
                .padding(Tokens.Space.xxl)
                .frame(maxWidth: 480)
                .frame(maxWidth: .infinity)
            }
        }
        .task(id: link.icon) {
            icon = nil
            guard let data = link.icon else { return }
            let image = await Self.thumbnail(data)
            if !Task.isCancelled { icon = image }
        }
    }

    @concurrent private static func thumbnail(_ data: Data) async -> UIImage? {
        guard data.starts(with: [137, 80, 78, 71, 13, 10, 26, 10]),
              let source = CGImageSourceCreateWithData(data as CFData, nil),
              CGImageSourceGetCount(source) == 1,
              let info = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any],
              let width = info[kCGImagePropertyPixelWidth] as? Int, (1...512).contains(width),
              info[kCGImagePropertyPixelHeight] as? Int == width,
              let image = CGImageSourceCreateImageAtIndex(source, 0, [kCGImageSourceShouldCacheImmediately: true] as CFDictionary)
        else { return nil }
        return UIImage(cgImage: image)
    }

    private var header: some View {
        VStack(spacing: Tokens.Space.s) {
            let side = Tokens.Size.agentIconLarge * 2
            if let icon {
                Image(uiImage: icon).resizable().scaledToFit().frame(width: side, height: side)
                    .clipShape(.rect(cornerRadius: side * Tokens.Ratio.tileRadius))
                    .accessibilityHidden(true)
            } else {
                GlyphTile(symbol: "app", color: .accentColor, side: side)
            }
            Text(verbatim: link.title).font(.title.bold()).padding(.top, Tokens.Space.m)
            Text("Version \(target.version)" + (target.build.map { " · Build \($0)" } ?? ""))
                .font(.subheadline.monospacedDigit())
            Text(verbatim: target.bundle).font(.footnote).foregroundStyle(.secondary)
        }
        .textSelection(.enabled)
        .multilineTextAlignment(.center)
        .padding(.top, Tokens.Space.xxxl)
    }

    @ViewBuilder private func notice(_ status: InstallTarget.Status) -> some View {
        switch status {
        case .ready:
            BannerCard(symbol: "arrow.down.app", title: "Ready to install",
                       message: target.isSelf
                        ? "Install updates an OTA copy. Switching from TestFlight? Open the page in Safari before removing Sheprd. Pairings stay in Keychain."
                        : "Tap Install, then confirm in the iOS alert. Follow the download on your Home Screen.")
        case .failed:
            BannerCard(symbol: "exclamationmark.triangle", tint: Tokens.Tone.held, title: "Install request failed",
                       message: "iOS couldn’t open the install link. Try again or open the page in Safari.")
        case .requested:
            BannerCard(symbol: "clock", tint: Tokens.Status.working, title: "Install requested", message: instructions)
        case .checking:
            BannerCard(symbol: "arrow.up.forward.app", title: "Waiting for verification",
                       message: "In the app, choose Verify in Sheprd. If that option is missing, compare the version and build manually.")
        case .expired:
            BannerCard(symbol: "clock", tint: Tokens.Tone.held, title: "Verification expired",
                       message: "No reply within five minutes. Open the app to start a new check.")
        case .openFailed:
            BannerCard(symbol: "exclamationmark.triangle", tint: Tokens.Tone.held, title: "Couldn’t open app",
                       message: "Check the download on your Home Screen. If the app doesn’t support verification, compare its version and build manually.")
        case .different(let version, let build):
            BannerCard(symbol: "exclamationmark.triangle", tint: Tokens.Tone.held, title: "Different build running",
                       message: "The app reported version \(version), build \(build). Check the download on your Home Screen and try again.")
        case .verified:
            BannerCard(symbol: "checkmark", tint: Tokens.Status.done, title: "Installation verified",
                       message: "The running app matched this bundle ID, version and build.")
        }
    }

    private var instructions: String {
        let prompt = "Confirm Install in the iOS alert. Follow the download on your Home Screen. "
        if target.canOpen { return prompt + "When it finishes, tap Open App to verify the build." }
        if target.isSelf && target.build != nil { return prompt + "Reopen this link in Sheprd to check the running build." }
        return prompt + "Open the app yourself to check its version. Automatic verification is unavailable."
    }

    private func actions(_ status: InstallTarget.Status, now: Date) -> some View {
        let installFirst = status == .ready || status == .failed
        return VStack(spacing: Tokens.Space.l) {
            if let opening { ProgressView(opening.rawValue) }
            if installFirst {
                Button { perform(.install) } label: {
                    Label(status == .ready ? "Install" : "Retry Install", systemImage: "arrow.down.app")
                        .frame(maxWidth: .infinity)
                }
                .buttonKind(.prominent)
            }
            if target.canOpen {
                Button { perform(.check) } label: {
                    Label(status == .verified ? "Open App to Recheck" : "Open App", systemImage: "arrow.up.forward.app")
                        .frame(maxWidth: .infinity)
                }
                .buttonKind(installFirst ? .secondary : .prominent)
            }
            if !installFirst && status != .verified {
                Button(status == .requested ? "No alert? Try again" : "Retry Install") { perform(.install) }
                    .buttonKind(.quiet).frame(minHeight: Tokens.Size.tapTargetIOS)
            }
            Button { perform(.safari) } label: {
                Label("Open in Safari", systemImage: "safari").frame(maxWidth: .infinity)
            }
            .buttonKind(.secondary)
            if now >= link.expires {
                Button("Refresh Expired Link") { perform(.refresh) }.buttonKind(.quiet)
            } else {
                ShareLink(item: link.page) {
                    Label("Share Install Page", systemImage: "square.and.arrow.up")
                        .frame(minHeight: Tokens.Size.tapTargetIOS)
                }
                .buttonKind(.quiet)
            }
        }
        .controlSize(.large)
        .disabled(opening != nil)
    }
}
