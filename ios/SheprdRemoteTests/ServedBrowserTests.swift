import CommonCrypto
import CryptoKit
import Foundation
import Network
import Security
import SheprdRemoteCore
import XCTest
import os
@testable import SheprdRemote

final class ServedBrowserTests: XCTestCase {
    func testBrowserPageStreamsOverPinnedTLSAndRejectsWrongFingerprint() async throws {
        let server = try await LoopbackHTTPSServer.start(body: "<html><body>served mockup</body></html>")
        defer { server.stop() }

        let pinned = Fingerprint(certificate: server.certificateDER)
        let goodClient = RemoteClient(origin: server.origin, fingerprint: pinned)
        let (bytes, response) = try await goodClient.browserPage(
            "/api/v2/browser/t1/page/",
            method: "GET",
            headers: [:],
            body: nil,
            bearer: "test-token"
        )
        var received = Data()
        for try await byte in bytes {
            received.append(byte)
        }
        XCTAssertEqual(response.statusCode, 200)
        XCTAssertEqual(String(data: received, encoding: .utf8), "<html><body>served mockup</body></html>")
        XCTAssertEqual(server.receivedRequestCount, 1)

        let wrong = Fingerprint(certificate: Data("untrusted-certificate".utf8))
        XCTAssertNotEqual(wrong, pinned)
        let badClient = RemoteClient(origin: server.origin, fingerprint: wrong)
        do {
            let (badBytes, _) = try await badClient.browserPage(
                "/api/v2/browser/t1/page/",
                method: "GET",
                headers: [:],
                body: nil,
                bearer: "secret-token"
            )
            for try await _ in badBytes {}
            XCTFail("Expected wrong fingerprint to be rejected during TLS handshake")
        } catch let error as URLError {
            let tlsRejectionCodes: Set<URLError.Code> = [
                .cancelled,
                .serverCertificateUntrusted,
                .serverCertificateHasUnknownRoot,
                .secureConnectionFailed,
            ]
            XCTAssertTrue(
                tlsRejectionCodes.contains(error.code),
                "Expected TLS rejection URLError, got \(error.code.rawValue): \(error)"
            )
        }
        // The rejected TLS handshake must terminate before any HTTP request reaches the server.
        XCTAssertEqual(server.receivedRequestCount, 1)

        // Also verify buffered data requests (session-level challenge callback) accept
        // the pinned certificate and reject a wrong fingerprint on fresh connections.
        let bufferedGood = RemoteClient(origin: server.origin, fingerprint: pinned)
        let bufferedData = try await bufferedGood.fleetCall("GET", "/api/v2/home", body: nil, bearer: "test-token")
        XCTAssertEqual(String(data: bufferedData, encoding: .utf8), "<html><body>served mockup</body></html>")
        XCTAssertEqual(server.receivedRequestCount, 2)

        let bufferedBad = RemoteClient(origin: server.origin, fingerprint: wrong)
        do {
            _ = try await bufferedBad.fleetCall("GET", "/api/v2/home", body: nil, bearer: "secret-token")
            XCTFail("Expected wrong fingerprint to be rejected for buffered requests")
        } catch let error as URLError {
            let tlsRejectionCodes: Set<URLError.Code> = [
                .cancelled,
                .serverCertificateUntrusted,
                .serverCertificateHasUnknownRoot,
                .secureConnectionFailed,
            ]
            XCTAssertTrue(
                tlsRejectionCodes.contains(error.code),
                "Expected TLS rejection URLError, got \(error.code.rawValue): \(error)"
            )
        }
        XCTAssertEqual(server.receivedRequestCount, 2)
    }

    func testFirstPromptUsesFreshPinnedPoolAfterSameAddressReconnect() async throws {
        let server = try await LoopbackHTTPSServer.start(body: "{}")
        defer { server.stop() }
        var computer = try XCTUnwrap(DemoFleet.computers.first)
        computer.fingerprint = Fingerprint(certificate: server.certificateDER)
        let sessions = Sessions()
        sessions.connected(computer, at: server.origin)
        let first = try XCTUnwrap(sessions.liveClient(for: computer.device))
        XCTAssertTrue(first === sessions.liveClient(for: computer.device))
        sessions.disconnected(computer.device)
        XCTAssertNil(sessions.liveClient(for: computer.device))
        sessions.connected(computer, at: server.origin)
        let next = try XCTUnwrap(sessions.liveClient(for: computer.device))
        XCTAssertFalse(first.session === next.session)
        XCTAssertEqual(next.session.configuration.httpMaximumConnectionsPerHost, 2)
        let refusal = try await next.command(.prompt(text: "hello", attachments: [], shortcuts: []),
                                             pane: "chat", bearer: "test-token")
        XCTAssertNil(refusal)
        XCTAssertEqual(server.receivedRequestCount, 1)
    }

    func testFleetOfflineErrorSurvivesWebKitProcessBoundary() {
        let bridged = BrowserTabURL.schemeError(FleetError.offline("m4max"))
        let roundTripped = NSError(domain: bridged.domain, code: bridged.code, userInfo: bridged.userInfo)
        XCTAssertEqual(roundTripped.localizedDescription, "m4max is not connected.")
    }
}

/// Minimal loopback HTTPS server backed by an ephemeral in-memory self-signed
/// P-256 certificate so pinned-TLS streaming tests exercise the real TLS
/// handshake without committed key material or expiring fixtures.
private final class LoopbackHTTPSServer: @unchecked Sendable {
    let port: UInt16
    let certificateDER: Data
    var origin: String { "https://127.0.0.1:\(port)" }
    var receivedRequestCount: Int { state.withLock { $0.requestCount } }

    private let listener: NWListener
    private let queue: DispatchQueue
    private let state: OSAllocatedUnfairLock<State>

    private struct State {
        var requestCount = 0
        var connections: [NWConnection] = []
    }

    private init(
        listener: NWListener,
        port: UInt16,
        certificateDER: Data,
        queue: DispatchQueue,
        state: OSAllocatedUnfairLock<State>
    ) {
        self.listener = listener
        self.port = port
        self.certificateDER = certificateDER
        self.queue = queue
        self.state = state
    }

    static func start(body: String) async throws -> LoopbackHTTPSServer {
        let (identity, certDER) = try EphemeralLoopbackIdentity.make()
        guard let secIdentity = sec_identity_create(identity) else {
            throw TestServerError.identityCreationFailed
        }

        let tls = NWProtocolTLS.Options()
        sec_protocol_options_set_local_identity(tls.securityProtocolOptions, secIdentity)
        let parameters = NWParameters(tls: tls, tcp: .init())
        parameters.requiredLocalEndpoint = .hostPort(host: "127.0.0.1", port: .any)

        let listener = try NWListener(using: parameters)
        let responseBody = Data(body.utf8)
        let responseData = Data(
            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: \(responseBody.count)\r\nConnection: close\r\n\r\n".utf8
        ) + responseBody

        let queue = DispatchQueue(label: "so.pen.herdr.remote.tests.https.listener")
        let state = OSAllocatedUnfairLock(initialState: State())

        listener.newConnectionHandler = { connection in
            state.withLock { $0.connections.append(connection) }
            connection.start(queue: queue)
            Self.readAndRespond(on: connection, buffer: Data(), response: responseData, state: state)
        }

        try await withCheckedThrowingContinuation { (ready: CheckedContinuation<Void, Error>) in
            listener.stateUpdateHandler = { status in
                switch status {
                case .ready:
                    listener.stateUpdateHandler = nil
                    ready.resume()
                case let .failed(error):
                    listener.stateUpdateHandler = nil
                    ready.resume(throwing: error)
                case .cancelled:
                    listener.stateUpdateHandler = nil
                    ready.resume(throwing: CancellationError())
                default:
                    break
                }
            }
            listener.start(queue: queue)
        }

        guard let port = listener.port?.rawValue else {
            listener.cancel()
            throw TestServerError.noAssignedPort
        }
        return LoopbackHTTPSServer(
            listener: listener,
            port: port,
            certificateDER: certDER,
            queue: queue,
            state: state
        )
    }

    func stop() {
        listener.cancel()
        let active = state.withLock { state -> [NWConnection] in
            let list = state.connections
            state.connections.removeAll()
            return list
        }
        for connection in active {
            connection.cancel()
        }
    }

    private static func readAndRespond(
        on connection: NWConnection,
        buffer: Data,
        response: Data,
        state: OSAllocatedUnfairLock<State>
    ) {
        connection.receive(minimumIncompleteLength: 1, maximumLength: 4096) { data, _, isComplete, error in
            if error != nil {
                connection.cancel()
                return
            }
            var accumulated = buffer
            if let data { accumulated.append(data) }
            if accumulated.range(of: Data("\r\n\r\n".utf8)) != nil {
                state.withLock { $0.requestCount += 1 }
                connection.send(content: response, completion: .contentProcessed { _ in
                    connection.cancel()
                })
                return
            }
            if isComplete || accumulated.count > 65_536 {
                connection.cancel()
                return
            }
            Self.readAndRespond(on: connection, buffer: accumulated, response: response, state: state)
        }
    }

    private enum TestServerError: Error {
        case identityCreationFailed
        case noAssignedPort
    }
}

/// Builds an ephemeral self-signed P-256 X.509 v3 certificate for `127.0.0.1`
/// and imports it into an in-memory `SecIdentity` via `SecPKCS12Import`.
private enum EphemeralLoopbackIdentity {
    enum BuildError: Error {
        case pkcs12ImportFailed(OSStatus)
        case missingIdentity
        case cryptoFailed(CCCryptorStatus)
    }

    static func make() throws -> (SecIdentity, Data) {
        let key = P256.Signing.PrivateKey()
        let sigAlg = seq([oid([0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x04, 0x03, 0x02])]) // ecdsa-with-SHA256
        let subject = seq([set([seq([oid([0x55, 0x04, 0x03]), tlv(0x0C, Data("127.0.0.1".utf8))])])])
        let now = Date()
        let validity = seq([
            utcTime(now.addingTimeInterval(-3600)),
            utcTime(now.addingTimeInterval(86_400)),
        ])
        let basicConstraints = seq([
            oid([0x55, 0x1D, 0x13]),
            tlv(0x01, Data([0xFF])),
            octets(seq([tlv(0x01, Data([0xFF]))])),
        ])
        let keyUsage = seq([
            oid([0x55, 0x1D, 0x0F]),
            tlv(0x01, Data([0xFF])),
            octets(tlv(0x03, Data([0x02, 0x84]))), // digitalSignature | keyCertSign
        ])
        let eku = seq([
            oid([0x55, 0x1D, 0x25]),
            octets(seq([oid([0x2B, 0x06, 0x01, 0x05, 0x05, 0x07, 0x03, 0x01])])), // serverAuth
        ])
        let san = seq([
            oid([0x55, 0x1D, 0x11]),
            octets(seq([tlv(0x87, Data([127, 0, 0, 1]))])), // iPAddress 127.0.0.1
        ])
        let extensions = explicit(3, seq([basicConstraints, keyUsage, eku, san]))

        let tbs = seq([
            explicit(0, int([0x02])), // v3
            int([0x01]),
            sigAlg,
            subject,
            validity,
            subject,
            key.publicKey.derRepresentation,
            extensions,
        ])
        let signature = try key.signature(for: tbs).derRepresentation
        let certDER = seq([tbs, sigAlg, bitString(signature)])

        let password = "test"
        let pfx = try buildPKCS12(privateKeyDER: key.derRepresentation, certificateDER: certDER, password: password)

        var imported: CFArray?
        let status = SecPKCS12Import(
            pfx as CFData,
            [kSecImportExportPassphrase as String: password] as CFDictionary,
            &imported
        )
        guard status == errSecSuccess else {
            throw BuildError.pkcs12ImportFailed(status)
        }
        guard let entries = imported as? [[String: Any]],
              let rawIdentity = entries.first?[kSecImportItemIdentity as String],
              CFGetTypeID(rawIdentity as CFTypeRef) == SecIdentityGetTypeID()
        else {
            throw BuildError.missingIdentity
        }
        let identity = rawIdentity as! SecIdentity
        return (identity, certDER)
    }

    private static func buildPKCS12(privateKeyDER: Data, certificateDER: Data, password: String) throws -> Data {
        let salt = Data([0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08])
        let iv = Data(repeating: 0x11, count: 16)
        let encryptedKey = try encryptPBES2AES256(privateKeyDER, password: password, salt: salt, iv: iv)

        let oidData: [UInt8] = [0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x07, 0x01]
        let oidShroudedKeyBag: [UInt8] = [0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x0C, 0x0A, 0x01, 0x02]
        let oidCertBag: [UInt8] = [0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x0C, 0x0A, 0x01, 0x03]
        let oidX509Cert: [UInt8] = [0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x09, 0x16, 0x01]
        let oidLocalKeyId: [UInt8] = [0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x09, 0x15]
        let oidSHA256: [UInt8] = [0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x01]
        let oidPBES2: [UInt8] = [0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x05, 0x0D]
        let oidPBKDF2: [UInt8] = [0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x05, 0x0C]
        let oidHMACSHA256: [UInt8] = [0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x02, 0x09]
        let oidAES256CBC: [UInt8] = [0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x01, 0x2A]

        let pbkdf2Params = seq([octets(salt), int([0x01]), seq([oid(oidHMACSHA256), tlv(0x05, Data())])])
        let pbes2Alg = seq([
            oid(oidPBES2),
            seq([seq([oid(oidPBKDF2), pbkdf2Params]), seq([oid(oidAES256CBC), octets(iv)])]),
        ])
        let encryptedPrivateKeyInfo = seq([pbes2Alg, octets(encryptedKey)])

        let attrs = set([seq([oid(oidLocalKeyId), set([octets(Data([0x01]))])])])
        let keyBag = seq([oid(oidShroudedKeyBag), explicit(0, encryptedPrivateKeyInfo), attrs])
        let certBag = seq([oid(oidCertBag), explicit(0, seq([oid(oidX509Cert), explicit(0, octets(certificateDER))])), attrs])

        let authenticatedSafe = seq([seq([oid(oidData), explicit(0, octets(seq([keyBag, certBag])))])])
        let authSafe = seq([oid(oidData), explicit(0, octets(authenticatedSafe))])

        let macKey = pkcs12MacKeySHA256(salt: salt, password: password)
        let mac = Data(HMAC<SHA256>.authenticationCode(for: authenticatedSafe, using: macKey))
        let macData = seq([seq([seq([oid(oidSHA256), tlv(0x05, Data())]), octets(mac)]), octets(salt), int([0x01])])
        return seq([int([0x03]), authSafe, macData])
    }

    private static func pkcs12MacKeySHA256(salt: Data, password: String) -> SymmetricKey {
        let blockSize = 64
        let diversifier = Data(repeating: 3, count: blockSize)
        let paddedSaltCount = ((salt.count + blockSize - 1) / blockSize) * blockSize
        var paddedSalt = Data(capacity: paddedSaltCount)
        for index in 0..<paddedSaltCount { paddedSalt.append(salt[index % salt.count]) }

        var bmpPassword = Data()
        for unit in password.utf16 {
            bmpPassword.append(UInt8(unit >> 8))
            bmpPassword.append(UInt8(unit & 0xFF))
        }
        bmpPassword.append(contentsOf: [0x00, 0x00])
        let paddedPasswordCount = ((bmpPassword.count + blockSize - 1) / blockSize) * blockSize
        var paddedPassword = Data(capacity: paddedPasswordCount)
        for index in 0..<paddedPasswordCount { paddedPassword.append(bmpPassword[index % bmpPassword.count]) }

        return SymmetricKey(data: Data(SHA256.hash(data: diversifier + paddedSalt + paddedPassword)))
    }

    private static func encryptPBES2AES256(_ plaintext: Data, password: String, salt: Data, iv: Data) throws -> Data {
        var derived = [UInt8](repeating: 0, count: 32)
        let passwordUTF8 = Array(password.utf8)
        let kdfStatus = salt.withUnsafeBytes { saltPtr in
            CCKeyDerivationPBKDF(
                CCPBKDFAlgorithm(kCCPBKDF2),
                password, passwordUTF8.count,
                saltPtr.bindMemory(to: UInt8.self).baseAddress, salt.count,
                CCPseudoRandomAlgorithm(kCCPRFHmacAlgSHA256),
                1,
                &derived, derived.count
            )
        }
        guard kdfStatus == kCCSuccess else { throw BuildError.cryptoFailed(kdfStatus) }

        var output = [UInt8](repeating: 0, count: plaintext.count + kCCBlockSizeAES128)
        var outputLength = 0
        let cryptStatus = plaintext.withUnsafeBytes { inputPtr in
            iv.withUnsafeBytes { ivPtr in
                CCCrypt(
                    CCOperation(kCCEncrypt),
                    CCAlgorithm(kCCAlgorithmAES),
                    CCOptions(kCCOptionPKCS7Padding),
                    derived, derived.count,
                    ivPtr.baseAddress,
                    inputPtr.baseAddress, plaintext.count,
                    &output, output.count,
                    &outputLength
                )
            }
        }
        guard cryptStatus == kCCSuccess else { throw BuildError.cryptoFailed(cryptStatus) }
        return Data(output.prefix(outputLength))
    }

    private static func derLength(_ count: Int) -> Data {
        if count < 0x80 { return Data([UInt8(count)]) }
        var bytes: [UInt8] = []
        var value = count
        while value > 0 {
            bytes.insert(UInt8(value & 0xFF), at: 0)
            value >>= 8
        }
        return Data([0x80 | UInt8(bytes.count)] + bytes)
    }

    private static func tlv(_ tag: UInt8, _ body: Data) -> Data {
        Data([tag]) + derLength(body.count) + body
    }

    private static func seq(_ items: [Data]) -> Data { tlv(0x30, items.reduce(Data(), +)) }
    private static func set(_ items: [Data]) -> Data { tlv(0x31, items.reduce(Data(), +)) }
    private static func oid(_ bytes: [UInt8]) -> Data { tlv(0x06, Data(bytes)) }
    private static func int(_ bytes: [UInt8]) -> Data { tlv(0x02, Data(bytes)) }
    private static func octets(_ data: Data) -> Data { tlv(0x04, data) }
    private static func bitString(_ data: Data) -> Data { tlv(0x03, Data([0x00]) + data) }
    private static func explicit(_ tag: UInt8, _ data: Data) -> Data { tlv(0xA0 | tag, data) }

    private static func utcTime(_ date: Date) -> Data {
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.timeZone = TimeZone(secondsFromGMT: 0)
        formatter.dateFormat = "yyMMddHHmmss'Z'"
        return tlv(0x17, Data(formatter.string(from: date).utf8))
    }
}
