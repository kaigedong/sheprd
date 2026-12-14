package org.sheprd.remote.net

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import okhttp3.Call
import okhttp3.Callback
import okhttp3.HttpUrl
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import okhttp3.Response
import okhttp3.WebSocket
import java.io.IOException
import kotlin.coroutines.resume
import kotlin.coroutines.resumeWithException
import org.sheprd.fleetlog.FleetApiStatus
import org.sheprd.fleetlog.FleetJoinRequest
import org.sheprd.fleetlog.FleetJoined
import org.sheprd.fleetlog.FleetSyncApplied
import org.sheprd.fleetlog.FleetSyncRequest
import org.sheprd.fleetlog.HostLink
import org.sheprd.fleetlog.HostPairRequest
import org.sheprd.fleetlog.HostState
import org.sheprd.fleetlog.HostsResponse
import org.sheprd.github.LeaseAnswer
import org.sheprd.model.ApiModels
import org.sheprd.model.ChangeList
import org.sheprd.model.ChangeScope
import org.sheprd.model.ChatCommand
import org.sheprd.model.ChatSnapshot
import org.sheprd.model.CheckLogExcerpt
import org.sheprd.model.ComputerUpdate
import org.sheprd.model.Created
import org.sheprd.model.FileDiff
import org.sheprd.model.Fingerprint
import org.sheprd.model.Home
import org.sheprd.model.ChatInbox
import org.sheprd.model.InstallLink
import org.sheprd.model.LabelEdit
import org.sheprd.model.ChatVideoRequest
import org.sheprd.model.LibraryCursor
import org.sheprd.model.LibraryItem
import org.sheprd.model.LibraryListing
import org.sheprd.model.LibraryPurged
import org.sheprd.model.LibraryQuery
import org.sheprd.model.MachineFrameResult
import org.sheprd.model.NewChatRequest
import org.sheprd.model.NewOptions
import org.sheprd.model.NewProjectRequest
import org.sheprd.model.NewSources
import org.sheprd.model.NewWorkspaceRequest
import org.sheprd.model.ProviderUsage
import org.sheprd.model.PullRequestChecks
import org.sheprd.model.PushApiPayloads
import org.sheprd.model.RecentWorkspace
import org.sheprd.model.SearchAnswer
import org.sheprd.model.SessionMessage
import org.sheprd.model.SheprdJson
import org.sheprd.model.TermAction
import org.sheprd.model.TermPrompt
import org.sheprd.model.TextShortcuts
import org.sheprd.vault.VaultDeliverRequest
import org.sheprd.vault.VaultDeliverResponse
import org.sheprd.vault.VaultHeldResponse
import org.sheprd.vault.VaultRemoveRequest
import org.sheprd.vault.VaultRemoveResponse
import org.sheprd.vault.VaultRequestsResponse
import org.sheprd.vault.VaultWire
import java.io.File
import java.net.URLEncoder
import java.util.concurrent.TimeUnit

class RemoteStatusException(val statusCode: Int, message: String) : Exception(message)

/** The computer drew the [drawn] design (its wire name) when asked for another: its Sheprd predates the designs. */
class CardDesignNotDrawnException(val drawn: String) : Exception("The computer drew the $drawn card")
class UnauthorizedDeviceException : Exception("This device was unpaired or revoked on the computer")

/**
 * Typed HTTPS + WebSocket client for `sheprd-remote-control` at one origin,
 * trusting only the computer's pinned CA (`PinnedTrustManager`).
 */
class RemoteClient(
    val origin: String,
    val fingerprint: Fingerprint,
    events: okhttp3.EventListener = okhttp3.EventListener.NONE,
) {
    private val isLoopback = origin.startsWith("https://127.0.0.1:")
    private val client: OkHttpClient = PinnedTrustManager.buildClient(fingerprint, isLoopbackRelay = isLoopback)
        .newBuilder().eventListener(events).build()

    internal suspend fun botChallenge(): BotChallenge = send("POST", "/api/v2/bots/challenge")

    internal suspend fun bots(body: String, bearer: String? = null): BotPage =
        send("POST", if (bearer == null) "/api/v2/bots/recipient" else "/api/v2/bots", body, bearer, 65)

    suspend fun pingFingerprint(): Fingerprint {
        @Serializable data class Ping(val fingerprint: Fingerprint)
        return send<Ping>("GET", "/api/ping", timeoutSec = 3).fingerprint
    }

    suspend fun claim(req: ApiModels.ClaimRequest): ApiModels.ClaimResponse =
        send("POST", "/api/pair/claim", bodyJson = SheprdJson.encodeToString(ApiModels.ClaimRequest.serializer(), req))

    suspend fun claimStatus(claimId: String): ApiModels.ClaimStatusResponse =
        send("GET", "/api/pair/claim/${seg(claimId)}")

    suspend fun startSession(device: String, key: DeviceKey): ApiModels.SessionResponse {
        val challenge = try {
            send<ApiModels.ChallengeResponse>(
                "POST",
                "/api/session/challenge",
                bodyJson = SheprdJson.encodeToString(ApiModels.ChallengeRequest.serializer(), ApiModels.ChallengeRequest(device)),
            )
        } catch (e: RemoteStatusException) {
            if (e.statusCode == 403) throw UnauthorizedDeviceException()
            throw e
        }
        val toSign = SessionMessage.bytes(challenge.nonce)
        val sig = key.signBase64Url(toSign)
        return send(
            "POST",
            "/api/session",
            bodyJson = SheprdJson.encodeToString(
                ApiModels.SessionRequest.serializer(),
                ApiModels.SessionRequest(challenge.challenge, sig),
            ),
        )
    }

    /**
     * The live socket, its lists compressed: [listener] reads every message
     * as text, the lists inflated from the daemon's binary frames. A daemon
     * that predates compression ignores the query and sends text.
     */
    internal fun openLiveSocket(bearer: String, listener: LiveSocketListener): WebSocket {
        val wsUrl = origin.replaceFirst("https://", "wss://") + "/api/v2/live?compress=deflate"
        val wsClient = client.newBuilder().readTimeout(0, TimeUnit.SECONDS).build()
        val req = Request.Builder()
            .url(wsUrl)
            .header("Authorization", "Bearer $bearer")
            .build()
        return wsClient.newWebSocket(req, InflatingListener(listener))
    }

    suspend fun continuation(bearer: String, request: org.sheprd.model.ContinueRequest): org.sheprd.model.ContinueReply =
        send("POST", "/api/v2/continuations", bodyJson = SheprdJson.encodeToString(
            org.sheprd.model.ContinueRequest.serializer(), request,
        ), bearer = bearer, timeoutSec = 20)

    internal suspend fun moveChat(req: MoveRequest, bearer: String): MoveReply =
        send("POST", "/api/v2/chat-moves", SheprdJson.encodeToString(MoveRequest.serializer(), req), bearer, 90)

    suspend fun automations(bearer: String, script: String?): org.sheprd.model.AutomationInventory =
        send("GET", "/api/v2/automations" + (script?.let { "?script=" + q(it) } ?: ""), bearer = bearer, timeoutSec = 35)

    suspend fun automationRun(bearer: String, id: Long): org.sheprd.model.AutomationRecord =
        send("GET", "/api/v2/automations/runs/$id", bearer = bearer)

    suspend fun automationAction(bearer: String, body: String): org.sheprd.model.AutomationAnswer =
        send("POST", "/api/v2/automations/actions", bodyJson = body, bearer = bearer, timeoutSec = 35)

    suspend fun getHome(bearer: String): Home = send("GET", "/api/v2/home", bearer = bearer)

    suspend fun getChat(pane: String, bearer: String): ChatSnapshot =
        send("GET", "/api/v2/chat/${seg(pane)}", bearer = bearer)

    suspend fun browserAction(tab: String, request: org.sheprd.model.BrowserRequest, bearer: String): org.sheprd.model.BrowserReply =
        send("POST", "/api/v2/browser/${seg(tab)}/live", bodyJson = SheprdJson.encodeToString(
            org.sheprd.model.BrowserRequest.serializer(), request), bearer = bearer, timeoutSec = 5)

    suspend fun deviceAction(target: String, request: org.sheprd.model.DeviceRequest, bearer: String): org.sheprd.model.BrowserReply =
        send("POST", "/api/v2/simulators/${seg(target)}/live", bodyJson = SheprdJson.encodeToString(
            org.sheprd.model.DeviceRequest.serializer(), request), bearer = bearer, timeoutSec = 7)

    /**
     * [pane]'s plan credit for [draft] (`POST /api/v2/chat/{pane}/credit`), or null while
     * nothing is known. The draft goes in the body, never the URL; older computers answer 404.
     */
    suspend fun chatCredit(bearer: String, pane: String, draft: String): org.sheprd.model.ChatCredit? = send(
        "POST",
        "/api/v2/chat/${seg(pane)}/credit",
        bodyJson = SheprdJson.encodeToString(
            org.sheprd.model.ChatCreditRequest.serializer(),
            org.sheprd.model.ChatCreditRequest(org.sheprd.model.ChatCredit.draftForRequest(draft)),
        ),
        bearer = bearer,
        timeoutSec = 20,
    )

    suspend fun getMachineFrame(
        name: String,
        hostId: String?,
        width: Int,
        quality: Int,
        since: String?,
        bearer: String,
    ): MachineFrameResult = withContext(Dispatchers.IO) {
        val qs = buildString {
            append("width=").append(width).append("&quality=").append(quality)
            if (!hostId.isNullOrEmpty()) append("&host=").append(q(hostId))
            if (!since.isNullOrEmpty()) append("&since=").append(seg(since))
        }
        val req = Request.Builder()
            .url("$origin/api/v2/machines/${seg(name)}/frame?$qs")
            .get()
            .header("Authorization", "Bearer $bearer")
            .apply { if (!since.isNullOrEmpty()) header("If-None-Match", "\"$since\"") }
            .build()
        executeFrameRequest(req, since)
    }

    suspend fun getDisplayFrame(
        id: String,
        width: Int,
        quality: Int,
        since: String?,
        bearer: String,
    ): MachineFrameResult = withContext(Dispatchers.IO) {
        val qs = buildString {
            append("width=").append(width).append("&quality=").append(quality)
            if (!since.isNullOrEmpty()) append("&since=").append(seg(since))
        }
        val req = Request.Builder()
            .url("$origin/api/v2/displays/${seg(id)}/frame?$qs")
            .get()
            .header("Authorization", "Bearer $bearer")
            .apply { if (!since.isNullOrEmpty()) header("If-None-Match", "\"$since\"") }
            .build()
        executeFrameRequest(req, since)
    }

    private fun executeFrameRequest(req: Request, since: String?): MachineFrameResult {
        val callClient = client.newBuilder().readTimeout(15, TimeUnit.SECONDS).build()
        callClient.newCall(req).execute().use { resp ->
            val etag = (resp.header("ETag") ?: since.orEmpty()).trim().trim('"')
            val screenW = resp.header("X-Sheprd-Screen-Width")?.toIntOrNull() ?: 0
            val screenH = resp.header("X-Sheprd-Screen-Height")?.toIntOrNull() ?: 0
            return when (resp.code) {
                304 -> MachineFrameResult.Unchanged(etag, screenW, screenH)
                200 -> {
                    val bytes = resp.body?.bytes() ?: ByteArray(0)
                    if (bytes.isEmpty()) throw RemoteStatusException(502, "Empty display frame")
                    MachineFrameResult.Image(bytes, etag, screenW, screenH)
                }
                401, 403 -> throw UnauthorizedDeviceException()
                else -> throw RemoteStatusException(resp.code, "Couldn't load display frame (HTTP ${resp.code})")
            }
        }
    }

    suspend fun sendCommand(command: ChatCommand, pane: String, bearer: String, contextEpoch: String? = null): String? {
        val guardQuery = contextEpoch?.let { "?context_epoch=" + q(it) }.orEmpty()
        @Serializable data class Answer(val rejected: String? = null)
        return send<Answer>(
            "POST",
            "/api/chat/${seg(pane)}/command$guardQuery",
            bodyJson = command.toJsonObject().toString(),
            bearer = bearer,
        ).rejected
    }

    @Serializable
    internal data class Delivery(val status: String, val reason: String? = null)

    internal suspend fun delivery(
        pane: String,
        id: String,
        bearer: String,
        target: JsonElement,
        prompt: ChatCommand.Prompt?,
    ): Delivery = send(
        if (prompt == null) "GET" else "POST",
        "/api/chat/${seg(pane)}/deliveries/$id",
        bodyJson = prompt?.let { buildJsonObject {
            put("target", target)
            put("prompt", it.toJsonObject())
        }.toString() },
        bearer = bearer,
    )

    suspend fun uploadAnswerFile(
        pane: String, permission: Long, token: String, name: String, bytes: ByteArray, bearer: String,
    ): String {
        @Serializable data class Answer(val id: String)
        val path = "/api/chat/${seg(pane)}/questions/$permission/${seg(token)}/file?name=${seg(name)}"
        return sendBinary<Answer>("POST", path, bytes, bearer, timeoutSec = 60).id
    }

    suspend fun uploadChatImage(bytes: ByteArray, pane: String, bearer: String): String {
        @Serializable data class Answer(val id: String)
        return sendBinary<Answer>("POST", "/api/chat/${seg(pane)}/upload", bytes, bearer, timeoutSec = 60).id
    }

    /** Uploads an image before a workspace or chat pane exists (`POST /api/v2/uploads`). */
    suspend fun uploadImage(bytes: ByteArray, bearer: String): String {
        @Serializable data class Answer(val id: String)
        return sendBinary<Answer>("POST", "/api/v2/uploads", bytes, bearer, timeoutSec = 60).id
    }

    suspend fun downloadSharedFile(
        fileId: String,
        destFile: File,
        bearer: String,
        onProgress: (downloadedBytes: Long, totalBytes: Long) -> Unit = { _, _ -> },
    ): File = download("/api/v2/files/${seg(fileId)}", destFile, bearer, onProgress)

    /** A page of this computer's Library (`GET /api/v2/library`), after [before]. */
    suspend fun library(query: LibraryQuery, before: LibraryCursor?, limit: Int, bearer: String): LibraryListing =
        withContext(Dispatchers.IO) {
            LibraryListing.decode(executeRaw("GET", "/api/v2/library?${query.parameters(before, limit)}", null, bearer, 20))
        }

    suspend fun chatVideo(request: ChatVideoRequest, bearer: String): LibraryItem? = withContext(Dispatchers.IO) {
        val body = SheprdJson.encodeToString(ChatVideoRequest.serializer(), request)
        try {
            val text = executeRaw("POST", "/api/v2/library/video", body, bearer, 20)
            LibraryItem.decode(SheprdJson.parseToJsonElement(text))
        } catch (e: RemoteStatusException) {
            if (e.statusCode == 404) null else throw e
        }
    }

    /** A Library item's JPEG preview, or null when the computer has none. */
    suspend fun libraryThumb(id: String, bearer: String): ByteArray? = withContext(Dispatchers.IO) {
        val req = Request.Builder()
            .url("$origin/api/v2/library/${seg(id)}/thumb")
            .header("Authorization", "Bearer $bearer")
            .build()
        client.newBuilder().readTimeout(20, TimeUnit.SECONDS).build().newCall(req).execute().use { res ->
            when {
                res.code == 404 -> null
                !res.isSuccessful -> throw RemoteStatusException(res.code, "Could not load the preview (HTTP ${res.code})")
                else -> res.body?.source()?.let { source ->
                    // A preview is at most 48 KiB; anything far larger is not one.
                    if (source.request(MAX_THUMB + 1)) null else source.readByteArray()
                }
            }
        }
    }

    /** The copy of a Library item kept on this computer: 410 once purged, 409 when another computer has it. */
    suspend fun downloadLibraryFile(
        id: String,
        destFile: File,
        bearer: String,
        onProgress: (downloadedBytes: Long, totalBytes: Long) -> Unit = { _, _ -> },
    ): File = download("/api/v2/library/${seg(id)}/file", destFile, bearer, onProgress)

    /** Removes the copies this computer keeps of what was sent before [before], or with [dryRun] only sizes them. */
    suspend fun purgeLibrary(before: Long, dryRun: Boolean, bearer: String): LibraryPurged {
        val body = buildJsonObject { put("before", before); put("dry_run", dryRun) }.toString()
        return send("POST", "/api/v2/library/purge", bodyJson = body, bearer = bearer, timeoutSec = 60)
    }

    suspend fun downloadWorkspaceVideo(
        workspace: String,
        query: org.sheprd.model.FileQuery,
        destFile: File,
        bearer: String,
        onProgress: (Long, Long) -> Unit,
    ): File = download(
        "/api/v2/workspaces/${seg(workspace)}/files", destFile, bearer, onProgress,
        SheprdJson.encodeToString(org.sheprd.model.FileQuery.serializer(), query),
    )

    private suspend fun download(
        path: String,
        destFile: File,
        bearer: String,
        onProgress: (downloadedBytes: Long, totalBytes: Long) -> Unit,
        videoQuery: String? = null,
    ): File =
        withContext(Dispatchers.IO) {
            destFile.parentFile?.mkdirs()
            val partFile = File(destFile.parentFile, "${destFile.name}.part")
            val req = Request.Builder()
                .url(origin + path)
                .header("Authorization", "Bearer $bearer")
                .apply { if (videoQuery != null) post(videoQuery.toRequestBody("application/json".toMediaType())) }
                .build()
            try {
                client.newBuilder().readTimeout(60, TimeUnit.SECONDS).build().newCall(req).execute().use { res ->
                    if (!res.isSuccessful) throw RemoteStatusException(res.code, "Could not download file (HTTP ${res.code})")
                    val body = res.body ?: error("Empty response body")
                    val total = body.contentLength()
                    if (videoQuery != null && body.contentType()?.toString() != "application/octet-stream") {
                        val answer = res.peekBody(8192).string()
                        val error = runCatching { SheprdJson.decodeFromString(org.sheprd.model.FileAnswer.serializer(), answer).error }.getOrNull()
                        throw IOException(when (error) {
                            "large" -> "Video preview is limited to 512 MiB."
                            "moved" -> "Workspace changed. Reopen Files."
                            "busy" -> "Computer busy. Try again."
                            else -> "Couldn’t download video. Check that the computer is up to date."
                        })
                    }
                    onProgress(0L, total)
                    body.byteStream().use { input ->
                        partFile.outputStream().use { output ->
                            val buffer = ByteArray(64 * 1024)
                            var copied = 0L
                            var lastReported = 0L
                            while (true) {
                                ensureActive()
                                val read = input.read(buffer)
                                if (read < 0) break
                                output.write(buffer, 0, read)
                                copied += read
                                if (copied - lastReported >= 64 * 1024L || (total > 0L && copied >= total)) {
                                    lastReported = copied
                                    onProgress(copied, total)
                                }
                            }
                            onProgress(copied, total)
                        }
                    }
                    if (destFile.exists()) destFile.delete()
                    if (!partFile.renameTo(destFile)) {
                        partFile.copyTo(destFile, overwrite = true)
                        partFile.delete()
                    }
                    destFile
                }
            } catch (e: Exception) {
                partFile.delete()
                throw e
            }
        }

    /** Opens a temporary 1-hour relay install link for a shared `.ipa` or `.apk`. */
    suspend fun installLink(fileId: String, bearer: String): InstallLink =
        send("GET", "/api/v2/files/${seg(fileId)}/install", bearer = bearer, timeoutSec = 25)

    suspend fun newOptions(bearer: String): NewOptions = send("GET", "/api/v2/new", bearer = bearer)

    suspend fun newSources(cwd: String, bearer: String): NewSources? = try {
        send("GET", "/api/v2/new/sources?cwd=${q(cwd)}", bearer = bearer, timeoutSec = 30)
    } catch (e: RemoteStatusException) {
        if (e.statusCode == 404) null else throw e
    }

    suspend fun createProject(req: NewProjectRequest, bearer: String): String {
        @Serializable data class Answer(val path: String)
        return send<Answer>(
            "POST",
            "/api/v2/projects",
            bodyJson = SheprdJson.encodeToString(NewProjectRequest.serializer(), req),
            bearer = bearer,
            timeoutSec = 260,
        ).path
    }

    suspend fun createWorkspace(req: NewWorkspaceRequest, bearer: String): Created =
        send(
            "POST",
            "/api/v2/workspaces",
            bodyJson = SheprdJson.encodeToString(NewWorkspaceRequest.serializer(), req),
            bearer = bearer,
            timeoutSec = if (req.source?.kind == "pull") 100 else 30,
        )

    /** Starts creating a workspace in the background (`POST /api/v2/creations`). */
    suspend fun startCreation(req: NewWorkspaceRequest, bearer: String): org.sheprd.model.CreationAccepted =
        send(
            "POST",
            "/api/v2/creations",
            bodyJson = SheprdJson.encodeToString(NewWorkspaceRequest.serializer(), req),
            bearer = bearer,
            timeoutSec = 15,
        )

    /** Polls a background workspace creation job (`GET /api/v2/creations/{id}`). */
    suspend fun creationStatus(id: String, bearer: String): org.sheprd.model.CreationStatus =
        send(
            "GET",
            "/api/v2/creations/${seg(id)}",
            bearer = bearer,
            timeoutSec = 10,
        )

    suspend fun startChat(req: NewChatRequest, workspace: String, bearer: String): Created =
        send(
            "POST",
            "/api/v2/workspaces/${seg(workspace)}/chats",
            bodyJson = SheprdJson.encodeToString(NewChatRequest.serializer(), req),
            bearer = bearer,
            timeoutSec = 30,
        )

    suspend fun newTerminal(workspace: String, bearer: String): String {
        @Serializable data class Answer(val pane: String)
        return send<Answer>("POST", "/api/v2/workspaces/${seg(workspace)}/terminals", bodyJson = "{}", bearer = bearer, timeoutSec = 30).pane
    }

    suspend fun termKeys(keys: List<String>, pane: String, bearer: String) {
        @Serializable data class Body(val keys: List<String>)
        sendUnit("POST", "/api/term/${seg(pane)}/keys", SheprdJson.encodeToString(Body.serializer(), Body(keys)), bearer)
    }

    suspend fun termPaste(text: String, pane: String, bearer: String) {
        @Serializable data class Body(val text: String)
        sendUnit("POST", "/api/term/${seg(pane)}/paste", SheprdJson.encodeToString(Body.serializer(), Body(text)), bearer)
    }

    suspend fun termPrompt(pane: String, bearer: String): TermPrompt? =
        send<TermPrompt.Answer>("GET", "/api/term/${seg(pane)}/prompt", bearer = bearer).prompt

    suspend fun termChoose(choice: TermPrompt.Choice, prompt: TermPrompt, text: String?, pane: String, bearer: String) {
        @Serializable data class Body(val question: List<String>, val number: Int, val label: String, val text: String? = null)
        sendUnit(
            "POST",
            "/api/term/${seg(pane)}/prompt",
            SheprdJson.encodeToString(Body.serializer(), Body(prompt.question, choice.number, choice.label, text)),
            bearer,
        )
    }

    suspend fun termUploadImage(bytes: ByteArray, pane: String, bearer: String) {
        sendBinaryUnit("POST", "/api/term/${seg(pane)}/upload", bytes, bearer, timeoutSec = 60)
    }

    suspend fun termUploadFile(bytes: ByteArray, name: String, pane: String, bearer: String) {
        sendBinaryUnit("POST", "/api/term/${seg(pane)}/file?name=${q(name)}", bytes, bearer, timeoutSec = 300)
    }

    suspend fun termAction(action: TermAction, pane: String, bearer: String): String? {
        @Serializable data class Body(val action: String)
        @Serializable data class Answer(val pane: String? = null)
        return send<Answer>(
            "POST",
            "/api/term/${seg(pane)}/action",
            bodyJson = SheprdJson.encodeToString(Body.serializer(), Body(action.wire)),
            bearer = bearer,
        ).pane
    }

    suspend fun convertToChat(offer: Home.TerminalRow.ConvertOffer, bearer: String): String? {
        @Serializable data class Body(val agent: String)
        @Serializable data class Answer(val pane: String? = null)
        return send<Answer>(
            "POST",
            "/api/v2/term/${seg(offer.pane)}/convert",
            bodyJson = SheprdJson.encodeToString(Body.serializer(), Body(offer.agent)),
            bearer = bearer,
            timeoutSec = 90,
        ).pane
    }

    suspend fun renamePane(label: String, pane: String, bearer: String) {
        val body = buildJsonObject { put("label", label) }.toString()
        sendUnit("POST", "/api/term/${seg(pane)}/rename", body, bearer)
    }

    suspend fun renameWorkspace(workspace: String, label: String, bearer: String) {
        val body = buildJsonObject { put("label", label) }.toString()
        sendUnit("POST", "/api/v2/workspaces/${seg(workspace)}/rename", body, bearer)
    }

    suspend fun closeWorkspace(workspace: String, bearer: String) {
        sendUnit("POST", "/api/v2/workspaces/${seg(workspace)}/close", "{}", bearer, timeoutSec = 40)
    }

    suspend fun removeWorktree(workspace: String, discard: Boolean, bearer: String) {
        val suffix = if (discard) "?discard=true" else ""
        sendUnit("POST", "/api/v2/workspaces/${seg(workspace)}/remove-worktree$suffix", "{}", bearer, timeoutSec = 80)
    }

    suspend fun git(workspace: String, request: org.sheprd.model.GitRequest, bearer: String): org.sheprd.model.GitReply =
        send("POST", "/api/v2/workspaces/${seg(workspace)}/changes/git",
            bodyJson = SheprdJson.encodeToString(org.sheprd.model.GitRequest.serializer(), request),
            bearer = bearer, timeoutSec = if (request.action.writes) 210 else 50)

    suspend fun changes(workspace: String, scope: ChangeScope, bearer: String): ChangeList =
        send("GET", "/api/v2/workspaces/${seg(workspace)}/changes?scope=${scope.wire}", bearer = bearer, timeoutSec = 30)

    suspend fun draftSource(workspace: String, pane: String, tab: String?, bearer: String): org.sheprd.model.ContextAnswer {
        val fields = kotlinx.serialization.json.buildJsonObject {
            put("kind", kotlinx.serialization.json.JsonPrimitive(if (tab == null) "chat" else "terminal"))
            put("pane", kotlinx.serialization.json.JsonPrimitive(pane))
            if (tab != null) put("tab", kotlinx.serialization.json.JsonPrimitive(tab))
        }
        return send("POST", "/api/v2/workspaces/${seg(workspace)}/context", bodyJson = fields.toString(),
            bearer = bearer, timeoutSec = 15)
    }

    suspend fun files(workspace: String, query: org.sheprd.model.FileQuery, bearer: String): org.sheprd.model.FileAnswer =
        withContext(Dispatchers.IO) {
            send("POST", "/api/v2/workspaces/${seg(workspace)}/files",
                bodyJson = SheprdJson.encodeToString(org.sheprd.model.FileQuery.serializer(), query),
                bearer = bearer, timeoutSec = 30)
        }

    suspend fun fileDiff(path: String, workspace: String, scope: ChangeScope, bearer: String): FileDiff =
        send("GET", "/api/v2/workspaces/${seg(workspace)}/changes/diff?path=${q(path)}&scope=${scope.wire}", bearer = bearer, timeoutSec = 30)

    suspend fun checks(workspace: String, bearer: String): PullRequestChecks =
        send("GET", "/api/v2/workspaces/${seg(workspace)}/checks", bearer = bearer, timeoutSec = 30)

    suspend fun checkLog(job: Long, workspace: String, bearer: String): CheckLogExcerpt =
        send("GET", "/api/v2/workspaces/${seg(workspace)}/checks/$job/log", bearer = bearer, timeoutSec = 30)

    suspend fun githubTokenLease(host: String, bearer: String): LeaseAnswer =
        send("GET", "/api/v2/github/token?host=${q(host)}", bearer = bearer, timeoutSec = 30)

    suspend fun editInbox(pane: String, edit: ChatInbox.Edit, bearer: String): ChatInbox =
        send("POST", "/api/v2/chat/${seg(pane)}/inbox",
            bodyJson = SheprdJson.encodeToString(ChatInbox.Edit.serializer(), edit), bearer = bearer)

    suspend fun summarize(pane: String, bearer: String) {
        sendUnit("POST", "/api/v2/chat/${seg(pane)}/summarize", "{}", bearer)
    }

    suspend fun suggestTitle(pane: String, bearer: String): String {
        @Serializable data class Answer(val title: String)
        return send<Answer>("POST", "/api/v2/chat/${seg(pane)}/title", bodyJson = "{}", bearer = bearer, timeoutSec = 100).title
    }

    suspend fun saveLabels(edit: LabelEdit, bearer: String) {
        sendUnit("POST", "/api/v2/labels", SheprdJson.encodeToString(LabelEdit.serializer(), edit), bearer)
    }

    suspend fun setFavorite(favorite: Boolean, pane: String, bearer: String) {
        val body = buildJsonObject { put("pane", pane); put("favorite", favorite) }.toString()
        sendUnit("POST", "/api/v2/favorites", body, bearer)
    }

    suspend fun setRead(read: Boolean, panes: List<String>, bearer: String) {
        @Serializable data class Body(val panes: List<String>, val read: Boolean)
        sendUnit("POST", "/api/v2/read", SheprdJson.encodeToString(Body.serializer(), Body(panes, read)), bearer)
    }

    suspend fun offerTags(tags: Home.Tags, bearer: String): Home.Tags =
        send("PUT", "/api/v2/tags", bodyJson = SheprdJson.encodeToString(Home.Tags.serializer(), tags), bearer = bearer)

    /** Tells the computer what a workspace was just made with; an older computer answers 404. */
    suspend fun madeWorkspace(made: RecentWorkspace, bearer: String): RecentWorkspace =
        send("PUT", "/api/v2/new/recent", bodyJson = SheprdJson.encodeToString(RecentWorkspace.serializer(), made), bearer = bearer)

    suspend fun getShortcuts(bearer: String): TextShortcuts = send("GET", "/api/v2/shortcuts", bearer = bearer)

    suspend fun offerShortcuts(shortcuts: TextShortcuts, bearer: String): TextShortcuts =
        send("PUT", "/api/v2/shortcuts", bodyJson = SheprdJson.encodeToString(TextShortcuts.serializer(), shortcuts), bearer = bearer)

    suspend fun relayInfo(bearer: String): ApiModels.RelayInfo? = try {
        send("GET", "/api/relay", bearer = bearer)
    } catch (e: RemoteStatusException) {
        if (e.statusCode == 404) null else throw e
    }

    suspend fun enrollRelay(keys: ApiModels.RelayKeys, bearer: String) {
        sendUnit("POST", "/api/relay", SheprdJson.encodeToString(ApiModels.RelayKeys.serializer(), keys), bearer)
    }

    suspend fun search(query: String, bearer: String): SearchAnswer? = try {
        send("GET", "/api/v2/search?q=${q(query)}", bearer = bearer)
    } catch (e: RemoteStatusException) {
        if (e.statusCode == 404) null else throw e
    }

    suspend fun computerUpdate(bearer: String): ComputerUpdate = send("GET", "/api/v2/update", bearer = bearer)
    suspend fun askToUpdate(bearer: String): ComputerUpdate = send("POST", "/api/v2/update", bodyJson = "{}", bearer = bearer)

    suspend fun computerAgents(bearer: String): org.sheprd.model.ManagedAgentsStatus =
        send("GET", "/api/v2/agents", bearer = bearer, timeoutSec = 15)

    suspend fun installComputerAgent(agentId: String, bearer: String): org.sheprd.model.ManagedAgentsStatus =
        send("POST", "/api/v2/agents/${seg(agentId)}/install", bodyJson = "{}", bearer = bearer, timeoutSec = 15)

    suspend fun startComputerAgentAuth(agentId: String, methodId: String, bearer: String): org.sheprd.model.ManagedAgentsStatus =
        send(
            "POST",
            "/api/v2/agents/${seg(agentId)}/auth/start",
            bodyJson = SheprdJson.encodeToString(
                org.sheprd.model.StartAgentAuthRequest.serializer(),
                org.sheprd.model.StartAgentAuthRequest(methodId),
            ),
            bearer = bearer,
            timeoutSec = 15,
        )

    suspend fun submitComputerAgentAuth(agentId: String, code: String, bearer: String): org.sheprd.model.ManagedAgentsStatus =
        send(
            "POST",
            "/api/v2/agents/${seg(agentId)}/auth/submit",
            bodyJson = SheprdJson.encodeToString(
                org.sheprd.model.SubmitAgentAuthRequest.serializer(),
                org.sheprd.model.SubmitAgentAuthRequest(code),
            ),
            bearer = bearer,
            timeoutSec = 15,
        )

    suspend fun cancelComputerAgentAuth(agentId: String, bearer: String): org.sheprd.model.ManagedAgentsStatus =
        send("POST", "/api/v2/agents/${seg(agentId)}/auth/cancel", bodyJson = "{}", bearer = bearer, timeoutSec = 15)

    suspend fun mcpOverview(bearer: String): McpOverview = send("GET", "/api/v2/mcp/manage", bearer = bearer)

    suspend fun mcpImports(bearer: String): List<McpImport> = send("GET", "/api/v2/mcp/imports", bearer = bearer)

    suspend fun manageMcp(bearer: String, request: JsonElement): McpReceipt =
        send("POST", "/api/v2/mcp/manage", bodyJson = request.toString(), bearer = bearer, timeoutSec = 40)

    suspend fun mcpServers(bearer: String): List<McpServer> = send("GET", "/api/v2/mcp", bearer = bearer)

    suspend fun changeMcp(bearer: String, server: McpServer, enabled: Boolean?): List<McpServer> =
        send("POST", "/api/v2/mcp", bodyJson = buildJsonObject {
            put("id", server.id)
            put("version", server.version)
            if (enabled == null) put("forget", true) else put("enabled", enabled)
        }.toString(), bearer = bearer)

    suspend fun providerUsage(bearer: String): ProviderUsage = send("GET", "/api/v2/usage", bearer = bearer, timeoutSec = 30)
    suspend fun refreshProviderUsage(bearer: String): ProviderUsage = send("POST", "/api/v2/usage/refresh", bodyJson = "{}", bearer = bearer, timeoutSec = 30)

    suspend fun loadHistory(bearer: String, range: String): org.sheprd.model.LoadHistory =
        send("GET", "/api/v2/load/history?range=${q(range)}", bearer = bearer, timeoutSec = 15)

    /** Token and cost activity over [range] (`GET /api/v2/usage/activity`), optionally for one fleet [host]. */
    suspend fun usageActivity(bearer: String, range: String, tzMinutes: Int, host: String? = null): org.sheprd.model.UsageSummary {
        val hostQuery = host?.takeIf { it.isNotBlank() }?.let { "&host=${q(it)}" }.orEmpty()
        return send("GET", "/api/v2/usage/activity?range=${q(range)}&tz=$tzMinutes$hostQuery", bearer = bearer, timeoutSec = 30)
    }

    /**
     * Your prompting habits over [range] (`GET /api/v2/usage/you`), optionally on one fleet [host];
     * older computers ignore [host] and echo none, and the oldest answer 404.
     */
    suspend fun usageYou(bearer: String, range: String, tzMinutes: Int, host: String? = null): org.sheprd.model.YouSummary {
        val hostQuery = host?.takeIf { it.isNotBlank() }?.let { "&host=${q(it)}" }.orEmpty()
        return send("GET", "/api/v2/usage/you?range=${q(range)}&tz=$tzMinutes$hostQuery", bearer = bearer, timeoutSec = 30)
    }

    /**
     * Draws the posted You card [body] (`POST /api/v2/usage/you/card`, a [org.sheprd.model.UsageCardJson.you]
     * body) in [design] as PNG bytes; computers from before the post answer 404 or 405.
     */
    suspend fun postUsageYouCard(bearer: String, design: String, body: String): ByteArray =
        cardImage(Request.Builder().url("$origin/api/v2/usage/you/card").post(body.toRequestBody("application/json".toMediaType())), bearer, design)

    /**
     * Draws the posted cost card [body] (`POST /api/v2/usage/activity/card`, a [org.sheprd.model.UsageCardJson.cost]
     * body) in [design] as PNG bytes; computers from before the cost card answer 404 or 405.
     */
    suspend fun postUsageCostCard(bearer: String, design: String, body: String): ByteArray =
        cardImage(Request.Builder().url("$origin/api/v2/usage/activity/card").post(body.toRequestBody("application/json".toMediaType())), bearer, design)

    /**
     * The shareable You card for [range] in [design] as PNG bytes (`GET /api/v2/usage/you/card`);
     * older computers ignore [design], draw the classic card, and name no design, which throws
     * [CardDesignNotDrawnException] rather than pass the wrong card off; the oldest answer 404.
     */
    suspend fun usageYouCard(bearer: String, range: String, tzMinutes: Int, design: String): ByteArray {
        return cardImage(Request.Builder().url("$origin/api/v2/usage/you/card?range=${q(range)}&tz=$tzMinutes&design=${q(design)}").get(), bearer, design)
    }

    /**
     * A card's PNG bytes; throws [CardDesignNotDrawnException] when the computer names another
     * design than [design], or none, which computers from before the designs do.
     */
    private suspend fun cardImage(builder: Request.Builder, bearer: String, design: String): ByteArray = withContext(Dispatchers.IO) {
        val req = builder.header("Authorization", "Bearer $bearer").build()
        val callClient = client.newBuilder().readTimeout(30, TimeUnit.SECONDS).build()
        callClient.newCall(req).execute().use { resp ->
            when (resp.code) {
                200 -> {
                    val drawn = resp.header(org.sheprd.model.YouCardDesign.DRAWN_HEADER) ?: org.sheprd.model.YouCardDesign.CLASSIC.wire
                    if (drawn != design) throw CardDesignNotDrawnException(drawn)
                    resp.body?.bytes()?.takeIf { it.isNotEmpty() } ?: throw RemoteStatusException(502, "Empty card image")
                }
                401, 403 -> throw UnauthorizedDeviceException()
                else -> throw RemoteStatusException(resp.code, extractRefusal(resp.code, resp.body?.string().orEmpty()))
            }
        }
    }

    suspend fun registerWebPush(sub: ApiModels.WebPushSubscription, bearer: String) {
        sendUnit("POST", "/api/push", SheprdJson.encodeToString(ApiModels.WebPushSubscription.serializer(), sub), bearer)
    }

    /** Registers or clears this device's sealed push relay handle & notify key (`POST /api/apns`). */
    suspend fun registerPush(bodyJson: String, bearer: String): PushApiPayloads.RegisterAnswer =
        send("POST", "/api/apns", bodyJson = bodyJson, bearer = bearer)

    /** Asks this computer to send one sealed test alert via the push relay (`POST /api/apns/test`). */
    suspend fun sendTestPush(testId: String, bearer: String): PushApiPayloads.TestAnswer =
        send("POST", "/api/apns/test", bodyJson = PushApiPayloads.testPushRequestJson(testId), bearer = bearer)

    /** Reads this computer's fleet view and member standing (`GET /api/v2/fleet?member=ID`). */
    suspend fun getFleetStatus(memberHex: String? = null, bearer: String): FleetApiStatus {
        val path = if (memberHex.isNullOrBlank()) "/api/v2/fleet" else "/api/v2/fleet?member=${q(memberHex)}"
        return send("GET", path, bearer = bearer)
    }

    /** Submits this phone's signed bundle to join the computer's fleet (`POST /api/v2/fleet/join`). */
    suspend fun joinFleet(req: FleetJoinRequest, bearer: String): FleetJoined =
        send("POST", "/api/v2/fleet/join", bodyJson = SheprdJson.encodeToString(FleetJoinRequest.serializer(), req), bearer = bearer)

    /** Syncs signed fleet operations with this computer (`POST /api/v2/fleet/sync`). */
    suspend fun syncFleet(req: FleetSyncRequest, bearer: String): FleetSyncApplied =
        send("POST", "/api/v2/fleet/sync", bodyJson = SheprdJson.encodeToString(FleetSyncRequest.serializer(), req), bearer = bearer)

    /** Lists the other SSH/cloud hosts this computer knows (`GET /api/v2/hosts`). */
    suspend fun listHosts(bearer: String): List<HostLink> =
        send<HostsResponse>("GET", "/api/v2/hosts", bearer = bearer).hosts

    /** Hands over a freshly generated device key for [host] (`POST /api/v2/hosts/{host}/pair`). */
    suspend fun pairHost(host: String, publicKey: String, bearer: String): HostState = withContext(Dispatchers.IO) {
        val body = SheprdJson.encodeToString(HostPairRequest.serializer(), HostPairRequest(publicKey))
        val text = executeRaw("POST", "/api/v2/hosts/${seg(host)}/pair", body, bearer, 20)
        val obj = SheprdJson.parseToJsonElement(text) as kotlinx.serialization.json.JsonObject
        HostState.fromJson(obj)
    }

    /** Pending secret requests on this computer (`GET /api/v2/vault/requests`); a 404 means the daemon predates the vault. */
    suspend fun vaultRequests(bearer: String): VaultRequestsResponse = withContext(Dispatchers.IO) {
        VaultWire.decodeRequests(executeRaw("GET", "/api/v2/vault/requests", null, bearer, 15))
    }

    /** Writes up to 16 values (`POST /api/v2/vault/deliver`); one receipt per item, in order. The body is never logged. */
    suspend fun vaultDeliver(body: VaultDeliverRequest, bearer: String): VaultDeliverResponse = withContext(Dispatchers.IO) {
        VaultWire.decodeDeliver(executeRaw("POST", "/api/v2/vault/deliver", VaultWire.encodeDeliver(body), bearer, 30))
    }

    /** Removes what earlier deliveries wrote, while each is still the latest (`POST /api/v2/vault/remove`). */
    suspend fun vaultRemove(body: VaultRemoveRequest, bearer: String): VaultRemoveResponse = withContext(Dispatchers.IO) {
        VaultWire.decodeRemove(executeRaw("POST", "/api/v2/vault/remove", VaultWire.encodeRemove(body), bearer, 30))
    }

    /** What this computer holds from this phone (`GET /api/v2/vault/held`). */
    suspend fun vaultHeld(bearer: String): VaultHeldResponse = withContext(Dispatchers.IO) {
        VaultWire.decodeHeld(executeRaw("GET", "/api/v2/vault/held", null, bearer, 15))
    }

    private suspend inline fun <reified T> send(
        method: String,
        path: String,
        bodyJson: String? = null,
        bearer: String? = null,
        timeoutSec: Long = 15,
    ): T = withContext(Dispatchers.IO) {
        val text = executeRaw(method, path, bodyJson, bearer, timeoutSec)
        SheprdJson.decodeFromString<T>(text)
    }

    private suspend fun sendUnit(
        method: String,
        path: String,
        bodyJson: String? = null,
        bearer: String? = null,
        timeoutSec: Long = 15,
    ) = withContext(Dispatchers.IO) {
        executeRaw(method, path, bodyJson, bearer, timeoutSec)
        Unit
    }

    private suspend inline fun <reified T> sendBinary(
        method: String,
        path: String,
        bytes: ByteArray,
        bearer: String,
        timeoutSec: Long,
    ): T = withContext(Dispatchers.IO) {
        val req = Request.Builder()
            .url(origin + path)
            .header("Authorization", "Bearer $bearer")
            .method(method, bytes.toRequestBody("application/octet-stream".toMediaType()))
            .build()
        val callClient = client.newBuilder().readTimeout(timeoutSec, TimeUnit.SECONDS).build()
        callClient.newCall(req).execute().use { res ->
            val body = res.body?.string().orEmpty()
            if (!res.isSuccessful) throw RemoteStatusException(res.code, extractRefusal(res.code, body))
            SheprdJson.decodeFromString<T>(body)
        }
    }

    private suspend fun sendBinaryUnit(method: String, path: String, bytes: ByteArray, bearer: String, timeoutSec: Long) =
        withContext(Dispatchers.IO) {
            val req = Request.Builder()
                .url(origin + path)
                .header("Authorization", "Bearer $bearer")
                .method(method, bytes.toRequestBody("application/octet-stream".toMediaType()))
                .build()
            val callClient = client.newBuilder().readTimeout(timeoutSec, TimeUnit.SECONDS).build()
            callClient.newCall(req).execute().use { res ->
                val body = res.body?.string().orEmpty()
                if (!res.isSuccessful) throw RemoteStatusException(res.code, extractRefusal(res.code, body))
            }
        }

    private suspend fun executeRaw(
        method: String,
        path: String,
        bodyJson: String?,
        bearer: String?,
        timeoutSec: Long,
    ): String {
        val url = (origin + path).toHttpUrlOrNull() ?: throw IllegalArgumentException("Invalid URL: $origin$path")
        val transport = client.newBuilder().readTimeout(timeoutSec, TimeUnit.SECONDS)
        val request = transport.jsonRequest(url, method, bodyJson, bearer)
        val call = transport.build().newCall(request)
        return suspendCancellableCoroutine { cont ->
            cont.invokeOnCancellation { call.cancel() }
            call.enqueue(
                object : Callback {
                    override fun onFailure(call: Call, e: IOException) {
                        if (cont.isActive) cont.resumeWithException(e)
                    }

                    override fun onResponse(call: Call, response: Response) {
                        try {
                            response.use { res ->
                                val text = res.body?.string().orEmpty()
                                if (!res.isSuccessful) {
                                    if (cont.isActive) {
                                        cont.resumeWithException(RemoteStatusException(res.code, extractRefusal(res.code, text)))
                                    }
                                    return
                                }
                                if (cont.isActive) cont.resume(text)
                            }
                        } catch (e: Exception) {
                            if (cont.isActive) cont.resumeWithException(e)
                        }
                    }
                },
            )
        }
    }

    private fun extractRefusal(code: Int, body: String): String {
        return try {
            val el: JsonElement = SheprdJson.parseToJsonElement(body)
            val obj = el as? kotlinx.serialization.json.JsonObject
            obj?.get("error")?.let { (it as? kotlinx.serialization.json.JsonPrimitive)?.content }
                ?: obj?.get("message")?.let { (it as? kotlinx.serialization.json.JsonPrimitive)?.content }
                ?: "Computer refused request (HTTP $code)"
        } catch (_: Exception) {
            body.trim().take(200).ifEmpty { "Computer refused request (HTTP $code)" }
        }
    }

    private fun seg(text: String): String = URLEncoder.encode(text, "UTF-8").replace("+", "%20")
    private fun q(text: String): String = URLEncoder.encode(text, "UTF-8").replace("+", "%20")

    private companion object {
        const val MAX_THUMB = 1024L * 1024
    }
}

/** Decide retry policy from the route alone. A context_epoch query must never allow replay. */
internal fun OkHttpClient.Builder.jsonRequest(
    url: HttpUrl, method: String, bodyJson: String?, bearer: String?,
): Request {
    val request = Request.Builder().url(url)
    if (bearer != null) request.header("Authorization", "Bearer $bearer")
    if (method == "GET" || method == "DELETE") return request.method(method, null).build()

    val path = url.encodedPath
    val oneShot = path.endsWith("/command") || "/deliveries/" in path ||
        "/auth/" in path || "/vault/" in path || path.endsWith("/changes/git") ||
        path.endsWith("/chats") || path.endsWith("/chat-moves") || path.endsWith("/automations/actions")
    val json = bodyJson ?: "{}"
    val media = "application/json".toMediaType()
    if (!oneShot) return request.method(method, json.toRequestBody(media)).build()

    // Even a retryable HTTP response must not duplicate a prompt or action.
    retryOnConnectionFailure(false).followRedirects(false)
    val bytes = json.toByteArray()
    return request.method(method, object : okhttp3.RequestBody() {
        override fun isOneShot() = true
        override fun contentType() = media
        override fun contentLength() = bytes.size.toLong()
        override fun writeTo(sink: okio.BufferedSink) { sink.write(bytes) }
    }).build()
}
