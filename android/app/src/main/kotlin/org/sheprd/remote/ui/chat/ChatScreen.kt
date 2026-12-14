package org.sheprd.remote.ui.chat

import android.net.Uri
import android.os.Build
import android.view.HapticFeedbackConstants
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.FilterList
import androidx.compose.material.icons.filled.Layers
import androidx.compose.material.icons.filled.Replay
import androidx.compose.material.icons.filled.Star
import androidx.compose.material.icons.filled.StarOutline
import androidx.compose.material.icons.filled.Terminal
import androidx.compose.material.icons.rounded.AutoAwesome
import androidx.compose.material.icons.rounded.CloudOff
import androidx.compose.material.icons.rounded.Terminal
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.nestedscroll.NestedScrollConnection
import androidx.compose.ui.input.nestedscroll.NestedScrollSource
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.fragment.app.FragmentActivity
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleStartEffect
import androidx.lifecycle.repeatOnLifecycle
import java.io.IOException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.sheprd.github.GitHubPullSummary
import org.sheprd.model.AgentRoute
import org.sheprd.model.ChatCommand
import org.sheprd.model.ChatCreditTrigger
import org.sheprd.model.ChatItem
import org.sheprd.model.Home
import org.sheprd.model.NextStep
import org.sheprd.model.NextSuggestion
import org.sheprd.model.OptionCategory
import org.sheprd.model.OptionKind
import org.sheprd.model.PaneKey
import org.sheprd.model.ScreenEffect
import org.sheprd.model.ScreenLink
import org.sheprd.model.SharedFileLink
import org.sheprd.model.TerminalItem
import org.sheprd.model.Transcript
import org.sheprd.model.WorkspaceKey
import org.sheprd.remote.data.ChatCreditFeed
import org.sheprd.model.displayName
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.data.MachineLinkState
import org.sheprd.remote.data.loadChatCredit
import org.sheprd.remote.ui.chat.component.ChatComponents
import org.sheprd.remote.ui.chat.component.ComponentKey
import org.sheprd.remote.ui.components.ContextRing
import org.sheprd.remote.ui.components.EmptyStateView
import org.sheprd.remote.ui.components.JumpToLatestFab
import org.sheprd.remote.ui.components.openWebLink
import org.sheprd.remote.ui.design.AnswerCard
import org.sheprd.remote.ui.design.ComposerAction
import org.sheprd.remote.ui.design.WorkingOrbit
import org.sheprd.remote.ui.theme.SheprdColors

private data class ChatScreenMeta(
    val item: ChatItem? = null,
    val terminal: TerminalItem? = null,
    val workspace: Home.Workspace? = null,
    val activeMachine: Home.Machine? = null,
    val title: String = "",
    val link: MachineLinkState? = null,
    val pin: String? = null,
    val computerName: String = "",
    /** The computer's name as the session sheet shows it, told apart from same-named ones. */
    val hostName: String? = null,
    val secrets: List<Home.Secret> = emptyList(),
    val devices: List<org.sheprd.model.Simulator> = emptyList(),
)

@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
fun ChatScreen(
    fleet: FleetController,
    key: PaneKey,
    fallbackTitle: String,
    activity: FragmentActivity?,
    showBack: Boolean = true,
    onBack: () -> Unit,
    onOpenWorkspace: (WorkspaceKey) -> Unit,
    onOpenTerm: (PaneKey, String) -> Unit,
    onOpenIssue: (org.sheprd.github.GitHubIssueSummary) -> Unit,
    onOpenPullRequest: (GitHubPullSummary) -> Unit,
    onWatch: (org.sheprd.model.ChatPullRequest) -> Unit,
    onOpenRoute: (AgentRoute) -> Unit,
) {
    // Scope observation strictly to this chat's metadata so unrelated workspace updates across
    // the fleet never recompose an open conversation.
    val metaFlow = remember(key, fallbackTitle) {
        fleet.state.map { st ->
            val foundItem = st.chatItems.firstOrNull { it.key == key }
            val foundTerm = st.terminalItems.firstOrNull { it.computer.device == key.device && it.agent?.pane == key.pane }
            val ws = foundItem?.workspace ?: foundTerm?.workspace
            val computer = st.machines.firstOrNull { it.computer.device == key.device }
            val machine = computer?.home?.liveTargetFor(key.pane, ws?.id)
            val resolvedTitle = foundItem?.chat?.title?.takeIf { it.isNotBlank() } ?: foundTerm?.title ?: fallbackTitle
            ChatScreenMeta(
                foundItem, foundTerm, ws, machine, resolvedTitle,
                // The raw link, not presentedStatus: a stale "needs update" must
                // never hide that the computer went offline or unpaired.
                link = computer?.status.takeUnless { st.demoMode },
                pin = computer?.computer?.fingerprint?.hex.takeUnless { st.demoMode },
                computerName = computer?.computer?.name.orEmpty(),
                hostName = st.machines.map { it.computer }.displayName(forDevice = key.device),
                devices = computer?.home?.simulators.orEmpty().filter { it.pane == key.pane },
                secrets = computer?.home?.secrets.orEmpty().filter { it.pane == key.pane },
            )
        }.distinctUntilChanged()
    }
    val meta by metaFlow.collectAsState(initial = ChatScreenMeta(title = fallbackTitle))
    val settings by fleet.settings.collectAsState()
    val chatFlow = remember(key) { fleet.chatState(key) }
    val chatState by chatFlow.collectAsState()
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val listState = rememberLazyListState()

    val item = meta.item
    val terminal = meta.terminal
    val workspace = meta.workspace
    val activeMachine = meta.activeMachine
    // Kept once seen, so an answered card shows its receipt until the chat is left.
    val askedSecrets = remember(key) { mutableStateListOf<Home.Secret>() }
    LaunchedEffect(askedSecrets, meta.secrets) {
        askedSecrets += meta.secrets.filter { new -> askedSecrets.none { it.id == new.id } }
    }
    val title = meta.title
    val favoriteKey = item?.key ?: terminal?.let { t -> t.agent?.pane?.let { PaneKey(t.computer.device, it) } }
    val isFavorite = item?.favorite ?: terminal?.favorite ?: false
    val transcript = chatState.transcript
    val contextScope = item?.takeIf { transcript?.readOnly == false && !fleet.state.value.demoMode }
        ?.let { ContextScope(fleet, it, chatState.cursor?.epoch.orEmpty()) }
    val review = rememberReview(fleet, chatState, workspace, title, contextScope, onOpenPullRequest) { chatFlow.value }
    var queuedEdit by remember(key) { mutableStateOf<MessageEdit?>(null) }
    queuedEdit?.let { edit ->
        if (!edit.folded) HostMessageEditor(fleet, key, chatState, edit) { queuedEdit = null }
    }

    var promptsOnly by remember { mutableStateOf(false) }
    var hideSessionRibbon by remember { mutableStateOf(false) }
    var continuation by rememberContinuation(key)
    fun fork(request: org.sheprd.model.ContinueRequest) {
        workspace?.let { continuation = ContinuationDestination(WorkspaceKey(key.device, it.id), key.pane, request) }
    }
    var showMove by remember(key) { mutableStateOf(false) }
    var showSessionSheet by remember { mutableStateOf(false) }
    // The agent picked while this chat's agent answered, switched to once that turn ends.
    val nextAgents by fleet.agentPicks.next.collectAsState()
    var showActivityPanel by remember { mutableStateOf(false) }
    var showDevices by remember(key) { mutableStateOf(false) }
    if (showDevices) {
        DeviceViewer(fleet, key, meta.devices, meta.computerName, meta.link == MachineLinkState.ONLINE) { showDevices = false }
    }
    var showLiveMachine by remember { mutableStateOf(false) }
    var expandLiveMachine by remember { mutableStateOf(false) }
    val liveMachineState = remember(key) { LiveMachineViewerState() }
    LaunchedEffect(key.device, activeMachine?.name, activeMachine?.hostId) {
        liveMachineState.syncTarget(key.device, activeMachine)
    }
    var activeScreenEffect by remember { mutableStateOf<ScreenEffect?>(null) }
    var activeSharedFile by remember { mutableStateOf<SharedFileLink?>(null) }
    // A link tapped in a reply, in prose or on an action button: a shared file opens its sheet,
    // and a link to a screen of this app opens there.
    val openChatLink: (String) -> Unit = { url ->
        val shared = SharedFileLink.parse(url)
        val screen = ScreenLink.parse(url)
        when {
            shared != null -> activeSharedFile = shared
            screen != null -> when (val opening = ChatLinkOpening.of(screen, key.device, fleet.state.value.machines)) {
                is ChatLinkOpening.Opens -> onOpenRoute(opening.route)
                is ChatLinkOpening.Refused -> fleet.notify(opening.message)
            }
            else -> openWebLink(context, url, settings.linkOpening)
        }
    }
    var openedPicture by remember(key) { mutableStateOf<Long?>(null) }
    // Kept per pane outside this screen, so leaving the chat or rotating keeps the message.
    val draftText = remember(key) { ChatDrafts.text(key) }
    val draftImages = remember(key) { ChatDrafts.images(key) }
    var draft by draftText
    var pickedImages by draftImages
    var recent by remember(key) { mutableStateOf<String?>(null) }
    val saved by fleet.outbox.rows.collectAsState()
    val waiting = saved.filter { it.message.key == key && it.message.pin == meta.pin && !it.expired }
    val online = meta.link == MachineLinkState.ONLINE && chatState.connected
    val lifecycle = androidx.lifecycle.compose.LocalLifecycleOwner.current.lifecycle
    var sending by remember(key) { mutableStateOf(false) }
    // A copied photo is still being read; nothing is sent until it has joined the message.
    var pasting by remember(key) { mutableStateOf(false) }
    var sendError by remember { mutableStateOf<String?>(null) }
    val composerFocus = remember { FocusRequester() }
    val keyboard = LocalSoftwareKeyboardController.current
    val focusManager = LocalFocusManager.current
    val view = LocalView.current
    val ribbonThresholdPx = with(LocalDensity.current) { 28.dp.toPx() }
    val ribbonScrollConnection = remember(ribbonThresholdPx, keyboard, focusManager) {
        object : NestedScrollConnection {
            private var accumulated = 0f

            override fun onPostScroll(consumed: Offset, available: Offset, source: NestedScrollSource): Offset {
                if (source != NestedScrollSource.UserInput || consumed.y == 0f) return Offset.Zero
                // Dragging downward (consumed.y > 0) scrolls up toward earlier messages.
                accumulated = if ((accumulated > 0f && consumed.y < 0f) || (accumulated < 0f && consumed.y > 0f)) {
                    consumed.y
                } else {
                    accumulated + consumed.y
                }
                if (accumulated >= ribbonThresholdPx) {
                    hideSessionRibbon = true
                    // Scrolling back through the chat puts the keyboard away, as in
                    // Messages; clearing focus lets a tap on the composer bring it back.
                    keyboard?.hide()
                    focusManager.clearFocus()
                    accumulated = 0f
                } else if (accumulated <= -ribbonThresholdPx) {
                    hideSessionRibbon = false
                    accumulated = 0f
                }
                return Offset.Zero
            }
        }
    }

    LaunchedEffect(listState.canScrollForward, promptsOnly) {
        if (!listState.canScrollForward || promptsOnly) hideSessionRibbon = false
    }

    fun toggleFavorite() {
        val target = favoriteKey ?: return
        if (settings.haptics) view.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
        fleet.setFavorite(target, !isFavorite)
    }

    val picker = remember(key) { DraftPicker(key) }
    val contexts = ChatDrafts[key].context

    // Sends the composer's text and pictures, or types the text into a read-only chat's terminal.
    fun submit(text: String, uris: List<Uri>, includeContext: Boolean = false, typed: Boolean = false, onSent: () -> Unit) {
        if (sending) return
        if (transcript?.readOnly == true && terminal == null) return
        if (!includeContext && text.trim() == "/resume" && uris.isEmpty() && transcript?.readOnly == false && workspace != null) {
            continuation = ContinuationDestination(WorkspaceKey(key.device, workspace.id), key.pane)
            onSent()
            return
        }
        sending = true
        sendError = null
        scope.launch {
            val err = if (meta.pin == null && !fleet.state.value.demoMode) {
                "Wait for the paired computer."
            } else if (includeContext && !online) {
                "Reconnect to this chat before sending context."
            } else if (includeContext) {
                sendWithContext(context, picker, contextScope, text, uris, contexts)
            } else if (transcript?.readOnly == true) {
                fleet.sendTermPaste(key, text)
                fleet.sendTermKeys(key, listOf("Enter"))
                null
            } else {
                val imgs = try {
                    org.sheprd.remote.data.readPictures(context, uris)
                } catch (_: Exception) {
                    sendError = "Couldn’t read every picture. Reattach them or choose smaller images."
                    sending = false
                    return@launch
                }
                val pin = meta.pin
                val cursor = chatState.cursor
                val ordinary = !text.trimStart().startsWith("/") && transcript?.auth == null &&
                    transcript?.permissions.isNullOrEmpty()
                if (pin != null && (!online || waiting.isNotEmpty() || (ordinary && transcript?.promptDelivery == true))) {
                    if (!ordinary || cursor == null || transcript == null || meta.link == MachineLinkState.REVOKED) {
                        "Wait for the live chat before sending commands or answering questions."
                    } else {
                        val target = org.sheprd.remote.data.DeliveryTarget.of(transcript, cursor)
                        val message = org.sheprd.remote.data.PhonePrompt(key, pin, cursor, target, text)
                        val row = org.sheprd.remote.data.SavedPrompt(message, imgs)
                        if (fleet.outbox.enqueue(row)) {
                            // A damaged record may be an earlier send in this chat.
                            val clear = waiting.isEmpty() && fleet.outbox.unreadable.value.isEmpty()
                            recent = row.id.takeIf { typed && !online && clear }
                            if (online && clear && transcript.promptDelivery) {
                                scope.launch {
                                    if (lifecycle.currentState == androidx.lifecycle.Lifecycle.State.RESUMED) {
                                        fleet.outbox.deliver(fleet, listOf(row), target, active = {
                                            lifecycle.currentState == androidx.lifecycle.Lifecycle.State.RESUMED
                                        })
                                    }
                                }
                            }
                            null
                        } else "Couldn’t save this message. Your draft was kept."
                    }
                } else fleet.uploadAndPrompt(key, text, imgs)
            }
            if (err == null) {
                onSent()
            } else {
                sendError = err
            }
            ClipboardPictures.discard(context, uris - pickedImages.toSet())
            sending = false
        }
    }

    val dismissedNext = NextStepDismissals.of(key)
    val composerEmpty = draft.isBlank() && pickedImages.isEmpty() && contexts.isEmpty()
    val (dictation, dictate) = rememberDictation(key, { draft }, { draft = it }, { sendError = it })
    val composerIdle = composerEmpty && !dictation.active
    val nextStep = remember(transcript, composerIdle, dismissedNext) {
        NextStep.shown(transcript, composerEmpty = composerIdle, dismissedEntry = dismissedNext)
    }
    // Plan credit: the line under the composer, the factors in the settings, and a model for the draft.
    val creditFeed = remember(key) { ChatCreditFeed { words -> fleet.loadChatCredit(key, words) } }
    val credit by creditFeed.credit.collectAsState()
    LaunchedEffect(creditFeed, lifecycle) {
        lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) { creditFeed.run() }
    }
    val creditTrigger = remember(transcript?.options, transcript?.status, transcript?.answering, transcript?.readOnly) {
        transcript?.takeUnless { it.readOnly }?.let(ChatCreditTrigger::of)
    }
    LaunchedEffect(creditTrigger, draft) { creditTrigger?.let { creditFeed.offer(it, draft) } }
    // A suggested text shortcut shows as its label and sends its text; one this phone lacks is left out.
    val nextSuggestions = remember(nextStep, settings.shortcuts) {
        nextStep?.let { NextSuggestion.resolve(it.suggestions, settings.shortcuts) }.orEmpty()
    }

    val photoPicker = rememberLauncherForActivityResult(
        ActivityResultContracts.PickMultipleVisualMedia(maxItems = MAX_CHAT_PICTURES),
    ) { uris -> if (uris.isNotEmpty()) pickedImages = withPictures(pickedImages, uris) }

    fun pastePhotos() {
        if (pasting) return
        pasting = true
        sendError = null
        scope.launch {
            try {
                val pasted = ClipboardPictures.paste(context, MAX_CHAT_PICTURES - pickedImages.size)
                pickedImages = withPictures(pickedImages, pasted)
                ClipboardPictures.discard(context, pasted - pickedImages.toSet())
            } catch (e: IOException) {
                sendError = e.message
            } finally {
                pasting = false
            }
        }
    }

    // Split turns and parse Markdown blocks off the UI thread so streaming multi-MB transcripts
    // never block frames, and flatten into per-block LazyColumn items for silky 120Hz scrolling.
    val flatItems by produceState<List<ChatListItem>>(initialValue = emptyList(), transcript?.entries, promptsOnly) {
        val entries = transcript?.entries.orEmpty()
        value = if (entries.isEmpty()) {
            emptyList()
        } else {
            withContext(Dispatchers.Default) { flattenChatTurns(entries, promptsOnly) }
        }
    }
    var jumpedInitially by remember(key) { mutableStateOf(false) }

    LaunchedEffect(flatItems.size) {
        val jump = fleet.responseJump?.takeIf { it.first == key }
        if (jump != null && flatItems.isNotEmpty()) {
            val index = flatItems.indexOfFirst { it is ChatListItem.TurnFooter && it.point?.through == jump.second }
            if (index >= 0) {
                jumpedInitially = true
                listState.scrollToItem((index - 1).coerceAtLeast(0))
                fleet.responseJump = null
                return@LaunchedEffect
            }
        }
        if (flatItems.isNotEmpty()) {
            val target = (listState.layoutInfo.totalItemsCount - 1).coerceAtLeast(flatItems.lastIndex)
            if (!jumpedInitially) {
                jumpedInitially = true
                listState.scrollToItem(target)
            } else {
                val lastVisible = listState.layoutInfo.visibleItemsInfo.lastOrNull()?.index ?: 0
                if (target - lastVisible <= 4) {
                    listState.animateScrollToItem(target)
                }
            }
        }
    }

    // Components whose message went stop; "prompts only" hides them without ending them.
    LaunchedEffect(flatItems, transcript?.entries?.isEmpty()) {
        heldComponents(transcript?.entries, flatItems, promptsOnly)?.let { ChatComponents.store.retain(key, it) }
    }
    // Keep the home feed for notifications, but stream the transcript only while visible.
    LifecycleStartEffect(key, fleet) {
        fleet.observeChat(key)
        ChatComponents.store.enter(key)
        onStopOrDispose {
            fleet.closeChat(key)
            ChatComponents.store.leave(key)
        }
    }
    // A result a component put in the message box is the person's to send.
    LaunchedEffect(key) {
        ChatComponents.offered(key).collect {
            composerFocus.requestFocus()
            keyboard?.show()
        }
    }

    // The latest prompt pins over the chat once scrolled above it, unless the title only repeats
    // its start: that title opens a panel with the whole prompt instead, as on iOS.
    val latestPromptIndex = remember(flatItems) { flatItems.indexOfLast { it is ChatListItem.Prompt } }
    val latestPrompt = (flatItems.getOrNull(latestPromptIndex) as? ChatListItem.Prompt)?.text
    val promptAbove by remember(latestPromptIndex) {
        derivedStateOf { latestPromptIndex >= 0 && listState.firstVisibleItemIndex > latestPromptIndex }
    }
    val ribbonLine = transcript?.let { tr ->
        val modelName = tr.options.firstOrNull { it.category == OptionCategory.MODEL }?.let { opt ->
            (opt.kind as? OptionKind.Select)?.let { sel -> sel.choices.firstOrNull { it.id == sel.current }?.name ?: sel.current }
        }
        val modeName = tr.modes?.let { m -> m.available.firstOrNull { it.id == m.current }?.name }
        listOfNotNull(tr.agent, modelName, modeName).joinToString(" · ")
    }
    // Read from the transcript, not the rows still being laid out, so the bar opens settled.
    val lastPromptText = remember(transcript?.entries) { ChatTitle.latestPrompt(transcript?.entries.orEmpty()) }
    val titlePrompt = remember(title, lastPromptText) { lastPromptText?.takeIf { ChatTitle.repeats(title, it) } }
    val promptVisible = !hideSessionRibbon && !promptsOnly && promptAbove && latestPrompt != null && titlePrompt == null
    var showPromptPanel by remember(key) { mutableStateOf(false) }
    LaunchedEffect(titlePrompt == null) { if (titlePrompt == null) showPromptPanel = false }
    var topBarHeight by remember { mutableIntStateOf(0) }
    fun revealLatestPrompt() {
        if (latestPromptIndex >= 0) scope.launch { listState.animateScrollToItem(latestPromptIndex) }
    }

    Box(modifier = Modifier.fillMaxSize()) {
        Column(modifier = Modifier.fillMaxSize().imePadding()) {
            ChatTopBar(
                title = title,
                promptOpen = showPromptPanel.takeIf { titlePrompt != null },
                onTogglePrompt = {
                    keyboard?.hide()
                    showPromptPanel = !showPromptPanel
                },
                answering = transcript?.answering == true,
                running = transcript?.runningActivities ?: 0,
                workspace = workspace,
                onOpenWorkspace = { onOpenWorkspace(WorkspaceKey(key.device, it.id)) },
                onBack = onBack.takeIf { showBack },
                modifier = Modifier.onSizeChanged { topBarHeight = it.height },
                actions = {
                    if (terminal != null) {
                        IconButton(onClick = { onOpenTerm(key, terminal.title) }) {
                            Icon(Icons.Default.Terminal, contentDescription = "Open terminal")
                        }
                    }
                    if (meta.devices.isNotEmpty()) {
                        IconButton(onClick = { showDevices = true }) {
                            DeviceCount(meta.devices.size)
                        }
                    }
                    if (activeMachine != null) {
                        LiveMachineToolbarAction(
                            machine = activeMachine,
                            active = showLiveMachine,
                            onClick = { showLiveMachine = !showLiveMachine },
                        )
                    }
                    if (flatItems.isNotEmpty()) {
                        IconButton(onClick = { promptsOnly = !promptsOnly }) {
                            Icon(
                                Icons.Default.FilterList,
                                contentDescription = "Prompts only",
                                tint = if (promptsOnly) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                    }
                    if (transcript?.hasActivityPanel == true) {
                        IconButton(onClick = { showActivityPanel = true }) {
                            Icon(Icons.Default.Layers, contentDescription = "Agent activity panel")
                        }
                    }
                    ContextRing(
                        percent = transcript?.usage?.percent,
                        enabled = transcript != null,
                        onClick = { showSessionSheet = true },
                    )
                },
            )

            workspace?.let {
                org.sheprd.remote.ui.github.LinkedIssue(fleet, key.device, it, onOpenIssue)
            }
            // Session subtitle ribbon ("Claude Opus · Default")
            transcript?.let { tr ->
                val ribbon = ribbonLine.orEmpty()
                AnimatedVisibility(
                    visible = !hideSessionRibbon && titlePrompt == null,
                    enter = expandVertically() + fadeIn(),
                    exit = shrinkVertically() + fadeOut(),
                ) {
                    Surface(
                        color = MaterialTheme.colorScheme.surfaceContainerLow,
                        modifier = Modifier.fillMaxWidth().clickable { if (terminal == null) showSessionSheet = true },
                    ) {
                        Row(
                            modifier = Modifier.padding(horizontal = 16.dp, vertical = 6.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            if (tr.answering) WorkingOrbit(size = 11.dp)
                            Text(ribbon, style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.weight(1f), maxLines = 1, overflow = TextOverflow.Ellipsis)
                            if (tr.runningActivities > 0) {
                                Text("${tr.runningActivities} running", style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.primary)
                            }
                            if (favoriteKey != null) {
                                IconButton(onClick = { toggleFavorite() }, modifier = Modifier.size(32.dp)) {
                                    Icon(
                                        if (isFavorite) Icons.Default.Star else Icons.Default.StarOutline,
                                        contentDescription = if (isFavorite) "Remove from Favorites" else "Add to Favorites",
                                        tint = if (isFavorite) SheprdColors.PrWaiting else MaterialTheme.colorScheme.onSurfaceVariant,
                                        modifier = Modifier.size(20.dp),
                                    )
                                }
                            }
                        }
                    }
                }
            }

            // Live VM session preview card (zero frames fetched while collapsed)
            if (showLiveMachine && !showDevices && activeMachine != null) {
                LiveMachineCard(
                    fleet = fleet,
                    device = key.device,
                    machine = activeMachine,
                    state = liveMachineState,
                    expanded = expandLiveMachine,
                    onExpand = { expandLiveMachine = true },
                    onClose = {
                        expandLiveMachine = false
                        showLiveMachine = false
                    },
                )
            }
            if (expandLiveMachine && activeMachine != null) {
                LiveMachineFullScreenDialog(
                    fleet = fleet,
                    device = key.device,
                    machine = activeMachine,
                    state = liveMachineState,
                    onDismiss = { expandLiveMachine = false },
                )
            }

            // Transcript document body
            Box(modifier = Modifier.weight(1f).fillMaxWidth()) {
                when {
                    transcript == null && chatState.problem != null -> {
                        Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                            EmptyStateView(
                                title = "Can't show this conversation",
                                subtitle = chatState.problem!!,
                                icon = Icons.Rounded.CloudOff,
                                accent = MaterialTheme.colorScheme.error,
                                primaryActionLabel = if (terminal != null) "Open Terminal" else null,
                                primaryActionIcon = if (terminal != null) Icons.Rounded.Terminal else null,
                                onPrimaryAction = if (terminal != null) {
                                    { onOpenTerm(key, terminal.title) }
                                } else null,
                            )
                        }
                    }

                    transcript == null -> {
                        Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) { CircularProgressIndicator() }
                    }

                    else -> {
                        LazyColumn(
                            state = listState,
                            modifier = Modifier.fillMaxSize().nestedScroll(ribbonScrollConnection),
                            contentPadding = PaddingValues(16.dp),
                            verticalArrangement = Arrangement.spacedBy(10.dp),
                        ) {
                            if (flatItems.isEmpty() && transcript.entries.isEmpty() && transcript.permissions.isEmpty() && transcript.queued.isEmpty()) {
                                item(key = "chat-empty", contentType = "empty") {
                                    EmptyStateView(
                                        title = "Start the conversation",
                                        subtitle = "Send a prompt below to get this agent working.",
                                        icon = Icons.Rounded.AutoAwesome,
                                        accent = MaterialTheme.colorScheme.primary,
                                        compact = true,
                                        modifier = Modifier.padding(top = 36.dp),
                                    )
                                }
                            }
                            items(flatItems, key = { it.key }, contentType = { it.contentType }) { row ->
                                when (row) {
                                    is ChatListItem.Prompt -> {
                                        Surface(
                                            color = MaterialTheme.colorScheme.primaryContainer.copy(alpha = 0.55f),
                                            shape = MaterialTheme.shapes.large,
                                            modifier = Modifier.fillMaxWidth().padding(top = 4.dp),
                                        ) {
                                            Text(
                                                text = row.text,
                                                style = MaterialTheme.typography.titleSmall.copy(fontWeight = FontWeight.SemiBold),
                                                modifier = Modifier.padding(14.dp),
                                            )
                                        }
                                    }

                                    is ChatListItem.Tools -> ToolStepsCard(row.tools)

                                    is ChatListItem.MarkdownRow -> ResponseActions(
                                        row.point, key, transcript, false, ::fork,
                                    ) {
                                        if (row.video != null) {
                                            PlayChatVideo(row.video, row.entry, fleet, key, chatState.cursor?.epoch)
                                        } else {
                                            MarkdownBlockItem(row.block, openChatLink, ComponentKey(key, row.id), settling = transcript.answering)
                                        }
                                    }

                                    is ChatListItem.BubbleRow -> BubbleEffectView(row.effect, row.blocks, openChatLink)

                                    is ChatListItem.ButtonRow -> ActionButtonRow(row.buttons, openChatLink)

                                    is ChatListItem.InteractionRow -> AgentInteractionCard(
                                        interaction = row.interaction,
                                        onQuickReply = { reply -> scope.launch { fleet.sendChatCommand(key, ChatCommand.Prompt(reply)) } },
                                        secretCard = { secret ->
                                            SecretRequestCard(fleet, key, row.id, row.interaction, secret, activity, settings.requireBiometricLock)
                                        },
                                    )

                                    is ChatListItem.ReplayEffectRow -> {
                                        TextButton(onClick = { activeScreenEffect = row.effect }) {
                                            Icon(Icons.Default.Replay, contentDescription = null, modifier = Modifier.size(14.dp))
                                            Spacer(Modifier.width(4.dp))
                                            Text("Replay ${row.effect.label}", style = MaterialTheme.typography.labelSmall)
                                        }
                                    }

                                    is ChatListItem.PictureRow -> ChatPictureRow(row.picture) {
                                        openedPicture = row.picture.entryId
                                    }

                                    is ChatListItem.NoticeRow -> {
                                        Surface(
                                            color = MaterialTheme.colorScheme.surfaceVariant,
                                            shape = MaterialTheme.shapes.medium,
                                            modifier = Modifier.fillMaxWidth(),
                                        ) {
                                            Text(row.text, style = MaterialTheme.typography.bodySmall, modifier = Modifier.padding(10.dp))
                                        }
                                    }

                                    is ChatListItem.TurnFooter -> ResponseActions(
                                        row.point, key, transcript, true, ::fork,
                                    ) {
                                        if (review != null && row.summary.end == org.sheprd.model.TurnEnd.DONE) {
                                            TurnReviewCard(row, transcript.entries) {
                                                review.open(row.turnId, transcript.entries)
                                            }
                                        } else {
                                            TurnCompletion(row.summary, row.steps)
                                        }
                                    }
                                }
                            }

                            // Waiting permissions at bottom of document
                            if (transcript.permissions.isNotEmpty() && item != null) {
                                items(transcript.permissions, key = { "perm:${it.id}" }, contentType = { "perm" }) { perm ->
                                    AnswerCard(
                                        item = item,
                                        question = perm,
                                        activity = activity,
                                        onOpenChat = {},
                                        onAnswer = { opt -> fleet.sendChatCommand(key, ChatCommand.Answer(perm.id, opt.id)) },
                                        fileFleet = fleet,
                                        onAnswerQuestion = { answers -> fleet.sendChatCommand(key, ChatCommand.AnswerQuestion(perm.id, answers)) },
                                    )
                                }
                            }

                            items(askedSecrets, key = { "secret:${it.id}" }, contentType = { "secret" }) { secret ->
                                val asked = meta.secrets.any { it.id == secret.id }
                                CommandSecretCard(fleet, key, secret, activity, settings.requireBiometricLock, asked)
                            }

                            if (item?.chat?.summary?.inbox != null) {
                                item(key = "inbox-recovery") { InboxRecovery(fleet, item) }
                            }

                            // Queued / steered prompts, each as the person's prompt not yet sent
                            items(transcript.queued, key = { "queued:${it.id}" }, contentType = { "queued" }) { q ->
                                QueuedPromptRow(
                                    queued = q,
                                    onEdit = if (online && !transcript.readOnly && queuedEdit == null && meta.pin != null) {
                                        { queuedEdit = MessageEdit(q.text, emptyList(), q, meta.pin) }
                                    } else null,
                                    onSendNow = { scope.launch { fleet.sendChatCommand(key, ChatCommand.SendNow(q.id)) } },
                                    onRemove = { scope.launch { fleet.sendChatCommand(key, ChatCommand.Unqueue(q.id)) } },
                                )
                            }
                        }
                    }
                }
                androidx.compose.animation.AnimatedVisibility(
                    visible = promptVisible,
                    enter = fadeIn() + expandVertically(),
                    exit = fadeOut() + shrinkVertically(),
                    modifier = Modifier.align(Alignment.TopCenter),
                ) {
                    latestPrompt?.let { prompt -> PinnedPromptCard(prompt, ::revealLatestPrompt) }
                }
                if (transcript != null) {
                    JumpToLatestFab(
                        listState = listState,
                        modifier = Modifier.align(Alignment.BottomEnd).padding(end = 16.dp, bottom = 8.dp),
                    )
                }
            }

            val browse = composerActions(
                fleet, settings, transcript, draft, picker.takeIf { contextScope != null && !sending },
                full = pickedImages.size >= MAX_CHAT_PICTURES || pasting || sending,
                hasAttachments = pickedImages.isNotEmpty() || contexts.isNotEmpty() || pasting,
                onPhotos = { photoPicker.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly)) },
                onCapture = { uri ->
                    pickedImages = withPictures(pickedImages, listOf(uri))
                    if (uri !in pickedImages) ClipboardPictures.discard(context, listOf(uri))
                },
                onPaste = ::pastePhotos,
                onSession = { showSessionSheet = true },
                onText = { text, focus ->
                    dictation.cancel()
                    draft = text
                    if (focus) composerFocus.requestFocus()
                },
            )

            if (sendError != null) {
                Text(sendError!!, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.labelSmall, modifier = Modifier.padding(horizontal = 16.dp, vertical = 4.dp))
            }

            transcript?.auth?.let { authPrompt ->
                AgentAuthCard(
                    auth = authPrompt,
                    onCommand = { cmd ->
                        scope.launch { fleet.sendChatCommand(key, cmd) }
                    },
                )
            }

            ChatLinkBanner(meta.link, meta.computerName.ifBlank { "this computer" }) {
                fleet.retry(listOf(key.device))
            }
            if (transcript?.readOnly == true && terminal == null && key.pane.startsWith("core:")) {
                MoveNotice { showMove = true }
            } else
            // Composer bar: on the chat's own background, like iOS, so only the
            // message card stands out rather than a tinted band down to the edge.
            Surface(
                color = Color.Transparent,
                modifier = Modifier.fillMaxWidth(),
            ) {
                Column(modifier = Modifier.padding(horizontal = 12.dp, vertical = 8.dp)) {
                    if (meta.pin != null) {
                        OutboxPanel(fleet, key, waiting, chatState, online, meta.hostName ?: meta.computerName, recent)
                    }
                    queuedEdit?.takeIf { it.folded }?.let { edit ->
                        androidx.compose.material3.TextButton(onClick = { edit.folded = false }) {
                            Text("Review unsent edit · This chat only")
                        }
                    }
                    if (sending) Text("Preparing message…", style = MaterialTheme.typography.labelSmall)
                    val shownNext = nextStep?.takeUnless { sending }
                    if (shownNext != null && nextSuggestions.isNotEmpty()) {
                        NextStepSuggestions(
                            suggestions = nextSuggestions,
                            onSend = { step ->
                                if (settings.haptics) {
                                    view.performHapticFeedback(
                                        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) HapticFeedbackConstants.CONFIRM
                                        else HapticFeedbackConstants.VIRTUAL_KEY,
                                    )
                                }
                                // A shortcut counts as used, as when picked in the composer.
                                step.shortcut?.let { id ->
                                    scope.launch {
                                        fleet.repository.updateSettings { s ->
                                            s.copy(shortcuts = s.shortcuts.recordingUse(id, System.currentTimeMillis()))
                                        }
                                    }
                                }
                                submit(step.text, emptyList()) { NextStepDismissals.dismiss(key, shownNext.entry) }
                            },
                            onEdit = { step ->
                                draft = step.text
                                composerFocus.requestFocus()
                                keyboard?.show()
                            },
                            onDismiss = { NextStepDismissals.dismiss(key, shownNext.entry) },
                            modifier = Modifier.padding(bottom = 8.dp),
                        )
                    }
                    credit?.suggestion?.takeIf { !composerEmpty && !sending && transcript?.answering != true }?.let { suggestion ->
                        ChatCreditSuggestion(suggestion, onUse = {
                            if (settings.haptics) view.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
                            creditFeed.took()
                            scope.launch { fleet.sendChatCommand(key, suggestion.command)?.let { sendError = it } }
                        }, modifier = Modifier.padding(bottom = 4.dp))
                    }
                    if (contextScope != null) ContextPanel(contextScope, picker, sending, onOpenRoute, onOpenPullRequest)
                    else if (contexts.isNotEmpty()) Text("Reconnect to this chat to inspect context.")
                    ChatComposer(
                        context = picker.takeIf { contextScope != null && !sending },
                        draft = draft,
                        onDraftChange = { next ->
                            // Typing takes over from the voice, which would overwrite it.
                            dictation.cancel()
                            draft = if (next.endsWith(" ")) {
                                val (expanded, matchedId) = settings.shortcuts.expandWithMatch(next.dropLast(1))
                                if (matchedId != null) {
                                    scope.launch {
                                        fleet.repository.updateSettings { s ->
                                            s.copy(shortcuts = s.shortcuts.recordingUse(matchedId, System.currentTimeMillis()))
                                        }
                                    }
                                }
                                "$expanded "
                            } else {
                                next
                            }
                        },
                        placeholder = when {
                            dictation.active -> "Listening…"
                            transcript?.readOnly == true -> "Send to terminal"
                            else -> "Message ${transcript?.agent ?: "agent"}"
                        },
                        images = pickedImages,
                        pasting = pasting,
                        action = composerAction(answering = transcript?.answering == true, empty = composerEmpty, dictation = dictation.phase),
                        canSend = !sending && !pasting && !composerEmpty,
                        onAttach = browse,
                        onRemoveImage = { uri ->
                            pickedImages = pickedImages - uri
                            // A send under way may still be reading it; it discards it itself.
                            if (!sending) ClipboardPictures.discard(context, listOf(uri))
                        },
                        onAction = {
                            when (composerAction(transcript?.answering == true, composerEmpty, dictation.phase)) {
                                ComposerAction.DICTATE -> {
                                    sendError = null
                                    dictate()
                                }
                                ComposerAction.STOP_DICTATING -> dictation.finish()
                                ComposerAction.FINISH_DICTATING -> Unit
                                ComposerAction.STOP -> scope.launch { fleet.sendChatCommand(key, ChatCommand.Cancel) }
                                ComposerAction.SEND -> {
                                    // Clears only what was sent: words and pictures added meanwhile stay.
                                    val sentDraft = draft
                                    val sentImages = pickedImages
                                    submit(if (contexts.isEmpty()) sentDraft.trim() else sentDraft, sentImages, includeContext = contexts.isNotEmpty(), typed = true) {
                                        if (contexts.isNotEmpty()) ChatDrafts.update(key) { it.copy(context = it.context - contexts.toSet()) }
                                        draft = draft.removePrefix(sentDraft)
                                        pickedImages = pickedImages - sentImages.toSet()
                                    }
                                }
                            }
                        },
                        focusRequester = composerFocus,
                    )
                    credit?.let { ChatCreditLine(it, Modifier.padding(top = 4.dp)) }
                }
            }
        }

        PromptPanelOverlay(
            open = showPromptPanel && titlePrompt != null,
            onClose = { showPromptPanel = false },
            modifier = Modifier.padding(top = with(LocalDensity.current) { topBarHeight.toDp() }),
        ) {
            PromptPanel(
                prompt = titlePrompt.orEmpty(),
                session = ribbonLine.orEmpty(),
                favorite = isFavorite,
                onReveal = {
                    showPromptPanel = false
                    revealLatestPrompt()
                },
                onSession = {
                    showPromptPanel = false
                    showSessionSheet = true
                }.takeIf { terminal == null },
                onFavorite = ::toggleFavorite.takeIf { favoriteKey != null },
            )
        }

        ScreenEffectOverlay(effect = activeScreenEffect, onFinished = { activeScreenEffect = null })
    }

    continuation?.let { destination ->
        ChatContinuations(
            fleet, destination,
            onPending = { continuation = destination.copy(pending = it) },
            onDismiss = { continuation = null },
        ) { target, title -> if (target != key) onOpenRoute(AgentRoute.Chat(target, title)) }
    }
    if (showMove && transcript != null) {
        ContinueChatSheet(fleet, key, transcript, sending, { showMove = false }, onOpenRoute)
    }
    if (showSessionSheet && transcript != null) {
        SessionSettingsSheet(
            transcript = transcript,
            hostName = meta.hostName,
            backend = meta.item?.chat?.backendName,
            canFavorite = favoriteKey != null,
            isFavorite = isFavorite,
            onToggleFavorite = { toggleFavorite() },
            onDismiss = { showSessionSheet = false },
            onHistory = workspace?.let { ws ->
                {
                    showSessionSheet = false
                    continuation = ContinuationDestination(WorkspaceKey(key.device, ws.id), key.pane)
                }
            },
            onMove = if (key.pane.startsWith("core:")) {
                { showSessionSheet = false; showMove = true }
            } else null,
            onCommand = { cmd -> scope.launch { fleet.sendChatCommand(key, cmd) } },
            nextAgent = nextAgents[key]?.waiting(transcript),
            onPickAgent = { agent -> fleet.agentPicks.pick(key, agent, transcript) },
            credit = credit?.takeUnless { transcript.readOnly },
        )
    }

    if (showActivityPanel && transcript != null) {
        val pullRequests by remember(fleet) {
            fleet.state.map { it.pullRequests }.distinctUntilChanged()
        }.collectAsState(initial = fleet.state.value.pullRequests)
        AgentActivitySheet(
            transcript = transcript,
            branchPullRequest = workspace?.pullRequest?.url,
            pullRequests = pullRequests,
            onDismiss = { showActivityPanel = false },
            onWatch = { showActivityPanel = false; onWatch(it) },
            onOpenPullRequest = { pull ->
                showActivityPanel = false
                onOpenPullRequest(pull)
            },
            // Awaited in the chat's scope, so a failure still shows once the sheet is closed.
            onStopActivity = { callId ->
                scope.async {
                    fleet.stopActivity(key, callId).also { error ->
                        if (error != null && !showActivityPanel) sendError = error
                    }
                }.await()
            },
        )
    }

    openedPicture?.let { entryId ->
        val pictures = remember(flatItems) { chatPictures(flatItems) }
        ChatPictureViewer(pictures, entryId, onDismiss = { openedPicture = null })
    }
    activeSharedFile?.let { shared ->
        SharedFileSheet(
            fleet = fleet,
            deviceId = key.device,
            file = shared,
            onDismiss = { activeSharedFile = null },
        )
    }
}
