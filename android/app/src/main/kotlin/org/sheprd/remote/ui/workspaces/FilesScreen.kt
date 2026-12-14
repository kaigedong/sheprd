package org.sheprd.remote.ui.workspaces

import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.filled.Description
import androidx.compose.material.icons.filled.Folder
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.Tune
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.launch
import java.io.File
import java.util.UUID
import org.sheprd.remote.ui.components.VideoActivity
import org.sheprd.remote.ui.library.LibraryWords
import org.sheprd.model.*
import org.sheprd.remote.data.FileDraftStore
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.data.files
import org.sheprd.remote.ui.DetailRoute
import org.sheprd.remote.ui.design.Tokens

@Composable
private fun supportedFiles(fleet: FleetController, key: WorkspaceKey, branch: String?, online: Boolean): DetailRoute.Files? {
    var route by remember(key, branch) { mutableStateOf<DetailRoute.Files?>(null) }
    LaunchedEffect(key, branch, online) {
        if (online && !branch.isNullOrEmpty()) {
            route = runCatching { fleet.files(key, FileQuery("probe", branch)) }.getOrNull()?.let {
                DetailRoute.Files(key, branch, it.checkout)
            }
        }
    }
    return route
}

@Composable
internal fun FilesEntry(fleet: FleetController, key: WorkspaceKey, branch: String?, online: Boolean, open: (DetailRoute.Files) -> Unit) {
    val route = supportedFiles(fleet, key, branch, online) ?: return
    ListItem(
        headlineContent = { Text("Files") },
        supportingContent = { Text("Browse this worktree") },
        leadingContent = { Icon(Icons.Default.Folder, contentDescription = null) },
        modifier = Modifier.clickable { open(route) },
    )
}

internal fun sourceHash(text: String): String =
    Base64Url.encode(java.security.MessageDigest.getInstance("SHA-256").digest(text.toByteArray()))

@Composable
internal fun DiffFilesEntry(fleet: FleetController, key: WorkspaceKey, path: String, line: DiffLine, open: (DetailRoute.Files) -> Unit) {
    val state by fleet.state.collectAsState()
    val machine = state.machines.firstOrNull { it.computer.device == key.device }
    val branch = machine?.home?.workspaces?.firstOrNull { it.id == key.workspace }?.branch
    val route = supportedFiles(fleet, key, branch, true) ?: return
    TextButton(onClick = { open(route.copy(path = path, line = line.new, expectedHash = sourceHash(line.text))) }) {
        Text("Open line " + line.new + " in Files")
    }
}

@Composable
internal fun FileBreadcrumb(path: String, visit: (String) -> Unit) {
    Row(Modifier.horizontalScroll(rememberScrollState())) {
        TextButton(onClick = { visit("") }) { Text("Root") }
        val parts = path.split('/').filter { it.isNotEmpty() }
        parts.forEachIndexed { i, name ->
            TextButton(onClick = { visit(parts.take(i + 1).joinToString("/")) }) { Text("›  $name") }
        }
    }
}

internal fun DetailRoute.Files.query(action: String) = FileQuery(action, branch, checkout, path.orEmpty())

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun FilesScreen(fleet: FleetController, route: DetailRoute.Files, back: () -> Unit, attach: AttachSource? = null,
                         open: (DetailRoute.Files) -> Unit) {
    val context = LocalContext.current
    val store = remember(route.key) { FileDraftStore(context.applicationContext, route.key.device) }
    val state by fleet.state.collectAsState()
    val machine = state.machines.firstOrNull { it.computer.device == route.key.device }
    val workspace = machine?.home?.workspaces?.firstOrNull { it.id == route.key.workspace }
    val id = route.key.workspace + "\u0000" + route.checkout
    Column(Modifier.fillMaxSize().imePadding()) {
        TopAppBar(
            title = { Text(route.path?.substringAfterLast('/') ?: "Files", maxLines = 1) },
            navigationIcon = { IconButton(onClick = back) { Icon(Icons.AutoMirrored.Filled.ArrowBack, "Back") } },
        )
        Text(listOfNotNull(workspace?.label, route.branch, machine?.computer?.name).joinToString(" · "),
            Modifier.padding(horizontal = Tokens.Space.xl), style = MaterialTheme.typography.bodySmall)
        if (route.path != null) {
            SourceScreen(fleet, route, store, id, workspace?.chats.orEmpty(), attach)
        } else {
            Browser(fleet, route, store, id, open)
        }
    }
}

@Composable
private fun Browser(fleet: FleetController, route: DetailRoute.Files, store: FileDraftStore, id: String, open: (DetailRoute.Files) -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var download by remember(id) { mutableStateOf<String?>(null) }
    fun play(path: String) {
        if (download != null) return
        download = "Downloading video…"
        scope.launch {
            try {
                val (client, token) = fleet.sessionFor(route.key.device)
                val cache = fleet.repository.cache
                val file = File(cache.shared, UUID.randomUUID().toString() + "-video." + path.substringAfterLast('.'))
                cache.hold(file, handoff = true).use {
                    client.downloadWorkspaceVideo(route.key.workspace, route.copy(path = path).query("video"), file, token) { read, total ->
                        download = LibraryWords.progress(read, total)
                    }
                    ensureActive()
                    VideoActivity.open(context, file)
                }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (error: Exception) {
                fleet.notify(error.message ?: "Couldn’t open video.")
            } finally {
                download = null
            }
        }
    }
    var folder by rememberSaveable(id) { mutableStateOf("") }
    var query by rememberSaveable(id) { mutableStateOf("") }
    var content by rememberSaveable(id) { mutableStateOf(false) }
    var hidden by rememberSaveable(id) { mutableStateOf(false) }
    var ignored by rememberSaveable(id) { mutableStateOf(false) }
    var options by remember { mutableStateOf(false) }
    var more by remember { mutableStateOf(false) }
    var partial by remember { mutableStateOf(false) }
    var offset by remember { mutableIntStateOf(0) }
    var retry by remember { mutableIntStateOf(0) }
    var error by remember { mutableStateOf<String?>(null) }
    var loading by remember { mutableStateOf(true) }
    var entries by remember { mutableStateOf<List<FileAnswer.Entry>>(emptyList()) }
    var drafts by remember { mutableStateOf<List<String>>(emptyList()) }
    fun visit(path: String) {
        offset = 0
        query = ""
        folder = path
    }

    LaunchedEffect(id, folder, query, content, hidden, ignored, offset, retry) {
        loading = true
        error = null
        more = false
        partial = false
        if (offset == 0) entries = emptyList()
        try {
            drafts = store.load(id).keys.sorted()
            if (query.isNotBlank()) delay(240)
            val action = when { query.isBlank() -> "list"; content -> "content"; else -> "name" }
            val result = fleet.files(route.key, route.query(action).copy(
                path = folder, query = query, hidden = hidden, ignored = ignored, offset = offset,
            ))
            val previous = entries.size
            entries = (entries + result.entries).distinct()
            more = result.more && entries.size > previous
            partial = result.partial
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            error = e.message ?: "Could not load files"
        } finally { loading = false }
    }

    Column(Modifier.padding(horizontal = Tokens.Space.xl)) {
        OutlinedTextField(
            value = query, onValueChange = { query = it; offset = 0 },
            modifier = Modifier.fillMaxWidth(), singleLine = true, placeholder = { Text("Search this worktree") },
            trailingIcon = {
                IconButton(onClick = { options = true }) { Icon(Icons.Default.Tune, "Visibility") }
                DropdownMenu(expanded = options, onDismissRequest = { options = false }) {
                    DropdownMenuItem(text = { Text("Show hidden files") }, leadingIcon = { Checkbox(hidden, null) },
                        onClick = { hidden = !hidden; visit("") })
                    DropdownMenuItem(text = { Text("Include ignored files") }, leadingIcon = { Checkbox(ignored, null) },
                        onClick = { ignored = !ignored; visit("") })
                    DropdownMenuItem(text = { Text("Refresh") }, onClick = { offset = 0; retry++; options = false })
                }
            },
        )
        if (query.isBlank()) FileBreadcrumb(folder, ::visit) else Row(horizontalArrangement = Arrangement.spacedBy(Tokens.Space.m)) {
            FilterChip(!content, { content = false; offset = 0 }, { Text("Name") })
            FilterChip(content, { content = true; offset = 0 }, { Text("Content") })
        }
        download?.let {
            LinearProgressIndicator(Modifier.fillMaxWidth())
            Text(it, style = MaterialTheme.typography.bodySmall)
        }
        LazyColumn {
            items(drafts) { path ->
                TextButton(onClick = { open(route.copy(path = path)) }) { Text("Resume draft · $path") }
            }
            items(entries) { entry ->
                val video = !entry.directory && VideoSource.isFile(entry.path)
                ListItem(
                    headlineContent = { Text(if (query.isBlank()) entry.path.substringAfterLast('/') else entry.path) },
                    leadingContent = { Icon(if (entry.directory) Icons.Default.Folder else if (video) Icons.Default.PlayArrow else Icons.Default.Description, null) },
                    supportingContent = entry.snippet?.let { snippet -> {
                        Text("Line " + entry.line + " · " + snippet, fontFamily = FontFamily.Monospace, maxLines = 2)
                    } },
                    modifier = Modifier.clickable {
                        if (entry.directory) visit(entry.path)
                        else if (video) play(entry.path)
                        else open(route.copy(path = entry.path, line = entry.line))
                    },
                )
            }
            item {
                when {
                    loading -> { LinearProgressIndicator(); Text(if (query.isBlank()) "Listing files" else "Searching worktree") }
                    error != null -> { Text(error.orEmpty()); TextButton(onClick = { retry++ }) { Text("Retry") } }
                    entries.isEmpty() -> Text(if (query.isBlank()) "No visible files" else "No matches")
                    more -> TextButton(onClick = { offset = entries.size }) { Text("Load more") }
                }
                if (partial) Text("Partial results. Refine your search.")
            }
        }
    }
}
