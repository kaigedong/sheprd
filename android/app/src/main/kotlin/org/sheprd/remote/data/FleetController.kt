package org.sheprd.remote.data

import android.content.Context
import android.net.ConnectivityManager
import android.net.Network
import android.os.Build
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.cancelChildren
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import org.sheprd.fleetlog.FleetApiHost
import org.sheprd.fleetlog.FleetStatus
import org.sheprd.fleetlog.HostLink
import org.sheprd.github.ComputerWorkspaces
import org.sheprd.github.GitHubClient
import org.sheprd.github.IssueDemoData
import org.sheprd.github.IssueDetail
import org.sheprd.github.IssueFilter
import org.sheprd.github.IssueLists
import org.sheprd.github.PullRequestDetail
import org.sheprd.github.PullRequestLists
import org.sheprd.github.ReactionContent
import org.sheprd.github.ReactionGroup
import org.sheprd.model.AgentPicks
import org.sheprd.model.ApiModels
import org.sheprd.model.AskAgent
import org.sheprd.model.ChangeList
import org.sheprd.model.ChangeScope
import org.sheprd.model.ChatCommand
import org.sheprd.model.ChatItem
import org.sheprd.model.ChatSnapshot
import org.sheprd.model.Computer
import org.sheprd.model.Created
import org.sheprd.model.Cursor
import org.sheprd.model.CursorChange
import org.sheprd.model.DemoData
import org.sheprd.model.FileDiff
import org.sheprd.model.Home
import org.sheprd.model.LinkAttempts
import org.sheprd.model.LiveEvent
import org.sheprd.model.LiveHome
import org.sheprd.model.LiveRequest
import org.sheprd.model.LiveView
import org.sheprd.model.MachineFrameResult
import org.sheprd.model.NewChatRequest
import org.sheprd.model.NewOptions
import org.sheprd.model.NewProjectRequest
import org.sheprd.model.NewSources
import org.sheprd.model.NewWorkspaceRequest
import org.sheprd.model.PairingLink
import org.sheprd.model.PaneKey
import org.sheprd.model.WorkspaceKey
import org.sheprd.model.ProviderUsage
import org.sheprd.model.PullRequestChecks
import org.sheprd.model.RecentWorkspace
import org.sheprd.model.favoriteState
import org.sheprd.model.withFavorite
import org.sheprd.model.hints
import org.sheprd.model.SheprdJson
import org.sheprd.model.TermAction
import org.sheprd.model.TermPrompt
import org.sheprd.model.TermScreen
import org.sheprd.model.TermSize
import org.sheprd.model.TerminalItem
import org.sheprd.model.Transcript
import org.sheprd.model.applyChange
import org.sheprd.nearby.NearbyComputer
import org.sheprd.remote.net.DeviceKey
import org.sheprd.remote.net.NearbyDiscovery
import org.sheprd.remote.net.RelayManager
import org.sheprd.remote.net.RemoteClient
import org.sheprd.remote.net.UnauthorizedDeviceException
import org.sheprd.remote.push.PushCoordinator
import org.sheprd.remote.system.NeedsYouWidget
import org.sheprd.remote.system.SheprdNotifications
import org.sheprd.voice.VoiceCatalog
import java.util.concurrent.ConcurrentHashMap

/**
 * Multi-computer connection coordinator (`Fleet` + `ComputerLink` + `DemoFleet` + `GitHubDirect`):
 * - Opens instantly from cached homes on disk
 * - Races saved origins per computer with capped exponential backoff
 * - Maintains one authenticated `/api/v2/live` WebSocket per computer
 * - Coalesces latest UI state via [StateFlow] and pushes updates to Glance Widget & Live Progress notifications.
 */
class FleetController(
    private val context: Context,
    val repository: AppRepository,
) {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    val nearby = NearbyDiscovery(context)
    val github = GitHubClient()
    internal val issueLinks = LinkedHashMap<WorkspaceKey, NewWorkspaceRequest.IssueTask>()
    val push = PushCoordinator(context)
    val relayManager = RelayManager(context)

    /** What was sent in the chats of every paired computer; built when a screen first shows it. */
    val library: LibraryController by lazy { LibraryController(this, scope) }

    val settings: StateFlow<UserSettings> = repository.settingsFlow
        .stateIn(scope, SharingStarted.Eagerly, UserSettings())

    private val _networkUnavailable = MutableStateFlow(false)
    internal val networkUnavailable = _networkUnavailable.asStateFlow()
    private val _state = MutableStateFlow(FleetUiState())
    val state: StateFlow<FleetUiState> = _state.asStateFlow()

    /** Each chat's agent picks, sent in order, and the agent it switches to next. */
    val agentPicks = AgentPicks(scope) { key, command -> sendChatCommand(key, command) }

    /** Each computer's latest address attempts, for its page. */
    val attempts = LinkAttempts()

    /** Answers computers' agents driving this app, and keeps each link's log for them. */
    val driver = AgentDriver()

    private val pairingCoordinator = PairingCoordinator(
        scope = scope,
        nearby = nearby,
        relayManager = relayManager,
        onPaired = { addComputer(it) },
    )
    val pairing: StateFlow<PairingState> = pairingCoordinator.state

    private val fleetMembership = FleetMembershipCoordinator(
        context = context,
        scope = scope,
        relayManager = relayManager,
        computersProvider = { _state.value.machines.map { it.computer } },
        sessionProvider = { device -> sessionFor(device) },
        onComputerLinked = { addComputer(it) },
        onUpdateComputer = { device, transform -> updateComputer(device, transform) },
    )

    private val shortcutSync = ShortcutSyncCoordinator(
        scope = scope,
        repository = repository,
        sessionFor = { device -> sessionFor(device) },
    )

    private val hostLinks = HostLinksCoordinator(
        scope = scope,
        computersProvider = { _state.value.machines.map { it.computer } },
        sessionProvider = { device -> sessionFor(device) },
        onHostPaired = { addComputer(it) },
    )

    val githubAuth: GitHubCoordinator = GitHubCoordinator(
        scope = scope,
        repository = repository,
        settings = settings,
        sessionFor = { device -> sessionFor(device) },
        invalidateSession = { device -> cachedSessions.remove(device) },
        onCredentialsChanged = {
            if (settings.value.githubToken.isBlank()) {
                _state.update {
                    it.copy(
                        pullRequests = null,
                        pullRequestsError = null,
                        issues = null,
                        issuesError = null,
                    )
                }
            }
            refreshPullRequests()
            refreshIssues()
        },
    )

    private class ChatFlushState {
        val queue = mutableListOf<CursorChange>()
        var scheduled = false
        var job: Job? = null
    }

    private val chats = ConcurrentHashMap<PaneKey, MutableStateFlow<ChatViewState>>()
    private val chatFlushes = ConcurrentHashMap<PaneKey, ChatFlushState>()
    private val terms = ConcurrentHashMap<PaneKey, MutableStateFlow<TermViewState>>()
    private val activeLinks = ConcurrentHashMap<String, LinkRunner>()
    private val cachedSessions = ConcurrentHashMap<String, Pair<RemoteClient, String>>()
    private val subscribedViews = ConcurrentHashMap<String, MutableSet<LiveView>>()
    private val surfaceSyncLock = Any()
    private var surfaceSyncDirty = false
    private var surfaceSyncRunning = false
    @Volatile private var cacheSaveJob: Job? = null
    @Volatile private var prRefreshJob: Job? = null
    @Volatile private var issueRefreshJob: Job? = null

    init {
        val saved = repository.loadComputers()
        val cachedHomes = repository.loadCachedHomes()
        if (saved.isNotEmpty()) {
            _state.update {
                it.copy(
                    machines = saved.map { pc ->
                        MachineState(computer = pc, status = MachineLinkState.CONNECTING, home = cachedHomes[pc.device])
                    },
                )
            }
            saved.forEach { startLink(it) }
        }
        scope.launch {
            fleetMembership.status.collect { st ->
                _state.update { it.copy(fleetStatus = st) }
            }
        }
        scope.launch {
            hostLinks.rowsByDevice.collect { rows ->
                _state.update { it.copy(hostLinksByDevice = rows) }
            }
        }
        scope.launch {
            hostLinks.posting.collect { posting ->
                _state.update { it.copy(postingHosts = posting) }
            }
        }
        fleetMembership.onComputersChanged()
        push.refreshFcmTokenIfAvailable { onFcmTokenRefreshed(it) }
        registerNetworkMonitor()
    }

    private fun registerNetworkMonitor() {
        val cm = context.getSystemService(Context.CONNECTIVITY_SERVICE) as? ConnectivityManager ?: return
        runCatching {
            _networkUnavailable.value = cm.activeNetwork == null
            cm.registerDefaultNetworkCallback(
                object : ConnectivityManager.NetworkCallback() {
                    override fun onLost(network: Network) {
                        _networkUnavailable.value = cm.activeNetwork == null
                    }

                    override fun onAvailable(network: Network) {
                        _networkUnavailable.value = false
                        reconnectOffline(includeStalledConnecting = false)
                    }
                },
            )
        }
    }

    /** Called when the activity returns to the foreground; wakes stalled/offline links immediately. */
    fun onForeground() {
        reconnectOffline(includeStalledConnecting = true)
    }

    private fun reconnectOffline(includeStalledConnecting: Boolean) {
        if (_state.value.demoMode) return
        val now = android.os.SystemClock.elapsedRealtime()
        _state.value.machines.forEach { m ->
            val runner = activeLinks[m.computer.device]
            val shouldReconnect = when (m.status) {
                MachineLinkState.OFFLINE -> true
                MachineLinkState.CONNECTING -> includeStalledConnecting && (runner == null || runner.isStalled(now))
                else -> false
            }
            if (shouldReconnect) {
                runner?.reconnectNow() ?: startLink(m.computer)
            }
        }
    }

    /** A chat debug builds show in place of the demo's own ([showSampleChat]). */
    private var sampleChat: Pair<PaneKey, Transcript>? = null

    /** Starts the demo with [transcript] as its first chat, and returns where that is. */
    fun showSampleChat(transcript: Transcript): PaneKey {
        startDemo()
        val key = PaneKey(DemoData.computers.first().device, "sample")
        sampleChat = key to transcript
        return key
    }

    fun startDemo() {
        stopAllLinks()
        val demoMachines = DemoData.computers.map { pc ->
            MachineState(
                computer = pc,
                status = MachineLinkState.ONLINE,
                activeOrigin = DemoData.ORIGIN,
                home = DemoData.home(pc.device),
            )
        }
        _state.update {
            it.copy(
                machines = demoMachines,
                demoMode = true,
                pullRequests = GitHubClient.demoLists,
                issues = IssueDemoData.demoLists,
            )
        }
        syncSystemSurfaces()
    }

    fun exitDemo() {
        val saved = repository.loadComputers()
        _state.update {
            it.copy(
                demoMode = false,
                machines = saved.map { pc -> MachineState(pc, MachineLinkState.CONNECTING) },
                pullRequests = null,
                issues = null,
            )
        }
        saved.forEach { startLink(it) }
        syncSystemSurfaces()
    }

    /** Says [text] along the bottom of the screen. */
    fun notify(text: String) {
        _state.update { it.copy(notice = text) }
    }

    fun clearNotice() {
        _state.update { it.copy(notice = null) }
    }

    fun resetPairing() {
        pairingCoordinator.reset()
    }

    fun pairWithLink(rawLink: String) {
        pairingCoordinator.pairWithLink(rawLink)
    }

    fun pairWithNearby(computer: NearbyComputer) {
        pairingCoordinator.pairWithNearby(computer)
    }

    fun addComputer(computer: Computer) {
        if (_state.value.demoMode) exitDemo()
        val existing = repository.loadComputers()
        // Never overwrite a directly paired computer with a vouched/fleet-linked copy of the same host.
        if (computer.via != null && existing.any { it.fingerprint == computer.fingerprint && it.via == null }) {
            fleetMembership.onComputersChanged()
            hostLinks.onComputersChanged()
            return
        }
        val replaced = existing.filter {
            it.device == computer.device || (it.fingerprint == computer.fingerprint && it.via != null)
        }
        replaced.forEach { old ->
            if (old.device != computer.device) {
                activeLinks.remove(old.device)?.stop()
                cachedSessions.remove(old.device)
            }
        }
        val updated = existing.filterNot { old -> replaced.any { it.device == old.device } } + computer
        repository.saveComputers(updated)
        _state.update { st ->
            st.copy(
                machines = st.machines.filterNot { m -> replaced.any { it.device == m.computer.device } } +
                    MachineState(computer),
            )
        }
        startLink(computer)
        fleetMembership.onComputersChanged()
        hostLinks.onComputersChanged()
    }

    fun forgetComputer(computer: Computer) {
        if (DemoData.owns(computer.device)) {
            exitDemo()
            return
        }
        activeLinks.remove(computer.device)?.stop()
        cachedSessions.remove(computer.device)
        attempts.forget(computer.device)
        driver.forget(computer.device)
        creations.forget(computer.device)
        DeviceKey.delete(computer)
        push.onComputerRemoved(computer.device)
        relayManager.removeComputer(computer.device)
        hostLinks.forget(computer)
        shortcutSync.offline(computer.device)
        library.forget(computer.device)
        val remaining = repository.loadComputers().filterNot { it.device == computer.device }
        repository.saveComputers(remaining)
        if (repository.recentWorkspace?.device == computer.device) repository.recentWorkspace = null
        _state.update { st ->
            st.copy(
                machines = st.machines.filterNot { it.computer.device == computer.device },
                pendingFavorites = st.pendingFavorites.forget { it.device == computer.device },
            )
        }
        fleetMembership.onComputersChanged()
        hostLinks.onComputersChanged()
        syncSystemSurfaces()
    }

    fun joinFleet() {
        if (_state.value.demoMode) return
        fleetMembership.join()
    }

    fun cancelFleetJoin() {
        if (_state.value.demoMode) return
        fleetMembership.cancelJoin()
    }

    fun linkFleetHosts(hosts: List<FleetApiHost> = emptyList()) {
        if (_state.value.demoMode) return
        fleetMembership.linkHosts(hosts)
    }

    fun refreshFleet() {
        if (_state.value.demoMode) return
        fleetMembership.refresh()
    }

    fun dismissFleetOffer() {
        fleetMembership.dismissOffer()
    }

    fun pairVouchedHost(throughDevice: String, hostId: String) {
        if (_state.value.demoMode) return
        hostLinks.pairHost(throughDevice, hostId)
    }

    fun updateComputer(device: String, transform: (Computer) -> Computer) {
        val current = repository.loadComputers()
        val updated = current.map { if (it.device == device) transform(it) else it }
        repository.saveComputers(updated)
        _state.update { st ->
            st.copy(machines = st.machines.map { m -> if (m.computer.device == device) m.copy(computer = transform(m.computer)) else m })
        }
    }

    fun refreshAll() = retry(_state.value.machines.map { it.computer.device })

    /** Restarts [devices]' links now. */
    fun retry(devices: Collection<String>) {
        if (_state.value.demoMode) return
        _state.value.machines.filter { it.computer.device in devices }.forEach { m ->
            activeLinks[m.computer.device]?.reconnectNow() ?: startLink(m.computer)
            if (m.computer.via == null) hostLinks.onComputerOnline(m.computer, force = true)
        }
        fleetMembership.refresh()
    }

    /** Lets [device]'s agents drive this app (`sheprd phone`), or stops them. */
    fun setAgentsAllowed(device: String, allowed: Boolean) {
        updateComputer(device) { it.copy(agentsOff = !allowed) }
        if (!allowed) driver.stopGuiding(device)
        activeLinks[device]?.send(LiveRequest.AgentControl(allowed))
    }

    fun observeChat(key: PaneKey): StateFlow<ChatViewState> {
        paneViewOwners.acquire(LiveView.Chat(key.pane) to key.device)
        val flow = chats.getOrPut(key) { MutableStateFlow(ChatViewState(key)) }
        if (DemoData.owns(key.device)) {
            val transcript = sampleChat?.takeIf { it.first == key }?.second ?: DemoData.transcript(key.pane)
            flow.value = ChatViewState(
                key = key,
                transcript = transcript,
                connected = transcript != null,
                problem = if (transcript == null) "This demo chat has no sample transcript." else null,
            )
            return flow.asStateFlow()
        }
        subscribe(key.device, LiveView.Chat(key.pane))
        val wsOpen = activeLinks[key.device]?.isOpen == true
        scope.launch {
            // When the live WebSocket is already open, it pushes ChatSnapshotEvent immediately.
            // Wait briefly before falling back to HTTP to avoid fetching and decoding a multi-MB
            // snapshot twice on every chat open.
            if (wsOpen) {
                delay(1_200L)
                if (flow.value.transcript != null) return@launch
            }
            runCatching {
                val (client, bearer) = sessionFor(key.device)
                val snap: ChatSnapshot = client.getChat(key.pane, bearer)
                flow.update { cur ->
                    if (cur.transcript != null) cur
                    else cur.copy(transcript = snap.transcript, cursor = snap.cursor, connected = snap.connected, problem = null)
                }
            }.onFailure { err ->
                flow.update { if (it.transcript == null) it.copy(problem = err.message) else it }
            }
        }
        return flow.asStateFlow()
    }

    /** Closes one screen's hold on [key]'s chat; the subscription ends with the last one. */
    fun closeChat(key: PaneKey) {
        if (!paneViewOwners.release(LiveView.Chat(key.pane) to key.device)) return
        resetChatFlush(key)
        if (!DemoData.owns(key.device)) unsubscribe(key.device, LiveView.Chat(key.pane))
    }

    fun observeTerm(key: PaneKey, size: TermSize? = null): StateFlow<TermViewState> {
        paneViewOwners.acquire(LiveView.Term(key.pane) to key.device)
        val flow = terms.getOrPut(key) { MutableStateFlow(TermViewState(key, size = size)) }
        if (DemoData.owns(key.device)) {
            val screen = DemoData.screen(key.pane)
            flow.value = TermViewState(key, screen = screen, size = size)
            return flow.asStateFlow()
        }
        subscribe(key.device, LiveView.Term(key.pane), size = size)
        return flow.asStateFlow()
    }

    /** Closes one screen's hold on [key]'s terminal; the subscription ends with the last one. */
    fun closeTerm(key: PaneKey) {
        if (!paneViewOwners.release(LiveView.Term(key.pane) to key.device)) return
        if (!DemoData.owns(key.device)) unsubscribe(key.device, LiveView.Term(key.pane))
    }

    fun scrollTerm(key: PaneKey, lines: Int) {
        if (DemoData.owns(key.device)) return
        activeLinks[key.device]?.send(LiveRequest.TermScroll(key.pane, lines))
    }

    suspend fun sendChatCommand(key: PaneKey, command: ChatCommand): String? {
        if (DemoData.owns(key.device)) return "Demo mode — pair a real computer to send commands."
        val error = runCatching {
            val (client, bearer) = sessionFor(key.device)
            client.sendCommand(withShortcutHints(command), key.pane, bearer)
        }.getOrElse { it.message ?: "Command failed" }
        if (error == null) {
            when (command) {
                is ChatCommand.SetAgent -> recordRecentAgent(command.agent)
                is ChatCommand.SwitchAgentWhenIdle -> recordRecentAgent(command.agent)
                else -> Unit
            }
        }
        return error
    }

    /** A prompt names the person's text shortcuts, so its agent can suggest one as the next message. */
    private fun withShortcutHints(command: ChatCommand): ChatCommand =
        if (command is ChatCommand.Prompt) command.copy(shortcuts = settings.value.shortcuts.hints()) else command

    /**
     * Asks the agent to end one activity; returns why it could not, or null.
     * Sent in the fleet's scope, so leaving the chat while its computer
     * reconnects does not drop the request.
     */
    suspend fun stopActivity(key: PaneKey, callId: String): String? =
        scope.async { sendChatCommand(key, ChatCommand.StopActivity(callId)) }.await()

    /**
     * Starts a failed chat's agent again; returns why it could not, or null,
     * and shows a refusal as a notice. Sent in the fleet's scope, so
     * scrolling its row away does not drop the request.
     */
    suspend fun restartAgent(key: PaneKey): String? = scope.async {
        sendChatCommand(key, ChatCommand.Restart)?.also { error ->
            _state.update { it.copy(notice = "Could not restart the agent: $error") }
        }
    }.await()

    suspend fun uploadAndPrompt(key: PaneKey, text: String, images: List<ByteArray>): String? {
        if (DemoData.owns(key.device)) return "Demo mode — pair a real computer to send prompts."
        return runCatching {
            val (client, bearer) = sessionFor(key.device)
            val ids = images.map { client.uploadChatImage(it, key.pane, bearer) }
            client.sendCommand(withShortcutHints(ChatCommand.Prompt(text, ids)), key.pane, bearer)
        }.getOrElse { it.message ?: "Could not send prompt" }
    }

    suspend fun sendTermKeys(key: PaneKey, keys: List<String>) {
        if (DemoData.owns(key.device)) return
        runCatching {
            val (client, bearer) = sessionFor(key.device)
            client.termKeys(keys, key.pane, bearer)
        }
    }

    suspend fun sendTermPaste(key: PaneKey, text: String) {
        if (DemoData.owns(key.device)) return
        runCatching {
            val (client, bearer) = sessionFor(key.device)
            client.termPaste(text, key.pane, bearer)
        }
    }

    suspend fun sendTermAction(key: PaneKey, action: TermAction): String? {
        if (DemoData.owns(key.device)) return null
        return runCatching {
            val (client, bearer) = sessionFor(key.device)
            client.termAction(action, key.pane, bearer)
        }.getOrNull()
    }

    suspend fun uploadTermFile(key: PaneKey, bytes: ByteArray, fileName: String? = null) {
        if (DemoData.owns(key.device)) return
        runCatching {
            val (client, bearer) = sessionFor(key.device)
            if (fileName == null) client.termUploadImage(bytes, key.pane, bearer)
            else client.termUploadFile(bytes, fileName, key.pane, bearer)
        }.onFailure { err -> _state.update { it.copy(notice = err.message) } }
    }

    suspend fun loadTermPrompt(key: PaneKey): TermPrompt? {
        if (DemoData.owns(key.device)) return null
        return runCatching {
            val (client, bearer) = sessionFor(key.device)
            client.termPrompt(key.pane, bearer)
        }.getOrNull()
    }

    suspend fun chooseTermPrompt(key: PaneKey, prompt: TermPrompt, choice: TermPrompt.Choice, text: String?): String? {
        if (DemoData.owns(key.device)) return "Demo mode"
        return runCatching {
            val (client, bearer) = sessionFor(key.device)
            client.termChoose(choice, prompt, text, key.pane, bearer)
            null
        }.getOrElse { it.message }
    }

    suspend fun convertTerminalToChat(device: String, offer: Home.TerminalRow.ConvertOffer): Result<String?> {
        if (DemoData.owns(device)) return Result.failure(IllegalStateException("Demo mode"))
        return runCatching {
            val (client, bearer) = sessionFor(device)
            client.convertToChat(offer, bearer)
        }
    }

    fun setFavorite(key: PaneKey, favorite: Boolean) {
        if (DemoData.owns(key.device)) {
            _state.update { st ->
                st.copy(
                    machines = st.machines.map { m ->
                        if (m.computer.device == key.device) m.copy(home = m.home?.withFavorite(key.pane, favorite)) else m
                    },
                )
            }
            return
        }
        var shouldStart = false
        _state.update { st ->
            val began = st.pendingFavorites.begin(key, favorite)
            shouldStart = began.shouldStart
            st.copy(pendingFavorites = began.state)
        }
        if (shouldStart) {
            scope.launch { runFavoriteLoop(key) }
        }
    }

    private suspend fun runFavoriteLoop(key: PaneKey) {
        while (true) {
            var next: org.sheprd.model.PendingFavorites.Request? = null
            _state.update { st ->
                val taken = st.pendingFavorites.takeNext(key)
                next = taken.request
                st.copy(pendingFavorites = taken.state)
            }
            val request = next ?: return
            val result = runCatching {
                val (client, bearer) = sessionFor(key.device)
                client.setFavorite(request.favorite, key.pane, bearer)
            }
            var keepGoing = false
            if (result.isSuccess) {
                _state.update { st ->
                    val current = st.machines.firstOrNull { it.computer.device == key.device }?.home?.favoriteState(key.pane)
                    val step = st.pendingFavorites.complete(key, request.token, matchesServer = current == request.favorite)
                    keepGoing = step.keepGoing
                    st.copy(pendingFavorites = step.state)
                }
            } else {
                val err = result.exceptionOrNull()
                if (err is CancellationException) throw err
                _state.update { st ->
                    val step = st.pendingFavorites.fail(key, request.token)
                    keepGoing = step.keepGoing
                    st.copy(
                        pendingFavorites = step.state,
                        notice = if (step.keepGoing) st.notice else err?.message ?: if (request.favorite) "Could not add to Favorites" else "Could not remove from Favorites",
                    )
                }
            }
            if (!keepGoing) return
        }
    }

    private val readRequests = OrderedRequests(scope)

    /** Marks [panes] read or unread, after any earlier such request to [device] has finished. */
    fun setRead(device: String, panes: List<String>, read: Boolean) {
        if (DemoData.owns(device) || panes.isEmpty()) return
        readRequests.launch(device) {
            runCatching {
                val (client, bearer) = sessionFor(device)
                client.setRead(read, panes, bearer)
            }
        }
    }

    fun summarizeChat(key: PaneKey) {
        if (DemoData.owns(key.device)) return
        scope.launch {
            runCatching {
                val (client, bearer) = sessionFor(key.device)
                client.summarize(key.pane, bearer)
            }.onFailure { err -> _state.update { it.copy(notice = err.message) } }
        }
    }

    suspend fun suggestWorkspaceTitle(key: PaneKey): Result<String> {
        if (DemoData.owns(key.device)) return Result.failure(IllegalStateException("Demo mode"))
        return runCatching {
            val (client, bearer) = sessionFor(key.device)
            client.suggestTitle(key.pane, bearer)
        }
    }

    suspend fun renameWorkspace(device: String, workspaceId: String, label: String): Result<Unit> {
        if (DemoData.owns(device)) return Result.failure(IllegalStateException("Demo mode"))
        return runCatching {
            val (client, bearer) = sessionFor(device)
            client.renameWorkspace(workspaceId, label, bearer)
        }
    }

    /**
     * Closes a row's agent on its computer: a chat's pane, which stops its
     * agent, or a terminal agent's whole tab. The next `home` drops the row
     * on every device; a refusal shows as a notice.
     */
    fun closeAgent(key: PaneKey, wholeTab: Boolean) {
        if (DemoData.owns(key.device)) return
        scope.launch {
            runCatching {
                val (client, bearer) = sessionFor(key.device)
                client.termAction(if (wholeTab) TermAction.CLOSE_TAB else TermAction.CLOSE_PANE, key.pane, bearer)
            }.onFailure { err -> _state.update { it.copy(notice = err.message ?: "It did not close") } }
        }
    }

    suspend fun closeWorkspace(device: String, workspaceId: String): Result<Unit> {
        if (DemoData.owns(device)) return Result.failure(IllegalStateException("Demo mode"))
        return runCatching {
            val (client, bearer) = sessionFor(device)
            client.closeWorkspace(workspaceId, bearer)
        }
    }

    suspend fun removeWorktree(device: String, workspaceId: String, discard: Boolean): Result<Unit> {
        if (DemoData.owns(device)) return Result.failure(IllegalStateException("Demo mode"))
        return runCatching {
            val (client, bearer) = sessionFor(device)
            client.removeWorktree(workspaceId, discard, bearer)
        }
    }

    suspend fun newOptions(device: String): Result<NewOptions> {
        if (DemoData.owns(device)) {
            return Result.success(
                NewOptions(
                    agents = VoiceCatalog.defaultAgents,
                    recent = listOf("/Users/demo/sheprd"),
                    roots = listOf(NewOptions.Root(path = "/Users/demo", folders = listOf("/Users/demo/sheprd"))),
                ),
            )
        }
        return runCatching {
            val (client, bearer) = sessionFor(device)
            client.newOptions(bearer)
        }
    }

    suspend fun fetchHome(device: String): Result<Home> {
        if (DemoData.owns(device)) {
            val demoHome = _state.value.machines.firstOrNull { it.computer.device == device }?.home
            return if (demoHome != null) Result.success(demoHome)
            else Result.failure(IllegalStateException("Demo home unavailable"))
        }
        return runCatching {
            val (client, bearer) = sessionFor(device)
            client.getHome(bearer)
        }
    }

    suspend fun newSources(device: String, cwd: String): NewSources? {
        if (DemoData.owns(device)) return NewSources(branches = listOf("main", "feat/chart-legend"))
        return runCatching {
            val (client, bearer) = sessionFor(device)
            client.newSources(cwd, bearer)
        }.getOrNull()
    }

    suspend fun createProject(device: String, req: NewProjectRequest): Result<String> {
        if (DemoData.owns(device)) return Result.failure(IllegalStateException("Demo mode"))
        return runCatching {
            val (client, bearer) = sessionFor(device)
            client.createProject(req, bearer)
        }
    }

    suspend fun createWorkspace(device: String, req: NewWorkspaceRequest): Result<PaneKey?> =
        createWorkspaceResult(device, req).map { created -> created.pane?.let { PaneKey(device, it) } }

    suspend fun createWorkspaceResult(device: String, req: NewWorkspaceRequest): Result<Created> {
        if (DemoData.owns(device)) return Result.failure(IllegalStateException("Demo mode"))
        return runCatching {
            val (client, bearer) = sessionFor(device)
            val created = client.createWorkspace(req, bearer)
            if (req.opens != "shell") recordRecentAgent(req.agent)
            created
        }
    }

    /** New workspaces being made in the background, for the creation toasts. */
    val creations = CreationTracker(
        scope = scope,
        begin = { device, req ->
            val (client, bearer) = sessionFor(device)
            client.startCreation(req, bearer)
        },
        poll = { device, remote ->
            val (client, bearer) = sessionFor(device)
            client.creationStatus(remote, bearer)
        },
    )

    /**
     * Asks [device] to make [req] in the background and returns once it is
     * accepted. False when the computer is too old for background creation.
     */
    suspend fun startCreation(
        device: String,
        req: NewWorkspaceRequest,
        origin: String?,
        issue: NewWorkspaceRequest.IssueTask? = req.task,
        onMade: () -> Unit = {},
    ): Result<Boolean> {
        if (DemoData.owns(device)) return Result.failure(IllegalStateException("Demo mode"))
        return runCatching {
            creations.start(device, req, origin, issue, onMade).also { started ->
                if (started && req.opens != "shell") recordRecentAgent(req.agent)
            }
        }.onFailure { if (it is CancellationException) throw it }
    }

    /** Starts the agent chats that look for what a search missed. */
    val finder = AgentFinder(
        scope = scope,
        options = ::newOptions,
        agent = { options ->
            val last = settings.value.recentAgent
            options.startingAgent(null, recentWorkspace(), last)?.id ?: last.ifBlank { "claude" }
        },
        start = { device, req, origin -> startCreation(device, req, origin) },
        create = { device, req, origin ->
            createWorkspace(device, req).map { creations.made(device, req, origin, Created(pane = it?.pane)) }
        },
    )

    /** Asks an agent on [device] to look for [query] among what every paired computer lists. */
    fun askAgent(query: String, device: String, origin: String) = finder.ask(query, device, origin) {
        val shown = _state.value
        val pulls = shown.pullRequests?.let { it.mine + it.reviewRequested }.orEmpty()
        AskAgent.places(shown.machines.map { it.computer to it.home }, pulls.associate { it.url to it.title })
    }

    /** What the last workspace was made with, from this phone or another: the New Workspace form opens with it. */
    fun recentWorkspace(): RecentWorkspace.Made? = RecentWorkspace.latest(
        repository.recentWorkspace,
        _state.value.machines.map { it.computer.device to it.home },
    )

    /**
     * Keeps what the form was created with, and tells its computer, whose home tells the person's
     * other phones. One too old to answers 404, and this phone alone remembers.
     */
    fun rememberWorkspace(made: RecentWorkspace.Made) {
        repository.recentWorkspace = made
        scope.launch {
            try {
                val (client, bearer) = sessionFor(made.device)
                val kept = client.madeWorkspace(made.workspace, bearer)
                // By the computer's clock, as the other phones read it.
                if (repository.recentWorkspace == made) {
                    repository.recentWorkspace = made.copy(workspace = made.workspace.copy(updatedMs = kept.updatedMs))
                }
            } catch (e: CancellationException) {
                throw e
            } catch (_: Exception) {
                // The workspace was made; only its choices stay on this phone.
            }
        }
    }

    /** Uploads pictures for a first prompt before its workspace exists; their ids go in its request. */
    suspend fun uploadImages(device: String, images: List<ByteArray>): Result<List<String>> =
        if (DemoData.owns(device)) Result.failure(IllegalStateException("Demo mode")) else runCatching {
            val (client, bearer) = sessionFor(device)
            images.map { client.uploadImage(it, bearer) }
        }.onFailure { if (it is CancellationException) throw it }

    suspend fun startWorktreeFromShare(
        device: String,
        req: NewWorkspaceRequest,
        images: List<ByteArray>,
        onStep: (String) -> Unit = {},
    ): Result<Unit> =
        if (DemoData.owns(device)) Result.failure(IllegalStateException("Demo mode")) else runCatching {
            val (client, bearer) = sessionFor(device)
            val ids = images.map { client.uploadImage(it, bearer) }
            val built = if (ids.isEmpty()) req else req.copy(attachments = ids)
            val expectsPrompt = built.prompt.isNotBlank() || ids.isNotEmpty()
            val created = try {
                val accepted = client.startCreation(built, bearer)
                onStep(accepted.step)
                awaitCreation(client, bearer, accepted.id, onStep)
            } catch (e: org.sheprd.remote.net.RemoteStatusException) {
                if (e.statusCode == 404) client.createWorkspace(built, bearer) else throw e
            }
            if (expectsPrompt && !created.prompted) {
                throw IllegalStateException(
                    "Worktree was created, but the agent did not receive the prompt or settings. Open it in Sheprd to retry."
                )
            }
        }.onFailure { if (it is CancellationException) throw it }

    suspend fun startChatInWorktreeFromShare(
        device: String,
        workspaceId: String,
        req: NewChatRequest,
        images: List<ByteArray>,
    ): Result<Unit> =
        if (DemoData.owns(device)) Result.failure(IllegalStateException("Demo mode")) else runCatching {
            val (client, bearer) = sessionFor(device)
            val ids = images.map { client.uploadImage(it, bearer) }
            val built = if (ids.isEmpty()) req else req.copy(attachments = ids)
            val expectsPrompt = built.prompt.isNotBlank() || ids.isNotEmpty()
            val created = client.startChat(built, workspaceId, bearer)
            if (expectsPrompt && !created.prompted) {
                throw IllegalStateException(
                    "Chat opened in the worktree, but the agent did not receive the prompt or settings. Open it in Sheprd to retry."
                )
            }
        }.onFailure { if (it is CancellationException) throw it }

    private suspend fun awaitCreation(
        client: RemoteClient,
        bearer: String,
        id: String,
        onStep: (String) -> Unit,
    ): org.sheprd.model.Created {
        val deadlineMs = System.currentTimeMillis() + 90_000L
        var lastStep: String? = null
        while (System.currentTimeMillis() < deadlineMs) {
            val status = client.creationStatus(id, bearer)
            if (status.step != lastStep) {
                lastStep = status.step
                onStep(status.step)
            }
            when (status.step) {
                "done" -> return status.created
                    ?: throw IllegalStateException("Worktree creation finished without workspace details.")
                "failed" -> throw IllegalStateException(status.error ?: "Worktree creation failed.")
                else -> delay(500L)
            }
        }
        throw IllegalStateException("Timed out waiting for the worktree and agent to start.")
    }

    suspend fun startChat(device: String, workspaceId: String, req: NewChatRequest): Result<PaneKey?> {
        if (DemoData.owns(device)) return Result.failure(IllegalStateException("Demo mode"))
        return runCatching {
            val (client, bearer) = sessionFor(device)
            val created = client.startChat(req, workspaceId, bearer)
            recordRecentAgent(req.agent)
            created.pane?.let { PaneKey(device, it) }
        }
    }

    private suspend fun recordRecentAgent(agent: String) {
        val id = agent.trim()
        if (id.isEmpty()) return
        try {
            repository.updateSettings { if (it.recentAgent == id) it else it.copy(recentAgent = id) }
        } catch (e: CancellationException) {
            throw e
        } catch (_: Exception) {
            // Preference persistence must not fail an already-completed remote action.
        }
    }

    suspend fun startTerminal(device: String, workspaceId: String): Result<PaneKey> {
        if (DemoData.owns(device)) return Result.failure(IllegalStateException("Demo mode"))
        return runCatching {
            val (client, bearer) = sessionFor(device)
            PaneKey(device, client.newTerminal(workspaceId, bearer))
        }
    }

    suspend fun loadChanges(device: String, workspaceId: String, scope: ChangeScope): Result<ChangeList> {
        if (DemoData.owns(device)) return Result.success(DemoData.changes)
        return runCatching {
            val (client, bearer) = sessionFor(device)
            client.changes(workspaceId, scope, bearer)
        }
    }

    suspend fun loadFileDiff(device: String, workspaceId: String, path: String, scope: ChangeScope): Result<FileDiff> {
        if (DemoData.owns(device)) return Result.success(DemoData.fileDiff(path))
        return runCatching {
            val (client, bearer) = sessionFor(device)
            client.fileDiff(path, workspaceId, scope, bearer)
        }
    }

    suspend fun loadChecks(device: String, workspaceId: String): PullRequestChecks? {
        if (DemoData.owns(device)) return null
        return runCatching {
            val (client, bearer) = sessionFor(device)
            client.checks(workspaceId, bearer)
        }.getOrNull()
    }

    suspend fun loadMachineFrame(device: String, name: String, hostId: String?, width: Int, quality: Int, since: String?): Result<MachineFrameResult> {
        if (DemoData.owns(device)) return Result.failure(IllegalStateException("Demo mode"))
        return runCatching {
            val (client, bearer) = sessionFor(device)
            client.getMachineFrame(name, hostId, width, quality, since, bearer)
        }
    }

    suspend fun loadDisplayFrame(device: String, id: String, width: Int, quality: Int, since: String?): Result<MachineFrameResult> {
        if (DemoData.owns(device)) return Result.failure(IllegalStateException("Demo mode"))
        return runCatching {
            val (client, bearer) = sessionFor(device)
            client.getDisplayFrame(id, width, quality, since, bearer)
        }
    }

    suspend fun sendFailingCheckLog(device: String, workspaceId: String, job: Long, targetPane: String): Result<Unit> {
        if (DemoData.owns(device)) return Result.failure(IllegalStateException("Demo mode"))
        return runCatching {
            val (client, bearer) = sessionFor(device)
            val excerpt = client.checkLog(job, workspaceId, bearer)
            val prompt = "The CI check `${excerpt.name ?: "job #$job"}` failed. Here is the log excerpt:\n\n```\n${excerpt.excerpt}\n```\n\nPlease investigate and fix it."
            client.sendCommand(withShortcutHints(ChatCommand.Prompt(prompt)), targetPane, bearer)
            Unit
        }
    }

    fun setGitHubSection(section: String) {
        scope.launch {
            repository.updateSettings { it.copy(githubSection = section) }
        }
    }

    // A rejected lease can be replaced on the next request. Never replay a write.
    internal suspend fun <T> withProjectToken(operation: suspend (String) -> T): T {
        check(!networkUnavailable.value) { "Reconnect to GitHub." }
        check(!state.value.demoMode) { "GitHub Projects is unavailable in demo mode." }
        val token = resolveGitHubToken("github.com")
        return try {
            operation(token)
        } catch (e: org.sheprd.github.ProjectTasks.Unauthorized) {
            githubAuth.evictLease("github.com", rejectedToken = token)
            throw e
        }
    }

    private suspend fun resolveGitHubToken(host: String): String =
        githubAuth.resolveToken(host, _state.value.machines)

    private suspend fun <T> withGitHubRetry(host: String, block: suspend (String) -> T): Result<T> {
        val token = resolveGitHubToken(host)
        if (token.isBlank()) return Result.failure(IllegalStateException("NO_GITHUB_TOKEN"))
        val first = runCatching { block(token) }
        val err = first.exceptionOrNull() ?: return first
        if (settings.value.githubToken.isBlank() && err.message?.contains("(401)") == true) {
            githubAuth.evictLease(host)
            val refreshed = resolveGitHubToken(host)
            if (refreshed.isNotBlank()) return runCatching { block(refreshed) }
        }
        return first
    }

    fun refreshPullRequests(force: Boolean = true) {
        if (_state.value.demoMode) {
            _state.update { it.copy(pullRequests = GitHubClient.demoLists, pullRequestsError = null) }
            return
        }
        if (!force && prRefreshJob?.isActive == true) return
        prRefreshJob?.cancel()
        prRefreshJob = scope.launch {
            _state.update { it.copy(pullRequestsLoading = true, pullRequestsError = null) }
            val host = settings.value.githubHost.ifBlank { "github.com" }
            val res = withGitHubRetry(host) { token -> github.fetchPullLists(token, host) }
            res
                .onSuccess { lists ->
                    android.util.Log.d("SheprdGitHub", "Loaded PRs: mine=${lists.mine.size}, reviewRequested=${lists.reviewRequested.size}")
                    _state.update { it.copy(pullRequests = lists, pullRequestsLoading = false, pullRequestsError = null) }
                }
                .onFailure { err ->
                    if (err is CancellationException) throw err
                    val message = if (err.message == "NO_GITHUB_TOKEN") null else err.message
                    if (message != null) android.util.Log.w("SheprdGitHub", "PR refresh failed: $message")
                    _state.update { it.copy(pullRequestsLoading = false, pullRequestsError = message) }
                }
        }
    }

    suspend fun loadPullRequestDetail(host: String, owner: String, repo: String, number: Long): Result<PullRequestDetail> {
        val token = resolveGitHubToken(host)
        if (token.isBlank()) return Result.failure(IllegalStateException("Sign in to GitHub to inspect pull request details."))
        return runCatching { github.fetchPullDetail(token, host, owner, repo, number) }
    }

    suspend fun loadProviderUsage(device: String, forceRefresh: Boolean = false): Result<ProviderUsage> = runCatching {
        if (_state.value.demoMode) return@runCatching org.sheprd.model.DemoProviderUsage.forDevice(device) ?: ProviderUsage()
        val (client, bearer) = sessionFor(device)
        if (forceRefresh) client.refreshProviderUsage(bearer) else client.providerUsage(bearer)
    }

    suspend fun loadComputerAgents(device: String): Result<org.sheprd.model.ManagedAgentsStatus> = runCatching {
        val (client, bearer) = sessionFor(device)
        client.computerAgents(bearer)
    }

    suspend fun installComputerAgent(device: String, agentId: String): Result<org.sheprd.model.ManagedAgentsStatus> = runCatching {
        val (client, bearer) = sessionFor(device)
        client.installComputerAgent(agentId, bearer)
    }

    suspend fun startComputerAgentAuth(device: String, agentId: String, methodId: String): Result<org.sheprd.model.ManagedAgentsStatus> = runCatching {
        val (client, bearer) = sessionFor(device)
        client.startComputerAgentAuth(agentId, methodId, bearer)
    }

    suspend fun submitComputerAgentAuth(device: String, agentId: String, code: String): Result<org.sheprd.model.ManagedAgentsStatus> = runCatching {
        val (client, bearer) = sessionFor(device)
        client.submitComputerAgentAuth(agentId, code, bearer)
    }

    suspend fun cancelComputerAgentAuth(device: String, agentId: String): Result<org.sheprd.model.ManagedAgentsStatus> = runCatching {
        val (client, bearer) = sessionFor(device)
        client.cancelComputerAgentAuth(agentId, bearer)
    }

    fun refreshIssues(
        states: Set<IssueFilter.State> = IssueFilter.openStates,
        contributedOnly: Boolean = true,
        force: Boolean = true,
    ) {
        if (_state.value.demoMode) {
            _state.update { it.copy(issues = IssueDemoData.demoLists, issuesError = null) }
            return
        }
        if (!force && issueRefreshJob?.isActive == true) return
        issueRefreshJob?.cancel()
        issueRefreshJob = scope.launch {
            _state.update { it.copy(issuesLoading = true, issuesError = null) }
            val host = settings.value.githubHost.ifBlank { "github.com" }
            val knownRepos = _state.value.gitHubRepositories(host)
            val res = withGitHubRetry(host) { token ->
                val sanitizedKnown = GitHubClient.sanitizeRepositories(knownRepos)
                val searchedRepos = if (contributedOnly && sanitizedKnown.isNotEmpty()) {
                    runCatching { github.fetchContributedRepositories(token, host, sanitizedKnown) }
                        .getOrDefault(sanitizedKnown)
                } else {
                    sanitizedKnown
                }
                val searchesRecent = searchedRepos.isNotEmpty() || sanitizedKnown.isEmpty()
                github.fetchIssueLists(
                    token = token,
                    host = host,
                    states = states,
                    repositories = searchedRepos,
                    searchesRecent = searchesRecent,
                )
            }
            res
                .onSuccess { lists ->
                    android.util.Log.d("SheprdGitHub", "Loaded issues: count=${lists.items.size}, total=${lists.total}")
                    _state.update { it.copy(issues = lists, issuesLoading = false, issuesError = null) }
                }
                .onFailure { err ->
                    if (err is CancellationException) throw err
                    val message = if (err.message == "NO_GITHUB_TOKEN") null else err.message
                    if (message != null) android.util.Log.w("SheprdGitHub", "Issue refresh failed: $message")
                    _state.update { it.copy(issuesLoading = false, issuesError = message) }
                }
        }
    }

    suspend fun loadIssueDetail(host: String, owner: String, repo: String, number: Long): Result<IssueDetail> {
        if (_state.value.demoMode) {
            return Result.success(IssueDemoData.demoDetail(host, owner, repo, number))
        }
        val token = resolveGitHubToken(host)
        if (token.isBlank()) {
            return Result.failure(IllegalStateException("Sign in to GitHub in Settings to inspect issue details."))
        }
        return runCatching { github.fetchIssueDetail(token, host, owner, repo, number) }
    }

    suspend fun toggleIssueReaction(
        host: String,
        subjectId: String,
        content: ReactionContent,
        add: Boolean,
    ): Result<List<ReactionGroup>> {
        if (_state.value.demoMode) {
            return Result.success(listOf(ReactionGroup(content = content, count = if (add) 1 else 0, viewerHasReacted = add)).filter { it.count > 0 })
        }
        val token = resolveGitHubToken(host)
        if (token.isBlank()) {
            return Result.failure(IllegalStateException("Sign in to GitHub or share a computer's sign-in to react."))
        }
        return runCatching { github.setReaction(token, host, subjectId, content, add) }
    }
    fun clearCache() {
        repository.clearCache()
        library.clear()
        _state.update { it.copy(notice = "Cache cleared") }
    }

    internal suspend fun sessionFor(device: String): Pair<RemoteClient, String> {
        cachedSessions[device]?.let { return it }
        val machine = _state.value.machines.firstOrNull { it.computer.device == device }
            ?: error("Unknown computer")
        return try {
            dialSession(machine.computer, machine.activeOrigin, relayManager, attempts)
                .also { cachedSessions[device] = it }
        } catch (e: UnauthorizedDeviceException) {
            updateMachineStatus(device, MachineLinkState.REVOKED, diagnostic = e.message)
            throw e
        }
    }

    private fun startLink(computer: Computer) {
        activeLinks.remove(computer.device)?.stop()
        val runner = LinkRunner(computer)
        activeLinks[computer.device] = runner
        runner.start()
    }

    private fun stopAllLinks() {
        activeLinks.values.forEach { it.stop() }
        activeLinks.clear()
        cachedSessions.clear()
        relayManager.closeAll()
    }

    // Screens holding each chat or terminal view, keyed by view and device.
    private val paneViewOwners = ViewOwners<Pair<LiveView, String>>()

    private fun subscribe(device: String, view: LiveView, size: TermSize? = null) {
        subscribedViews.getOrPut(device) { ConcurrentHashMap.newKeySet() }.add(view)
        activeLinks[device]?.send(LiveRequest.Subscribe(view, size = size))
    }

    private fun unsubscribe(device: String, view: LiveView) {
        subscribedViews[device]?.remove(view)
        activeLinks[device]?.send(LiveRequest.Unsubscribe(view))
    }

    private fun updateMachineStatus(device: String, status: MachineLinkState, origin: String? = null, diagnostic: String? = null) {
        val before = _state.value.machines.firstOrNull { it.computer.device == device }
        if (before != null && before.status != status && status == MachineLinkState.OFFLINE) {
            shortcutSync.offline(device)
        }
        if (before != null && before.status != status) {
            driver.logStatus(before.computer, status, origin, diagnostic, attempts.state.value[device])
        }
        _state.update { st ->
            st.copy(
                machines = st.machines.map { m ->
                    if (m.computer.device == device) {
                        m.copy(
                            status = status,
                            activeOrigin = origin ?: m.activeOrigin,
                            diagnostic = diagnostic,
                        )
                    } else m
                },
            )
        }
    }

    private fun handleLiveEvent(device: String, event: LiveEvent) {
        when (event) {
            is LiveEvent.HomeEvent -> {
                val hadGitHubHosts = !event.home.githubHosts.isNullOrEmpty()
                _state.update { st ->
                    st.copy(
                        machines = st.machines.map { m ->
                            if (m.computer.device == device) m.copy(home = event.home, status = MachineLinkState.ONLINE, diagnostic = null) else m
                        },
                        pendingFavorites = st.pendingFavorites.settle({ it.device == device }) { event.home.favoriteState(it.pane) },
                    )
                }
                driver.seen(device)
                if (!DemoData.owns(device)) shortcutSync.home(device, event.home.shortcutsMs)
                if (!_state.value.demoMode && hadGitHubHosts) {
                    if (_state.value.pullRequests == null) {
                        refreshPullRequests(force = false)
                    }
                    if (_state.value.issues == null) {
                        refreshIssues(force = false)
                    }
                }
                scheduleCacheSave()
                syncSystemSurfaces()
            }

            is LiveEvent.ChatSnapshotEvent -> {
                val key = PaneKey(device, event.pane)
                resetChatFlush(key)
                chats.getOrPut(key) { MutableStateFlow(ChatViewState(key)) }.value =
                    ChatViewState(key, event.transcript, event.cursor, event.connected, null)
            }

            is LiveEvent.ChatResumed -> {
                val key = PaneKey(device, event.pane)
                chats[key]?.update { it.copy(cursor = event.cursor, connected = event.connected, problem = null) }
            }

            is LiveEvent.ChatChanges -> {
                val key = PaneKey(device, event.pane)
                val flush = chatFlushes.getOrPut(key) { ChatFlushState() }
                synchronized(flush) {
                    flush.queue.addAll(event.changes)
                    if (!flush.scheduled) {
                        flush.scheduled = true
                        flush.job = scope.launch {
                            drainChatChangesLoop(key, flush)
                        }
                    }
                }
            }

            is LiveEvent.ChatConnection -> {
                chats[PaneKey(device, event.pane)]?.update { it.copy(connected = event.connected) }
            }

            is LiveEvent.TermScreenEvent -> {
                val key = PaneKey(device, event.pane)
                terms.getOrPut(key) { MutableStateFlow(TermViewState(key)) }.update {
                    it.copy(screen = event.toScreen(), problem = null)
                }
            }

            is LiveEvent.ErrorEvent -> {
                when (val refused = event.refusedView()) {
                    is LiveView.Chat -> chats[PaneKey(device, refused.pane)]?.update { it.copy(problem = event.message) }
                    is LiveView.Term -> terms[PaneKey(device, refused.pane)]?.update { it.copy(problem = event.message) }
                    else -> _state.update { it.copy(notice = event.message) }
                }
            }

            is LiveEvent.Bye -> {
                cachedSessions.remove(device)
                if (event.reason == "revoked") {
                    updateMachineStatus(device, MachineLinkState.REVOKED, diagnostic = "Device was revoked on computer")
                }
            }

            is LiveEvent.Reload -> {
                val view = event.liveView()
                activeLinks[device]?.send(LiveRequest.Subscribe(view))
            }

            is LiveEvent.Drive -> {
                val st = _state.value
                val (outcome, retrying) = driver.outcome(device, event, st.machines, attempts.state.value, settings.value.requireBiometricLock)
                activeLinks[device]?.send(LiveRequest.Driven(event.id, outcome))
                retry(retrying)
            }
        }
    }

    private fun resetChatFlush(key: PaneKey) {
        val flush = chatFlushes[key] ?: return
        synchronized(flush) {
            flush.queue.clear()
            flush.job?.cancel()
            flush.job = null
            flush.scheduled = false
        }
    }

    private suspend fun drainChatChangesLoop(key: PaneKey, flush: ChatFlushState) {
        val myJob = kotlin.coroutines.coroutineContext[Job]
        try {
            while (true) {
                // Coalesce bursty streaming token deltas into ~25 Hz state emissions.
                delay(40L)
                val batch = synchronized(flush) {
                    if (flush.queue.isEmpty()) {
                        if (flush.job === myJob) {
                            flush.scheduled = false
                            flush.job = null
                        }
                        return
                    }
                    val copy = flush.queue.toList()
                    flush.queue.clear()
                    copy
                }
                chats[key]?.update { st ->
                    var transcript = st.transcript ?: return@update st
                    var cursor = st.cursor
                    for (cc in batch) {
                        transcript = runCatching { transcript.applyChange(cc.change) }.getOrDefault(transcript)
                        cursor = cc.cursor
                    }
                    st.copy(transcript = transcript, cursor = cursor)
                }
                // Re-check atomically so deltas arriving during apply always trigger another pass.
                val hasMore = synchronized(flush) {
                    if (flush.queue.isEmpty()) {
                        if (flush.job === myJob) {
                            flush.scheduled = false
                            flush.job = null
                        }
                        false
                    } else {
                        true
                    }
                }
                if (!hasMore) return
            }
        } catch (e: CancellationException) {
            synchronized(flush) {
                if (flush.job === myJob) {
                    flush.scheduled = false
                    flush.job = null
                }
            }
            throw e
        }
    }

    private fun scheduleCacheSave() {
        if (cacheSaveJob?.isActive == true) return
        cacheSaveJob = scope.launch {
            delay(3_000L)
            val cacheMap = _state.value.machines.mapNotNull { m -> m.home?.let { m.computer.device to it } }.toMap()
            runCatching { repository.saveCachedHomes(cacheMap) }
        }
    }

    private fun syncSystemSurfaces() {
        val shouldLaunch = synchronized(surfaceSyncLock) {
            surfaceSyncDirty = true
            if (surfaceSyncRunning) {
                false
            } else {
                surfaceSyncRunning = true
                true
            }
        }
        if (!shouldLaunch) return
        scope.launch {
            while (true) {
                delay(1_000L)
                synchronized(surfaceSyncLock) { surfaceSyncDirty = false }
                val latestSt = _state.value
                val latestCfg = settings.value
                runCatching { NeedsYouWidget.refresh(context) }
                runCatching { SheprdNotifications.syncLiveProgress(context, latestSt, latestCfg) }
                val runAgain = synchronized(surfaceSyncLock) {
                    if (surfaceSyncDirty) {
                        true
                    } else {
                        surfaceSyncRunning = false
                        false
                    }
                }
                if (!runAgain) break
            }
        }
    }

    /** Called when FCM issues or rotates this phone's registration token. */
    fun onFcmTokenRefreshed(token: String) {
        push.onFcmToken(token)
        syncAllPushRegistrations()
    }

    /** Turns Push Relay on or off across all paired computers (clearing & revoking handles when off). */
    fun setPushRelayEnabled(enabled: Boolean) {
        scope.launch {
            repository.updateSettings { it.copy(pushRelayEnabled = enabled) }
            if (!enabled) {
                val online = _state.value.machines.mapNotNull { m ->
                    val (client, bearer) = cachedSessions[m.computer.device] ?: return@mapNotNull null
                    Triple(m.computer, client, bearer)
                }
                push.disablePushRelay(online)
            } else {
                push.refreshFcmTokenIfAvailable { onFcmTokenRefreshed(it) }
                syncAllPushRegistrations()
            }
        }
    }

    /** Sends a sealed test push from the specified paired computer through the push relay. */
    fun sendComputerTestPush(deviceId: String) {
        scope.launch {
            val machine = _state.value.machines.firstOrNull { it.computer.device == deviceId } ?: return@launch
            val (client, bearer) = runCatching { sessionFor(deviceId) }.getOrNull() ?: return@launch
            push.sendComputerTestPush(machine.computer, client, bearer)
        }
    }

    /** Sends a self-test push straight from this phone through the push relay. */
    fun sendSelfTestPush() {
        scope.launch { push.sendSelfTestPush() }
    }

    private fun syncAllPushRegistrations() {
        if (_state.value.demoMode) return
        scope.launch {
            for (m in _state.value.machines) {
                val (client, bearer) = cachedSessions[m.computer.device] ?: continue
                push.syncComputerRegistration(
                    computer = m.computer,
                    client = client,
                    bearer = bearer,
                    isPushRelayEnabled = { settings.value.pushRelayEnabled },
                    liveStyle = { settings.value.liveStyle },
                )
            }
        }
    }

    private inner class LinkRunner(private val computer: Computer) {
        private var job: Job? = null
        @Volatile private var ws: WebSocket? = null
        @Volatile private var attemptStartedMs: Long = 0L

        val isOpen: Boolean get() = ws != null

        fun isStalled(nowMs: Long): Boolean = ws == null && nowMs - attemptStartedMs > 3_000L

        fun start() {
            job?.cancel()
            job = scope.launch {
                var backoffMs = 1500L
                while (isActive) {
                    attemptStartedMs = android.os.SystemClock.elapsedRealtime()
                    updateMachineStatus(computer.device, MachineLinkState.CONNECTING)
                    try {
                        val (client, bearer) = sessionFor(computer.device)
                        val done = kotlinx.coroutines.CompletableDeferred<Unit>()
                        // This socket's home, which each `home_changes` builds on.
                        val liveHome = LiveHome()
                        val socket = client.openLiveSocket(
                            bearer,
                            object : WebSocketListener() {
                                override fun onOpen(webSocket: WebSocket, response: Response) {
                                    ws = webSocket
                                    backoffMs = 1500L
                                    android.util.Log.d("SheprdLive", "WS open origin=${client.origin} device=${computer.device}")
                                    updateMachineStatus(computer.device, MachineLinkState.ONLINE, origin = client.origin)
                                    attempts.update(computer.device) { it.settle() }
                                    webSocket.send(LiveRequest.Subscribe(LiveView.Home).toJsonObject().toString())
                                    if (_state.value.machines.none { it.computer.device == computer.device && it.computer.agentsOff }) {
                                        webSocket.send(LiveRequest.AgentControl(true).toJsonObject().toString())
                                    }
                                    subscribedViews[computer.device]?.forEach { v ->
                                        webSocket.send(LiveRequest.Subscribe(v).toJsonObject().toString())
                                    }
                                    scope.launch {
                                        val currentComputer = _state.value.machines
                                            .firstOrNull { it.computer.device == computer.device }
                                            ?.computer ?: computer
                                        push.syncComputerRegistration(
                                            computer = currentComputer,
                                            client = client,
                                            bearer = bearer,
                                            isPushRelayEnabled = { settings.value.pushRelayEnabled },
                                            liveStyle = { settings.value.liveStyle },
                                        )
                                        val updatedRelay = relayManager.syncRelayEnrollment(currentComputer, client, bearer)
                                        if (updatedRelay != null && updatedRelay != currentComputer.relay) {
                                            updateComputer(computer.device) { it.copy(relay = updatedRelay) }
                                        }
                                        fleetMembership.onComputerOnline(currentComputer, client, bearer)
                                        hostLinks.onComputerOnline(currentComputer)
                                    }
                                }

                                override fun onMessage(webSocket: WebSocket, text: String) {
                                    // A home change that cannot be applied ends the socket.
                                    runCatching { liveHome.event(text) }
                                        .onSuccess { event ->
                                            if (event != null) {
                                                android.util.Log.d("SheprdLive", "WS event=${event::class.simpleName} (${text.length} chars)")
                                                handleLiveEvent(computer.device, event)
                                            } else {
                                                android.util.Log.w("SheprdLive", "Unrecognized/undecodable live event (${text.length} chars, prefix=${text.take(160)})")
                                            }
                                        }
                                        .onFailure { err ->
                                            android.util.Log.w("SheprdLive", "Live socket event failed (${err.message}); reconnecting")
                                            webSocket.cancel()
                                        }
                                }

                                override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) {
                                    android.util.Log.w("SheprdLive", "WS failure: ${t::class.simpleName}: ${t.message} code=${response?.code}")
                                    ws = null
                                    cachedSessions.remove(computer.device)
                                    updateMachineStatus(computer.device, MachineLinkState.OFFLINE, diagnostic = t.message)
                                    done.complete(Unit)
                                }

                                override fun onClosed(webSocket: WebSocket, code: Int, reason: String) {
                                    android.util.Log.d("SheprdLive", "WS closed code=$code reason=$reason")
                                    ws = null
                                    done.complete(Unit)
                                }
                            },
                        )
                        ws = socket
                        done.await()
                    } catch (e: UnauthorizedDeviceException) {
                        updateMachineStatus(computer.device, MachineLinkState.REVOKED, diagnostic = e.message)
                        return@launch
                    } catch (e: Exception) {
                        updateMachineStatus(computer.device, MachineLinkState.OFFLINE, diagnostic = e.message)
                    }
                    delay(backoffMs)
                    backoffMs = (backoffMs * 2).coerceAtMost(30_000L)
                }
            }
        }

        fun send(request: LiveRequest) {
            ws?.send(request.toJsonObject().toString())
        }

        fun reconnectNow() {
            ws?.close(1000, "reconnect")
            start()
        }

        fun stop() {
            job?.cancel()
            ws?.close(1000, "stopped")
            ws = null
        }
    }
}
