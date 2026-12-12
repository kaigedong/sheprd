import SheprdFleetLog
import SwiftUI

/// Only plain text from the public site. The order is the order of publication.
struct MobileRelease: Decodable, Identifiable, Sendable {
    struct Change: Decodable, Sendable {
        let kind: String
        let text: String
    }

    let version: String?
    let build: String?
    let builds: Int?
    let date: String?
    let changes: [Change]

    var id: String { version ?? "beta" }
    static var versionName: String { Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String ?? "" }
    static var buildNumber: String { Bundle.main.infoDictionary?["CFBundleVersion"] as? String ?? "" }

    /// Where to name the installed build when no release row can carry the
    /// Installed badge: in the beta header, or on its own once betas are promoted.
    enum InstalledLabel: Equatable { case none, beta, alone }

    static func installedLabel(_ releases: [Self], build: String) -> InstalledLabel {
        guard let first = releases.first else { return .none }
        if releases.contains(where: { $0.version != nil && $0.build == build }) { return .none }
        return first.builds == nil ? .alone : .beta
    }

    static func decode(_ data: Data) throws -> [Self] {
        guard data.count <= limit else { throw URLError(.dataLengthExceedsMaximum) }
        let releases = try JSONDecoder().decode([Self].self, from: data)
        guard (1...21).contains(releases.count), Set(releases.map(\.id)).count == releases.count else {
            throw URLError(.cannotParseResponse)
        }
        for (index, release) in releases.enumerated() {
            if let count = release.builds {
                guard index == 0, count > 0, release.version == nil, release.build == nil else {
                    throw URLError(.cannotParseResponse)
                }
            } else if release.version?.isEmpty != false || release.build?.isEmpty != false {
                throw URLError(.cannotParseResponse)
            }
        }
        return releases
    }

    private static let limit = 512 * 1024
    private static let signedLimit = limit + 64
    private static let file = "ios-changelog.json.signed"

    @concurrent static func load(cached: Bool) async throws -> [Self] {
        let url = URL.cachesDirectory.appending(path: file)
        if cached {
            let handle = try FileHandle(forReadingFrom: url)
            defer { try? handle.close() }
            let data = try handle.read(upToCount: signedLimit + 1) ?? Data()
            return try decode(SignedChangelog.verifiedJSON(data))
        }
        let session = PublicRelayDownload.session()
        defer { session.invalidateAndCancel() }
        let data = try await PublicRelayDownload.download(file, limit: signedLimit, session: session)
        let releases = try decode(SignedChangelog.verifiedJSON(data))
        try Task.checkCancellation()
        try? data.write(to: url, options: .atomic)
        return releases
    }
}

struct ChangelogView: View {
    @State private var releases: [MobileRelease] = []
    @State private var expanded = Set<String>()
    @State private var failed = false
    @State private var attempt = 0
    @AppStorage("lastChangelogBuild") private var lastBuild = ""
    @State private var previous = ""

    var body: some View {
        List {
            if failed {
                Section {
                    Text(releases.isEmpty ? "Couldn’t load the changelog." : "Couldn’t refresh. Showing saved changes.")
                    Button("Try Again") {
                        failed = false
                        attempt += 1
                    }
                }
            } else if releases.isEmpty {
                ProgressView("Loading release notes…")
            }
            let production = releases.filter { $0.version != nil }
            let installed = MobileRelease.installedLabel(releases, build: MobileRelease.buildNumber)
            if installed == .alone {
                Section { installedText }
            }
            if let beta = releases.first, let builds = beta.builds {
                Section {
                    HStack(spacing: Tokens.Space.l) {
                        if let icon = UIImage(named: "sheprd-github-app-200.png") {
                            Image(uiImage: icon).resizable().accessibilityHidden(true)
                                .frame(width: Tokens.Size.tapTargetIOS, height: Tokens.Size.tapTargetIOS)
                                .clipShape(.rect(cornerRadius: Tokens.Radius.sm))
                        }
                        VStack(alignment: .leading, spacing: Tokens.Space.xxs) {
                            Text("Recent betas").font(.title3.bold())
                            let count = builds == 1 ? "1 build" : "\(builds) builds"
                            Text(production.first?.version.map { "\(count) since \($0)" } ?? count)
                                .font(.subheadline).foregroundStyle(.secondary)
                            if installed == .beta { installedText }
                        }
                    }
                    notes(beta)
                }
            }
            ForEach(production) { release in
                Section {
                    HStack(spacing: Tokens.Space.m) {
                        Text(verbatim: release.id).font(.title3.bold())
                        if release.build == MobileRelease.buildNumber {
                            Pill(text: "Installed", color: Tokens.Status.done, ink: Tokens.StatusInk.done)
                        } else if release.build == previous {
                            Pill(text: "You had this", look: .neutral)
                        }
                        Spacer()
                        if let date = release.date {
                            Text(verbatim: date).font(.subheadline).foregroundStyle(.secondary)
                        }
                    }
                    notes(release)
                } header: {
                    if release.id == production.first?.id { Text("Releases") }
                }
            }
        }
        .navigationTitle("Changelog")
        .navigationBarTitleDisplayMode(.inline)
        .task(id: attempt) {
            if releases.isEmpty {
                previous = lastBuild
                releases = (try? await MobileRelease.load(cached: true)) ?? []
            }
            do {
                let fresh = try await MobileRelease.load(cached: false)
                guard !Task.isCancelled else { return }
                releases = fresh
                lastBuild = MobileRelease.buildNumber
            } catch {
                if !Task.isCancelled { failed = true }
            }
        }
    }

    private var installedText: some View {
        Text("Installed · \(MobileRelease.versionName) (\(MobileRelease.buildNumber))")
            .font(.caption).foregroundStyle(.secondary)
    }

    @ViewBuilder private func notes(_ release: MobileRelease) -> some View {
        let open = expanded.contains(release.id)
        let count = release.changes.count
        if count == 0 { Text("No changes for iOS.").foregroundStyle(.secondary) }
        changeRows(release, rows: 0..<min(count, 3))
        if count > 3 {
            Button(open ? "Show less" : "View all \(count) changes") {
                if open { expanded.remove(release.id) } else { expanded.insert(release.id) }
            }
            if open { changeRows(release, rows: 3..<count) }
        }
    }

    private func changeRows(_ release: MobileRelease, rows: Range<Int>) -> some View {
        ForEach(rows, id: \.self) { index in
            let change = release.changes[index]
            HStack(alignment: .firstTextBaseline, spacing: Tokens.Space.l) {
                Text(verbatim: change.kind).font(.subheadline.weight(.semibold))
                    .foregroundStyle(ink(change.kind)).frame(minWidth: 68, alignment: .leading)
                Text(verbatim: change.text).font(.callout)
            }
        }
    }

    private func ink(_ kind: String) -> Color {
        switch kind {
        case "New": Tokens.StatusInk.idle
        case "Fixed": Tokens.StatusInk.working
        case "Security": Tokens.ToneInk.attention
        default: .accentColor
        }
    }
}
