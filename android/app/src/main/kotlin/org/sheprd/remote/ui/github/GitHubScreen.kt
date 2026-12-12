package org.sheprd.remote.ui.github

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material.icons.rounded.FilterList
import androidx.compose.material.icons.rounded.SwapVert
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import org.sheprd.github.GitHubIssueSummary
import org.sheprd.github.GitHubPullSummary
import org.sheprd.github.IssueFilter
import org.sheprd.github.IssueSort
import org.sheprd.github.IssueWorktrees
import org.sheprd.github.PullRequestFilter
import org.sheprd.github.PullRequestSort
import org.sheprd.model.WorkspaceKey
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.ui.account.LocalTabChrome
import org.sheprd.remote.ui.account.TabAccountButton
import org.sheprd.remote.ui.components.jsonSaver
import org.sheprd.remote.ui.components.openWebLink
import org.sheprd.remote.ui.design.CompactSwitch
import org.sheprd.remote.ui.design.SearchPill
import org.sheprd.remote.ui.design.SearchPillButton
import org.sheprd.remote.ui.design.TabHeader

/** Which segment the GitHub tab shows: Pull Requests or Issues (mirrors iOS `GitHubTabSection`). */
enum class GitHubTabSection(val wire: String, val label: String) {
    PULL_REQUESTS("pullRequests", "PRs"),
    ISSUES("issues", "Issues");

    companion object {
        fun fromWire(raw: String?): GitHubTabSection =
            entries.firstOrNull { it.wire == raw } ?: PULL_REQUESTS
    }
}

/**
 * The GitHub tab: switches between Pull Requests and Issues via a segmented
 * control centered in the top bar, matching iOS `GitHubTab`.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun GitHubScreen(
    fleet: FleetController,
    scrollToTopTrigger: Int = 0,
    onOpenWorkspace: (WorkspaceKey) -> Unit,
    place: () -> String,
    onOpenPullRequest: (GitHubPullSummary) -> Unit,
    onOpenProjects: () -> Unit,
    onOpenIssue: (GitHubIssueSummary) -> Unit,
    onOpenGitHubSettings: () -> Unit,
) {
    val settings by fleet.settings.collectAsState()
    val computers by remember(fleet) {
        fleet.state
            .map { it.computerWorkspaces() }
            .distinctUntilChanged()
    }.collectAsState(initial = emptyList())
    val issueOwners by remember(fleet) {
        fleet.state
            .map { it.issues?.owners.orEmpty() }
            .distinctUntilChanged()
    }.collectAsState(initial = emptyList())
    val context = LocalContext.current

    var localSection by remember(settings.githubSection) {
        mutableStateOf(GitHubTabSection.fromWire(settings.githubSection))
    }

    // Saved, so the lists come back as they were after a pushed pull request or issue, or a rotation.
    var prQuery by rememberSaveable { mutableStateOf("") }
    var prFilter by rememberSaveable(stateSaver = jsonSaver(PullRequestFilter.serializer())) { mutableStateOf(PullRequestFilter()) }
    var prSort by rememberSaveable { mutableStateOf(PullRequestSort.UPDATED) }

    var issueQuery by rememberSaveable { mutableStateOf("") }
    var issueFilter by rememberSaveable(stateSaver = jsonSaver(IssueFilter.serializer())) { mutableStateOf(IssueFilter()) }
    var issueSort by rememberSaveable { mutableStateOf(IssueSort.UPDATED) }
    var creatingWorktreeFor by remember { mutableStateOf<GitHubIssueSummary?>(null) }

    var showSortMenu by remember { mutableStateOf(false) }
    var showIssueFilterMenu by remember { mutableStateOf(false) }
    var showSignInSheet by remember { mutableStateOf(false) }
    var listScrollTrigger by remember { mutableIntStateOf(0) }
    var lastRetap by remember { mutableIntStateOf(scrollToTopTrigger) }

    LaunchedEffect(scrollToTopTrigger) {
        if (scrollToTopTrigger != lastRetap) {
            lastRetap = scrollToTopTrigger
            listScrollTrigger++
        }
    }

    fun refresh() {
        if (localSection == GitHubTabSection.PULL_REQUESTS) {
            fleet.refreshPullRequests()
        } else {
            fleet.refreshIssues(issueFilter.effectiveStates, issueFilter.contributedOnly)
        }
    }
    // The account takes its room on a phone, where pulling the list refreshes too.
    val refreshInMenu = LocalTabChrome.current.floats

    // Leads each list's filter chips, so the two share one row.
    val sectionSwitch: @Composable () -> Unit = {
        CompactSwitch(
            labels = GitHubTabSection.entries.map { it.label },
            selected = localSection.ordinal,
            onSelect = { index ->
                val section = GitHubTabSection.entries[index]
                if (localSection != section) {
                    localSection = section
                    fleet.setGitHubSection(section.wire)
                } else {
                    listScrollTrigger++
                }
            },
        )
    }

    Column(modifier = Modifier.fillMaxSize()) {
        TabHeader {
            val pullRequests = localSection == GitHubTabSection.PULL_REQUESTS
            SearchPill(
                query = if (pullRequests) prQuery else issueQuery,
                onQueryChange = { if (pullRequests) prQuery = it else issueQuery = it },
                placeholder = if (pullRequests) "Search pull requests" else "Search issues",
                modifier = Modifier.weight(1f).padding(horizontal = 8.dp),
            ) {
                Box {
                    SearchPillButton(onClick = { showSortMenu = true }) {
                        Icon(Icons.Rounded.SwapVert, contentDescription = if (refreshInMenu) "Sort and refresh" else "Sort")
                    }
                    DropdownMenu(expanded = showSortMenu, onDismissRequest = { showSortMenu = false }) {
                        if (localSection == GitHubTabSection.PULL_REQUESTS) {
                            PullRequestSort.entries.forEach { s ->
                                DropdownMenuItem(
                                    text = { Text(s.label, fontWeight = if (s == prSort) FontWeight.Bold else null) },
                                    trailingIcon = if (s == prSort) {
                                        { Icon(Icons.Default.Check, contentDescription = null) }
                                    } else null,
                                    onClick = { prSort = s; showSortMenu = false },
                                )
                            }
                        } else {
                            IssueSort.entries.forEach { s ->
                                DropdownMenuItem(
                                    text = { Text(s.label, fontWeight = if (s == issueSort) FontWeight.Bold else null) },
                                    trailingIcon = if (s == issueSort) {
                                        { Icon(Icons.Default.Check, contentDescription = null) }
                                    } else null,
                                    onClick = { issueSort = s; showSortMenu = false },
                                )
                            }
                        }
                        if (refreshInMenu) {
                            HorizontalDivider()
                            DropdownMenuItem(
                                text = { Text("Refresh") },
                                leadingIcon = { Icon(Icons.Default.Refresh, contentDescription = null) },
                                onClick = { showSortMenu = false; refresh() },
                            )
                        }
                    }
                }
                if (localSection == GitHubTabSection.ISSUES) {
                    Box {
                        val filtered = !issueFilter.isStandard
                        SearchPillButton(onClick = { showIssueFilterMenu = true }) {
                            Icon(
                                Icons.Rounded.FilterList,
                                contentDescription = if (filtered) "Filter issues, active" else "Filter issues",
                                tint = if (filtered) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                        DropdownMenu(expanded = showIssueFilterMenu, onDismissRequest = { showIssueFilterMenu = false }) {
                            DropdownMenuItem(
                                text = { Text("Show Open Issues") },
                                enabled = filtered,
                                onClick = {
                                    issueFilter = IssueFilter()
                                    showIssueFilterMenu = false
                                },
                            )
                            HorizontalDivider()
                            IssueFilter.Scope.entries.forEach { scope ->
                                DropdownMenuItem(
                                    text = { Text(scope.label, fontWeight = if (issueFilter.scope == scope) FontWeight.Bold else null) },
                                    trailingIcon = if (issueFilter.scope == scope) {
                                        { Icon(Icons.Default.Check, contentDescription = null) }
                                    } else null,
                                    onClick = {
                                        issueFilter = issueFilter.copy(scope = scope)
                                        showIssueFilterMenu = false
                                    },
                                )
                            }
                            HorizontalDivider()
                            IssueFilter.State.entries.forEach { st ->
                                val on = st in issueFilter.effectiveStates
                                val canDisable = !(on && issueFilter.effectiveStates.size == 1)
                                DropdownMenuItem(
                                    text = { Text(st.label, fontWeight = if (on) FontWeight.Bold else null) },
                                    enabled = canDisable,
                                    trailingIcon = if (on) {
                                        { Icon(Icons.Default.Check, contentDescription = null) }
                                    } else null,
                                    onClick = {
                                        issueFilter = issueFilter.togglingState(st)
                                    },
                                )
                            }
                            HorizontalDivider()
                            DropdownMenuItem(
                                text = { Text("Contributed To", fontWeight = if (issueFilter.contributedOnly) FontWeight.Bold else null) },
                                trailingIcon = if (issueFilter.contributedOnly) {
                                    { Icon(Icons.Default.Check, contentDescription = null) }
                                } else null,
                                onClick = {
                                    issueFilter = issueFilter.copy(contributedOnly = !issueFilter.contributedOnly)
                                },
                            )
                            val allRepos = issueOwners.flatMap { it.repositories }
                            if (allRepos.size > 1 || issueFilter.normalizedRepository != null) {
                                HorizontalDivider()
                                DropdownMenuItem(
                                    text = { Text("All Repositories", fontWeight = if (issueFilter.normalizedRepository == null) FontWeight.Bold else null) },
                                    trailingIcon = if (issueFilter.normalizedRepository == null) {
                                        { Icon(Icons.Default.Check, contentDescription = null) }
                                    } else null,
                                    onClick = {
                                        issueFilter = issueFilter.copy(repository = null)
                                        showIssueFilterMenu = false
                                    },
                                )
                                allRepos.forEach { repo ->
                                    val selected = issueFilter.normalizedRepository == repo
                                    DropdownMenuItem(
                                        text = { Text(repo, fontWeight = if (selected) FontWeight.Bold else null) },
                                        trailingIcon = if (selected) {
                                            { Icon(Icons.Default.Check, contentDescription = null) }
                                        } else null,
                                        onClick = {
                                            issueFilter = issueFilter.copy(repository = repo)
                                            showIssueFilterMenu = false
                                        },
                                    )
                                }
                            }
                        }
                    }
                }
            }
            if (!refreshInMenu) {
                IconButton(onClick = ::refresh) {
                    Icon(Icons.Default.Refresh, contentDescription = "Refresh")
                }
            }
            TabAccountButton()
        }

        when (localSection) {
            GitHubTabSection.PULL_REQUESTS -> PullRequestsListContent(
                fleet = fleet,
                scrollToTopTrigger = listScrollTrigger,
                query = prQuery,
                onClearQuery = { prQuery = "" },
                sectionSwitch = sectionSwitch,
                filter = prFilter,
                onFilterChange = { prFilter = it },
                sort = prSort,
                onSelectPr = onOpenPullRequest,
                onStartSignIn = { showSignInSheet = true },
                onOpenGitHubSettings = onOpenGitHubSettings,
            )

            GitHubTabSection.ISSUES -> IssuesListContent(
                fleet = fleet,
                computers = computers,
                scrollToTopTrigger = listScrollTrigger,
                query = issueQuery,
                onClearQuery = { issueQuery = "" },
                sectionSwitch = sectionSwitch,
                filter = issueFilter,
                onFilterChange = { issueFilter = it },
                sort = issueSort,
                onSelectIssue = onOpenIssue,
                onOpenProjects = onOpenProjects,
                onCreateWorktree = { creatingWorktreeFor = it },
                onOpenWorkspace = onOpenWorkspace,
                onOpenBrowser = { url -> openWebLink(context, url, settings.linkOpening) },
                onStartSignIn = { showSignInSheet = true },
                onOpenGitHubSettings = onOpenGitHubSettings,
            )
        }
    }

    if (showSignInSheet) {
        GitHubDeviceSignInSheet(
            fleet = fleet,
            onDismiss = { showSignInSheet = false },
        )
    }

    creatingWorktreeFor?.let { issue ->
        IssueWorktreeSheet(
            fleet = fleet,
            worktrees = IssueWorktrees(issue),
            computers = computers,
            title = issue.title,
            issueUrl = issue.webUrl,
            startsInForm = true,
            onDismiss = { creatingWorktreeFor = null },
            onOpenWorkspace = onOpenWorkspace,
            place = place,
        )
    }
}
