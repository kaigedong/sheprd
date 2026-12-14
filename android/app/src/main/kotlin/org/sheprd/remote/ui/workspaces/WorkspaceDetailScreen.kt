package org.sheprd.remote.ui.workspaces

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.AccountTree
import androidx.compose.material.icons.filled.Merge
import androidx.compose.material.icons.filled.History
import androidx.compose.material.icons.filled.Bolt
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.filled.AutoAwesome
import androidx.compose.material.icons.filled.CheckCircle
import androidx.compose.material.icons.filled.Computer
import androidx.compose.material.icons.filled.Difference
import androidx.compose.material.icons.filled.Edit
import androidx.compose.material.icons.filled.Error
import androidx.compose.material.icons.automirrored.filled.OpenInNew
import androidx.compose.material.icons.filled.Schedule
import androidx.compose.material.icons.automirrored.filled.Send
import androidx.compose.material.icons.filled.Terminal
import androidx.compose.material.icons.rounded.ChatBubbleOutline
import androidx.compose.material.icons.rounded.CheckCircleOutline
import androidx.compose.material.icons.rounded.ErrorOutline
import androidx.compose.material.icons.rounded.FolderOff
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ListItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch
import org.sheprd.github.GitHubPullSummary
import org.sheprd.github.hostedPull
import org.sheprd.remote.ui.github.PrivateLogSheet
import org.sheprd.model.ChangeList
import org.sheprd.model.ChangeScope
import org.sheprd.model.ChatItem
import org.sheprd.model.Home
import org.sheprd.model.NewChatRequest
import org.sheprd.model.PaneKey
import org.sheprd.model.PullRequestChecks
import org.sheprd.model.RowLines
import org.sheprd.model.TerminalItem
import org.sheprd.model.WorkspaceKey
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.data.MachineLinkState
import org.sheprd.remote.data.MachineState
import org.sheprd.remote.ui.components.EmptyStateView
import org.sheprd.remote.ui.components.LoadGauge
import org.sheprd.remote.ui.components.MachineStatusBadge
import org.sheprd.remote.ui.components.openWebLink
import org.sheprd.model.HomeRow
import org.sheprd.remote.ui.home.rememberLabelEditor
import org.sheprd.remote.ui.design.ChatAgentRow
import org.sheprd.remote.ui.design.RepositoryAvatar
import org.sheprd.remote.ui.design.current
import org.sheprd.remote.ui.design.icon
import org.sheprd.remote.ui.design.ink
import org.sheprd.remote.ui.design.TagPill
import org.sheprd.remote.ui.design.TerminalAgentRow
import org.sheprd.model.isTestFile
import org.sheprd.remote.ui.chat.ReviewFilter
import org.sheprd.remote.ui.chat.ReviewSession
import org.sheprd.remote.ui.chat.ReviewTurnPicker
import org.sheprd.remote.ui.design.UncommittedMark
import org.sheprd.remote.ui.theme.SheprdColors

/** How long a pull shows while it redials a computer, as Home's does. */
private const val REDIAL_SHOWN_MS = 650L

@Immutable
private data class WorkspaceDetailSlice(
    val machine: MachineState? = null,
    val workspace: Home.Workspace? = null,
    val pull: WorkspacePull? = null,
)

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun WorkspaceDetailScreen(
    onFilterLabel: (String) -> Unit,
    fleet: FleetController,
    key: WorkspaceKey,
    onBack: () -> Unit,
    onOpenChat: (PaneKey, String) -> Unit,
    onOpenTerm: (PaneKey, String) -> Unit,
    onOpenPull: (GitHubPullSummary) -> Unit,
    onOpenWorkspace: (WorkspaceKey) -> Unit,
    onNewWorkspace: (String?, String?) -> Unit,
    onOpenAutomations: (WorkspaceKey) -> Unit,
    onOpenChanges: (WorkspaceKey) -> Unit,
    onOpenIssue: (org.sheprd.github.GitHubIssueSummary) -> Unit,
    onOpenFiles: (org.sheprd.remote.ui.DetailRoute.Files) -> Unit,
    onOpenComputer: (String) -> Unit,
) {
    var history by org.sheprd.remote.ui.chat.rememberContinuation(key)
    history?.let { destination ->
        org.sheprd.remote.ui.chat.ChatContinuations(
            fleet, destination,
            onPending = { history = destination.copy(pending = it) },
            onDismiss = { history = null },
            open = onOpenChat,
        )
    }
    val manageLabels = rememberLabelEditor(fleet)
    // Scope observation strictly to this workspace so unrelated HomeEvent updates across the
    // rest of the fleet never recompose an open workspace detail screen.
    val detail by remember(key) {
        fleet.state
            .map { st ->
                val m = st.machines.firstOrNull { it.computer.device == key.device }
                val ws = m?.home?.workspaces?.firstOrNull { it.id == key.workspace }
                WorkspaceDetailSlice(m, ws, ws?.workspacePull(st.pullRequests))
            }
            .distinctUntilChanged()
    }.collectAsState(initial = WorkspaceDetailSlice())
    val settings by fleet.settings.collectAsState()
    val context = LocalContext.current
    val scope = rememberCoroutineScope()

    val machine = detail.machine
    val workspace = detail.workspace

    val launcher = remember(fleet, key) { LauncherAgentsLoad { fleet.newOptions(key.device).map { it.agents } } }
    var refreshing by remember { mutableStateOf(false) }
    var showWorktrees by remember(key) { mutableStateOf(false) }
    var changedCount by remember(key, workspace?.branch, workspace?.uncommitted) { mutableStateOf<Int?>(null) }
    var renaming by remember { mutableStateOf(false) }
    var newName by remember { mutableStateOf("") }
    var confirmingClose by remember { mutableStateOf(false) }
    var confirmingDelete by remember { mutableStateOf(false) }
    var deleteRefusal by remember { mutableStateOf<String?>(null) }
    var starting by remember { mutableStateOf<String?>(null) }
    var error by remember { mutableStateOf<String?>(null) }

    val online = machine?.status == MachineLinkState.ONLINE
    var watching by remember(key) { mutableStateOf<String?>(null) }
    val liveTabs = workspace?.browsers.orEmpty().filter { it.live && it.kind == "web" }
    watching?.let { tab ->
        LiveBrowserDialog(fleet, key, liveTabs.find { it.tab == tab }, online) { watching = null }
    }
    // On every connection, as agents can be installed or removed while it is away.
    LaunchedEffect(launcher, online) { if (online) launcher.follow() else launcher.disconnected() }
    suspend fun loadChangedCount() {
        if (online && workspace?.branch != null) {
            fleet.loadChanges(key.device, key.workspace, ChangeScope.UNCOMMITTED).onSuccess { changedCount = it.total }
        }
    }
    // Apart from the agents, so neither waits for the other.
    LaunchedEffect(key, online, workspace?.branch, workspace?.uncommitted) { loadChangedCount() }

    /** Reads again what the computer does not push, or redials it when it is not connected. */
    fun refresh() {
        if (refreshing) return
        refreshing = true
        scope.launch {
            if (online) {
                launch { loadChangedCount() }
                launcher.refresh()
            } else {
                fleet.retry(listOf(key.device))
                // The computer's badge follows the redial from here.
                delay(REDIAL_SHOWN_MS)
            }
            refreshing = false
        }
    }

    Column(modifier = Modifier.fillMaxSize()) {
        TopAppBar(
            title = { Text(workspace?.label ?: "Workspace", maxLines = 1, overflow = TextOverflow.Ellipsis) },
            navigationIcon = {
                IconButton(onClick = onBack) { Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = "Back") }
            },
            actions = {
                if (workspace != null) {
                    IconButton(onClick = { newName = workspace.label; renaming = true }) {
                        Icon(Icons.Default.Edit, contentDescription = "Rename workspace")
                    }
                }
            },
        )

        if (machine == null || workspace == null) {
            Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                EmptyStateView(
                    title = "This workspace is gone",
                    subtitle = "It was closed in Sheprd or its paired computer is currently offline.",
                    icon = Icons.Rounded.FolderOff,
                    accent = MaterialTheme.colorScheme.onSurfaceVariant,
                    primaryActionLabel = "Go Back",
                    onPrimaryAction = onBack,
                    prominentPrimary = false,
                )
            }
            return
        }

        if (showWorktrees) {
            WorkspaceWorktrees(fleet, key, workspace, onOpenWorkspace, onNewWorkspace) { showWorktrees = false }
        }

        PullToRefreshBox(
            isRefreshing = refreshing,
            onRefresh = ::refresh,
            modifier = Modifier.weight(1f).fillMaxWidth(),
        ) {
            LazyColumn(
                modifier = Modifier.fillMaxSize(),
                contentPadding = PaddingValues(16.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                item(key = "linked-issue") {
                    org.sheprd.remote.ui.github.LinkedIssue(fleet, key.device, workspace, onOpenIssue)
                }
                // Summary card
                item(key = "ws-summary", contentType = "summary") {
                    Card(
                        modifier = Modifier.fillMaxWidth(),
                        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerLow),
                    ) {
                        Column(modifier = Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                            val repository = workspace.worktree?.label ?: workspace.label
                            val checkout = workspace.branch ?: workspace.label
                            ListItem(
                                headlineContent = { Text(repository, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                                supportingContent = if (checkout == repository) null else {
                                    { Text(checkout, fontFamily = FontFamily.Monospace, maxLines = 1, overflow = TextOverflow.Ellipsis) }
                                },
                                leadingContent = { RepositoryAvatar(repository) },
                                trailingContent = { Icon(Icons.Default.AccountTree, contentDescription = "Worktrees") },
                                modifier = Modifier.clickable { showWorktrees = true },
                            )
                            ListItem(
                                headlineContent = { Text(machine.computer.name) },
                                leadingContent = { Icon(Icons.Default.Computer, contentDescription = null) },
                                trailingContent = { MachineStatusBadge(machine.presentedStatus) },
                                modifier = Modifier.clickable { onOpenComputer(machine.computer.device) },
                            )
                            detail.pull?.let { pull ->
                                ListItem(
                                    headlineContent = { Text("Pull request #${pull.badge.number}") },
                                    supportingContent = { Text(pull.caption, maxLines = 3, overflow = TextOverflow.Ellipsis) },
                                    leadingContent = {
                                        Icon(
                                            if (pull.native == null) Icons.AutoMirrored.Filled.OpenInNew else Icons.Default.Merge,
                                            contentDescription = if (pull.native == null) "Open in browser" else null,
                                        )
                                    },
                                    trailingContent = {
                                        val tone = pull.badge.tone
                                        Icon(tone.icon(), contentDescription = null, tint = tone.ink().current)
                                    },
                                    modifier = Modifier.clickable {
                                        if (pull.native != null) onOpenPull(pull.native)
                                        else openWebLink(context, pull.badge.url, settings.linkOpening)
                                    },
                                )
                            }
                            ListItem(
                                headlineContent = { Text("Agent history") },
                                leadingContent = { Icon(Icons.Default.History, contentDescription = null) },
                                modifier = Modifier.clickable { history = org.sheprd.remote.ui.chat.ContinuationDestination(key) },
                            )
                            if (workspace.branch != null) {
                                ListItem(
                                    headlineContent = { Text("Changes") },
                                    supportingContent = { Text(changesCaption(changedCount, workspace.uncommitted)) },
                                    leadingContent = {
                                        if (workspace.uncommitted == true || (changedCount ?: 0) > 0) UncommittedMark()
                                        else Icon(Icons.Default.Difference, contentDescription = null)
                                    },
                                    modifier = Modifier.clickable { onOpenChanges(key) },
                                )
                                FilesEntry(fleet, key, workspace.branch, online, onOpenFiles)
                            }
                            ListItem(
                                headlineContent = { Text("Automations") },
                                leadingContent = { Icon(Icons.Default.Bolt, contentDescription = null) },
                                modifier = Modifier.clickable { onOpenAutomations(key) },
                            )
                        }
                    }
                }

                // Tabs section
                item(key = "ws-tabs-hdr", contentType = "header") {
                    val count = workspace.chats.size + workspace.terminals.size + liveTabs.size
                    Text(
                        if (count == 1) "1 tab" else "$count tabs",
                        style = MaterialTheme.typography.labelLarge,
                        color = MaterialTheme.colorScheme.primary,
                    )
                }

                items(workspace.chats, key = { "c:${it.pane}" }, contentType = { "chat_row" }) { chat ->
                    val item = ChatItem(machine.computer, workspace, chat)
                    ChatAgentRow(
                        item = item,
                        titleLines = RowLines.clamp(settings.titleLines),
                        detailLines = RowLines.clamp(settings.detailLines),
                        showsComputer = false,
                        showsWorkspace = false,
                        showsPullRequest = false,
                        onClick = { onOpenChat(item.key, chat.title) },
                        onFilterLabel = onFilterLabel,
                        onManageLabels = { manageLabels(HomeRow.Chat(item)) },
                        onToggleFavorite = { fleet.setFavorite(item.key, !item.favorite) },
                        onSummarize = { fleet.summarizeChat(item.key) },
                        onToggleRead = { fleet.setRead(key.device, listOf(chat.pane), item.unread) },
                        onRestart = { fleet.restartAgent(item.key) },
                    )
                }

                items(workspace.terminals, key = { "t:${it.tab}" }, contentType = { "term_row" }) { term ->
                    val pane = term.agentPane?.pane ?: return@items
                    if (term.agent != null) {
                        val item = TerminalItem(machine.computer, workspace, term)
                        val favPane = item.agent?.pane
                        TerminalAgentRow(
                            item = item,
                            titleLines = RowLines.clamp(settings.titleLines),
                            detailLines = RowLines.clamp(settings.detailLines),
                            showsComputer = false,
                            showsWorkspace = false,
                            showsPullRequest = false,
                            onClick = {
                                val paneKey = PaneKey(key.device, pane)
                                if (item.opensAsChat) onOpenChat(paneKey, item.title)
                                else onOpenTerm(paneKey, item.title)
                            },
                            onFilterLabel = onFilterLabel,
                            onManageLabels = favPane?.let { { manageLabels(HomeRow.AgentTerminal(item)) } },
                            onToggleFavorite = favPane?.let { targetPane ->
                                { fleet.setFavorite(PaneKey(key.device, targetPane), !item.favorite) }
                            },
                        )
                    } else {
                        Card(
                            modifier = Modifier.fillMaxWidth().clickable { onOpenTerm(PaneKey(key.device, pane), term.label) },
                            shape = MaterialTheme.shapes.medium,
                            colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerLow),
                        ) {
                            Row(
                                modifier = Modifier.padding(start = 15.dp, end = 12.dp, top = 10.dp, bottom = 10.dp),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(10.dp),
                            ) {
                                Icon(
                                    Icons.Default.Terminal,
                                    contentDescription = null,
                                    tint = MaterialTheme.colorScheme.onSurfaceVariant,
                                    modifier = Modifier.size(18.dp),
                                )
                                Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                                    Text(term.label, style = MaterialTheme.typography.titleSmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
                                    Text(
                                        term.cwd ?: "Terminal",
                                        style = MaterialTheme.typography.bodySmall,
                                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                }
                            }
                        }
                    }
                }

                items(liveTabs, key = { "browser:${it.tab}" }) { tab ->
                    ListItem(
                        headlineContent = { Text(tab.title, maxLines = 1) },
                        supportingContent = { Text("Watch live on ${machine.computer.name}") },
                        modifier = Modifier.clickable { watching = tab.tab },
                    )
                }

                // Start new tab launcher
                item {
                    WorkspaceLauncher(
                        agents = launcher.agents,
                        loadingAgents = online && launcher.agents.isEmpty(),
                        agentsProblem = launcher.problem,
                        recentAgent = settings.recentAgent,
                        enabled = starting == null,
                        starting = starting,
                        onTerminal = {
                            starting = TERMINAL_LAUNCH_ID
                            scope.launch {
                                fleet.startTerminal(key.device, key.workspace)
                                    .onSuccess { onOpenTerm(it, "Terminal") }
                                    .onFailure { error = it.message }
                                starting = null
                            }
                        },
                        onAgent = { agent ->
                            starting = agent.id
                            scope.launch {
                                fleet.startChat(key.device, key.workspace, NewChatRequest(agent = agent.id))
                                    .onSuccess { pane -> if (pane != null) onOpenChat(pane, agent.name) }
                                    .onFailure { error = it.message }
                                starting = null
                            }
                        },
                    )
                }

                if (error != null) {
                    item { Text(error!!, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall) }
                }

                // Close Workspace / Delete Linked Worktree
                item {
                    WorkspaceEndings(
                        linked = workspace.worktree?.linked == true,
                        enabled = starting == null,
                        onClose = { confirmingClose = true },
                        onDelete = { confirmingDelete = true },
                    )
                }
            }
        }
    }

    if (renaming && workspace != null) {
        val namerPane = workspace.chats.filter { it.summary?.connected == true }
            .maxByOrNull { maxOf(it.summary?.turnStartedMs ?: 0L, it.summary?.lastTurnEndedMs ?: 0L) }?.pane
        val namingScope = rememberCoroutineScope()
        var asking by remember { mutableStateOf(false) }
        var namingError by remember { mutableStateOf<String?>(null) }
        AlertDialog(
            onDismissRequest = { renaming = false },
            title = { Text("Rename Workspace") },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    OutlinedTextField(value = newName, onValueChange = { newName = it; namingError = null }, enabled = !asking, singleLine = true, label = { Text("Name") })
                    if (namerPane != null) {
                        TextButton(enabled = !asking, onClick = {
                            asking = true
                            namingError = null
                            namingScope.launch {
                                fleet.suggestWorkspaceTitle(PaneKey(key.device, namerPane))
                                    .onSuccess { suggested -> newName = suggested }
                                    .onFailure { namingError = it.message ?: "Could not suggest a name." }
                                asking = false
                            }
                        }) {
                            Icon(Icons.Default.AutoAwesome, contentDescription = null, modifier = Modifier.size(16.dp))
                            Spacer(Modifier.width(6.dp))
                            Text(if (asking) "Asking for a name…" else "Ask Agent for Name")
                        }
                    }
                    namingError?.let { Text(it, color = MaterialTheme.colorScheme.error) }
                }
            },
            confirmButton = {
                TextButton(
                    enabled = !asking && newName.isNotBlank(),
                    onClick = {
                        renaming = false
                        scope.launch {
                            fleet.renameWorkspace(key.device, key.workspace, newName.trim())
                                .onFailure { error = it.message }
                        }
                    },
                ) { Text("Rename") }
            },
            dismissButton = { TextButton(onClick = { renaming = false }) { Text("Cancel") } },
        )
    }

    if (confirmingClose) {
        AlertDialog(
            onDismissRequest = { confirmingClose = false },
            title = { Text("Close workspace?") },
            text = { Text("Closes all tabs in this workspace. Files on disk remain intact.") },
            confirmButton = {
                TextButton(onClick = {
                    confirmingClose = false
                    scope.launch { fleet.closeWorkspace(key.device, key.workspace).onSuccess { onBack() } }
                }) { Text("Close", color = MaterialTheme.colorScheme.error) }
            },
            dismissButton = { TextButton(onClick = { confirmingClose = false }) { Text("Cancel") } },
        )
    }

    if (confirmingDelete) {
        val deletion = WorktreeDeletion(changedCount ?: 0, refusal = deleteRefusal)
        AlertDialog(
            onDismissRequest = { confirmingDelete = false; deleteRefusal = null },
            title = { Text(deletion.question) },
            text = { Text(deletion.consequence) },
            confirmButton = {
                TextButton(onClick = {
                    confirmingDelete = false
                    deleteRefusal = null
                    scope.launch {
                        fleet.removeWorktree(key.device, key.workspace, discard = deletion.discards)
                            .onSuccess { onBack() }
                            .onFailure { failure ->
                                // Changes made since the phone counted them are a conflict (409):
                                // recount and offer to discard them, as iOS does.
                                val recount = if (WorktreeDeletion.isConflict(failure, deletion.discards)) {
                                    fleet.loadChanges(key.device, key.workspace, ChangeScope.UNCOMMITTED).getOrNull()?.total
                                } else {
                                    null
                                }
                                if (recount != null && recount > 0) {
                                    changedCount = recount
                                    deleteRefusal = failure.message
                                    confirmingDelete = true
                                } else {
                                    error = failure.message
                                }
                            }
                    }
                }) { Text(deletion.action, color = MaterialTheme.colorScheme.error) }
            },
            dismissButton = { TextButton(onClick = { confirmingDelete = false; deleteRefusal = null }) { Text("Cancel") } },
        )
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun ChangesScreen(
    fleet: FleetController,
    key: WorkspaceKey,
    onBack: () -> Unit,
    onOpenPull: (GitHubPullSummary) -> Unit,
    onOpenFile: (path: String, scope: ChangeScope) -> Unit,
    review: ReviewSession? = null,
) {
    val state by fleet.state.collectAsState()
    val settings by fleet.settings.collectAsState()
    val context = LocalContext.current
    var selectedJob by remember(key) { mutableStateOf<Long?>(null) }
    selectedJob?.let { job ->
        PrivateLogSheet(fleet, job, key = key, onClose = { selectedJob = null })
    }

    var changeScope by rememberSaveable { mutableStateOf(review?.scope ?: ChangeScope.UNCOMMITTED) }
    var changes by remember(key, changeScope, review?.scope, review?.selected) { mutableStateOf<ChangeList?>(null) }
    var checks by remember { mutableStateOf<PullRequestChecks?>(null) }
    var loading by remember { mutableStateOf(true) }
    var error by remember { mutableStateOf<String?>(null) }

    val workspace = state.machines.firstOrNull { it.computer.device == key.device }
        ?.home?.workspaces?.firstOrNull { it.id == key.workspace }

    val turnMode = review != null && review.scope == null
    val turn = if (turnMode) review?.current else null
    val computer = state.machines.firstOrNull { it.computer.device == key.device }
    val gitScope = rememberCoroutineScope()
    val git = remember(key, fleet) {
        WorkspaceGit(key, fleet, gitScope, context.getSharedPreferences("git-pending", 0))
    }
    LaunchedEffect(key, computer?.status, changeScope, turnMode) {
        if (review == null && changeScope == ChangeScope.UNCOMMITTED) git.refresh()
    }
    GitSheets(git)
    val hasGit = review == null && changeScope == ChangeScope.UNCOMMITTED &&
        (git.status != null || git.pending != null || git.busy || git.notice.isNotEmpty())

    LaunchedEffect(key) { checks = fleet.loadChecks(key.device, key.workspace) }
    LaunchedEffect(key, changeScope, turnMode, turn?.id, review?.loading) {
        if (turnMode) {
            changes = turn?.changes
            loading = review?.loading == true
            error = null
            return@LaunchedEffect
        }
        loading = true
        error = null
        fleet.loadChanges(key.device, key.workspace, changeScope)
            .onSuccess { changes = it }
            .onFailure { error = it.message }
        loading = false
    }


    Column(Modifier.fillMaxSize()) {
        TopAppBar(
            title = { Text("Changes") },
            navigationIcon = { IconButton(onClick = onBack) { Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = "Back") } },
        )

        SingleChoiceSegmentedButtonRow(modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp)) {
            val options = if (review == null) ChangeScope.entries else listOf(null) + ChangeScope.entries
            options.forEachIndexed { idx, sc ->
                SegmentedButton(
                    selected = sc == (if (turnMode) null else changeScope),
                    onClick = {
                        review?.scope = sc
                        if (sc != null) changeScope = sc
                    },
                    shape = SegmentedButtonDefaults.itemShape(index = idx, count = options.size),
                    icon = {
                        if (review == null) SegmentedButtonDefaults.Icon(active = sc == changeScope)
                    },
                ) {
                    Text(sc?.label ?: review?.turnTitle.orEmpty(),
                        style = if (review == null) MaterialTheme.typography.labelLarge else MaterialTheme.typography.labelMedium)
                }
            }
        }

        if (loading && !hasGit) {
            Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) { CircularProgressIndicator() }
        } else if (error != null && !hasGit) {
            Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                EmptyStateView(
                    title = "Couldn't load changes",
                    subtitle = error!!,
                    icon = Icons.Rounded.ErrorOutline,
                    accent = MaterialTheme.colorScheme.error,
                    compact = true,
                )
            }
        } else {
            LazyColumn(
                modifier = Modifier.fillMaxSize(),
                contentPadding = PaddingValues(16.dp),
                verticalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                workspace?.hostedPull()?.let { pr ->
                    item { TextButton(onClick = { onOpenPull(pr) }) { Text("Open pull request #${pr.number}") } }
                }
                fun addChecks() {
                    checks?.checks?.takeIf { it.isNotEmpty() }?.let { list ->
                        item { Text("Pull Request Checks", style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.primary) }
                        items(list) { check ->
                            Card(colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerLow)) {
                                Row(
                                    modifier = Modifier.fillMaxWidth().padding(12.dp),
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                                ) {
                                    val icon = when {
                                        check.failed -> Icons.Default.Error
                                        check.passed -> Icons.Default.CheckCircle
                                        else -> Icons.Default.Schedule
                                    }
                                    val tint = when {
                                        check.failed -> SheprdColors.PrAttention
                                        check.passed -> SheprdColors.PrReady
                                        else -> SheprdColors.PrWaiting
                                    }
                                    Icon(icon, contentDescription = null, tint = tint)
                                    Column(Modifier.weight(1f)) {
                                        Text(check.name, style = MaterialTheme.typography.bodyMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                                        Text(check.state.wire, style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                                    }
                                    if (check.failed && check.job != null) {
                                        IconButton(onClick = { selectedJob = check.job }) {
                                            Icon(Icons.AutoMirrored.Filled.Send, contentDescription = "Preview failed check log")
                                        }
                                    }
                                    check.url?.let { url ->
                                        IconButton(onClick = { openWebLink(context, url, settings.linkOpening) }) {
                                            Icon(Icons.AutoMirrored.Filled.OpenInNew, contentDescription = "Open check")
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                if (!turnMode) addChecks()
                if (turnMode) {
                    item { ReviewTurnPicker(review) }
                }

                if (hasGit) {
                    gitChanges(git, workspace?.worktree?.label ?: workspace?.label ?: key.workspace, computer?.computer?.name.orEmpty(), onOpenPull)
                    if (git.status != null) return@LazyColumn
                }
                val allFiles = changes?.files.orEmpty()
                val tests = if (review != null) allFiles.filter { it.isTestFile } else emptyList()
                val files = if (review?.hideTests == true) allFiles.filterNot { it.isTestFile } else allFiles
                if (review != null && tests.isNotEmpty()) {
                    item {
                        ReviewFilter(review.hideTests, tests.size, tests.sumOf { review.count(it.path) },
                            files, changes?.total ?: allFiles.size) { review.hideTests = it }
                    }
                }
                if (allFiles.isEmpty()) {
                    item(key = "changes-empty") {
                        EmptyStateView(
                            title = if (turnMode) turn?.attribution ?: "Turn diff unavailable" else if (changeScope == ChangeScope.UNCOMMITTED) "Working tree is clean" else "No branch changes",
                            subtitle = if (turnMode) "Choose another response, Uncommitted or Branch." else if (changeScope == ChangeScope.UNCOMMITTED) {
                                "No modified or untracked files in this workspace right now."
                            } else {
                                "This branch has no diff against its base branch yet."
                            },
                            icon = Icons.Rounded.CheckCircleOutline,
                            accent = SheprdColors.PrReady,
                            compact = true,
                        )
                    }
                } else {
                    item {
                        val total = changes?.total ?: allFiles.size
                        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            Text(if (total == 1) "1 changed file" else "$total changed files", Modifier.weight(1f),
                                style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.primary)
                            if (review != null && total == allFiles.size && allFiles.all { it.added != null && it.removed != null }) {
                                Text("+${allFiles.sumOf { it.added ?: 0 }}", color = SheprdColors.PrReady, style = MaterialTheme.typography.labelLarge)
                                Text("−${allFiles.sumOf { it.removed ?: 0 }}", color = SheprdColors.PrAttention, style = MaterialTheme.typography.labelLarge)
                            }
                        }
                    }

                    items(files, key = { it.path }) { file ->
                        Card(
                            modifier = Modifier.fillMaxWidth().clickable {
                                onOpenFile(file.path, changeScope)
                            },
                            colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerLow),
                        ) {
                            Row(modifier = Modifier.padding(12.dp), verticalAlignment = Alignment.CenterVertically) {
                                Column(Modifier.weight(1f)) {
                                    Text(file.path.substringAfterLast('/'), style = MaterialTheme.typography.titleSmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
                                    Text(file.path, style = MaterialTheme.typography.bodySmall.copy(fontFamily = FontFamily.Monospace), color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
                                }
                                Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                                    val notes = review?.count(file.path) ?: 0
                                    if (notes > 0) {
                                        Icon(Icons.Rounded.ChatBubbleOutline, "Comments", Modifier.size(16.dp), tint = MaterialTheme.colorScheme.primary)
                                        Text("$notes", color = MaterialTheme.colorScheme.primary)
                                    }
                                    val added = file.added ?: 0
                                    val removed = file.removed ?: 0
                                    if (added > 0) Text("+$added", color = SheprdColors.PrReady, style = MaterialTheme.typography.labelSmall.copy(fontFamily = FontFamily.Monospace))
                                    if (removed > 0) Text("-$removed", color = SheprdColors.PrAttention, style = MaterialTheme.typography.labelSmall.copy(fontFamily = FontFamily.Monospace))
                                    if (file.shown != org.sheprd.model.DiffShown.TEXT) {
                                        Text(file.shown.wire, color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.labelSmall)
                                    }
                                }
                            }
                        }
                    }
                }
                if (turnMode) addChecks()
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ComputerDetailScreen(
    onOpenChat: (PaneKey, String) -> Unit,
    fleet: FleetController,
    device: String,
    onBack: () -> Unit,
) {
    val state by fleet.state.collectAsState()
    val machine = state.machines.firstOrNull { it.computer.device == device }
    var tagInput by remember { mutableStateOf("") }

    Column(Modifier.fillMaxSize()) {
        TopAppBar(
            title = { Text(machine?.computer?.name ?: "Computer") },
            navigationIcon = { IconButton(onClick = onBack) { Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = "Back") } },
        )
        if (machine == null) return
        val pc = machine.computer

        LazyColumn(
            modifier = Modifier.fillMaxSize(),
            contentPadding = PaddingValues(16.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            item {
                Card(colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerLow)) {
                    Column(Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
                            Text("Connection", style = MaterialTheme.typography.titleSmall)
                            MachineStatusBadge(machine.presentedStatus, machine.home?.waiting ?: 0)
                        }
                        Text("CA Fingerprint: ${pc.fingerprint.short}", style = MaterialTheme.typography.bodySmall.copy(fontFamily = FontFamily.Monospace))
                        machine.activeOrigin?.let { Text("Active route: $it", style = MaterialTheme.typography.bodySmall) }
                        machine.home?.version?.let { Text("Sheprd version: $it", style = MaterialTheme.typography.bodySmall) }
                        machine.home?.load?.let { load ->
                            Row(horizontalArrangement = Arrangement.spacedBy(16.dp)) {
                                LoadGauge("CPU", load.cpu)
                                LoadGauge("MEM", load.memory)
                            }
                        }
                    }
                }
            }
            item { ComputerAddressesCard(fleet, machine) }
            item { BotsEntry(fleet, device, onOpenChat) }
            item { org.sheprd.remote.ui.chat.ComputerOutbox(fleet, pc) }
            item {
                ComputerAgentsCard(
                    fleet = fleet,
                    device = pc.device,
                    computerName = pc.name,
                    online = machine.status == org.sheprd.remote.data.MachineLinkState.ONLINE,
                )
            }
            item {
                Card(colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerLow)) {
                    ListItem(
                        headlineContent = { Text("Hold Alerts at Desk") },
                        supportingContent = { Text("Uses Bluetooth presence to pause phone notifications while near this computer.") },
                        trailingContent = {
                            Switch(
                                checked = pc.presence,
                                onCheckedChange = { on -> fleet.updateComputer(pc.device) { it.copy(presence = on) } },
                            )
                        },
                    )
                }
            }
            item {
                Card(colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerLow)) {
                    ListItem(
                        headlineContent = { Text("Let Agents Drive This Phone") },
                        supportingContent = { Text("Agents on ${pc.name} can see how this phone reaches your computers, retry them, and open a computer's page.") },
                        trailingContent = {
                            Switch(checked = !pc.agentsOff, onCheckedChange = { on -> fleet.setAgentsAllowed(pc.device, on) })
                        },
                    )
                }
            }
            item {
                Card(colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerLow)) {
                    Column(Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        Text("Tags", style = MaterialTheme.typography.titleSmall)
                        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            OutlinedTextField(
                                value = tagInput,
                                onValueChange = { tagInput = it },
                                label = { Text("Add tag") },
                                singleLine = true,
                                modifier = Modifier.weight(1f),
                            )
                            FilledTonalButton(
                                enabled = tagInput.isNotBlank(),
                                onClick = {
                                    val clean = org.sheprd.model.ComputerTags.normalize(tagInput)
                                    if (clean.isNotEmpty()) {
                                        fleet.updateComputer(pc.device) { it.copy(tags = (it.tags + clean).distinct()) }
                                        tagInput = ""
                                    }
                                },
                            ) { Text("Add") }
                        }
                        Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                            pc.tags.forEach { t ->
                                Box(Modifier.clickable { fleet.updateComputer(pc.device) { it.copy(tags = it.tags - t) } }) {
                                    TagPill("$t ×")
                                }
                            }
                        }
                    }
                }
            }
            item {
                Button(
                    onClick = { org.sheprd.remote.ui.chat.ChatDrafts.forgetContext(pc.device); fleet.forgetComputer(pc); onBack() },
                    colors = ButtonDefaults.buttonColors(containerColor = MaterialTheme.colorScheme.error),
                    modifier = Modifier.fillMaxWidth(),
                ) { Text("Forget ${pc.name}") }
            }
        }
    }
}
