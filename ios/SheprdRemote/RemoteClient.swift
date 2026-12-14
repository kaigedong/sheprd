import CryptoKit
import Foundation
import SheprdRemoteCore
import Security
import os

private let log = Logger(subsystem: "so.pen.herdr.remote", category: "network")

/// What the terminal's action sheet asks of Sheprd.
enum TermAction: String, Encodable, CaseIterable {
    case splitRight = "split_right"
    case splitDown = "split_down"
    case zoom
    case newTab = "new_tab"
    case closePane = "close_pane"
    case closeTab = "close_tab"
}

/// Trusts a server only through the computer's own CA: the presented chain
/// must contain the certificate whose SHA-256 the pairing QR carried, and
/// the chain must then verify with that certificate as its only anchor
/// (host name and validity included). No profile install is needed, and no
/// other CA, public or installed, is accepted for these addresses. ATS
/// would still fail a non-local address such as Tailscale's 100.x after
/// this delegate accepts it, as the CA is not a system root;
/// `NSAllowsArbitraryLoads` in `project.yml` turns that check off, which
/// leaves this delegate as the only one. With ATS off it also refuses
/// what ATS would have: any load that is not `https` or `wss`, and every
/// redirect, so no address a computer sends can carry tokens in the clear.
final class PinnedTrust: NSObject, URLSessionTaskDelegate, Sendable {
    let fingerprint: Fingerprint

    init(fingerprint: Fingerprint) {
        self.fingerprint = fingerprint
    }

    func urlSession(_ session: URLSession, didCreateTask task: URLSessionTask) {
        guard Self.isEncrypted(task.originalRequest?.url) else { return task.cancel() }
    }

    func urlSession(
        _ session: URLSession,
        task: URLSessionTask,
        willPerformHTTPRedirection response: HTTPURLResponse,
        newRequest request: URLRequest
    ) async -> URLRequest? {
        nil
    }

    /// One line per request, failed or not: which addresses it used, and
    /// whether it rode a connection already open, tell a dead path from a
    /// daemon that is slow. `didCompleteWithError` is no use for this, as
    /// `URLSession` does not call it for async requests.
    func urlSession(_ session: URLSession, task: URLSessionTask, didFinishCollecting metrics: URLSessionTaskMetrics) {
        let last = metrics.transactionMetrics.last
        let request = task.originalRequest
        let route = PathFailure.route(request?.url)
        let took = PathFailure.seconds(.seconds(metrics.taskInterval.duration))
        let status = (task.response as? HTTPURLResponse)?.statusCode ?? 0
        let path = "\(last?.localAddress ?? "?") to \(last?.remoteAddress ?? "?") reused=\(last?.isReusedConnection ?? false)"
        let sent = last?.countOfRequestBodyBytesSent ?? 0
        if let error = task.error {
            let code = error as NSError
            log.error("\(request?.httpMethod ?? "?", privacy: .public) \(route, privacy: .public) at \(request?.url?.host() ?? "?", privacy: .public) failed \(code.code) in \(took, privacy: .public): \(path, privacy: .public) sent=\(sent)")
        } else {
            log.notice("\(request?.httpMethod ?? "?", privacy: .public) \(route, privacy: .public) at \(request?.url?.host() ?? "?", privacy: .public) answered \(status) in \(took, privacy: .public): \(path, privacy: .public) sent=\(sent)")
        }
    }

    static func isEncrypted(_ url: URL?) -> Bool {
        guard let scheme = url?.scheme?.lowercased() else { return false }
        return scheme == "https" || scheme == "wss"
    }

    func urlSession(
        _ session: URLSession,
        didReceive challenge: URLAuthenticationChallenge
    ) async -> (URLSession.AuthChallengeDisposition, URLCredential?) {
        respond(to: challenge)
    }

    /// `URLSession.bytes(for:)` uses an internal task delegate that dispatches
    /// server-trust challenges only to the task-level method, bypassing
    /// session-level `didReceive:`. Answering both keeps streaming requests
    /// (such as served browser pages) pinned to the computer's CA.
    func urlSession(
        _ session: URLSession,
        task: URLSessionTask,
        didReceive challenge: URLAuthenticationChallenge
    ) async -> (URLSession.AuthChallengeDisposition, URLCredential?) {
        respond(to: challenge)
    }

    private func respond(to challenge: URLAuthenticationChallenge) -> (URLSession.AuthChallengeDisposition, URLCredential?) {
        guard challenge.protectionSpace.authenticationMethod == NSURLAuthenticationMethodServerTrust,
              let trust = challenge.protectionSpace.serverTrust
        else { return (.performDefaultHandling, nil) }
        guard Self.evaluate(trust, pinned: fingerprint) else {
            return (.cancelAuthenticationChallenge, nil)
        }
        return (.useCredential, URLCredential(trust: trust))
    }

    static func evaluate(_ trust: SecTrust, pinned: Fingerprint) -> Bool {
        let chain = (SecTrustCopyCertificateChain(trust) as? [SecCertificate]) ?? []
        let der = chain.map { SecCertificateCopyData($0) as Data }
        guard let index = pinned.match(in: der) else { return false }
        guard SecTrustSetAnchorCertificates(trust, [chain[index]] as CFArray) == errSecSuccess,
              SecTrustSetAnchorCertificatesOnly(trust, true) == errSecSuccess
        else { return false }
        var error: CFError?
        return SecTrustEvaluateWithError(trust, &error)
    }
}

enum RemoteError: Error, LocalizedError {
    /// The status, and what to tell the person (`Refusal`).
    case status(Int, String)
    case notHTTP
    case unreachable

    var errorDescription: String? {
        switch self {
        case let .status(_, text): text
        case .notHTTP: "The computer's answer was not HTTP."
        case .unreachable: "None of the computer's addresses answered."
        }
    }
}

/// The daemon's API at one address, trusting only the pinned CA.
final class RemoteClient: Sendable {
    let origin: String
    let fingerprint: Fingerprint
    let session: URLSession

    /// The tags of the `Fleet.call` this request belongs to: each request
    /// gets the next, sent as `PathFailure.tagHeader` so the computer's
    /// log names it too.
    @TaskLocal static var callTags: CallTags?

    init(origin: String, fingerprint: Fingerprint) {
        self.origin = origin
        self.fingerprint = fingerprint
        let configuration = URLSessionConfiguration.ephemeral
        configuration.timeoutIntervalForRequest = 10
        configuration.waitsForConnectivity = false
        // Through a relay, each connection is a relay session, and a relay
        // allows four per dial key: two for calls leaves room for the live
        // socket and a reconnect.
        if URL(string: origin)?.host == "127.0.0.1" {
            configuration.httpMaximumConnectionsPerHost = 2
        }
        session = URLSession(
            configuration: configuration,
            delegate: PinnedTrust(fingerprint: fingerprint),
            delegateQueue: nil
        )
    }

    deinit {
        session.finishTasksAndInvalidate()
    }

    func claim(_ request: API.ClaimRequest) async throws -> API.ClaimResponse {
        try await send("POST", "/api/pair/claim", body: request)
    }

    func claimStatus(_ claim: String) async throws -> API.ClaimStatus {
        let escaped = claim.addingPercentEncoding(withAllowedCharacters: .urlPathAllowed) ?? claim
        return try await send("GET", "/api/pair/claim/\(escaped)")
    }

    func pairVoice<Body: Encodable, Answer: Decodable>(_ body: Body, bearer: String) async throws -> Answer {
        try await send("POST", "/api/v2/pair/voice", body: body, bearer: bearer, timeout: 18)
    }

    /// Whether this address answers at all, within three seconds.
    func ping() async -> Bool {
        (try? await fingerprint()) != nil
    }

    /// The fingerprint the computer at this address reports, within three
    /// seconds: an address saved on one network may be another computer
    /// on the next.
    func fingerprint() async throws -> String {
        struct Ping: Decodable { let fingerprint: String }
        let ping: Ping = try await send("GET", "/api/ping", timeout: 3)
        return ping.fingerprint
    }

    /// A chat's whole transcript (`GET /api/v2/chat/{pane}`).
    func chat(_ pane: String, bearer: String) async throws -> ChatSnapshot {
        try await send("GET", "/api/v2/chat/\(Self.segment(pane))", bearer: bearer)
    }

    /// Download directly to disk through the same pinned session as the chat.
    func download(_ file: SharedFileLink, bearer: String) async throws -> URL {
        guard let url = URL(string: origin + "/api/v2/files/" + file.id) else { throw RemoteError.unreachable }
        var request = URLRequest(url: url)
        request.timeoutInterval = 60
        request.setValue("Bearer \(bearer)", forHTTPHeaderField: "Authorization")
        let (temporary, response) = try await session.download(for: Self.tagged(request))
        guard let http = response as? HTTPURLResponse, http.statusCode == 200 else {
            try? FileManager.default.removeItem(at: temporary)
            let status = (response as? HTTPURLResponse)?.statusCode ?? 0
            throw RemoteError.status(status, status == 404
                ? "This file is unavailable. Ask the agent for a fresh link."
                : "The computer couldn’t send this file (HTTP \(status)).")
        }
        return temporary
    }

    /// Sends a chat command; answers why the chat refused it, if it did.
    func command(_ command: ChatCommand, pane: String, bearer: String, contextEpoch: String? = nil) async throws -> String? {
        let guardQuery = contextEpoch.map { "?context_epoch=" + Self.segment($0) } ?? ""
        struct Answer: Decodable { let rejected: String? }
        let answer: Answer = try await send(
            "POST", "/api/chat/\(Self.segment(pane))/command" + guardQuery, body: command, bearer: bearer
        )
        return answer.rejected
    }

    /// Uploads a picture for a prompt (JPEG, PNG, GIF, or WebP, at most
    /// 3.5 MB); answers the id a prompt's attachments name it by, and
    /// reports the share of its bytes sent as they go.
    func upload(
        _ image: Data,
        pane: String,
        bearer: String,
        progress: @escaping @Sendable (Double) -> Void = { _ in }
    ) async throws -> String {
        struct Answer: Decodable { let id: String }
        guard let url = URL(string: origin + "/api/chat/\(Self.segment(pane))/upload") else { throw RemoteError.unreachable }
        var request = URLRequest(url: url)
        request.httpMethod = "POST"
        request.timeoutInterval = 60
        request.setValue("application/octet-stream", forHTTPHeaderField: "Content-Type")
        request.setValue("Bearer \(bearer)", forHTTPHeaderField: "Authorization")
        let (data, response) = try await session.upload(for: Self.tagged(request), from: image, delegate: UploadWatcher(report: progress))
        let answer: Answer = try decode(data, response)
        return answer.id
    }

    func uploadAnswerFile(_ data: Data, name: String, pane: String, permission: PermissionId,
                          token: UUID, bearer: String) async throws -> String {
        struct Answer: Decodable { let id: String }
        let path = "/api/chat/\(Self.segment(pane))/questions/\(permission.value)/\(token.uuidString)/file"
        guard let safe = name.addingPercentEncoding(withAllowedCharacters: .alphanumerics),
              let url = URL(string: origin + path + "?name=" + safe) else { throw RemoteError.unreachable }
        var request = URLRequest(url: url)
        request.httpMethod = "POST"
        request.timeoutInterval = 60
        request.setValue("application/octet-stream", forHTTPHeaderField: "Content-Type")
        request.setValue("Bearer \(bearer)", forHTTPHeaderField: "Authorization")
        let (body, response) = try await session.upload(for: Self.tagged(request), from: data)
        let answer: Answer = try decode(body, response)
        return answer.id
    }

    /// Uploads a picture of the app's window an agent on the computer asked
    /// for (`sheprd phone snapshot`); answers the id its answer names.
    func snapshot(_ image: Data, bearer: String) async throws -> String {
        struct Answer: Decodable { let id: String }
        guard let url = URL(string: origin + "/api/agent/snapshot") else { throw RemoteError.unreachable }
        var request = URLRequest(url: url)
        request.httpMethod = "POST"
        request.timeoutInterval = 30
        request.setValue("application/octet-stream", forHTTPHeaderField: "Content-Type")
        request.setValue("Bearer \(bearer)", forHTTPHeaderField: "Authorization")
        let (data, response) = try await session.upload(for: Self.tagged(request), from: image)
        let answer: Answer = try decode(data, response)
        return answer.id
    }

    /// Uploads a picture before its workspace or chat pane exists
    /// (`POST /api/v2/uploads`), returning the opaque id attached to a
    /// creation's first prompt.
    func uploadImage(_ image: Data, bearer: String) async throws -> String {
        struct Answer: Decodable { let id: String }
        guard let url = URL(string: origin + "/api/v2/uploads") else { throw RemoteError.unreachable }
        var request = URLRequest(url: url)
        request.httpMethod = "POST"
        request.timeoutInterval = 45
        request.setValue("application/octet-stream", forHTTPHeaderField: "Content-Type")
        request.setValue("Bearer \(bearer)", forHTTPHeaderField: "Authorization")
        let (data, response) = try await session.upload(for: Self.tagged(request), from: image)
        let answer: Answer = try decode(data, response)
        return answer.id
    }

    /// The computer's open workspaces, chats, and pull requests.
    func home(bearer: String) async throws -> Home {
        try await send("GET", "/api/v2/home", bearer: bearer)
    }

    /// The agents and folders a new workspace or chat may use.
    func newOptions(bearer: String) async throws -> NewOptions {
        try await send("GET", "/api/v2/new", bearer: bearer)
    }

    /// What a new worktree of `cwd`'s repository may start from; nil from
    /// a computer too old to say, which offers only a new branch.
    func newSources(cwd: String, bearer: String) async throws -> NewSources? {
        do {
            return try await send("GET", "/api/v2/new/sources?\(Self.query(["cwd": cwd]))", bearer: bearer, timeout: Self.askTimeout)
        } catch RemoteError.status(404, _) {
            return nil
        }
    }

    func createProject(_ project: NewProjectRequest, bearer: String) async throws -> String {
        struct Answer: Decodable { let path: String }
        let answer: Answer = try await send("POST", "/api/v2/projects", body: project, bearer: bearer, timeout: 260)
        return answer.path
    }

    /// Creating waits up to ten seconds for the chat's program to report in.
    /// A pull request's head is fetched first, for up to a minute
    /// (`FETCH_WAIT` in the daemon's `sources.rs`), so that waits longer.
    func createWorkspace(_ request: NewWorkspaceRequest, bearer: String) async throws -> Created {
        let fetches = if case .pull = request.source { true } else { false }
        return try await send("POST", "/api/v2/workspaces", body: request, bearer: bearer, timeout: fetches ? 100 : 30)
    }

    /// Starts creating in the background: answers as soon as the request
    /// is checked. A computer too old for it answers 404.
    func startCreation(_ request: NewWorkspaceRequest, bearer: String) async throws -> CreationAccepted {
        try await send("POST", "/api/v2/creations", body: request, bearer: bearer, timeout: 15)
    }

    func creation(_ id: String, bearer: String) async throws -> CreationStatus {
        try await send("GET", "/api/v2/creations/\(Self.segment(id))", bearer: bearer, timeout: 10)
    }

    func startChat(_ request: NewChatRequest, workspace: String, bearer: String) async throws -> Created {
        try await send("POST", "/api/v2/workspaces/\(Self.segment(workspace))/chats", body: request, bearer: bearer, timeout: 30)
    }

    // MARK: Updates

    /// Where Sheprd's updater stands there. An older computer answers 404.
    func computerUpdate(bearer: String) async throws -> ComputerUpdate {
        try await send("GET", "/api/v2/update", bearer: bearer)
    }

    /// Asks Sheprd there to update and restart.
    func askToUpdate(bearer: String) async throws -> ComputerUpdate {
        try await send("POST", "/api/v2/update", bearer: bearer)
    }

    // MARK: Managed ACP Agents

    /// Installed/missing ACP coding agents and auth status on this computer.
    func computerAgents(bearer: String) async throws -> ManagedAgentsStatus {
        try await send("GET", "/api/v2/agents", bearer: bearer, timeout: 15)
    }

    /// Starts installing a missing ACP agent on this computer.
    func installComputerAgent(_ agentID: String, bearer: String) async throws -> ManagedAgentsStatus {
        try await send("POST", "/api/v2/agents/\(Self.segment(agentID))/install", bearer: bearer, timeout: 15)
    }

    /// Starts a headless sign-in flow for an installed ACP agent on this computer.
    func startComputerAgentAuth(_ agentID: String, methodID: String, bearer: String) async throws -> ManagedAgentsStatus {
        try await send(
            "POST",
            "/api/v2/agents/\(Self.segment(agentID))/auth/start",
            body: StartAgentAuthRequest(methodID: methodID),
            bearer: bearer,
            timeout: 15
        )
    }

    /// Submits an authorization code or API key to an active agent sign-in flow.
    func submitComputerAgentAuth(_ agentID: String, code: String, bearer: String) async throws -> ManagedAgentsStatus {
        try await send(
            "POST",
            "/api/v2/agents/\(Self.segment(agentID))/auth/submit",
            body: SubmitAgentAuthRequest(code: code),
            bearer: bearer,
            timeout: 15
        )
    }

    /// Cancels an active agent sign-in flow on this computer.
    func cancelComputerAgentAuth(_ agentID: String, bearer: String) async throws -> ManagedAgentsStatus {
        try await send("POST", "/api/v2/agents/\(Self.segment(agentID))/auth/cancel", bearer: bearer, timeout: 15)
    }

    // MARK: Load

    /// The computer's busy peaks over `range`. An older computer answers 404.
    func loadHistory(_ range: LoadHistory.Range, bearer: String) async throws -> LoadHistory {
        try await send("GET", "/api/v2/load/history?range=\(range.rawValue)", bearer: bearer)
    }

    // MARK: Provider Usage

    /// Connected LLM providers and their plan usage windows on this computer.
    /// An older computer answers 404.
    func providerUsage(bearer: String) async throws -> ProviderUsage {
        try await send("GET", "/api/v2/usage", bearer: bearer, timeout: 30)
    }

    /// Asks this computer to refresh LLM provider usage now.
    func refreshProviderUsage(bearer: String) async throws -> ProviderUsage {
        try await send("POST", "/api/v2/usage/refresh", body: NoBody(), bearer: bearer, timeout: 30)
    }

    // MARK: Hosts

    /// The other hosts this computer may pair the phone with.
    func hosts(bearer: String) async throws -> [HostLink] {
        let answer: API.Hosts = try await send("GET", "/api/v2/hosts", bearer: bearer)
        return answer.hosts
    }

    /// Hands over the key the phone made for `host`; answers where the
    /// phone now stands with it.
    func pairHost(_ host: String, publicKey: String, bearer: String) async throws -> HostState {
        try await send(
            "POST", "/api/v2/hosts/\(Self.segment(host))/pair",
            body: API.HostPairRequest(publicKey: publicKey), bearer: bearer
        )
    }

    /// Hands this phone's relay keys for another computer to this one, to
    /// carry there; posting the same request again reads where it stands.
    func carryRelay(_ request: API.HostRelayRequest, bearer: String) async throws -> API.HostRelayState {
        try await send("POST", "/api/v2/hosts/relay", body: request, bearer: bearer)
    }

    // MARK: Fleet

    /// A fleet call (`FleetClient`): JSON in, the answer's bytes out.
    func fleetCall(_ method: String, _ path: String, body: Data?, bearer: String) async throws -> Data {
        try await fleetResponse(method, path, body: body, bearer: bearer).0
    }

    /// `fleetCall` with the response, for a caller that reads its headers.
    func fleetResponse(
        _ method: String, _ path: String, body: Data?, bearer: String
    ) async throws -> (Data, HTTPURLResponse) {
        guard let url = URL(string: origin + path) else { throw RemoteError.unreachable }
        var request = URLRequest(url: url)
        request.httpMethod = method
        request.httpBody = body
        if body != nil { request.setValue("application/json", forHTTPHeaderField: "Content-Type") }
        request.setValue("Bearer \(bearer)", forHTTPHeaderField: "Authorization")
        let (data, response) = try await session.data(for: Self.tagged(request))
        guard let http = response as? HTTPURLResponse else { throw RemoteError.notHTTP }
        guard (200..<300).contains(http.statusCode) else {
            throw RemoteError.status(http.statusCode, Refusal.text(status: http.statusCode, body: data))
        }
        return (data, http)
    }

    // MARK: Browser tabs

    /// A request of a browser tab's page the computer serves
    /// (`/api/v2/browser/{tab}/page…`), answered as it streams in. A
    /// redirect comes back as is, as the session follows none. Cookies stay
    /// out of the session, which the daemon's other calls share.
    func browserPage(
        _ path: String, method: String, headers: [String: String], body: Data?, bearer: String
    ) async throws -> (URLSession.AsyncBytes, HTTPURLResponse) {
        guard let url = URL(string: origin + path) else { throw RemoteError.unreachable }
        var request = URLRequest(url: url)
        request.httpMethod = method
        request.httpBody = body
        request.httpShouldHandleCookies = false
        for (name, value) in headers { request.setValue(value, forHTTPHeaderField: name) }
        request.setValue("Bearer \(bearer)", forHTTPHeaderField: "Authorization")
        let (bytes, response) = try await session.bytes(for: Self.tagged(request))
        guard let http = response as? HTTPURLResponse else { throw RemoteError.notHTTP }
        return (bytes, http)
    }

    // MARK: Tags

    /// Offers this phone's copy of the computer's tags; answers those that
    /// stand, which are the computer's own if it heard of a later edit.
    func offerTags(_ tags: Home.Tags, bearer: String) async throws -> Home.Tags {
        try await send("PUT", "/api/v2/tags", body: tags, bearer: bearer)
    }

    // MARK: Favorites

    /// Stars or unstars the agent in `pane`; the computer's homes mark it.
    /// An older computer answers 404.
    func setFavorite(_ favorite: Bool, pane: String, bearer: String) async throws {
        struct Change: Encodable {
            let pane: String
            let favorite: Bool
        }
        let _: EmptyAnswer = try await send(
            "POST", "/api/v2/favorites", body: Change(pane: pane, favorite: favorite), bearer: bearer
        )
    }

    // MARK: Read marks

    /// Marks the agents in `panes` read or unread on every device; the
    /// computer's homes say so. An older computer answers 404.
    func setRead(_ read: Bool, panes: [String], bearer: String) async throws {
        struct Change: Encodable {
            let panes: [String]
            let read: Bool
        }
        let _: EmptyAnswer = try await send(
            "POST", "/api/v2/read", body: Change(panes: panes, read: read), bearer: bearer
        )
    }

    // MARK: Last workspace

    /// Tells the computer what a workspace was just made with; answers what
    /// it keeps, stamped by its clock. An older computer answers 404.
    func madeWorkspace(_ made: RecentWorkspace, bearer: String) async throws -> RecentWorkspace {
        try await send("PUT", "/api/v2/new/recent", body: made, bearer: bearer)
    }

    // MARK: Text shortcuts

    /// The computer's text shortcuts. An older computer answers 404, and
    /// leaves `shortcuts_ms` out of its home, so this is not asked of it.
    func shortcuts(bearer: String) async throws -> TextShortcuts {
        try await send("GET", "/api/v2/shortcuts", bearer: bearer)
    }

    /// Offers this phone's text shortcuts; answers those that stand, which
    /// are the computer's own if it heard of a later edit.
    func offerShortcuts(_ shortcuts: TextShortcuts, bearer: String) async throws -> TextShortcuts {
        try await send("PUT", "/api/v2/shortcuts", body: shortcuts, bearer: bearer)
    }

    // MARK: Signing

    /// The commits waiting there for this phone's signature. A computer too
    /// old to ask for one answers 404.
    func signingRequests(bearer: String) async throws -> SigningRequests {
        try await send("GET", "/api/v2/signing/requests", bearer: bearer)
    }

    func decideSigning(_ id: String, _ decision: SigningDecision, bearer: String) async throws -> SigningDecided.Outcome {
        let answer: SigningDecided = try await send("POST", "/api/v2/signing/requests/\(id)", body: decision, bearer: bearer)
        return answer.outcome
    }

    func enrollSigningKey(_ key: String, bearer: String) async throws {
        let _: SigningEnrolled = try await send("PUT", "/api/v2/signing/key", body: SigningEnrollment(key: key), bearer: bearer)
    }

    func forgetSigningKey(bearer: String) async throws {
        let _: SigningEnrolled = try await send("DELETE", "/api/v2/signing/key", bearer: bearer)
    }

    // MARK: Vault

    /// Pending secret requests there, as the daemon parsed them. A computer
    /// too old for the vault answers 404.
    func vaultRequests(bearer: String) async throws -> [VaultRequest] {
        let answer: VaultRequestsResponse = try await send("GET", "/api/v2/vault/requests", bearer: bearer)
        return answer.requests
    }

    /// Sends values; one receipt per item, in order, never a value.
    func vaultDeliver(_ request: VaultDeliverRequest, bearer: String) async throws -> [VaultDeliverReceipt] {
        let answer: VaultDeliverResponse = try await send("POST", "/api/v2/vault/deliver", body: request, bearer: bearer)
        return answer.receipts
    }

    func vaultRemove(_ request: VaultRemoveRequest, bearer: String) async throws -> [VaultRemoveReceipt] {
        let answer: VaultRemoveResponse = try await send("POST", "/api/v2/vault/remove", body: request, bearer: bearer)
        return answer.receipts
    }

    /// What the computer holds from this phone.
    func vaultHeld(bearer: String) async throws -> [VaultHeld] {
        let answer: VaultHeldResponse = try await send("GET", "/api/v2/vault/held", bearer: bearer)
        return answer.held
    }

    // MARK: Terminals

    /// Keys in Herdr's syntax (`TermInput`), at most 64.
    func termKeys(_ keys: [String], pane: String, bearer: String) async throws {
        struct Body: Encodable { let keys: [String] }
        let _: EmptyAnswer = try await send("POST", "/api/term/\(Self.segment(pane))/keys", body: Body(keys: keys), bearer: bearer)
    }

    func termPaste(_ text: String, pane: String, bearer: String) async throws {
        struct Body: Encodable { let text: String }
        let _: EmptyAnswer = try await send("POST", "/api/term/\(Self.segment(pane))/paste", body: Body(text: text), bearer: bearer)
    }

    /// The question the terminal agent in `pane` waits on, if any.
    func termPrompt(pane: String, bearer: String) async throws -> TermPrompt? {
        let answer: TermPrompt.Answer = try await send("GET", "/api/term/\(Self.segment(pane))/prompt", bearer: bearer)
        return answer.prompt
    }

    /// Takes `choice` of `prompt`, the question as shown, with `text` for
    /// a choice that takes words; refused when the question changed since,
    /// even to another with the same choices.
    func termChoose(_ choice: TermPrompt.Choice, of prompt: TermPrompt, text: String?, pane: String, bearer: String) async throws {
        struct Body: Encodable { let question: [String]; let number: UInt32; let label: String; let text: String? }
        let body = Body(question: prompt.question, number: choice.number, label: choice.label, text: text)
        let _: EmptyAnswer = try await send("POST", "/api/term/\(Self.segment(pane))/prompt", body: body, bearer: bearer)
    }

    /// A picture the computer stores and types the path of, as a file
    /// dropped on a terminal would.
    func termUpload(_ image: Data, pane: String, bearer: String) async throws {
        guard let url = URL(string: origin + "/api/term/\(Self.segment(pane))/upload") else { throw RemoteError.unreachable }
        var request = URLRequest(url: url)
        request.httpMethod = "POST"
        request.timeoutInterval = 60
        request.httpBody = image
        request.setValue("application/octet-stream", forHTTPHeaderField: "Content-Type")
        request.setValue("Bearer \(bearer)", forHTTPHeaderField: "Authorization")
        let _: EmptyAnswer = try await perform(request)
    }

    /// Any file the computer stores under its name and types the path of,
    /// as `termUpload` does a picture.
    func termFile(_ data: Data, name: String, pane: String, bearer: String) async throws {
        var components = URLComponents(string: origin + "/api/term/\(Self.segment(pane))/file")
        components?.queryItems = [URLQueryItem(name: "name", value: name)]
        guard let url = components?.url else { throw RemoteError.unreachable }
        var request = URLRequest(url: url)
        request.httpMethod = "POST"
        // Up to 16 MB, possibly through a relay.
        request.timeoutInterval = 300
        request.httpBody = data
        request.setValue("application/octet-stream", forHTTPHeaderField: "Content-Type")
        request.setValue("Bearer \(bearer)", forHTTPHeaderField: "Authorization")
        let _: EmptyAnswer = try await perform(request)
    }

    /// Runs an action from the sheet; answers the pane to show next, or
    /// `nil` when the pane or tab is gone.
    /// A terminal tab in `workspace`, which needs no pane there, so a
    /// workspace with nothing in it yet gets its first; answers its pane.
    func newTerminal(workspace: String, bearer: String) async throws -> String {
        struct Answer: Decodable { let pane: String }
        let answer: Answer = try await send("POST", "/api/v2/workspaces/\(Self.segment(workspace))/terminals", bearer: bearer, timeout: 30)
        return answer.pane
    }

    func termAction(_ action: TermAction, pane: String, bearer: String) async throws -> String? {
        struct Body: Encodable { let action: TermAction }
        struct Answer: Decodable { let pane: String? }
        let answer: Answer = try await send("POST", "/api/term/\(Self.segment(pane))/action", body: Body(action: action), bearer: bearer)
        return answer.pane
    }

    /// Moves the agent `offer` names into a chat in the same pane, as
    /// Sheprd's Move Agent into Chat does; answers the chat's pane once it is
    /// up, or `nil` when it is still starting. Stopping the agent can take
    /// a while, so this waits longer than other requests. A refusal leaves
    /// the agent running and says why.
    func convertToChat(_ offer: Home.TerminalRow.ConvertOffer, bearer: String) async throws -> String? {
        struct Body: Encodable { let agent: String }
        struct Answer: Decodable { let pane: String? }
        let answer: Answer = try await send(
            "POST", "/api/v2/term/\(Self.segment(offer.pane))/convert",
            body: Body(agent: offer.agent), bearer: bearer, timeout: 90
        )
        return answer.pane
    }

    /// Names the chat `pane` runs, or the terminal tab it is in; an empty
    /// name gives a chat its agent's title back.
    func rename(_ label: String, pane: String, bearer: String) async throws {
        struct Body: Encodable { let label: String }
        let _: EmptyAnswer = try await send("POST", "/api/term/\(Self.segment(pane))/rename", body: Body(label: label), bearer: bearer)
    }

    /// A workspace's changed files, which Sheprd reads from its checkout.
    func changes(workspace: String, scope: ChangeScope, bearer: String) async throws -> ChangeList {
        try await send("GET", "\(Self.changesPath(workspace))?\(Self.query(["scope": scope.rawValue]))",
                       bearer: bearer, timeout: Self.askTimeout)
    }

    /// One listed file's diff.
    func fileDiff(_ path: String, workspace: String, scope: ChangeScope, bearer: String) async throws -> FileDiff {
        let query = Self.query(["path": path, "scope": scope.rawValue])
        return try await send("GET", "\(Self.changesPath(workspace))/diff?\(query)", bearer: bearer, timeout: Self.askTimeout)
    }

    /// The checks of a workspace's pull request.
    func checks(workspace: String, bearer: String) async throws -> PullRequestChecks {
        try await send("GET", "/api/v2/workspaces/\(Self.segment(workspace))/checks", bearer: bearer, timeout: Self.askTimeout)
    }

    /// An excerpt of a failing check's log.
    func checkLog(job: UInt64, workspace: String, bearer: String) async throws -> CheckLogExcerpt {
        try await send("GET", "/api/v2/workspaces/\(Self.segment(workspace))/checks/\(job)/log",
                       bearer: bearer, timeout: Self.askTimeout)
    }

    /// A GitHub token this computer lends the phone for `host`
    /// (`GitHubLeases`): 404 when it has no account there, 403 when sharing
    /// is off, 429 and 504 when it asks the phone to wait. The answer is
    /// SheprdGitHub's `LeaseAnswer`, named by the caller: the share extension
    /// compiles this file without linking SheprdGitHub.
    func githubToken<Answer: Decodable>(host: String, bearer: String) async throws -> Answer {
        try await send("GET", "/api/v2/github/token?\(Self.query(["host": host]))", bearer: bearer, timeout: Self.askTimeout)
    }

    /// Longer than the computer waits for Sheprd (`ANSWER_WAIT`), so it is
    /// the computer that says what went wrong.
    private static let askTimeout: TimeInterval = 30

    private static func changesPath(_ workspace: String) -> String {
        "/api/v2/workspaces/\(segment(workspace))/changes"
    }

    static func query(_ items: [String: String]) -> String {
        var components = URLComponents()
        components.queryItems = items.sorted { $0.key < $1.key }.map(URLQueryItem.init)
        // A query string reads `+` as a space.
        return (components.percentEncodedQuery ?? "").replacingOccurrences(of: "+", with: "%2B")
    }

    /// Asks Claude, run once on its own, where the chat stands;
    /// the summary arrives on `home` when it is done.
    func summarize(pane: String, bearer: String) async throws {
        let _: EmptyAnswer = try await send("POST", "/api/v2/chat/\(Self.segment(pane))/summarize", body: NoBody(), bearer: bearer)
    }

    /// Asks Sheprd on this computer to show the chat `pane` in front, for
    /// a person who sat down at it. `automatic` asks on the phone's own:
    /// the computer refuses it (409) unless it saw input lately while this
    /// phone was near.
    func showChat(pane: String, automatic: Bool, bearer: String) async throws {
        struct Body: Encodable { let automatic: Bool }
        let _: EmptyAnswer = try await send("POST", "/api/v2/chat/\(Self.segment(pane))/show",
                                            body: Body(automatic: automatic), bearer: bearer, timeout: 15)
    }

    /// A short title for the chat `pane` runs, from a separate session
    /// of its agent; the chat is not renamed. The agent may take up to 90
    /// seconds, so this waits longer than that for the computer to say why.
    func suggestTitle(pane: String, bearer: String) async throws -> String {
        struct Answer: Decodable { let title: String }
        let answer: Answer = try await send("POST", "/api/v2/chat/\(Self.segment(pane))/title",
                                            body: NoBody(), bearer: bearer, timeout: 100)
        return answer.title
    }

    /// The relay a new share of `pane` would use and its active shares.
    func shareOverview(pane: String, relay: String?, bearer: String) async throws -> SessionShare.Overview {
        let query = relay.map { "?" + Self.query(["relay": $0]) } ?? ""
        return try await send("GET", "/api/v2/chat/\(Self.segment(pane))/share\(query)", bearer: bearer)
    }

    /// Exactly what a guest of `pane` would see under `choice`, with its card
    /// when one is asked for; drawing it takes a moment.
    func sharePreview(pane: String, choice: SessionShare.Choice, bearer: String) async throws -> SessionShare.Preview {
        try await send("POST", "/api/v2/chat/\(Self.segment(pane))/share/preview", body: choice, bearer: bearer, timeout: 30)
    }

    /// Shares `pane` read-only and returns its one-time link. The computer
    /// reaches its relay first, so this waits longer than most requests.
    func createShare(pane: String, choice: SessionShare.Choice, bearer: String) async throws -> SessionShare.Created {
        try await send("POST", "/api/v2/chat/\(Self.segment(pane))/share", body: choice, bearer: bearer, timeout: 40)
    }

    /// Ends a share and every link to it.
    func stopShare(_ share: UUID, bearer: String) async throws {
        let _: EmptyAnswer = try await send("POST", "/api/v2/shares/\(share.uuidString.lowercased())/stop", body: NoBody(), bearer: bearer)
    }

    /// Names a workspace; it always has a name.
    func renameWorkspace(_ workspace: String, to label: String, bearer: String) async throws {
        struct Body: Encodable { let label: String }
        let _: EmptyAnswer = try await send("POST", "/api/v2/workspaces/\(Self.segment(workspace))/rename", body: Body(label: label), bearer: bearer)
    }

    /// Closes a workspace: its tabs close and their programs end. Its
    /// checkout stays.
    func closeWorkspace(_ workspace: String, bearer: String) async throws {
        let _: EmptyAnswer = try await send("POST", "/api/v2/workspaces/\(Self.segment(workspace))/close", bearer: bearer, timeout: 40)
    }

    /// Deletes a workspace's linked worktree, then closes it. The computer
    /// refuses a checkout with uncommitted changes unless `discard`, sent
    /// only once the person confirmed losing them, and always one with an
    /// archive script, which Sheprd runs first. Git and Sheprd may take a
    /// while, so this waits longer than most requests.
    func removeWorktree(_ workspace: String, discard: Bool, bearer: String) async throws {
        let query = discard ? "?discard=true" : ""
        let _: EmptyAnswer = try await send("POST", "/api/v2/workspaces/\(Self.segment(workspace))/remove-worktree\(query)", bearer: bearer, timeout: 80)
    }

    /// How to reach this computer through its relays; nil from a daemon
    /// that listens on none.
    func relayInfo(bearer: String) async throws -> API.RelayInfo? {
        do {
            return try await send("GET", "/api/relay", bearer: bearer)
        } catch RemoteError.status(404, _) {
            return nil
        }
    }

    /// Sends this phone's relay keys, which the computer's relays then let
    /// through.
    func enrollRelay(_ keys: API.RelayKeys, bearer: String) async throws {
        let _: EmptyAnswer = try await send("POST", "/api/relay", body: keys, bearer: bearer)
    }

    /// Shares the private relays the person added on this phone, with
    /// their listen tokens, whole; an empty list withdraws them.
    func shareRelays(_ offer: PrivateRelayTokens.Offer, bearer: String) async throws {
        let _: EmptyAnswer = try await send("PUT", "/api/relay/shared", body: offer, bearer: bearer)
    }

    /// What was said in this computer's chats; nil from a daemon that
    /// cannot search, so the phone's index answers instead.
    func search(_ query: String, bearer: String) async throws -> SearchAnswer? {
        do {
            return try await send("GET", "/api/v2/search?\(Self.query(["q": query]))", bearer: bearer)
        } catch RemoteError.status(404, _) {
            return nil
        }
    }

    /// The live socket, authenticated like every other call.
    /// The live socket, its lists compressed (`LiveInflater`): a daemon
    /// that predates compression ignores the query and sends text.
    func live(bearer: String) -> URLSessionWebSocketTask {
        let url = URL(string: origin.replacingOccurrences(of: "https://", with: "wss://") + "/api/v2/live?compress=deflate")
        var request = URLRequest(url: url ?? URL(filePath: "/"))
        request.setValue("Bearer \(bearer)", forHTTPHeaderField: "Authorization")
        let task = session.webSocketTask(with: request)
        // A snapshot of a long transcript is larger than the 1 MiB default.
        task.maximumMessageSize = 16 << 20
        return task
    }

    static func segment(_ text: String) -> String {
        text.addingPercentEncoding(withAllowedCharacters: .urlPathAllowed.subtracting(CharacterSet(charactersIn: "/"))) ?? text
    }

    /// A bearer token for `device`, signing the challenge with `key`.
    func startSession(device: String, key: DeviceKey) async throws -> API.Session {
        let challenge: API.Challenge
        do {
            challenge = try await send("POST", "/api/session/challenge", body: API.ChallengeRequest(device: device))
        } catch RemoteError.status(403, _) {
            // The computer forgot this device: unpaired or revoked there.
            throw LinkError.unauthorized
        }
        let message = try SessionMessage.bytes(nonce: challenge.nonce)
        let signature = DeviceKeyEncoding.signature(try key.signature(for: message))
        return try await send(
            "POST", "/api/session",
            body: API.SessionRequest(challenge: challenge.challenge, signature: signature)
        )
    }

    func registerAPNs(_ registration: API.APNsRegistration, singleActivity: Bool, epoch: UUID?, prReady: Bool, bearer: String) async throws -> API.APNsAnswer {
        // Older computers ignore the query and continue accepting all the tokens.
        var query = singleActivity ? ["single=true"] : []
        if prReady { query.append("pr_ready=true") }
        if let epoch { query.append("epoch=" + epoch.uuidString) }
        let path = query.isEmpty ? "/api/apns" : "/api/apns?" + query.joined(separator: "&")
        return try await send("POST", path, body: registration, bearer: bearer)
    }

    /// Asks the computer to send this phone a sealed test alert carrying `id`.
    func sendTestPush(id: String, bearer: String) async throws -> API.PushTestAnswer {
        try await send("POST", "/api/apns/test", body: API.PushTestRequest(id: id), bearer: bearer)
    }

    /// Writes what only this phone saw to the computer's `daemon.log`. The
    /// route is open and rate limited, as pairing fails before any session.
    func report(context: String, message: String) async throws {
        struct Body: Encodable {
            let context: String
            let message: String
        }
        guard let url = URL(string: origin + "/api/log") else { throw RemoteError.unreachable }
        var request = URLRequest(url: url)
        request.httpMethod = "POST"
        request.httpBody = try JSONEncoder().encode(Body(context: context, message: message))
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        // Answers 204, which has no body to decode.
        let (data, response) = try await session.data(for: request)
        guard let http = response as? HTTPURLResponse else { throw RemoteError.notHTTP }
        guard (200..<300).contains(http.statusCode) else {
            throw RemoteError.status(http.statusCode, Refusal.text(status: http.statusCode, body: data))
        }
    }

    struct EmptyAnswer: Decodable {}
    private struct NoBody: Encodable {}

    func send<Answer: Decodable>(
        _ method: String,
        _ path: String,
        bearer: String? = nil,
        timeout: TimeInterval? = nil
    ) async throws -> Answer {
        try await send(method, path, body: Optional<NoBody>.none, bearer: bearer, timeout: timeout)
    }

    func send<Answer: Decodable, Body: Encodable>(
        _ method: String,
        _ path: String,
        body: Body?,
        bearer: String? = nil,
        timeout: TimeInterval? = nil
    ) async throws -> Answer {
        guard let url = URL(string: origin + path) else { throw RemoteError.unreachable }
        var request = URLRequest(url: url)
        request.httpMethod = method
        if let timeout { request.timeoutInterval = timeout }
        if let body {
            request.httpBody = try JSONEncoder().encode(body)
            request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        }
        if let bearer {
            request.setValue("Bearer \(bearer)", forHTTPHeaderField: "Authorization")
        }
        return try await perform(request)
    }

    private func perform<Answer: Decodable>(_ request: URLRequest) async throws -> Answer {
        let (data, response) = try await session.data(for: Self.tagged(request))
        return try decode(data, response)
    }

    static func tagged(_ request: URLRequest) -> URLRequest {
        guard let tags = callTags else { return request }
        var request = request
        request.setValue(tags.next(), forHTTPHeaderField: PathFailure.tagHeader)
        return request
    }

    private func decode<Answer: Decodable>(_ data: Data, _ response: URLResponse) throws -> Answer {
        guard let http = response as? HTTPURLResponse else { throw RemoteError.notHTTP }
        guard (200..<300).contains(http.statusCode) else {
            let text = Refusal.text(status: http.statusCode, body: data)
            log.error("\(PathFailure.route(http.url), privacy: .public) refused with \(http.statusCode): \(text, privacy: .public)")
            throw RemoteError.status(http.statusCode, text)
        }
        return try JSONDecoder().decode(Answer.self, from: data)
    }
}

/// Reports an upload's share of bytes sent; the session's delegate still
/// answers the server trust challenge.
private final class UploadWatcher: NSObject, URLSessionTaskDelegate, Sendable {
    let report: @Sendable (Double) -> Void

    init(report: @escaping @Sendable (Double) -> Void) {
        self.report = report
    }

    func urlSession(
        _ session: URLSession,
        task: URLSessionTask,
        didSendBodyData bytesSent: Int64,
        totalBytesSent: Int64,
        totalBytesExpectedToSend: Int64
    ) {
        guard totalBytesExpectedToSend > 0 else { return }
        report(Double(totalBytesSent) / Double(totalBytesExpectedToSend))
    }
}
