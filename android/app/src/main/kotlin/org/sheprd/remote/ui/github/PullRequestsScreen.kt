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
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.automirrored.filled.OpenInNew
import androidx.compose.material.icons.automirrored.rounded.MergeType
import androidx.compose.material.icons.filled.CheckCircle
import androidx.compose.material.icons.filled.Error
import androidx.compose.material.icons.filled.Schedule
import androidx.compose.material.icons.rounded.ErrorOutline
import androidx.compose.material.icons.rounded.FilterListOff
import androidx.compose.material.icons.rounded.Key
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material.icons.rounded.SearchOff
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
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
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import org.sheprd.github.GitHubPullSummary
import org.sheprd.github.PullRequestDetail
import org.sheprd.github.PullRequestFilter
import org.sheprd.github.PullRequestLists
import org.sheprd.github.PullRequestSort
import org.sheprd.model.Home
import org.sheprd.remote.R
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.data.MachineLinkState
import org.sheprd.remote.ui.account.LocalTabChrome
import org.sheprd.remote.ui.components.EmptyStateView
import org.sheprd.remote.ui.components.ScrollToTopEffect
import org.sheprd.remote.ui.components.ScrollToTopFab
import org.sheprd.remote.ui.design.PullRequestPill
import org.sheprd.remote.ui.theme.SheprdColors

@Immutable
private data class PullRequestsSlice(
    val pullRequests: PullRequestLists? = null,
    val loading: Boolean = false,
    val error: String? = null,
    val onlineCount: Int = 0,
)

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun PullRequestsListContent(
    fleet: FleetController,
    scrollToTopTrigger: Int = 0,
    query: String,
    onClearQuery: () -> Unit,
    /** Picks pull requests or issues, ahead of the filter chips. */
    sectionSwitch: @Composable () -> Unit,
    filter: PullRequestFilter,
    onFilterChange: (PullRequestFilter) -> Unit,
    sort: PullRequestSort,
    onSelectPr: (GitHubPullSummary) -> Unit,
    onStartSignIn: () -> Unit,
    onOpenGitHubSettings: () -> Unit,
) {
    val listState = rememberLazyListState()
    ScrollToTopEffect(trigger = scrollToTopTrigger, listState = listState)
    val state by remember(fleet) {
        fleet.state
            .map { st ->
                PullRequestsSlice(
                    pullRequests = st.pullRequests,
                    loading = st.pullRequestsLoading,
                    error = st.pullRequestsError,
                    onlineCount = st.machines.count { it.status == MachineLinkState.ONLINE },
                )
            }
            .distinctUntilChanged()
    }.collectAsState(initial = PullRequestsSlice())
    val leaseIssue by fleet.githubAuth.lastLeaseIssue.collectAsState()

    LaunchedEffect(state.onlineCount) {
        if (state.pullRequests == null) fleet.refreshPullRequests(force = false)
    }

    val shown = remember(state.pullRequests, filter, query, sort) {
        state.pullRequests?.filtered(filter)?.matching(query)?.sorted(sort)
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
                item(key = "pr-filter-attention") {
                    FilterChip(
                        selected = filter.onlyFailing,
                        onClick = { onFilterChange(filter.copy(onlyFailing = !filter.onlyFailing)) },
                        label = { Text("Needs attention") },
                    )
                }
                item(key = "pr-filter-drafts") {
                    FilterChip(
                        selected = !filter.includeDrafts,
                        onClick = { onFilterChange(filter.copy(includeDrafts = !filter.includeDrafts)) },
                        label = { Text("Hide drafts") },
                    )
                }
                val owners = state.pullRequests?.owners.orEmpty()
                items(owners, key = { "pr-owner:$it" }) { owner ->
                    FilterChip(
                        selected = filter.owner == owner,
                        onClick = { onFilterChange(filter.copy(owner = if (filter.owner == owner) null else owner)) },
                        label = { Text(owner) },
                    )
                }
            }
        }

        when {
            state.loading && shown == null -> {
                Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        CircularProgressIndicator(modifier = Modifier.size(20.dp), strokeWidth = 2.dp)
                        Text("Loading pull requests…", color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                }
            }

            shown == null && state.error != null -> {
                Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                    EmptyStateView(
                        title = "GitHub could not be read",
                        subtitle = state.error ?: "Check your connection and try again.",
                        icon = Icons.Rounded.ErrorOutline,
                        accent = MaterialTheme.colorScheme.error,
                        primaryActionLabel = "Try Again",
                        primaryActionIcon = Icons.Rounded.Refresh,
                        onPrimaryAction = { fleet.refreshPullRequests() },
                        secondaryActionLabel = "Sign In with GitHub",
                        onSecondaryAction = onStartSignIn,
                    )
                }
            }

            shown == null -> {
                Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                    EmptyStateView(
                        title = "Sign in to GitHub",
                        subtitle = "Connect with a quick one-time code to browse open pull requests, reviews, and checks directly on this phone.",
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

            else -> {
                PullToRefreshBox(
                    isRefreshing = state.loading,
                    onRefresh = { fleet.refreshPullRequests() },
                    modifier = Modifier.fillMaxSize(),
                ) {
                    LazyColumn(
                        state = listState,
                        modifier = Modifier.fillMaxSize(),
                        contentPadding = PaddingValues(start = 16.dp, end = 16.dp, top = 16.dp, bottom = 16.dp + LocalTabChrome.current.bottomInset),
                        verticalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        if (state.error != null) {
                            item(key = "pr-err", contentType = "pr_error") {
                                Text(
                                    "GitHub could not be refreshed: ${state.error}",
                                    style = MaterialTheme.typography.bodySmall,
                                    color = MaterialTheme.colorScheme.error,
                                )
                            }
                        }
                        if (shown.reviewRequested.isNotEmpty()) {
                            item(key = "pr-req-hdr", contentType = "pr_header") {
                                Text("Review requested (${shown.reviewRequested.size})", style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.primary)
                            }
                            items(shown.reviewRequested, key = { "req:${it.id}" }, contentType = { "pr_card" }) { pr ->
                                PullRequestRowCard(pr, showAuthor = true) { onSelectPr(pr) }
                            }
                        }
                        if (shown.mine.isNotEmpty()) {
                            item(key = "pr-mine-hdr", contentType = "pr_header") {
                                Text("Mine (${shown.mine.size})", style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.primary)
                            }
                            items(shown.mine, key = { "mine:${it.id}" }, contentType = { "pr_card" }) { pr ->
                                PullRequestRowCard(pr, showAuthor = false) { onSelectPr(pr) }
                            }
                        }
                        if (shown.mine.isEmpty() && shown.reviewRequested.isEmpty()) {
                            item(key = "pr-empty", contentType = "pr_empty") {
                                val filtering = query.isNotBlank() || filter.active
                                EmptyStateView(
                                    title = if (filtering) "No matching pull requests" else "All clear",
                                    subtitle = if (filtering) {
                                        "No open pull requests match your current search or filters."
                                    } else {
                                        "You have no open pull requests or pending review requests right now."
                                    },
                                    icon = if (filtering) Icons.Rounded.SearchOff else Icons.AutoMirrored.Rounded.MergeType,
                                    accent = if (filtering) MaterialTheme.colorScheme.secondary else SheprdColors.PrReady,
                                    primaryActionLabel = if (filtering) "Clear Filters" else null,
                                    primaryActionIcon = if (filtering) Icons.Rounded.FilterListOff else null,
                                    onPrimaryAction = if (filtering) {
                                        {
                                            onClearQuery()
                                            onFilterChange(PullRequestFilter())
                                        }
                                    } else null,
                                    prominentPrimary = false,
                                    compact = true,
                                )
                            }
                        }
                        item(key = "pr-spacer", contentType = "spacer") { Spacer(Modifier.height(64.dp)) }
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
private fun PullRequestRowCard(
    pr: GitHubPullSummary,
    showAuthor: Boolean,
    onClick: () -> Unit,
) {
    Card(
        modifier = Modifier.fillMaxWidth().clickable(onClick = onClick),
        shape = MaterialTheme.shapes.large,
        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerLow),
    ) {
        Column(modifier = Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(
                    pr.fullRepo,
                    style = MaterialTheme.typography.labelMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.weight(1f),
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                PullRequestPill(Home.PullRequest(pr.number, pr.url, pr.tone))
            }
            Text(pr.title, style = MaterialTheme.typography.titleSmall, maxLines = 2, overflow = TextOverflow.Ellipsis)
            Row(horizontalArrangement = Arrangement.spacedBy(10.dp), verticalAlignment = Alignment.CenterVertically) {
                if (showAuthor && pr.author.isNotEmpty()) {
                    Text("@${pr.author}", style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
                if (pr.branch.isNotEmpty()) {
                    Text(pr.branch, style = MaterialTheme.typography.labelSmall.copy(fontFamily = FontFamily.Monospace), color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f, fill = false))
                }
                Text("+${pr.additions}", color = SheprdColors.PrReady, style = MaterialTheme.typography.labelSmall.copy(fontFamily = FontFamily.Monospace))
                Text("-${pr.deletions}", color = SheprdColors.PrAttention, style = MaterialTheme.typography.labelSmall.copy(fontFamily = FontFamily.Monospace))
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun PullRequestDetailView(
    fleet: FleetController,
    pr: GitHubPullSummary,
    onBack: () -> Unit,
    onOpenBrowser: () -> Unit,
    onOpenWorkspace: ((org.sheprd.model.WorkspaceKey) -> Unit)? = null,
    onOpenTerm: ((org.sheprd.model.PaneKey) -> Unit)? = null,
) {
    val settings by fleet.settings.collectAsState()
    val signOuts by fleet.githubAuth.signOuts.collectAsState()
    val account = listOf(settings.githubHost, settings.githubLogin, settings.githubToken.isNotBlank(), signOuts).joinToString("/")
    var detail by remember(pr.id, account) { mutableStateOf<PullRequestDetail?>(null) }
    var loading by remember { mutableStateOf(true) }
    var error by remember { mutableStateOf<String?>(null) }

    var refresh by remember(pr.id) { mutableStateOf(0) }
    val published = pr.publication
    val tools = rememberReviewTools(fleet, pr, account, refresh, published)
    if (tools.accountKey != account) {
        CircularProgressIndicator()
        return
    }
    LaunchedEffect(pr.id, account, refresh) {
        loading = detail == null
        error = null
        if (fleet.state.value.demoMode) {
            error = "Demo mode · GitHub actions are unavailable."
            loading = false
            return@LaunchedEffect
        }
        fleet.loadPullRequestDetail(pr.host, pr.owner, pr.repo, pr.number)
            .onSuccess { detail = it }
            .onFailure { error = it.message }
        loading = false
    }

    // A chat may know only the number, so the title and state shown are the loaded ones once they arrive.
    val merges by remember(fleet) { fleet.state.map { it.merges }.distinctUntilChanged() }
        .collectAsState(initial = fleet.state.value.merges)
    val shown = merges.apply(detail?.summary ?: pr)
    Column(Modifier.fillMaxSize()) {
        TopAppBar(
            title = { Text("#${pr.number} · ${pr.repo}", maxLines = 1, overflow = TextOverflow.Ellipsis) },
            navigationIcon = { IconButton(onClick = onBack) { Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = "Back") } },
            actions = {
                TextButton(enabled = !tools.busy, onClick = { refresh++ }) { Text("Refresh") }
                IconButton(onClick = onOpenBrowser) { Icon(Icons.AutoMirrored.Filled.OpenInNew, contentDescription = "Open on GitHub") }
            },
        )
        LazyColumn(
            modifier = Modifier.fillMaxSize(),
            contentPadding = PaddingValues(16.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            item {
                Text(tools.review?.title ?: shown.title, style = MaterialTheme.typography.headlineSmall, fontWeight = FontWeight.Bold)
                Spacer(Modifier.height(6.dp))
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                    PullRequestPill(Home.PullRequest(shown.number, shown.url, shown.tone))
                    Text(listOf(shown.fullRepo, shown.branch).filter { it.isNotBlank() }.joinToString(" · "), style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
            item(key = "review-" + pr.id) {
                if (published != null) Text("Published by @" + published.account + " · " + published.workingBranch + " → " + published.baseRef)
                if (onOpenWorkspace != null && onOpenTerm != null) {
                    ReviewWorkspaces(fleet, tools, onOpenWorkspace, onOpenTerm)
                }
                HostedReviewPanel(fleet, tools) { refresh++ }
            }
            if (loading) {
                item { Box(Modifier.fillMaxWidth().padding(24.dp), contentAlignment = Alignment.Center) { CircularProgressIndicator() } }
            }
            if (error != null) {
                item { Text("Could not refresh the conversation. Check GitHub access.", color = MaterialTheme.colorScheme.onSurfaceVariant) }
            }
            if (detail != null) {
                val d = detail!!
                if (d.body.isNotBlank()) {
                    item {
                        Card(colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerLow)) {
                            Text(d.body, style = MaterialTheme.typography.bodyMedium, modifier = Modifier.padding(14.dp))
                        }
                    }
                }
                if (tools.review == null && d.checks.isNotEmpty()) {
                    item { Text("Checks (${d.checks.size})", style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.primary) }
                    items(d.checks) { c ->
                        val failed = c.conclusion in setOf("FAILURE", "ERROR", "TIMED_OUT")
                        val passed = c.conclusion in setOf("SUCCESS", "NEUTRAL", "SKIPPED")
                        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            Icon(
                                when {
                                    failed -> Icons.Default.Error
                                    passed -> Icons.Default.CheckCircle
                                    else -> Icons.Default.Schedule
                                },
                                contentDescription = null,
                                tint = when {
                                    failed -> SheprdColors.PrAttention
                                    passed -> SheprdColors.PrReady
                                    else -> SheprdColors.PrWaiting
                                },
                                modifier = Modifier.size(18.dp),
                            )
                            Text(c.name, style = MaterialTheme.typography.bodyMedium)
                        }
                    }
                }
                if (d.comments.isNotEmpty()) {
                    item { Text("Conversation (${d.comments.size})", style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.primary) }
                    items(d.comments, key = { it.id }) { comment ->
                        Card(colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerLow)) {
                            Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                                Text("@${comment.author}${comment.reviewState?.let { " · $it" }.orEmpty()}", style = MaterialTheme.typography.labelMedium, fontWeight = FontWeight.SemiBold)
                                Text(comment.body, style = MaterialTheme.typography.bodySmall)
                            }
                        }
                    }
                }
            }
        }
    }
}
