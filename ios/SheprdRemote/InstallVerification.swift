import Foundation
import Observation

struct InstallTarget: Codable, Equatable, Sendable {
    let bundle: String
    let version: String
    let build: String?
    private let optedIn: Bool

    init(bundle: String, version: String, build: String?, optedIn: Bool) {
        self.bundle = bundle
        self.version = version
        self.build = build.flatMap { Self.validBuild($0) ? $0 : nil }
        self.optedIn = optedIn
    }

    // The original client predates the plist marker and has its own reply host.
    var legacy: Bool { bundle == "so.pen.tempo" && !optedIn }
    var isSelf: Bool { bundle == Bundle.main.bundleIdentifier }
    var canOpen: Bool {
        guard !isSelf, optedIn || legacy, let build, Self.validBuild(build), Self.validVersion(version),
              bundle.utf8.count <= 155,
              bundle.wholeMatch(of: /[A-Za-z][A-Za-z0-9-]*(?:\.[A-Za-z0-9-]+)+/) != nil
        else { return false }
        return true
    }

    static func validVersion(_ value: String) -> Bool {
        value.utf8.count <= 32 && value.wholeMatch(of: /[0-9]+(?:\.[0-9]+){0,2}/) != nil
    }

    static func validBuild(_ value: String) -> Bool {
        value.utf8.count <= 32 && value.wholeMatch(of: /[0-9]+(?:\.[0-9]+){0,2}(?:(?:d|a|b|fc)[0-9]+)?/) != nil
    }

    enum Status: Equatable {
        case ready, requested, failed, checking, expired, openFailed, verified
        case different(version: String, build: String)
    }

    func compare(version: String, build: String) -> Status {
        self.version == version && self.build == build ? .verified : .different(version: version, build: build)
    }
}

/// Keep only the latest check across app switches. Never persist the share URL or relay secret.
@MainActor
@Observable
final class InstallVerification {
    private enum Phase: Codable {
        case requested, failed, openFailed
        case checking(UUID)
        case reply(version: String, build: String)
    }

    private struct Request: Codable {
        let target: InstallTarget
        let date: Date
        let phase: Phase
    }

    // A callback may relaunch Sheprd without the original installer sheet.
    struct ResumedCheck: Identifiable {
        let id: UUID
        let bundle: String
        let version: String
        let build: String
        let matches: Bool
    }

    var resumedCheck: ResumedCheck?
    private let processStart = Date()
    private let defaults: UserDefaults
    private static let key = "recentAppInstall.v1"
    private var request: Request? {
        didSet {
            defaults.set(try? request.map { try JSONEncoder().encode($0) }, forKey: Self.key)
        }
    }

    init(defaults: UserDefaults = .standard) {
        self.defaults = defaults
        if let data = defaults.data(forKey: Self.key) {
            request = try? JSONDecoder().decode(Request.self, from: data)
        }
    }

    var deadlines: [Date] {
        guard let request else { return [] }
        return [request.date.addingTimeInterval(300), request.date.addingTimeInterval(3600)]
    }

    func status(for target: InstallTarget, now: Date = Date()) -> InstallTarget.Status {
        let running = Bundle.main
        let recent = request.flatMap {
            $0.target == target && (0..<3600).contains(now.timeIntervalSince($0.date)) ? $0 : nil
        }
        if target.bundle == running.bundleIdentifier, target.build != nil,
           let version = running.infoDictionary?["CFBundleShortVersionString"] as? String,
           let build = running.infoDictionary?["CFBundleVersion"] as? String {
            let match = target.compare(version: version, build: build)
            if match == .verified { return match }
            if let recent, case .requested = recent.phase, recent.date < processStart { return match }
        }
        guard let recent else { return .ready }
        switch recent.phase {
        case .requested: return .requested
        case .failed: return .failed
        case .openFailed: return .openFailed
        case .checking: return now.timeIntervalSince(recent.date) < 300 ? .checking : .expired
        case let .reply(version, build): return target.compare(version: version, build: build)
        }
    }

    func handoff(_ target: InstallTarget, opened: Bool, now: Date = Date()) {
        request = Request(target: target, date: now, phase: opened ? .requested : .failed)
    }

    func openApp(for target: InstallTarget, now: Date = Date()) -> URL? {
        let nonce = UUID()
        guard target.canOpen,
              let url = URL(string: "\(target.bundle)://verify-install/\(nonce.uuidString)") else { return nil }
        request = Request(target: target, date: now, phase: .checking(nonce))
        return url
    }

    func failedToOpen(_ url: URL) {
        guard let request, case let .checking(nonce) = request.phase,
              nonce.uuidString == url.lastPathComponent else { return }
        self.request = Request(target: request.target, date: request.date, phase: .openFailed)
    }

    func receive(_ url: URL, now: Date = Date()) {
        guard let current = request, case let .checking(nonce) = current.phase,
              (0..<300).contains(now.timeIntervalSince(current.date)),
              current.target.canOpen, url.absoluteString.utf8.count <= 320 else { return }
        let prefix = current.target.legacy
            ? "sheprd://tempo-install/\(nonce.uuidString)/"
            : "sheprd://install-check/\(nonce.uuidString)/\(current.target.bundle)/"
        guard url.absoluteString.hasPrefix(prefix) else { return }
        let fields = url.absoluteString.dropFirst(prefix.count).split(separator: "/", omittingEmptySubsequences: false)
        guard fields.count == 2 else { return }
        let version = String(fields[0])
        let build = String(fields[1])
        guard InstallTarget.validVersion(version), InstallTarget.validBuild(build) else { return }
        request = Request(target: current.target, date: now, phase: .reply(version: version, build: build))
        if current.date < processStart {
            resumedCheck = ResumedCheck(id: nonce, bundle: current.target.bundle, version: version, build: build,
                                        matches: current.target.compare(version: version, build: build) == .verified)
        }
    }
}
