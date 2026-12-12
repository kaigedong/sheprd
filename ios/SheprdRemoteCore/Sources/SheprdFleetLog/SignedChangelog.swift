import Foundation
import SheprdRemoteCore

/// A site signature and the exact release notes it covers, downloaded and cached together.
public enum SignedChangelog {
    private struct Request: Encodable {
        let call = "verify_changelog"
        let platform = "ios"
        let file: String
    }

    private struct Answer: Decodable {
        let verified: Bool
    }

    public static func verifiedJSON(_ data: Data) throws -> Data {
        let answer = try FleetLogFFI.call(Request(file: Base64URL.encode(data)))
        guard try JSONDecoder().decode(Answer.self, from: answer).verified else {
            throw URLError(.cannotDecodeContentData)
        }
        return Data(data.dropFirst(64))
    }
}
