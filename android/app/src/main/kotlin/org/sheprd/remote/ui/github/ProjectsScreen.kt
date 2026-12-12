package org.sheprd.remote.ui.github

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.semantics
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import org.sheprd.github.*
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.ui.design.SearchField
import org.sheprd.remote.ui.design.Tokens

@Composable
internal fun ProjectItemLabel(title: String, metadata: String) {
    Column(Modifier.fillMaxWidth().padding(Tokens.Space.xl).semantics(mergeDescendants = true) {}) {
        Text(title, style = MaterialTheme.typography.bodyLarge)
        Text(metadata, style = MaterialTheme.typography.bodySmall)
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun ProjectsScreen(
    pages: ProjectPages,
    fleet: FleetController,
    onBack: () -> Unit,
    onSettings: () -> Unit,
    onIssue: (GitHubIssueSummary) -> Unit,
    onPull: (GitHubPullSummary) -> Unit,
) {
    val offline by fleet.networkUnavailable.collectAsState()
    val account by remember(fleet) { fleet.settings.map { it.githubLogin }.distinctUntilChanged() }
        .collectAsState(initial = fleet.settings.value.githubLogin)
    val lease by fleet.githubAuth.activeLease.collectAsState()
    val auth = account.ifBlank { lease?.takeIf { it.host.equals("github.com", ignoreCase = true) }?.login.orEmpty() }
    key(auth) {
        ProjectList(fleet, pages.forAccount(auth), offline, onBack, onSettings, onIssue, onPull)
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun ProjectList(
    fleet: FleetController,
    results: ProjectResults,
    offline: Boolean,
    onBack: () -> Unit,
    onSettings: () -> Unit,
    onIssue: (GitHubIssueSummary) -> Unit,
    onPull: (GitHubPullSummary) -> Unit,
) {
    var owner by rememberSaveable { mutableStateOf("") }
    var input by rememberSaveable { mutableStateOf("") }
    var login by rememberSaveable { mutableStateOf<String?>(null) }
    var organization by rememberSaveable { mutableStateOf(false) }
    var project by rememberSaveable { mutableStateOf<ProjectChoice?>(null) }
    var view by rememberSaveable { mutableStateOf<ProjectChoice?>(null) }
    var query by rememberSaveable { mutableStateOf("") }
    var choices by results.choices
    var rows by results.rows
    var after by results.after
    var next by results.next
    var error by results.error
    var lastRead by results.lastRead
    var pending by results.pending
    var generation by results.generation
    val loading = pending && !offline
    fun load(cursor: String? = null) {
        after = cursor
        pending = true
        error = null
        generation++
    }
    fun reset(selected: ProjectChoice?, saved: ProjectChoice?) {
        project = selected
        view = saved
        choices = emptyList()
        rows = emptyList()
        query = ""
        next = null
        lastRead = null
        load()
    }
    LaunchedEffect(results, generation, offline) {
        if (offline || !pending) return@LaunchedEffect
        val request = generation
        val projectAtStart = project
        val viewAtStart = view
        val reader = fleet.github.projects
        try {
            if (projectAtStart != null && viewAtStart != null) {
                val page = fleet.withProjectToken { token ->
                    reader.items(token, owner, organization, projectAtStart, viewAtStart, after, checkNotNull(login))
                }
                if (generation != request) return@LaunchedEffect
                rows = ((if (after == null) emptyList() else rows) + page.rows).distinctBy { it.id }
                next = page.after
            } else {
                val page = fleet.withProjectToken { reader.choices(it, owner, projectAtStart?.id, after, login) }
                if (generation != request) return@LaunchedEffect
                login = page.login
                if (projectAtStart == null) organization = page.organization
                choices = ((if (after == null) emptyList() else choices) + page.rows).distinctBy { it.id }
                next = page.after
            }
            lastRead = java.text.DateFormat.getTimeInstance(java.text.DateFormat.SHORT).format(java.util.Date())
        } catch (e: CancellationException) {
            throw e
        } catch (_: Exception) {
            if (generation == request) error = "Check your GitHub sign-in, owner, Projects access and connection."
        }
        if (generation == request) pending = false
    }
    val groups = remember(rows, query) {
        val words = query.trim().split(Regex("\\s+"))
        rows.filter { row ->
            words.all { "${row.title} ${row.metadata} ${row.status}".contains(it, ignoreCase = true) }
        }.groupBy { it.status }.toSortedMap()
    }
    Column(Modifier.fillMaxSize()) {
        TopAppBar(
            title = { Text("Projects") },
            navigationIcon = { IconButton(onClick = onBack) { Icon(Icons.AutoMirrored.Filled.ArrowBack, "Back") } },
            actions = { IconButton(onClick = { load() }, enabled = !offline && !loading) { Icon(Icons.Default.Refresh, "Refresh") } },
        )
        LazyColumn(
            modifier = Modifier.fillMaxSize().imePadding(),
            contentPadding = PaddingValues(Tokens.Space.xl),
            verticalArrangement = Arrangement.spacedBy(Tokens.Space.m),
        ) {
            item {
                if (offline) Text("Offline · Reconnect to refresh projects.")
                lastRead?.let { Text("Updated at $it", style = MaterialTheme.typography.labelMedium) }
                login?.let { Text("GitHub · @$it", style = MaterialTheme.typography.labelMedium) }
                if (project == null) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        OutlinedTextField(input, { input = it }, Modifier.weight(1f), singleLine = true,
                            label = { Text("Owner or organization") }, placeholder = { Text("My projects") })
                        TextButton(onClick = { owner = input.trim(); reset(null, null) }, enabled = !offline && !loading) { Text("Find") }
                    }
                    Box {
                        var picking by remember { mutableStateOf(false) }
                        TextButton(onClick = { picking = true }, enabled = !offline && !loading) { Text("Choose owner") }
                        DropdownMenu(expanded = picking, onDismissRequest = { picking = false }) {
                            val owners = fleet.state.value.gitHubRepositories().map { it.substringBefore('/') }.distinct().sorted()
                            (listOf("") + owners).forEach { name ->
                                DropdownMenuItem(text = { Text(name.ifEmpty { "My projects" }) }, onClick = {
                                    picking = false
                                    input = name
                                    owner = name
                                    reset(null, null)
                                })
                            }
                        }
                    }
                    Text(if (owner.isEmpty()) "My projects" else "Projects · $owner", style = MaterialTheme.typography.titleMedium)
                } else {
                    TextButton(onClick = { reset(null, null) }, enabled = !offline) { Text("Project · ${project?.title}") }
                    if (view == null) Text("Saved views", style = MaterialTheme.typography.titleMedium)
                    else {
                        TextButton(onClick = { reset(project, null) }, enabled = !offline) { Text("View · ${view?.title}") }
                        SearchField(query, { query = it }, "Search loaded items")
                    }
                }
            }
            items(choices, key = { it.id }) { choice ->
                Card(enabled = !offline, onClick = { if (project == null) reset(choice, null) else reset(project, choice) }) {
                    Text(choice.title, Modifier.fillMaxWidth().padding(Tokens.Space.xl))
                }
            }
            groups.forEach { (status, group) ->
                item { Text(status.ifBlank { "No status" }, style = MaterialTheme.typography.titleMedium) }
                items(group, key = { it.id }) { row ->
                    Card(
                        onClick = { row.issue?.let(onIssue); row.pull?.let(onPull) },
                        enabled = row.issue != null || row.pull != null,
                    ) {
                        ProjectItemLabel(row.title, row.metadata)
                    }
                }
            }
            item {
                when {
                    loading -> Text(if (view == null) "Loading projects and views…" else "Loading project items…")
                    error != null -> {
                        Text(error.orEmpty(), color = MaterialTheme.colorScheme.error)
                        TextButton(onClick = onSettings) { Text("GitHub Settings") }
                        TextButton(onClick = { load(after) }, enabled = !offline) { Text("Retry") }
                    }
                    !offline && choices.isEmpty() && groups.isEmpty() -> {
                        Text(if (view == null) "No accessible projects or views." else "No matching items on loaded pages.")
                        if (query.isNotEmpty()) TextButton(onClick = { query = "" }) { Text("Clear search") }
                    }
                }
                if (!offline && !loading && error == null && next != null) {
                    if (maxOf(rows.size, choices.size) < 500) TextButton(onClick = { load(next) }) { Text("Load more") }
                    else Text("Showing the first 500 results. Choose a narrower view.")
                }
            }
        }
    }
}
