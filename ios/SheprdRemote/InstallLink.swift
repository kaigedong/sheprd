import Foundation
import SheprdRemoteCore

/// Validate both relay URLs together, before either one can reach ShareLink or UIApplication.
struct InstallLink: Decodable, Sendable {
    let page: URL
    let install: URL
    let title: String
    let target: InstallTarget
    let icon: Data?
    let expires: Date

    private struct Response: Decodable {
        struct Details: Decodable {
            let bundle: String
            let build: String?
            let verification: Bool?
            let icon: String?
        }

        let page: String
        let install: String
        let title: String
        let version: String
        let ios: Details?
        let expires: TimeInterval?
    }

    init(from decoder: Decoder) throws {
        let reply = try Response(from: decoder)
        guard let page = Self.pageURL(reply.page),
              let parts = URLComponents(url: page, resolvingAgainstBaseURL: false),
              let query = parts.percentEncodedQuery,
              let fields = URLComponents(string: "?" + query.replacingOccurrences(of: "+", with: "%20"))?.queryItems,
              fields.count == 3,
              let bundle = fields.first(where: { $0.name == "b" })?.value,
              fields.contains(URLQueryItem(name: "v", value: reply.version)),
              fields.contains(URLQueryItem(name: "t", value: reply.title)),
              reply.ios == nil || reply.ios?.bundle == bundle,
              bundle.wholeMatch(of: /[A-Za-z0-9._-]{1,155}/) != nil,
              reply.version.wholeMatch(of: /[A-Za-z0-9._+-]{1,32}/) != nil,
              let install = Self.installURL(reply.install, page: parts)
        else {
            throw DecodingError.dataCorrupted(.init(codingPath: decoder.codingPath,
                                                    debugDescription: "Invalid app install link"))
        }
        self.page = page
        self.install = install
        // The relay window lasts at most an hour, including with older
        // daemons which don't send an expiry.
        let limit = Date().addingTimeInterval(3600)
        expires = min(reply.expires.map(Date.init(timeIntervalSince1970:)) ?? limit, limit)
        title = !reply.title.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            && reply.title.unicodeScalars.count <= 64
            && !reply.title.unicodeScalars.contains(where: { $0.properties.isBidiControl || $0.properties.generalCategory == .control })
            ? reply.title : bundle
        target = InstallTarget(bundle: bundle, version: reply.version, build: reply.ios?.build,
                               optedIn: reply.ios?.verification == true)
        if let encoded = reply.ios?.icon, encoded.utf8.count <= 128 * 1024 {
            icon = Data(base64Encoded: encoded)
        } else {
            icon = nil
        }
    }

    private static func pageURL(_ raw: String) -> URL? {
        guard raw.utf8.count <= 4096, raw.hasPrefix("https://"),
              let url = URL(string: raw, encodingInvalidCharacters: false),
              let host = url.host(), !host.isEmpty,
              url.user == nil, url.password == nil, url.fragment == nil else { return nil }

        // Endpoint preserves a proxy's path before the fixed install route.
        // Validate each prefix segment without rewriting the signed URL.
        let path = url.path(percentEncoded: true)
        guard let route = path.firstMatch(of: /\/install\/[A-Za-z0-9_-]{43}\/[A-Za-z0-9_-]{43}\z/) else { return nil }
        for segment in path[..<route.range.lowerBound].split(separator: "/") {
            guard let decoded = segment.removingPercentEncoding,
                  decoded != ".", decoded != "..", !decoded.contains("/"), !decoded.contains("\\"),
                  decoded.rangeOfCharacter(from: .controlCharacters) == nil else { return nil }
        }
        return url
    }

    private static func installURL(_ raw: String, page: URLComponents) -> URL? {
        var manifest = page
        manifest.percentEncodedPath += "/manifest.plist"
        let prefix = "itms-services://?action=download-manifest&url="
        guard raw.utf8.count <= 16384, raw.hasPrefix(prefix),
              let url = URL(string: raw, encodingInvalidCharacters: false),
              let items = URLComponents(url: url, resolvingAgainstBaseURL: false)?.queryItems,
              items.count == 2, url.fragment == nil,
              items.last?.value == manifest.string else { return nil }
        return url
    }
}

extension RemoteClient {
    /// Opens a shared app's install link (`GET /api/v2/files/{key}/install`)
    /// on a relay that serves them; `install` is the `itms-services` link
    /// iOS installs from.
    func installLink(_ file: SharedFileLink, bearer: String) async throws -> InstallLink {
        try await send("GET", "/api/v2/files/" + file.id + "/install", bearer: bearer, timeout: 20)
    }
}
