package org.sheprd.remote.ui.github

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
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.Chat
import androidx.compose.material.icons.automirrored.filled.OpenInNew
import androidx.compose.material.icons.filled.AccountTree
import androidx.compose.material.icons.filled.Cloud
import androidx.compose.material.icons.filled.Computer
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material.icons.filled.Search
import androidx.compose.material.icons.rounded.ErrorOutline
import androidx.compose.material.icons.rounded.FilterListOff
import androidx.compose.material.icons.rounded.Key
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material.icons.rounded.SearchOff
import androidx.compose.material.icons.rounded.TaskAlt
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import org.sheprd.github.ComputerWorkspaces
import org.sheprd.github.GitHubIssueSummary
import org.sheprd.github.IssueFilter
import org.sheprd.github.IssueLists
import org.sheprd.github.IssueSort
import org.sheprd.github.IssueWorktrees
import org.sheprd.github.WorkspacePlace
import org.sheprd.model.WorkspaceKey
import org.sheprd.remote.R
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.data.MachineLinkState
import org.sheprd.remote.ui.account.LocalTabChrome
import org.sheprd.remote.ui.components.EmptyStateView
import org.sheprd.remote.ui.components.ScrollToTopEffect
import org.sheprd.remote.ui.components.ScrollToTopFab
import org.sheprd.remote.ui.theme.SheprdColors

@Immutable
private data class IssuesSlice(
    val issues: IssueLists? = null,
    val loading: Boolean = false,
    val error: String? = null,
    val onlineCount: Int = 0,
)

/**
 * Issues segment of the GitHub tab, mirroring iOS `IssuesList.swift`:
 * recent issues across checked-out repositories + Assigned to Me + Created by Me,
 * with Open/Closed state filters, repository filters, sort, search, and worktree shortcuts.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun IssuesListContent(
    fleet: FleetController,
    computers: List<ComputerWorkspaces>,
    scrollToTopTrigger: Int = 0,
    query: String,
    onClearQuery: () -> Unit,
    /** Picks pull requests or issues, ahead of the filter chips. */
    sectionSwitch: @Composable () -> Unit,
    filter: IssueFilter,
    onFilterChange: (IssueFilter) -> Unit,
    sort: IssueSort,
    onOpenProjects: () -> Unit,
    onSelectIssue: (GitHubIssueSummary) -> Unit,
    onCreateWorktree: (GitHubIssueSummary) -> Unit,
    onOpenWorkspace: (WorkspaceKey) -> Unit,
    onOpenBrowser: (String) -> Unit,
    onStartSignIn: () -> Unit,
    onOpenGitHubSettings: () -> Unit,
) {
    val listState = rememberLazyListState()
    ScrollToTopEffect(trigger = scrollToTopTrigger, listState = listState)
    val state by remember(fleet) {
        fleet.state
            .map { st ->
                IssuesSlice(
                    issues = st.issues,
                    loading = st.issuesLoading,
                    error = st.issuesError,
                    onlineCount = st.machines.count { it.status == MachineLinkState.ONLINE },
                )
            }
            .distinctUntilChanged()
    }.collectAsState(initial = IssuesSlice())
    val leaseIssue by fleet.githubAuth.lastLeaseIssue.collectAsState()

    // Refresh whenever state filter, contributed-only setting, or online computers change.
    LaunchedEffect(filter.effectiveStates, filter.contributedOnly, state.onlineCount) {
        fleet.refreshIssues(states = filter.effectiveStates, contributedOnly = filter.contributedOnly)
    }

    val filtered = remember(state.issues, filter) {
        state.issues?.filtered(filter)
    }
    val shown = remember(filtered, query, sort) {
        filtered?.matching(query)?.sorted(sort)
    }

    Column(modifier = Modifier.fillMaxSize()) {
        Row(
            modifier = Modifier.fillMaxWidth().padding(start = 16.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            sectionSwitch()
            LazyRow(
                modifier = Modifier.weight(1f),
                contentPadding = PaddingValues(start = 8.dp, end = 16.dp),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                if (!fleet.state.value.demoMode) {
                    item(key = "projects") {
                        FilterChip(selected = false, onClick = onOpenProjects, label = { Text("Projects") })
                    }
                }
                items(IssueFilter.Scope.entries, key = { "scope:${it.name}" }) { scope ->
                    FilterChip(
                        selected = filter.scope == scope,
                        onClick = { onFilterChange(filter.copy(scope = scope)) },
                        label = { Text(scope.label) },
                    )
                }
                item(key = "state-closed") {
                    val includesClosed = IssueFilter.State.CLOSED in filter.effectiveStates
                    FilterChip(
                        selected = includesClosed,
                        onClick = { onFilterChange(filter.togglingState(IssueFilter.State.CLOSED)) },
                        label = { Text("Closed") },
                    )
                }
                item(key = "contributed-only") {
                    FilterChip(
                        selected = filter.contributedOnly,
                        onClick = { onFilterChange(filter.copy(contributedOnly = !filter.contributedOnly)) },
                        label = { Text("Contributed") },
                    )
                }
                val repos = state.issues?.owners?.flatMap { it.repositories }.orEmpty()
                if (repos.size > 1 || filter.normalizedRepository != null) {
                    items(repos, key = { "repo:$it" }) { repoName ->
                        val shortName = repoName.substringAfter('/')
                        FilterChip(
                            selected = filter.normalizedRepository == repoName,
                            onClick = {
                                onFilterChange(
                                    filter.copy(repository = if (filter.normalizedRepository == repoName) null else repoName),
                                )
                            },
                            label = { Text(shortName) },
                        )
                    }
                }
            }
        }

        val lists = state.issues
        when {
            state.loading && (lists == null || (filtered?.isEmpty == true && lists.states != filter.effectiveStates)) -> {
                Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        CircularProgressIndicator(modifier = Modifier.size(20.dp), strokeWidth = 2.dp)
                        Text("Loading issues…", color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                }
            }

            lists == null && state.error != null -> {
                Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                    EmptyStateView(
                        title = "GitHub could not be read",
                        subtitle = state.error ?: "Check your connection and try again.",
                        icon = Icons.Rounded.ErrorOutline,
                        accent = MaterialTheme.colorScheme.error,
                        primaryActionLabel = "Try Again",
                        primaryActionIcon = Icons.Rounded.Refresh,
                        onPrimaryAction = {
                            fleet.refreshIssues(filter.effectiveStates, filter.contributedOnly)
                        },
                        secondaryActionLabel = "Sign In with GitHub",
                        onSecondaryAction = onStartSignIn,
                    )
                }
            }

            lists == null -> {
                Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                    EmptyStateView(
                        title = "Sign in to GitHub",
                        subtitle = "Connect with a quick one-time code to browse issues across your repositories and spin up worktrees in one tap.",
                        painter = painterResource(R.drawable.ic_github_mark),
                        accent = MaterialTheme.colorScheme.primary,
                        footnote = leaseIssue,
                        primaryActionLabel = "Sign In with GitHub",
                        primaryActionIcon = Icons.Rounded.Key,
                        onPrimaryAction = onStartSignIn,
                        secondaryActionLabel = "GitHub Settings",
                        onSecondaryAction = onOpenGitHubSettings,
                    )
                }
            }

            filtered != null && filtered.isEmpty && (!lists.isEmpty || !filter.isStandard) -> {
                Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                    EmptyStateView(
                        title = "No matching issues",
                        subtitle = "None of your issues match the current filter.",
                        icon = Icons.Rounded.FilterListOff,
                        accent = MaterialTheme.colorScheme.secondary,
                        primaryActionLabel = "Show Open Issues",
                        onPrimaryAction = { onFilterChange(IssueFilter()) },
                        prominentPrimary = false,
                    )
                }
            }

            else -> {
                val activeList = shown ?: IssueLists()
                PullToRefreshBox(
                    isRefreshing = state.loading,
                    onRefresh = { fleet.refreshIssues(filter.effectiveStates, filter.contributedOnly) },
                    modifier = Modifier.fillMaxSize(),
                ) {
                    LazyColumn(
                        state = listState,
                        modifier = Modifier.fillMaxSize(),
                        contentPadding = PaddingValues(start = 16.dp, end = 16.dp, top = 16.dp, bottom = 16.dp + LocalTabChrome.current.bottomInset),
                        verticalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        if (state.error != null) {
                            item(key = "issue-err", contentType = "issue_error") {
                                Text(
                                    "GitHub could not be refreshed: ${state.error}",
                                    style = MaterialTheme.typography.bodySmall,
                                    color = MaterialTheme.colorScheme.error,
                                )
                            }
                        }

                        if (activeList.items.isNotEmpty()) {
                            item(key = "issue-hdr", contentType = "issue_header") {
                                Row(
                                    modifier = Modifier.fillMaxWidth(),
                                    verticalAlignment = Alignment.CenterVertically,
                                ) {
                                    Text(
                                        "${filter.scope.sectionTitle} (${activeList.items.size})",
                                        style = MaterialTheme.typography.labelLarge,
                                        color = MaterialTheme.colorScheme.primary,
                                        modifier = Modifier.weight(1f),
                                    )
                                    if (activeList.total > activeList.items.size) {
                                        Text(
                                            "${activeList.items.size} of ${activeList.total}",
                                            style = MaterialTheme.typography.labelSmall,
                                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                                        )
                                    }
                                }
                            }
                            items(activeList.items, key = { "issue:${it.id}" }, contentType = { "issue_card" }) { issue ->
                                val worktrees = remember(issue) { IssueWorktrees(issue) }
                                val places = remember(worktrees, computers) { worktrees.workspacePlaces(computers) }
                                val repoComputers = remember(worktrees, computers) { worktrees.repoComputers(computers) }
                                IssueRowCard(
                                    issue = issue,
                                    places = places,
                                    repoComputers = repoComputers,
                                    onClick = { onSelectIssue(issue) },
                                    onCreateWorktree = { onCreateWorktree(issue) },
                                    onOpenWorkspace = onOpenWorkspace,
                                    onOpenBrowser = { onOpenBrowser(issue.webUrl) },
                                )
                            }
                        } else {
                            item(key = "issue-empty", contentType = "issue_empty") {
                                val searching = query.isNotBlank()
                                EmptyStateView(
                                    title = if (searching) "No matching issues" else "No open issues",
                                    subtitle = if (searching) {
                                        "No issues matched \"$query\"."
                                    } else {
                                        "You're all caught up across your repositories."
                                    },
                                    icon = if (searching) Icons.Rounded.SearchOff else Icons.Rounded.TaskAlt,
                                    accent = if (searching) MaterialTheme.colorScheme.secondary else SheprdColors.PrReady,
                                    primaryActionLabel = if (searching) "Clear Search" else null,
                                    onPrimaryAction = if (searching) {
                                        { onClearQuery() }
                                    } else null,
                                    prominentPrimary = false,
                                    compact = true,
                                )
                            }
                        }
                        item(key = "issue-spacer", contentType = "spacer") { Spacer(Modifier.height(64.dp)) }
                    }
                    ScrollToTopFab(
                        listState = listState,
                        modifier = Modifier
                            .align(Alignment.BottomEnd)
                            .padding(end = 16.dp, bottom = 16.dp + LocalTabChrome.current.bottomInset),
                    )
                }
            }
        }
    }
}

@Composable
private fun IssueRowCard(
    issue: GitHubIssueSummary,
    places: List<WorkspacePlace>,
    repoComputers: List<String>,
    onClick: () -> Unit,
    onCreateWorktree: () -> Unit,
    onOpenWorkspace: (WorkspaceKey) -> Unit,
    onOpenBrowser: () -> Unit,
) {
    val look = remember(issue.state, issue.stateReason) { issueVisual(issue.state, issue.stateReason) }
    val age = remember(issue.updatedAt) { relativeIsoAge(issue.updatedAt) }
    var showMenu by remember { mutableStateOf(false) }

    Card(
        modifier = Modifier.fillMaxWidth().clickable(onClick = onClick),
        shape = MaterialTheme.shapes.large,
        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerLow),
    ) {
        Column(modifier = Modifier.padding(start = 14.dp, end = 6.dp, top = 12.dp, bottom = 12.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                Icon(look.icon, contentDescription = look.label, tint = look.color, modifier = Modifier.size(16.dp))
                Text(
                    "${issue.fullRepo} #${issue.number}",
                    style = MaterialTheme.typography.labelMedium.copy(fontFamily = FontFamily.Monospace),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.weight(1f),
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                if (age.isNotEmpty()) {
                    Text(age, style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
                Box {
                    IconButton(onClick = { showMenu = true }, modifier = Modifier.size(28.dp)) {
                        Icon(
                            Icons.Default.MoreVert,
                            contentDescription = "Issue actions",
                            tint = MaterialTheme.colorScheme.onSurfaceVariant,
                            modifier = Modifier.size(18.dp),
                        )
                    }
                    DropdownMenu(expanded = showMenu, onDismissRequest = { showMenu = false }) {
                        DropdownMenuItem(
                            text = { Text("Create Worktree") },
                            leadingIcon = { Icon(Icons.Default.AccountTree, contentDescription = null, modifier = Modifier.size(18.dp)) },
                            onClick = {
                                showMenu = false
                                onCreateWorktree()
                            },
                        )
                        places.forEach { place ->
                            DropdownMenuItem(
                                text = { Text("Open Workspace on ${place.computer}") },
                                leadingIcon = { Icon(Icons.Default.Computer, contentDescription = null, modifier = Modifier.size(18.dp)) },
                                onClick = {
                                    showMenu = false
                                    onOpenWorkspace(WorkspaceKey(place.device, place.workspace))
                                },
                            )
                        }
                        DropdownMenuItem(
                            text = { Text("Open on GitHub") },
                            leadingIcon = { Icon(Icons.AutoMirrored.Filled.OpenInNew, contentDescription = null, modifier = Modifier.size(18.dp)) },
                            onClick = {
                                showMenu = false
                                onOpenBrowser()
                            },
                        )
                    }
                }
            }

            Text(
                issue.title,
                style = MaterialTheme.typography.titleSmall,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.padding(end = 8.dp),
            )

            if (issue.labels.isNotEmpty() || issue.commentCount > 0) {
                Row(
                    modifier = Modifier.fillMaxWidth().padding(end = 8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    issue.labels.take(3).forEach { label -> IssueLabelPill(label) }
                    Spacer(Modifier.weight(1f))
                    if (issue.commentCount > 0) {
                        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(3.dp)) {
                            Icon(
                                Icons.AutoMirrored.Filled.Chat,
                                contentDescription = null,
                                tint = MaterialTheme.colorScheme.onSurfaceVariant,
                                modifier = Modifier.size(13.dp),
                            )
                            Text(
                                "${issue.commentCount}",
                                style = MaterialTheme.typography.labelSmall.copy(fontFamily = FontFamily.Monospace),
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                    }
                }
            }

            IssueWhereLine(places = places, repoComputers = repoComputers)
        }
    }
}

@Composable
private fun IssueWhereLine(
    places: List<WorkspacePlace>,
    repoComputers: List<String>,
) {
    val (icon, text, tint) = when {
        places.isNotEmpty() -> {
            val first = places.first()
            val others = places.map { it.device }.toSet().size - 1
            val label = if (others <= 0) "Worktree on ${first.computer}" else "Worktree on ${first.computer} and $others more"
            Triple(Icons.Default.Computer, label, MaterialTheme.colorScheme.onSurfaceVariant)
        }

        repoComputers.isNotEmpty() -> {
            val names = repoComputers.take(2).joinToString(", ")
            val suffix = if (repoComputers.size > 2) " +${repoComputers.size - 2}" else ""
            Triple(Icons.Default.AccountTree, "Repo on $names$suffix", MaterialTheme.colorScheme.primary)
        }

        else -> Triple(
            Icons.Default.Cloud,
            "No checkout on any computer",
            MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.65f),
        )
    }

    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(4.dp),
        modifier = Modifier.padding(end = 8.dp),
    ) {
        Icon(icon, contentDescription = null, tint = tint, modifier = Modifier.size(13.dp))
        Text(text, style = MaterialTheme.typography.labelSmall, color = tint, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}
