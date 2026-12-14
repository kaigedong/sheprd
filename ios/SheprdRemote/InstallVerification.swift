import Foundation
import Observation

struct InstallTarget: Codable, Equatable {
    static let tempo = "so.pen.tempo"
    static let sheprd = "so.pen.herdr.remote"

    let bundle: String
    let version: String
    let build: String?

    init(page: String, version: String, filename: String) {
        // The relay's manifest query identifies the package. Only our two OTA
        // recipes publish a known filename contract for the build number.
        let ids = URLComponents(string: page)?.queryItems?.filter { $0.name == "b" } ?? []
        bundle = ids.count == 1 ? ids.first?.value ?? "" : ""
        self.version = version
        let prefix: String
        switch bundle {
        case Self.tempo: prefix = "Tempo-"
        case Self.sheprd: prefix = "Sheprd-"
        default: build = nil; return
        }
        let number = String(filename.dropFirst(prefix.count).dropLast(4))
        build = filename.hasPrefix(prefix) && filename.hasSuffix(".ipa") && Self.valid(number) ? number : nil
    }

    var canVerifyTempo: Bool { bundle == Self.tempo && build != nil }

    fileprivate static func valid(_ number: String) -> Bool {
        let parts = number.split(separator: ".", omittingEmptySubsequences: false)
        return number.utf8.count <= 32 && (1...3).contains(parts.count)
            && parts.allSatisfy { !$0.isEmpty && $0.utf8.allSatisfy { (48...57).contains($0) } }
    }

    enum Status: Equatable {
        case ready, requested, checking, verified
        case different(version: String, build: String)
    }

    func compare(version: String, build: String) -> Status {
        self.version == version && self.build == build ? .verified : .different(version: version, build: build)
    }
}

/// The last local request survives an app switch or a cold launch. No file
/// links, computer identities or relay credentials are stored or passed on.
@MainActor
@Observable
final class InstallVerification {
    private struct Request: Codable {
        let target: InstallTarget
        let date: Date
        var requested = false
        var nonce: UUID?
        var version: String?
        var build: String?
    }

    private let defaults: UserDefaults
    private static let key = "recentAppInstall"
    private var request: Request? {
        didSet {
            if let request, let data = try? JSONEncoder().encode(request) {
                defaults.set(data, forKey: Self.key)
            } else {
                defaults.removeObject(forKey: Self.key)
            }
        }
    }

    init(defaults: UserDefaults = .standard) {
        self.defaults = defaults
        if let data = defaults.data(forKey: Self.key) {
            request = try? JSONDecoder().decode(Request.self, from: data)
        }
    }

    func status(for target: InstallTarget, now: Date = Date()) -> InstallTarget.Status {
        if target.bundle == Bundle.main.bundleIdentifier, target.build != nil,
           let info = Bundle.main.infoDictionary,
           let version = info["CFBundleShortVersionString"] as? String,
           let build = info["CFBundleVersion"] as? String,
           target.compare(version: version, build: build) == .verified { return .verified }
        guard let request, request.target == target, (0..<3600).contains(now.timeIntervalSince(request.date)) else {
            return .ready
        }
        if let version = request.version, let build = request.build {
            return target.compare(version: version, build: build)
        }
        if request.nonce != nil, now.timeIntervalSince(request.date) < 300 { return .checking }
        return request.requested ? .requested : .ready
    }

    func requested(_ target: InstallTarget) {
        request = Request(target: target, date: Date(), requested: true)
    }

    func openTempo(for target: InstallTarget, now: Date = Date()) -> URL? {
        guard target.canVerifyTempo else { return nil }
        let nonce = UUID()
        let requested = request?.target == target && request?.requested == true
        request = Request(target: target, date: now, requested: requested, nonce: nonce)
        return URL(string: "so.pen.tempo://verify-install/\(nonce.uuidString)")
    }

    func failedToOpen(_ url: URL) {
        guard let nonce = request?.nonce, nonce.uuidString == url.lastPathComponent else { return }
        request?.nonce = nil
    }

    func receive(_ url: URL, now: Date = Date()) {
        guard var current = request, let nonce = current.nonce,
              (0..<300).contains(now.timeIntervalSince(current.date)) else { return }
        let prefix = "sheprd://tempo-install/\(nonce.uuidString)/"
        guard url.absoluteString.hasPrefix(prefix) else { return }
        let fields = url.absoluteString.dropFirst(prefix.count).split(separator: "/", omittingEmptySubsequences: false)
        guard fields.count == 2, fields.allSatisfy({ InstallTarget.valid(String($0)) }) else { return }
        current.nonce = nil
        current.version = String(fields[0])
        current.build = String(fields[1])
        request = current
    }
}
