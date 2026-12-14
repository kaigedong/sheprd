package org.sheprd.remote.ui.home

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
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
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Computer
import androidx.compose.material.icons.filled.DoneAll
import androidx.compose.material.icons.filled.Folder
import androidx.compose.material.icons.filled.GraphicEq
import androidx.compose.material.icons.filled.MarkChatUnread
import androidx.compose.material.icons.filled.QrCodeScanner
import androidx.compose.material.icons.filled.UnfoldLess
import androidx.compose.material.icons.filled.UnfoldMore
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.ChatBubbleOutline
import androidx.compose.material.icons.rounded.FilterList
import androidx.compose.material.icons.rounded.SwapVert
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.material3.pulltorefresh.rememberPullToRefreshState
import androidx.compose.runtime.Composable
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
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.fragment.app.FragmentActivity
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.serialization.Serializable
import kotlinx.serialization.builtins.SetSerializer
import kotlinx.serialization.builtins.nullable
import kotlinx.serialization.builtins.serializer
import org.sheprd.github.GitHubPullSummary
import org.sheprd.model.AgentSort
import org.sheprd.model.InboxFolder
import org.sheprd.model.inboxFolder
import org.sheprd.model.ChatCommand
import org.sheprd.model.ComputerTags
import org.sheprd.model.HomeRow
import org.sheprd.model.matchesAgentLabel
import org.sheprd.model.LibraryEntry
import org.sheprd.model.LibraryQuery
import org.sheprd.model.PaneKey
import org.sheprd.model.RowLines
import org.sheprd.model.RowText
import org.sheprd.model.WorkspaceKey
import org.sheprd.model.matchesSearch
import org.sheprd.model.sessionGroups
import org.sheprd.remote.SheprdApp
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.ui.account.LocalTabChrome
import org.sheprd.remote.ui.account.TabAccountButton
import org.sheprd.remote.ui.components.jsonSaver
import org.sheprd.remote.ui.components.openWebLink
import org.sheprd.remote.ui.components.EmptyStateView
import org.sheprd.remote.ui.components.FleetOfferCard
import org.sheprd.remote.ui.components.OnboardingEmptyView
import org.sheprd.remote.ui.components.ScrollToTopEffect
import org.sheprd.remote.ui.components.ScrollToTopFab
import org.sheprd.remote.ui.components.shouldShowOfferCard
import org.sheprd.remote.ui.design.AnswerCard
import org.sheprd.remote.ui.library.LibraryBrowse
import org.sheprd.remote.ui.library.LibraryViewer
import org.sheprd.remote.ui.library.libraryFound
import org.sheprd.remote.ui.library.open
import org.sheprd.remote.ui.library.rememberLibraryFound
import org.sheprd.remote.ui.design.EdgeIndexStrip
import org.sheprd.remote.ui.design.MorningBulb
import org.sheprd.remote.ui.design.SearchPill
import org.sheprd.remote.ui.design.TabHeader
import org.sheprd.remote.ui.design.Tokens

@Serializable
private sealed class AgentFilterScope {
    abstract val label: String

    @Serializable
    data class Repo(val repoKey: String, override val label: String) : AgentFilterScope()

    @Serializable
    data class Workspace(val device: String, val workspaceId: String, override val label: String) : AgentFilterScope()
}

private data class RepoFilterChoice(
    val key: String,
    val label: String,
    val workspaces: List<Triple<String, String, String>>, // (device, wsId, title)
)

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun HomeScreen(
    agentLabel: String?,
    onLabelChange: (String?) -> Unit,
    fleet: FleetController,
    activity: FragmentActivity?,
    scrollToTopTrigger: Int = 0,
    onOpenChat: (PaneKey, String) -> Unit,
    onOpenTerm: (PaneKey, String) -> Unit,
    onOpenWorkspace: (WorkspaceKey) -> Unit,
    onOpenLibrary: (LibraryQuery) -> Unit,
    onOpenPair: () -> Unit,
    onOpenDeployServer: () -> Unit,
    onOpenVoice: () -> Unit,
    onNewWorkspace: () -> Unit,
    onOpenPullRequest: (GitHubPullSummary) -> Unit,
    onSearch: (String) -> Unit,
    place: () -> String,
) {
    val manageLabels = rememberLabelEditor(fleet)
    val state by fleet.state.collectAsState()
    val settings by fleet.settings.collectAsState()
    val nearbyComputers by fleet.nearby.computers.collectAsState()
    val scope = rememberCoroutineScope()
    val listState = rememberLazyListState()
    val context = LocalContext.current
    val morning = remember(context) { SheprdApp.from(context).morning }
    val recap = rememberRecapRow(morning, state, fleet, onOpenPullRequest, place)
    val announcements = remember(context) { SheprdApp.from(context).announcements }
    LaunchedEffect(state.demoMode) { announcements.setDemo(state.demoMode) }
    val announcement = rememberShownAnnouncement(announcements)
    ScrollToTopEffect(trigger = scrollToTopTrigger, listState = listState)

    // Saved, so search, filters and folded sections come back after a pushed screen or a rotation.
    var query by rememberSaveable { mutableStateOf("") }
    // Search is open from its first tap until it is closed: the Library shows before anything is typed.
    var searching by rememberSaveable { mutableStateOf(false) }
    val focusManager = LocalFocusManager.current
    fun closeSearch() {
        focusManager.clearFocus()
        query = ""
        searching = false
    }
    val labelBar = rememberLazyListState()
    val filterLabel: (String) -> Unit = { name ->
        onLabelChange(name.takeUnless { it.lowercase() == agentLabel?.lowercase() })
    }
    // A workspace can open Home with a label while a saved search is still active.
    var shownLabel by rememberSaveable { mutableStateOf<String?>(null) }
    LaunchedEffect(agentLabel) {
        if (agentLabel != shownLabel) {
            shownLabel = agentLabel
            if (agentLabel != null) {
                if (searching) closeSearch()
                listState.requestScrollToItem(0)
                labelBar.requestScrollToItem(0)
            }
        }
    }
    BackHandler(enabled = searching) { closeSearch() }
    LaunchedEffect(searching, query) { onSearch(if (searching) query.trim() else "") }
    val found = rememberLibraryFound(fleet, if (searching) query else "")
    var openedItem by rememberSaveable(stateSaver = jsonSaver(LibraryEntry.serializer().nullable)) { mutableStateOf<LibraryEntry?>(null) }
    openedItem?.let { entry ->
        LibraryViewer(
            entry,
            found?.shown?.entries.orEmpty(),
            fleet,
            onOpenChat = { it.open(onOpenChat, onOpenTerm) },
            onDismiss = { openedItem = null },
        )
    }
    var selectedTag by rememberSaveable { mutableStateOf<String?>(null) }
    var selectedDevice by rememberSaveable { mutableStateOf<String?>(null) }
    val askAgent = rememberAskAgentOffer(fleet, state, query, selectedDevice, place)
    var selectedScope by rememberSaveable(stateSaver = jsonSaver(AgentFilterScope.serializer().nullable)) {
        mutableStateOf<AgentFilterScope?>(null)
    }
    var collapsedSections by rememberSaveable(stateSaver = jsonSaver(SetSerializer(String.serializer()))) {
        mutableStateOf(setOf<String>())
    }
    var showSortMenu by remember { mutableStateOf(false) }
    var closing by remember { mutableStateOf<CloseRequest?>(null) }
    closing?.let { request ->
        CloseAgentDialog(
            request = request,
            onConfirm = {
                fleet.closeAgent(request.key, request.wholeTab)
                closing = null
            },
            onDismiss = { closing = null },
        )
    }
    var showFilterMenu by remember { mutableStateOf(false) }
    var inbox by remember { mutableStateOf<InboxRequest?>(null) }
    var refreshing by remember { mutableStateOf(false) }

    val allTags = remember(state.machines) { ComputerTags.all(state.machines.map { it.computer }) }
    val repoChoices = remember(state.machines, selectedTag, selectedDevice) {
        val map = linkedMapOf<String, MutableList<Triple<String, String, String>>>()
        val labels = mutableMapOf<String, String>()
        for (m in state.machines) {
            if (selectedTag != null && selectedTag !in m.computer.tags) continue
            if (selectedDevice != null && m.computer.device != selectedDevice) continue
            for (group in m.home?.sessionGroups().orEmpty()) {
                for (repo in group.repositories) {
                    labels.putIfAbsent(repo.key, repo.label)
                    val list = map.getOrPut(repo.key) { mutableListOf() }
                    for (ws in repo.workspaces) {
                        list.add(Triple(m.computer.device, ws.id, ws.label))
                    }
                }
            }
        }
        map.entries.map { (k, wsList) -> RepoFilterChoice(k, labels[k] ?: k, wsList) }
    }

    val repoWorkspaceIds: Set<String>? = remember(state.machines, selectedScope) {
        val repoScope = selectedScope as? AgentFilterScope.Repo ?: return@remember null
        buildSet<String> {
            for (m in state.machines) {
                for (group in m.home?.sessionGroups().orEmpty()) {
                    for (repo in group.repositories) {
                        if (repo.key == repoScope.repoKey) {
                            for (ws in repo.workspaces) add("${m.computer.device}/${ws.id}")
                        }
                    }
                }
            }
        }
    }

    fun matchesFilters(device: String, tags: List<String>, workspaceId: String): Boolean {
        if (selectedTag != null && selectedTag !in tags) return false
        if (selectedDevice != null && device != selectedDevice) return false
        return when (val s = selectedScope) {
            null -> true
            is AgentFilterScope.Repo -> "${device}/${workspaceId}" in (repoWorkspaceIds ?: emptySet())
            is AgentFilterScope.Workspace -> device == s.device && workspaceId == s.workspaceId
        }
    }

    val scopedChats = remember(state.chatItems, selectedTag, selectedDevice, selectedScope, repoWorkspaceIds, query, agentLabel) {
        state.chatItems.filter { item ->
            matchesFilters(item.computer.device, item.computer.tags, item.workspace.id) &&
                item.workspace.matchesAgentLabel(agentLabel, item.chat.labels) && item.matchesSearch(query)
        }
    }
    val filteredChats = scopedChats.filter { it.inboxFolder == InboxFolder.ACTIVE && (!settings.unreadOnly || it.unread) }
    val filteredAgents = remember(state.agentTerminals, selectedTag, selectedDevice, selectedScope, repoWorkspaceIds, settings.unreadOnly, query, agentLabel) {
        state.agentTerminals.filter { item ->
            matchesFilters(item.computer.device, item.computer.tags, item.workspace.id) &&
                (!settings.unreadOnly || item.unread) &&
                item.workspace.matchesAgentLabel(agentLabel, item.agent?.labels) && item.matchesSearch(query)
        }
    }

    val sections = remember(settings.agentSort, filteredChats, filteredAgents) {
        AgentSort.organize(settings.agentSort, filteredChats, filteredAgents)
    }

    val unreadCount = remember(state.chatItems, state.agentTerminals) {
        state.chatItems.count { it.unread && it.inboxFolder == InboxFolder.ACTIVE } + state.agentTerminals.count { it.unread }
    }

    inbox?.let { request ->
        val groups = if (request.folder == InboxFolder.ACTIVE) {
            sections.filterNot { "${settings.agentSort.name}/${it.id}" in collapsedSections }
        } else {
            AgentSort.organize(settings.agentSort, scopedChats.filter { it.inboxFolder == request.folder }, emptyList())
        }
        InboxList(fleet, request, groups, onOpenChat) { inbox = null }
    }

    val hasActiveFilter = agentLabel != null || selectedTag != null || selectedDevice != null || selectedScope != null || settings.unreadOnly
    val allCollapsed = sections.size > 1 && sections.all { "${settings.agentSort.name}/${it.id}" in collapsedSections }

    Column(modifier = Modifier.fillMaxSize()) {
        // Compact title-free action bar: search pill (with Sort/Filter; Collapse lives in the Sort menu), then Voice and the account (or Add, beside the rail)
        TabHeader {
            if (state.hasComputers) {
                // Search pill holding the Sort and Filter menus (one row, like iOS .searchable)
                SearchPill(
                    query = query,
                    onQueryChange = { query = it },
                    modifier = Modifier.weight(1f).padding(horizontal = 8.dp),
                    placeholder = if (searching) "Agents, media, links" else "Search",
                    onFocused = { searching = true },
                ) {
                    // They act on the agents, which the Library takes the place of until something is typed.
                    if (searching && query.isBlank()) return@SearchPill
                    // Sort menu (iOS AgentSortMenu — distinct vertical arrows vs FilterList bars)
                    Box {
                        IconButton(onClick = { showSortMenu = true }, modifier = Modifier.size(36.dp)) {
                            Icon(Icons.Rounded.SwapVert, contentDescription = "Sort agents")
                        }
                        DropdownMenu(expanded = showSortMenu, onDismissRequest = { showSortMenu = false }) {
                            AgentSort.entries.forEach { sort ->
                                DropdownMenuItem(
                                    text = { Text(sort.label, fontWeight = if (sort == settings.agentSort) FontWeight.Bold else null) },
                                    trailingIcon = {
                                        if (sort == settings.agentSort) Icon(Icons.Default.Check, contentDescription = null, modifier = Modifier.size(16.dp))
                                    },
                                    onClick = {
                                        showSortMenu = false
                                        scope.launch { fleet.repository.updateSettings { it.copy(agentSort = sort) } }
                                    },
                                )
                            }
                            // Collapse/Expand lives here, not in the bar, so narrow phones keep room to search.
                            if (sections.size > 1 && query.isEmpty()) {
                                HorizontalDivider()
                                DropdownMenuItem(
                                    text = { Text(if (allCollapsed) "Expand All Sections" else "Collapse All Sections") },
                                    leadingIcon = {
                                        Icon(
                                            if (allCollapsed) Icons.Default.UnfoldMore else Icons.Default.UnfoldLess,
                                            contentDescription = null,
                                            modifier = Modifier.size(18.dp),
                                        )
                                    },
                                    onClick = {
                                        showSortMenu = false
                                        val keys = sections.map { "${settings.agentSort.name}/${it.id}" }
                                        collapsedSections = if (allCollapsed) collapsedSections - keys.toSet() else collapsedSections + keys
                                    },
                                )
                            }
                        }
                    }

                    // Filter menu (iOS AgentFilterMenu + UnreadMenu)
                    Box {
                        IconButton(onClick = { showFilterMenu = true }, modifier = Modifier.size(36.dp)) {
                            Box {
                                Icon(
                                    Icons.Rounded.FilterList,
                                    contentDescription = if (hasActiveFilter) "Filter agents (active)" else "Filter agents",
                                    tint = if (hasActiveFilter) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurface,
                                )
                                if (hasActiveFilter) {
                                    Box(
                                        modifier = Modifier
                                            .align(Alignment.TopEnd)
                                            .size(7.dp)
                                            .clip(CircleShape)
                                            .background(MaterialTheme.colorScheme.primary),
                                    )
                                }
                            }
                        }
                        DropdownMenu(expanded = showFilterMenu, onDismissRequest = { showFilterMenu = false }) {
                            InboxFolder.entries.forEach { folder ->
                                DropdownMenuItem(
                                    text = { Text(if (folder == InboxFolder.ACTIVE) folder.title else "${folder.title} (${scopedChats.count { it.inboxFolder == folder }})") },
                                    onClick = { showFilterMenu = false; inbox = InboxRequest(folder) },
                                )
                            }
                            HorizontalDivider()
                            DropdownMenuItem(
                                text = { Text("Show All Agents") },
                                enabled = hasActiveFilter,
                                leadingIcon = { Icon(Icons.Default.Close, contentDescription = null, modifier = Modifier.size(18.dp)) },
                                onClick = {
                                    showFilterMenu = false
                                    onLabelChange(null)
                                    selectedTag = null
                                    selectedDevice = null
                                    selectedScope = null
                                    scope.launch { fleet.repository.updateSettings { it.copy(unreadOnly = false) } }
                                },
                            )
                            DropdownMenuItem(
                                text = { Text(if (unreadCount > 0) "Unread Only ($unreadCount)" else "Unread Only") },
                                leadingIcon = { Icon(Icons.Default.MarkChatUnread, contentDescription = null, modifier = Modifier.size(18.dp)) },
                                trailingIcon = {
                                    if (settings.unreadOnly) Icon(Icons.Default.Check, contentDescription = null, modifier = Modifier.size(16.dp))
                                },
                                onClick = {
                                    showFilterMenu = false
                                    scope.launch { fleet.repository.updateSettings { it.copy(unreadOnly = !it.unreadOnly) } }
                                },
                            )
                            if (unreadCount > 0) {
                                DropdownMenuItem(
                                    text = { Text("Mark All Read") },
                                    leadingIcon = { Icon(Icons.Default.DoneAll, contentDescription = null, modifier = Modifier.size(18.dp)) },
                                    onClick = {
                                        showFilterMenu = false
                                        state.chatItems.filter { it.unread && it.inboxFolder == InboxFolder.ACTIVE }.groupBy { it.computer.device }.forEach { (dev, list) ->
                                            fleet.setRead(dev, list.map { it.chat.pane }, true)
                                        }
                                    },
                                )
                            }
                            if (allTags.isNotEmpty()) {
                                HorizontalDivider()
                                allTags.forEach { tag ->
                                    DropdownMenuItem(
                                        text = { Text("Tag: $tag") },
                                        trailingIcon = {
                                            if (selectedTag == tag) Icon(Icons.Default.Check, contentDescription = null, modifier = Modifier.size(16.dp))
                                        },
                                        onClick = {
                                            showFilterMenu = false
                                            selectedTag = if (selectedTag == tag) null else tag
                                        },
                                    )
                                }
                            }
                            if (state.machines.size > 1) {
                                HorizontalDivider()
                                state.machines.forEach { m ->
                                    DropdownMenuItem(
                                        text = { Text(m.computer.name) },
                                        leadingIcon = { Icon(Icons.Default.Computer, contentDescription = null, modifier = Modifier.size(18.dp)) },
                                        trailingIcon = {
                                            if (selectedDevice == m.computer.device) Icon(Icons.Default.Check, contentDescription = null, modifier = Modifier.size(16.dp))
                                        },
                                        onClick = {
                                            showFilterMenu = false
                                            selectedDevice = if (selectedDevice == m.computer.device) null else m.computer.device
                                        },
                                    )
                                }
                            }
                            if (repoChoices.isNotEmpty()) {
                                HorizontalDivider()
                                repoChoices.take(12).forEach { repo ->
                                    val chosen = (selectedScope as? AgentFilterScope.Repo)?.repoKey == repo.key
                                    DropdownMenuItem(
                                        text = { Text(repo.label, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                                        leadingIcon = { Icon(Icons.Default.Folder, contentDescription = null, modifier = Modifier.size(18.dp)) },
                                        trailingIcon = {
                                            if (chosen) Icon(Icons.Default.Check, contentDescription = null, modifier = Modifier.size(16.dp))
                                        },
                                        onClick = {
                                            showFilterMenu = false
                                            selectedScope = if (chosen) null else AgentFilterScope.Repo(repo.key, repo.label)
                                        },
                                    )
                                }
                            }
                        }
                    }
                }

                if (searching) {
                    IconButton(onClick = ::closeSearch) {
                        Icon(Icons.Default.Close, contentDescription = "Close search")
                    }
                } else {
                    IconButton(onClick = onOpenVoice) {
                        Icon(Icons.Default.GraphicEq, contentDescription = "Talk to Sheprd")
                    }
                    if (!LocalTabChrome.current.floats) {
                        IconButton(onClick = onNewWorkspace) {
                            Icon(Icons.Default.Add, contentDescription = "New Workspace")
                        }
                    }
                }
                if (!searching) TabAccountButton()
            } else {
                Spacer(Modifier.weight(1f))
                IconButton(onClick = onOpenPair) {
                    Icon(Icons.Default.QrCodeScanner, contentDescription = "Pair computer")
                }
            }
        }

        if (!state.hasComputers) {
            OnboardingEmptyView(
                nearbyCount = nearbyComputers.count { it.pairing },
                onPair = onOpenPair,
                onDeployServer = onOpenDeployServer,
                onExploreDemo = { fleet.startDemo() },
            )
            return
        }

        if (searching && query.isBlank()) {
            LibraryBrowse(fleet, onOpenLibrary, onOpenChat, onOpenTerm)
            return
        }

        // The list's items above its sections, which the edge index counts past.
        val showFilterChips = state.demoMode || unreadCount > 0 || hasActiveFilter || state.machines.size > 1
        val showFleetOffer = query.isEmpty() && state.fleetStatus.shouldShowOfferCard(state.demoMode)
        val showNearby = nearbyComputers.any { it.pairing }
        val showAnnouncement = announcement.displayed != null
        val leadingItems = listOf(showAnnouncement, showFilterChips, showFleetOffer, showNearby).count { it }
        val showRecap = recap != null && !hasActiveFilter && !searching && query.isBlank()
        val recapAfterNeeds = showRecap && sections.firstOrNull()?.id == "needs_you"
        val index = remember(sections, collapsedSections, leadingItems, showRecap) {
            HomeIndex(sections, { "${settings.agentSort.name}/${it.id}" in collapsedSections }, leadingItems, showRecap)
        }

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
                contentPadding = PaddingValues(start = 16.dp, end = 16.dp, top = 2.dp, bottom = 8.dp + LocalTabChrome.current.bottomInset),
            ) {
                // The maintainer's message, first and scrolling with the list.
                if (showAnnouncement) {
                    item(key = "home-announcement", contentType = "announcement") {
                        HomeAnnouncement(
                            shown = announcement,
                            onOpenLink = { url -> openWebLink(context, url, settings.linkOpening) },
                            onClose = announcements::close,
                            modifier = Modifier.padding(bottom = 10.dp),
                        )
                    }
                }

                // Scrollable filter bar (Demo / Unread / Active scope / Hosts)
                if (showFilterChips) {
                    item(key = "home-filters", contentType = "filter_bar") {
                        LazyRow(
                            state = labelBar,
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                            modifier = Modifier.fillMaxWidth().padding(bottom = 8.dp),
                        ) {
                            if (agentLabel != null) {
                                item(key = "chip-agent-label") {
                                    FilterChip(
                                        selected = true,
                                        onClick = { onLabelChange(null) },
                                        label = { Text(agentLabel, maxLines = 1) },
                                        trailingIcon = { Icon(Icons.Default.Close, "Clear label filter", Modifier.size(14.dp)) },
                                    )
                                }
                            }
                            if (state.demoMode) {
                                item(key = "chip-demo") {
                                    FilterChip(
                                        selected = true,
                                        onClick = onOpenPair,
                                        label = { Text("Pair real computer") },
                                        leadingIcon = { Icon(Icons.Default.QrCodeScanner, contentDescription = null, modifier = Modifier.size(16.dp)) },
                                    )
                                }
                            }
                            if (unreadCount > 0 || settings.unreadOnly) {
                                item(key = "chip-unread") {
                                    FilterChip(
                                        selected = settings.unreadOnly,
                                        onClick = {
                                            scope.launch { fleet.repository.updateSettings { it.copy(unreadOnly = !it.unreadOnly) } }
                                        },
                                        label = { Text(if (unreadCount > 0) "Unread ($unreadCount)" else "Unread") },
                                        leadingIcon = { Icon(Icons.Default.MarkChatUnread, contentDescription = null, modifier = Modifier.size(16.dp)) },
                                    )
                                }
                            }
                            selectedScope?.let { sc ->
                                item(key = "chip-scope") {
                                    FilterChip(
                                        selected = true,
                                        onClick = { selectedScope = null },
                                        label = { Text(sc.label) },
                                        leadingIcon = { Icon(Icons.Default.Folder, contentDescription = null, modifier = Modifier.size(16.dp)) },
                                        trailingIcon = { Icon(Icons.Default.Close, contentDescription = "Clear", modifier = Modifier.size(14.dp)) },
                                    )
                                }
                            }
                            selectedTag?.let { tag ->
                                item(key = "chip-tag") {
                                    FilterChip(
                                        selected = true,
                                        onClick = { selectedTag = null },
                                        label = { Text(tag) },
                                        trailingIcon = { Icon(Icons.Default.Close, contentDescription = "Clear", modifier = Modifier.size(14.dp)) },
                                    )
                                }
                            }
                            if (state.machines.size > 1) {
                                items(state.machines, key = { "host:${it.computer.device}" }) { m ->
                                    FilterChip(
                                        selected = selectedDevice == m.computer.device,
                                        onClick = { selectedDevice = if (selectedDevice == m.computer.device) null else m.computer.device },
                                        label = { Text(m.computer.name) },
                                    )
                                }
                            }
                        }
                    }
                }

                if (showFleetOffer) {
                    item(key = "home-fleet-offer", contentType = "fleet_offer") {
                        FleetOfferCard(
                            status = state.fleetStatus,
                            onJoin = { fleet.joinFleet() },
                            onCancelJoin = { fleet.cancelFleetJoin() },
                            onAddHosts = { fleet.linkFleetHosts() },
                            onDismiss = { fleet.dismissFleetOffer() },
                            modifier = Modifier.padding(bottom = 10.dp),
                        )
                    }
                }

                if (showNearby) {
                    item(key = "nearby-banner", contentType = "banner") {
                        Surface(
                            color = MaterialTheme.colorScheme.primaryContainer,
                            shape = MaterialTheme.shapes.medium,
                            modifier = Modifier.fillMaxWidth().padding(bottom = 10.dp).clickable(onClick = onOpenPair),
                        ) {
                            Row(
                                modifier = Modifier.padding(12.dp),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.SpaceBetween,
                            ) {
                                Column(Modifier.weight(1f)) {
                                    Text("Computer nearby ready to pair", style = MaterialTheme.typography.titleSmall)
                                    Text(nearbyComputers.first { it.pairing }.name, style = MaterialTheme.typography.bodySmall)
                                }
                                TextButton(onClick = onOpenPair) { Text("Pair") }
                            }
                        }
                    }
                }

                fun recapItem() {
                    if (recap != null) item(key = "morning-recap-${recap.since}") {
                        Box(Modifier.padding(vertical = Tokens.Space.s)) {
                            MorningBulb(recap.summary, recap.seen, recap.animate, recap.markAnimated, recap.open)
                        }
                    }
                }
                if (showRecap && !recapAfterNeeds) recapItem()
                if (sections.isEmpty() && found?.any == true) {
                    item(key = "home-no-agents", contentType = "no_agents") {
                        NoAgentsMatched(askAgent)
                    }
                } else if (sections.isEmpty()) {
                    item(key = "home-empty", contentType = "empty") {
                        if (query.isNotBlank() || hasActiveFilter) {
                            NothingMatched(
                                askAgent,
                                onShowAll = {
                                    query = ""
                                    onLabelChange(null)
                                    selectedTag = null
                                    selectedDevice = null
                                    selectedScope = null
                                    scope.launch { fleet.repository.updateSettings { it.copy(unreadOnly = false) } }
                                },
                            )
                        } else {
                            EmptyStateView(
                                title = "No chats yet",
                                subtitle = "Chats and terminal agents running in Sheprd on your paired computers appear here.",
                                icon = Icons.Rounded.ChatBubbleOutline,
                                primaryActionLabel = "New Workspace",
                                primaryActionIcon = Icons.Rounded.Add,
                                onPrimaryAction = onNewWorkspace,
                                compact = true,
                                modifier = Modifier.padding(vertical = 24.dp),
                            )
                        }
                    }
                } else {
                    sections.forEachIndexed { sectionIndex, section ->
                        val sectionKey = "${settings.agentSort.name}/${section.id}"
                        val isFolded = sectionKey in collapsedSections
                        item(key = sectionHeaderKey(section), contentType = "section_header") {
                            AgentSectionHeader(
                                section = section,
                                folded = isFolded,
                                isFirst = sectionIndex == 0,
                                onToggle = {
                                    collapsedSections = if (isFolded) collapsedSections - sectionKey else collapsedSections + sectionKey
                                },
                                modifier = Modifier.animateItem(),
                            )
                        }

                        if (!isFolded) {
                            val rows = section.items
                            itemsIndexed(
                                items = rows,
                                key = { _, row -> row.id },
                                contentType = { _, row ->
                                    when (row) {
                                        is HomeRow.Chat -> if (row.item.question != null) "answer_card" else "chat_card"
                                        is HomeRow.AgentTerminal -> "agent_terminal_card"
                                    }
                                },
                            ) { idx, row ->
                                val placeVisibility = RowText.placeVisibility(
                                    sort = settings.agentSort,
                                    machineCount = state.machines.size,
                                    filteredByDevice = selectedDevice != null,
                                )
                                val inStarred = section.id == "starred"
                                val showsWorkspace = inStarred || placeVisibility.showsWorkspace
                                val showsComputer = if (inStarred) {
                                    selectedDevice == null && state.machines.size > 1
                                } else {
                                    placeVisibility.showsComputer
                                }
                                val prevRegular = idx > 0 && !(rows[idx - 1] is HomeRow.Chat && (rows[idx - 1] as HomeRow.Chat).item.question != null)
                                val nextRegular = idx < rows.lastIndex && !(rows[idx + 1] is HomeRow.Chat && (rows[idx + 1] as HomeRow.Chat).item.question != null)
                                val position = when {
                                    !prevRegular && !nextRegular -> GroupRowPosition.SINGLE
                                    !prevRegular -> GroupRowPosition.FIRST
                                    !nextRegular -> GroupRowPosition.LAST
                                    else -> GroupRowPosition.MIDDLE
                                }
                                // Rows slide to their new place when the list reorders, and fade
                                // in and out as they come and go, as iOS's table animates its moves.
                                Box(Modifier.animateItem()) {
                                    when (row) {
                                        is HomeRow.Chat -> {
                                            val question = row.item.question
                                            if (question != null) {
                                                Box(modifier = Modifier.padding(vertical = 5.dp)) {
                                                    AnswerCard(
                                                        item = row.item,
                                                        question = question,
                                                        onFilterLabel = filterLabel,
                                                        onManageLabels = { manageLabels(row) },
                                                        activity = activity,
                                                        onOpenChat = { onOpenChat(row.item.key, row.item.chat.title) },
                                                        onAnswer = { opt ->
                                                            fleet.sendChatCommand(row.item.key, ChatCommand.Answer(question.id, opt.id))
                                                        },
                                                        fileFleet = fleet,
                                                        onAnswerQuestion = { answers ->
                                                            fleet.sendChatCommand(row.item.key, ChatCommand.AnswerQuestion(question.id, answers))
                                                        },
                                                        showsComputer = showsComputer,
                                                    )
                                                }
                                            } else {
                                                ChatListCard(
                                                    item = row.item,
                                                    showsComputer = showsComputer,
                                                    showsWorkspace = showsWorkspace,
                                                    position = position,
                                                    titleLines = RowLines.clamp(settings.titleLines),
                                                    detailLines = RowLines.clamp(settings.detailLines),
                                                    onClick = { onOpenChat(row.item.key, row.item.chat.title) },
                                                    onFilterLabel = filterLabel,
                                                    onManageLabels = { manageLabels(row) },
                                                    onToggleFavorite = { fleet.setFavorite(row.item.key, !row.item.favorite) },
                                                    onToggleRead = { fleet.setRead(row.item.computer.device, listOf(row.item.chat.pane), row.item.unread) },
                                                    onSummarize = { fleet.summarizeChat(row.item.key) },
                                                    onSelect = { inbox = InboxRequest(InboxFolder.ACTIVE, row.item.key) },
                                                    onOpenWorkspace = { onOpenWorkspace(WorkspaceKey(row.item.computer.device, row.item.workspace.id)) },
                                                    onRestart = { fleet.restartAgent(row.item.key) },
                                                    onAskClose = { closing = it },
                                                )
                                            }
                                        }

                                        is HomeRow.AgentTerminal -> {
                                            val favPane = row.item.agent?.pane
                                            AgentTerminalCard(
                                                item = row.item,
                                                showsComputer = showsComputer,
                                                showsWorkspace = showsWorkspace,
                                                position = position,
                                                titleLines = RowLines.clamp(settings.titleLines),
                                                detailLines = RowLines.clamp(settings.detailLines),
                                                onClick = {
                                                    val pane = row.item.paneId ?: return@AgentTerminalCard
                                                    val key = PaneKey(row.item.computer.device, pane)
                                                    if (row.item.opensAsChat) onOpenChat(key, row.item.title)
                                                    else onOpenTerm(key, row.item.title)
                                                },
                                                onFilterLabel = filterLabel,
                                                onManageLabels = favPane?.let { { manageLabels(row) } },
                                                onToggleFavorite = favPane?.let { pane ->
                                                    { fleet.setFavorite(PaneKey(row.item.computer.device, pane), !row.item.favorite) }
                                                },
                                                onOpenWorkspace = { onOpenWorkspace(WorkspaceKey(row.item.computer.device, row.item.workspace.id)) },
                                                onToggleRead = favPane?.let { pane ->
                                                    { fleet.setRead(row.item.computer.device, listOf(pane), row.item.unread) }
                                                },
                                                onAskClose = { closing = it },
                                            )
                                        }
                                    }
                                }
                            }
                        }
                        if (recapAfterNeeds && sectionIndex == 0) recapItem()
                    }
                }
                found?.let { libraryFound(it, onOpenLibrary, onOpen = { entry -> openedItem = entry }) }
                item(key = "home-spacer", contentType = "spacer") { Spacer(Modifier.height(72.dp)) }
            }
            if (index.isUseful) {
                EdgeIndexStrip(
                    parts = index.parts,
                    label = index::labelOf,
                    onJump = { target -> index.itemOf(target)?.let { item -> scope.launch { listState.scrollToItem(item) } } },
                    haptics = settings.haptics,
                    // Ends above the scroll-to-top button and the floating tab bar, with as much
                    // room above, so the strip stays centered on the list.
                    modifier = Modifier
                        .align(Alignment.CenterEnd)
                        .padding(vertical = 76.dp + LocalTabChrome.current.bottomInset),
                )
            }
            ScrollToTopFab(
                listState = listState,
                modifier = Modifier
                    .align(Alignment.BottomEnd)
                    .padding(end = 16.dp, bottom = 16.dp + LocalTabChrome.current.bottomInset),
            )
            AnnouncementUndoToast(
                controller = announcements,
                modifier = Modifier
                    .align(Alignment.BottomCenter)
                    .padding(bottom = Tokens.Space.m + LocalTabChrome.current.bottomInset),
            )
        }
    }
}
