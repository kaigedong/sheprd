package org.sheprd.remote.ui.workspaces

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.filled.Bolt
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.ChevronRight
import androidx.compose.material.icons.filled.Computer
import androidx.compose.material.icons.filled.CreateNewFolder
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.Dns
import androidx.compose.material.icons.filled.ExpandLess
import androidx.compose.material.icons.filled.ExpandMore
import androidx.compose.material.icons.filled.Info
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material.icons.filled.NotificationsPaused
import androidx.compose.material.icons.filled.Search
import androidx.compose.material.icons.filled.UnfoldLess
import androidx.compose.material.icons.filled.UnfoldMore
import androidx.compose.material.icons.rounded.FolderOpen
import androidx.compose.material.icons.rounded.Layers
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.material3.pulltorefresh.rememberPullToRefreshState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.sheprd.fleetlog.HostLink
import org.sheprd.fleetlog.HostState
import org.sheprd.model.Computer
import org.sheprd.model.ComputerTags
import org.sheprd.model.Home
import org.sheprd.model.WorkspaceKey
import org.sheprd.model.branchMatches
import org.sheprd.model.sessionGroups
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.data.HostLinksCoordinator
import org.sheprd.remote.data.MachineState
import org.sheprd.remote.ui.account.LocalTabChrome
import org.sheprd.remote.ui.account.TabAccountButton
import org.sheprd.remote.ui.components.FleetOfferCard
import org.sheprd.remote.ui.components.EmptyStateView
import org.sheprd.remote.ui.components.LoadGauge
import org.sheprd.remote.ui.components.MachineStatusBadge
import org.sheprd.remote.ui.components.ScrollToTopEffect
import org.sheprd.remote.ui.components.ScrollToTopFab
import org.sheprd.remote.ui.components.shouldShowOfferCard
import org.sheprd.remote.ui.design.PullRequestPill
import org.sheprd.remote.ui.design.RepositoryAvatar
import org.sheprd.remote.ui.design.SearchPill
import org.sheprd.remote.ui.design.SearchPillButton
import org.sheprd.remote.ui.design.TabHeader
import org.sheprd.remote.ui.design.TagPill
import org.sheprd.remote.ui.design.UncommittedMark
import org.sheprd.remote.ui.design.UnopenedPrPill
import org.sheprd.remote.ui.design.WorkspaceMark

private val CardTopShape = RoundedCornerShape(topStart = 24.dp, topEnd = 24.dp)
private val CardBottomShape = RoundedCornerShape(bottomStart = 24.dp, bottomEnd = 24.dp)
private val CardFullShape = RoundedCornerShape(24.dp)

@Immutable
private sealed class WorkspaceListItem {
    abstract val key: String
    abstract val contentType: String

    data class MachineHeader(
        val machine: MachineState,
        val collapsed: Boolean,
        val isSingle: Boolean,
    ) : WorkspaceListItem() {
        override val key: String = "m:${machine.computer.device}"
        override val contentType: String = "machine_header"
    }

    data class EmptyMachine(
        val device: String,
        val message: String,
        val hint: String? = null,
        val action: EmptyMachineAction? = null,
        val isLastInCard: Boolean = true,
    ) : WorkspaceListItem() {
        override val key: String = "empty:$device"
        override val contentType: String = "empty_machine"
    }

    data class HostHeader(
        val device: String,
    ) : WorkspaceListItem() {
        override val key: String = "hosts_hdr:$device"
        override val contentType: String = "host_header"
    }

    data class HostOfferRow(
        val device: String,
        val link: HostLink,
        val posting: Boolean,
        val isLastInCard: Boolean,
    ) : WorkspaceListItem() {
        override val key: String = "host:$device:${link.host}"
        override val contentType: String = "host_row"
    }

    data class SessionHeader(
        val device: String,
        val name: String,
    ) : WorkspaceListItem() {
        override val key: String = "sess:$device:$name"
        override val contentType: String = "session_header"
    }

    data class RepoHeader(
        val device: String,
        val repoId: String,
        val label: String,
        val ownCwd: String?,
    ) : WorkspaceListItem() {
        override val key: String = "repo:$device:$repoId"
        override val contentType: String = "repo_header"
    }

    data class WorkspaceRow(
        val device: String,
        val workspace: Home.Workspace,
        val repoLabel: String,
        val isLastInCard: Boolean,
    ) : WorkspaceListItem() {
        override val key: String = "ws:$device:${workspace.id}"
        override val contentType: String = "workspace_row"
    }

    data class CardGap(val device: String) : WorkspaceListItem() {
        override val key: String = "gap:$device"
        override val contentType: String = "card_gap"
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun WorkspacesScreen(
    fleet: FleetController,
    scrollToTopTrigger: Int = 0,
    deploying: DeployingServerRow? = null,
    onOpenDeployServer: () -> Unit = {},
    onDismissFailedDeploy: () -> Unit = {},
    onOpenWorkspace: (WorkspaceKey) -> Unit,
    onOpenComputer: (String) -> Unit,
    onOpenAutomations: (String) -> Unit,
    onNewProject: (String) -> Unit,
    onNewWorkspace: (String?, String?) -> Unit,
) {
    val state by fleet.state.collectAsState()
    val scope = rememberCoroutineScope()
    val listState = rememberLazyListState()
    ScrollToTopEffect(trigger = scrollToTopTrigger, listState = listState)
    // Saved, so the search and tag filter come back after a pushed screen or a rotation.
    var query by rememberSaveable { mutableStateOf("") }
    var selectedTag by rememberSaveable { mutableStateOf<String?>(null) }
    val settings by fleet.settings.collectAsState()
    // Local copy so a tap folds at once; persisted so folds survive leaving the tab or app.
    // Each tap saves only its own change onto the latest stored set, and saved values are
    // adopted only once no write is pending, so an older save never undoes a newer tap.
    var collapsed by remember { mutableStateOf(settings.collapsedComputers) }
    var pendingFoldWrites by remember { mutableIntStateOf(0) }
    LaunchedEffect(settings.collapsedComputers, pendingFoldWrites) {
        if (pendingFoldWrites == 0) collapsed = settings.collapsedComputers
    }
    fun setFolded(devices: Set<String>, fold: Boolean) {
        collapsed = if (fold) collapsed + devices else collapsed - devices
        pendingFoldWrites++
        scope.launch {
            try {
                // Finish the save even if the person leaves the tab right after tapping.
                withContext(NonCancellable) {
                    fleet.repository.updateSettings {
                        val saved = it.collapsedComputers
                        it.copy(collapsedComputers = if (fold) saved + devices else saved - devices)
                    }
                }
            } finally {
                pendingFoldWrites--
            }
        }
    }
    var forgetting by remember { mutableStateOf<Computer?>(null) }
    var refreshing by remember { mutableStateOf(false) }

    val allTags = remember(state.machines) { ComputerTags.all(state.machines.map { it.computer }) }
    // A computer added while a tag hides it, like a server that just deployed, drops the filter.
    var seenDevices by remember { mutableStateOf(state.machines.map { it.computer.device }.toSet()) }
    LaunchedEffect(state.machines) {
        if (tagHidesNewComputer(selectedTag, seenDevices, state.machines)) selectedTag = null
        seenDevices = state.machines.map { it.computer.device }.toSet()
    }
    val machines = remember(state.machines, selectedTag) {
        if (selectedTag == null) state.machines
        else state.machines.filter { selectedTag in it.computer.tags }
    }

    val allCollapsed = machines.isNotEmpty() && machines.all { it.computer.device in collapsed }

    // Flatten computer -> session -> repo -> workspace (+ vouched hosts) hierarchy so LazyColumn
    // virtualizes every single row instead of composing all 50+ workspaces in one giant Card.
    val flatItems = remember(machines, collapsed, query, state.hostLinksByDevice, state.postingHosts) {
        val q = query.trim().lowercase()
        buildList {
            for (machine in machines) {
                val device = machine.computer.device
                val isCollapsed = q.isEmpty() && device in collapsed
                if (isCollapsed) {
                    add(WorkspaceListItem.MachineHeader(machine, collapsed = true, isSingle = true))
                    add(WorkspaceListItem.CardGap(device))
                    continue
                }

                val groups = machine.home?.sessionGroups().orEmpty()
                val body = mutableListOf<WorkspaceListItem>()
                for (sessionGroup in groups) {
                    var emittedSessionHeader = false
                    for (repo in sessionGroup.repositories) {
                        val matchingWs = if (q.isEmpty()) {
                            repo.workspaces
                        } else {
                            repo.workspaces.filter {
                                q in it.label.lowercase() ||
                                    it.branchMatches(q) ||
                                    q in repo.label.lowercase()
                            }
                        }
                        if (matchingWs.isEmpty()) continue
                        if (sessionGroup.name != null && !emittedSessionHeader) {
                            body.add(WorkspaceListItem.SessionHeader(device, sessionGroup.name!!))
                            emittedSessionHeader = true
                        }
                        body.add(
                            WorkspaceListItem.RepoHeader(
                                device = device,
                                repoId = "${sessionGroup.name.orEmpty()}:${repo.key}",
                                label = repo.label,
                                ownCwd = repo.ownCheckout?.cwd,
                            ),
                        )
                        for (ws in matchingWs) {
                            body.add(
                                WorkspaceListItem.WorkspaceRow(
                                    device = device,
                                    workspace = ws,
                                    repoLabel = repo.label,
                                    isLastInCard = false,
                                ),
                            )
                        }
                    }
                }

                val hostOffers = if (q.isEmpty()) state.hostLinksByDevice[device].orEmpty() else emptyList()
                add(WorkspaceListItem.MachineHeader(machine, collapsed = false, isSingle = false))
                val status = EmptyMachineStatus.of(machine)
                val emptyRow = WorkspaceListItem.EmptyMachine(
                    device = device,
                    message = status.title,
                    hint = status.subtitle,
                    action = status.action,
                    isLastInCard = false,
                )
                if (body.isEmpty() && hostOffers.isEmpty()) {
                    add(
                        if (q.isNotEmpty() && groups.isNotEmpty()) {
                            WorkspaceListItem.EmptyMachine(device = device, message = "No matching workspaces.")
                        } else {
                            emptyRow.copy(isLastInCard = true)
                        },
                    )
                } else {
                    if (body.isEmpty()) {
                        body.add(emptyRow)
                    }
                    if (hostOffers.isNotEmpty()) {
                        body.add(WorkspaceListItem.HostHeader(device))
                        for (link in hostOffers) {
                            val posting = HostLinksCoordinator.postingKey(device, link.host) in state.postingHosts
                            body.add(
                                WorkspaceListItem.HostOfferRow(
                                    device = device,
                                    link = link,
                                    posting = posting,
                                    isLastInCard = false,
                                ),
                            )
                        }
                    }
                    val lastIdx = body.lastIndex
                    when (val last = body[lastIdx]) {
                        is WorkspaceListItem.WorkspaceRow -> body[lastIdx] = last.copy(isLastInCard = true)
                        is WorkspaceListItem.HostOfferRow -> body[lastIdx] = last.copy(isLastInCard = true)
                        is WorkspaceListItem.EmptyMachine -> body[lastIdx] = last.copy(isLastInCard = true)
                        else -> Unit
                    }
                    addAll(body)
                }
                add(WorkspaceListItem.CardGap(device))
            }
        }
    }

    Column(modifier = Modifier.fillMaxSize()) {
        // Search pill (with Collapse/Expand All), then the account (or New Workspace, beside the rail)
        TabHeader {
            SearchPill(
                query = query,
                onQueryChange = { query = it },
                placeholder = "Search workspaces",
                modifier = Modifier.weight(1f).padding(horizontal = 8.dp),
            ) {
                if (query.isEmpty() && machines.isNotEmpty()) {
                    SearchPillButton(
                        onClick = {
                            setFolded(machines.mapTo(mutableSetOf()) { it.computer.device }, fold = !allCollapsed)
                        },
                    ) {
                        Icon(
                            imageVector = if (allCollapsed) Icons.Default.UnfoldMore else Icons.Default.UnfoldLess,
                            contentDescription = if (allCollapsed) "Expand all computers" else "Collapse all computers",
                        )
                    }
                }
            }
            if (!LocalTabChrome.current.floats) {
                IconButton(onClick = { onNewWorkspace(null, null) }, enabled = state.machines.isNotEmpty()) {
                    Icon(Icons.Default.Add, contentDescription = "New Workspace")
                }
            }
            TabAccountButton()
        }

        val cardBg = MaterialTheme.colorScheme.surfaceContainer
        val pullState = rememberPullToRefreshState()

        PullToRefreshBox(
            isRefreshing = refreshing,
            state = pullState,
            onRefresh = {
                refreshing = true
                fleet.refreshAll()
                scope.launch {
                    delay(650)
                    refreshing = false
                }
            },
            modifier = Modifier.fillMaxSize().clipToBounds(),
        ) {
            LazyColumn(
                state = listState,
                modifier = Modifier
                    .fillMaxSize()
                    .graphicsLayer {
                        val pull = if (refreshing) 1f else pullState.distanceFraction.coerceIn(0f, 1.25f)
                        translationY = pull * 64.dp.toPx()
                    },
                contentPadding = PaddingValues(start = 16.dp, end = 16.dp, top = 4.dp, bottom = 8.dp + LocalTabChrome.current.bottomInset),
            ) {

                if (query.isEmpty() && state.fleetStatus.shouldShowOfferCard(state.demoMode)) {
                    item(key = "ws-fleet-offer", contentType = "fleet_offer") {
                        FleetOfferCard(
                            status = state.fleetStatus,
                            onJoin = { fleet.joinFleet() },
                            onCancelJoin = { fleet.cancelFleetJoin() },
                            onAddHosts = { fleet.linkFleetHosts() },
                            onDismiss = { fleet.dismissFleetOffer() },
                            modifier = Modifier.padding(bottom = 12.dp),
                        )
                    }
                }

                if (allTags.isNotEmpty()) {
                    item(key = "ws-tags", contentType = "tags") {
                        LazyRow(
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                            modifier = Modifier.fillMaxWidth().padding(bottom = 10.dp),
                        ) {
                            item(key = "tag-all") {
                                FilterChip(selected = selectedTag == null, onClick = { selectedTag = null }, label = { Text("All") })
                            }
                            items(allTags, key = { it }) { tag ->
                                FilterChip(
                                    selected = selectedTag == tag,
                                    onClick = { selectedTag = if (selectedTag == tag) null else tag },
                                    label = { Text(tag) },
                                )
                            }
                        }
                    }
                }

                val shownDeploy = deploying.takeIf { query.isEmpty() }
                if (shownDeploy != null) {
                    item(key = "ws-deploying", contentType = "deploying_server") {
                        DeployingServerCard(
                            row = shownDeploy,
                            onOpen = onOpenDeployServer,
                            onDismiss = onDismissFailedDeploy,
                            modifier = Modifier.padding(bottom = 12.dp),
                        )
                    }
                }

                if (flatItems.isEmpty() && shownDeploy == null) {
                    item(key = "ws-empty-all", contentType = "empty_all") {
                        EmptyStateView(
                            title = if (selectedTag != null) "No computers with \"$selectedTag\"" else "No workspaces yet",
                            subtitle = if (selectedTag != null) {
                                "Try switching back to All tags to see your other computers."
                            } else {
                                "Workspaces open in Sheprd on your paired computers will appear here."
                            },
                            icon = Icons.Rounded.Layers,
                            accent = MaterialTheme.colorScheme.primary,
                            primaryActionLabel = if (selectedTag != null) "Show All" else null,
                            onPrimaryAction = if (selectedTag != null) {
                                { selectedTag = null }
                            } else null,
                            prominentPrimary = false,
                            compact = true,
                        )
                    }
                }

                items(
                    items = flatItems,
                    key = { it.key },
                    contentType = { it.contentType },
                ) { row ->
                    when (row) {
                        is WorkspaceListItem.MachineHeader -> {
                            val dev = row.machine.computer.device
                            MachineHeaderItem(
                                machine = row.machine,
                                collapsed = row.collapsed,
                                isSingle = row.isSingle,
                                cardBg = cardBg,
                                onToggleCollapse = {
                                    setFolded(setOf(dev), fold = !row.collapsed)
                                },
                                onOpenComputer = { onOpenComputer(dev) },
                                onOpenAutomations = { onOpenAutomations(dev) },
                                onNewProject = { onNewProject(dev) },
                                onTogglePresence = {
                                    fleet.updateComputer(dev) { it.copy(presence = !it.presence) }
                                },
                                onForget = { forgetting = row.machine.computer },
                            )
                        }

                        is WorkspaceListItem.EmptyMachine -> {
                            val shape = if (row.isLastInCard) CardBottomShape else RectangleShape
                            val onTap: (() -> Unit)? = row.action?.let { action ->
                                {
                                    when (action) {
                                        EmptyMachineAction.NEW_WORKSPACE -> onNewWorkspace(row.device, null)
                                        EmptyMachineAction.OPEN_DETAILS -> onOpenComputer(row.device)
                                    }
                                }
                            }
                            Row(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .clip(shape)
                                    .background(cardBg)
                                    .then(if (onTap != null) Modifier.clickable(onClick = onTap) else Modifier)
                                    .padding(
                                        start = 14.dp,
                                        end = 14.dp,
                                        bottom = if (row.isLastInCard) 16.dp else 8.dp,
                                        top = 6.dp,
                                    ),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(10.dp),
                            ) {
                                Icon(
                                    imageVector = Icons.Rounded.FolderOpen,
                                    contentDescription = null,
                                    tint = MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.7f),
                                    modifier = Modifier.size(18.dp),
                                )
                                Column(Modifier.weight(1f)) {
                                    Text(
                                        row.message,
                                        style = MaterialTheme.typography.bodySmall,
                                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    )
                                    row.hint?.let {
                                        Text(
                                            it,
                                            style = MaterialTheme.typography.labelSmall,
                                            color = MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.7f),
                                            maxLines = 2,
                                            overflow = TextOverflow.Ellipsis,
                                        )
                                    }
                                }
                                if (onTap != null) {
                                    Icon(
                                        Icons.Default.ChevronRight,
                                        contentDescription = null,
                                        tint = MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.7f),
                                    )
                                }
                            }
                        }

                        is WorkspaceListItem.HostHeader -> {
                            Column(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .background(cardBg)
                                    .padding(horizontal = 14.dp),
                            ) {
                                HorizontalDivider(
                                    color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.5f),
                                    modifier = Modifier.padding(top = 8.dp, bottom = 6.dp),
                                )
                                Text(
                                    "Other computers",
                                    style = MaterialTheme.typography.labelMedium,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                )
                            }
                        }

                        is WorkspaceListItem.HostOfferRow -> {
                            val shape = if (row.isLastInCard) CardBottomShape else RectangleShape
                            val link = row.link
                            val inFlight = row.posting || link.state is HostState.Asking || link.state is HostState.Pending || link.state is HostState.Allowed
                            Row(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .clip(shape)
                                    .background(cardBg)
                                    .padding(
                                        start = 14.dp,
                                        end = 14.dp,
                                        top = 6.dp,
                                        bottom = if (row.isLastInCard) 14.dp else 6.dp,
                                    ),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(10.dp),
                            ) {
                                Icon(
                                    Icons.Default.Computer,
                                    contentDescription = null,
                                    tint = MaterialTheme.colorScheme.onSurfaceVariant,
                                    modifier = Modifier.size(18.dp),
                                )
                                Column(modifier = Modifier.weight(1f)) {
                                    Text(
                                        link.name,
                                        style = MaterialTheme.typography.bodyMedium.copy(fontWeight = FontWeight.Medium),
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                    Text(
                                        link.state.summary,
                                        style = MaterialTheme.typography.labelSmall,
                                        color = if (link.state is HostState.Failed) MaterialTheme.colorScheme.error
                                        else MaterialTheme.colorScheme.onSurfaceVariant,
                                        maxLines = 2,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                }
                                if (inFlight) {
                                    CircularProgressIndicator(
                                        modifier = Modifier.size(18.dp),
                                        strokeWidth = 2.dp,
                                    )
                                } else {
                                    FilledTonalButton(
                                        onClick = { fleet.pairVouchedHost(row.device, link.host) },
                                        contentPadding = PaddingValues(horizontal = 12.dp, vertical = 4.dp),
                                        shape = RoundedCornerShape(10.dp),
                                    ) {
                                        Text(
                                            if (link.state is HostState.Failed) "Retry" else "Pair",
                                            style = MaterialTheme.typography.labelMedium,
                                        )
                                    }
                                }
                            }
                        }

                        is WorkspaceListItem.SessionHeader -> {
                            Box(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .background(cardBg)
                                    .padding(horizontal = 14.dp, vertical = 6.dp),
                            ) {
                                Text(
                                    "Session: ${row.name}",
                                    style = MaterialTheme.typography.labelMedium,
                                    color = MaterialTheme.colorScheme.primary,
                                )
                            }
                        }

                        is WorkspaceListItem.RepoHeader -> {
                            Column(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .background(cardBg)
                                    .padding(horizontal = 14.dp),
                            ) {
                                HorizontalDivider(
                                    color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.5f),
                                    modifier = Modifier.padding(top = 6.dp, bottom = 8.dp),
                                )
                                Row(
                                    modifier = Modifier.fillMaxWidth(),
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                                ) {
                                    RepositoryAvatar(row.label, size = 22.dp)
                                    Text(
                                        row.label,
                                        style = MaterialTheme.typography.titleSmall,
                                        modifier = Modifier.weight(1f),
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                    row.ownCwd?.let { cwd ->
                                        IconButton(onClick = { onNewWorkspace(row.device, cwd) }, modifier = Modifier.size(28.dp)) {
                                            Icon(Icons.Default.Add, contentDescription = "New worktree", modifier = Modifier.size(18.dp))
                                        }
                                    }
                                }
                            }
                        }

                        is WorkspaceListItem.WorkspaceRow -> {
                            val shape = if (row.isLastInCard) CardBottomShape else RectangleShape
                            Box(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .clip(shape)
                                    .background(cardBg)
                                    .padding(
                                        start = 14.dp,
                                        end = 14.dp,
                                        bottom = if (row.isLastInCard) 12.dp else 0.dp,
                                    ),
                            ) {
                                WorkspaceRowItem(
                                    ws = row.workspace,
                                    repoLabel = row.repoLabel,
                                    onClick = { onOpenWorkspace(WorkspaceKey(row.device, row.workspace.id)) },
                                )
                            }
                        }

                        is WorkspaceListItem.CardGap -> Spacer(Modifier.height(14.dp))
                    }
                }
                item(key = "bottom_spacer", contentType = "spacer") { Spacer(Modifier.height(56.dp)) }
            }
            ScrollToTopFab(
                listState = listState,
                modifier = Modifier
                    .align(Alignment.BottomEnd)
                    .padding(end = 16.dp, bottom = 16.dp + LocalTabChrome.current.bottomInset),
            )
        }
    }

    forgetting?.let { pc ->
        AlertDialog(
            onDismissRequest = { forgetting = null },
            title = { Text("Forget ${pc.name}?") },
            text = { Text("Removes this computer and its device key from this Android phone. Running daemons and terminals stay untouched.") },
            confirmButton = {
                TextButton(onClick = { org.sheprd.remote.ui.chat.ChatDrafts.forgetContext(pc.device); fleet.forgetComputer(pc); forgetting = null }) {
                    Text("Forget", color = MaterialTheme.colorScheme.error)
                }
            },
            dismissButton = { TextButton(onClick = { forgetting = null }) { Text("Cancel") } },
        )
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun MachineHeaderItem(
    machine: MachineState,
    collapsed: Boolean,
    isSingle: Boolean,
    cardBg: androidx.compose.ui.graphics.Color,
    onToggleCollapse: () -> Unit,
    onOpenComputer: () -> Unit,
    onOpenAutomations: () -> Unit,
    onNewProject: () -> Unit,
    onTogglePresence: () -> Unit,
    onForget: () -> Unit,
) {
    var menuOpen by remember { mutableStateOf(false) }
    val shape = if (isSingle) CardFullShape else CardTopShape

    Column(
        modifier = Modifier
            .fillMaxWidth()
            .clip(shape)
            .background(cardBg)
            .padding(
                start = 14.dp,
                end = 14.dp,
                top = 14.dp,
                bottom = if (isSingle) 14.dp else 6.dp,
            ),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth().clickable(onClick = onToggleCollapse),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Icon(
                if (collapsed) Icons.Default.ExpandMore else Icons.Default.ExpandLess,
                contentDescription = null,
                tint = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            Icon(
                if (machine.computer.isServer) Icons.Default.Dns else Icons.Default.Computer,
                contentDescription = null,
                modifier = Modifier.size(20.dp),
            )
            Text(
                machine.computer.name,
                style = MaterialTheme.typography.titleMedium.copy(fontWeight = FontWeight.SemiBold),
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f),
            )
            MachineStatusBadge(machine.presentedStatus, machine.home?.waiting ?: 0)
            Box {
                IconButton(onClick = { menuOpen = true }, modifier = Modifier.size(32.dp)) {
                    Icon(Icons.Default.MoreVert, contentDescription = "Computer actions")
                }
                DropdownMenu(expanded = menuOpen, onDismissRequest = { menuOpen = false }) {
                    DropdownMenuItem(
                        text = { Text("New Project…") },
                        leadingIcon = { Icon(Icons.Default.CreateNewFolder, contentDescription = null) },
                        onClick = { menuOpen = false; onNewProject() },
                    )
                    DropdownMenuItem(
                        text = { Text("Automations") },
                        leadingIcon = { Icon(Icons.Default.Bolt, contentDescription = null) },
                        onClick = { menuOpen = false; onOpenAutomations() },
                    )
                    DropdownMenuItem(
                        text = { Text(if (machine.computer.presence) "Desk Presence: On" else "Hold Alerts at Desk") },
                        leadingIcon = { Icon(Icons.Default.NotificationsPaused, contentDescription = null) },
                        onClick = { menuOpen = false; onTogglePresence() },
                    )
                    DropdownMenuItem(
                        text = { Text("Computer Details") },
                        leadingIcon = { Icon(Icons.Default.Info, contentDescription = null) },
                        onClick = { menuOpen = false; onOpenComputer() },
                    )
                    DropdownMenuItem(
                        text = { Text("Forget ${machine.computer.name}", color = MaterialTheme.colorScheme.error) },
                        leadingIcon = { Icon(Icons.Default.Delete, contentDescription = null, tint = MaterialTheme.colorScheme.error) },
                        onClick = { menuOpen = false; onForget() },
                    )
                }
            }
        }

        val workspaceCount = machine.home?.workspaces?.size ?: 0
        val load = machine.home?.load
        if (load != null || (collapsed && workspaceCount > 0)) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(16.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                if (load != null) {
                    LoadGauge("CPU", load.cpu)
                    LoadGauge("MEM", load.memory)
                }
                if (collapsed && workspaceCount > 0) {
                    Spacer(Modifier.weight(1f))
                    Text(
                        if (workspaceCount == 1) "1 workspace" else "$workspaceCount workspaces",
                        style = MaterialTheme.typography.labelSmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
        }

        if (machine.computer.tags.isNotEmpty()) {
            FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                machine.computer.tags.forEach { TagPill(it) }
            }
        }
    }
}

@Composable
internal fun WorkspaceRowItem(
    ws: Home.Workspace,
    repoLabel: String,
    selected: Boolean = false,
    onClick: () -> Unit,
) {
    val showBranch = ws.worktree?.linked != true && ws.label == repoLabel && ws.branch != null
    val subtitle = remember(ws.chats, ws.terminals) {
        val agentsCount = ws.chats.size + ws.terminals.count { it.agent != null }
        val shellsCount = ws.terminals.count { it.agent == null }
        if (agentsCount == 0 && shellsCount == 0) null
        else buildString {
            if (agentsCount > 0) append(if (agentsCount == 1) "1 agent" else "$agentsCount agents")
            if (agentsCount > 0 && shellsCount > 0) append(" · ")
            if (shellsCount > 0) append(if (shellsCount == 1) "1 terminal" else "$shellsCount terminals")
        }
    }

    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clickable(onClick = onClick)
            .padding(vertical = 8.dp, horizontal = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        WorkspaceMark(ws)
        if (selected) Icon(Icons.Default.Check, contentDescription = "Current workspace")
        Column(modifier = Modifier.weight(1f)) {
            Text(
                text = if (showBranch) ws.branch!! else ws.label,
                style = MaterialTheme.typography.bodyMedium.copy(
                    fontFamily = if (showBranch) FontFamily.Monospace else FontFamily.Default,
                    fontWeight = FontWeight.Medium,
                ),
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            if (subtitle != null) {
                Text(
                    subtitle,
                    style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
        if (ws.uncommitted == true) UncommittedMark()
        ws.pullRequest?.let { PullRequestPill(it) }
            ?: ws.unopenedCommits?.takeIf { it > 0 }?.let { UnopenedPrPill(it) }
    }
}
