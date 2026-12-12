package org.sheprd.remote.ui.chat

import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.MoreHoriz
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import org.sheprd.model.ContinueReply
import org.sheprd.model.ContinueRequest
import org.sheprd.model.PaneKey
import org.sheprd.model.ResponsePoint
import org.sheprd.model.Transcript
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.net.RemoteStatusException
import org.sheprd.remote.ui.design.AgentIcon
import org.sheprd.remote.ui.design.AgentIconSize

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun ResponseActions(
    point: ResponsePoint?, key: PaneKey, transcript: Transcript, footer: Boolean,
    onFork: (ContinueRequest) -> Unit, content: @Composable () -> Unit,
) {
    val session = transcript.session?.id
    if (point == null || session == null || transcript.readOnly) {
        content()
        return
    }
    var actions by remember(point) { mutableStateOf(false) }
    if (footer) {
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            Box(Modifier.weight(1f)) { content() }
            IconButton(onClick = { actions = true }) { Icon(Icons.Default.MoreHoriz, "Response actions") }
        }
    } else {
        Box(Modifier.pointerInput(point) { detectTapGestures(onLongPress = { actions = true }) }) { content() }
    }
    if (actions) {
        ModalBottomSheet(onDismissRequest = { actions = false }) {
            TextButton(onClick = {
                actions = false
                onFork(ContinueRequest("response", pane = key.pane, session = session, through = point.through, ended = point.ended))
            }, modifier = Modifier.fillMaxWidth()) { Text("Fork from this response") }
        }
    }
}

@Composable
internal fun ChatContinuations(
    fleet: FleetController,
    destination: ContinuationDestination,
    onPending: (PendingContinuation?) -> Unit,
    onDismiss: () -> Unit,
    open: (PaneKey, String) -> Unit,
) {
    val (workspace, pane, initial, pending) = destination
    val uncertain = pending != null
    val scope = rememberCoroutineScope()
    var query by rememberSaveable { mutableStateOf("") }
    var rows by remember { mutableStateOf(emptyList<ContinueReply.Previous>()) }
    var sourceUnavailable by remember { mutableStateOf(false) }
    var expired by remember { mutableStateOf(false) }
    var links by remember { mutableStateOf(emptyList<ContinueReply.Relation>()) }
    var previous by remember { mutableStateOf<ContinueReply.Previous?>(null) }
    var plan by remember { mutableStateOf<ContinueReply?>(null) }
    var busy by remember { mutableStateOf<String?>(null) }
    var problem by remember { mutableStateOf<String?>(null) }
    var name by rememberSaveable { mutableStateOf("") }
    var agent by rememberSaveable { mutableStateOf("") }
    var mode by rememberSaveable { mutableStateOf("context") }
    var launched by remember { mutableStateOf<PaneKey?>(null) }
    var refresh by remember { mutableIntStateOf(0) }

    suspend fun ask(request: ContinueRequest): ContinueReply {
        val (client, token) = fleet.sessionFor(workspace.device)
        return client.continuation(token, request)
    }

    LaunchedEffect(previous, refresh) {
        if (uncertain) {
            problem = "Check the existing request before trying again."
            return@LaunchedEffect
        }
        busy = "Reading history…"
        problem = null
        plan = null
        try {
            val row = previous
            if (row == null && initial.action == "history") {
                if (pane != null) {
                    val related = runCatching { ask(ContinueRequest("links", pane = pane)) }.getOrNull()
                    links = related?.links.orEmpty()
                    sourceUnavailable = related?.hasParent == true && links.none { it.parent }
                }
                rows = ask(initial).sessions
            } else {
                val result = ask(row?.let { ContinueRequest("session", workspace.workspace, id = it.id) } ?: initial)
                agent = result.agents.firstOrNull { if (row == null) it == result.agent else it != result.agent }
                    ?: result.agents.firstOrNull().orEmpty()
                name = if (row == null) "Alternative · ${result.folder}" else "${row.title.take(80)} · Handoff"
                mode = if (row == null) "context" else "status"
                plan = result
            }
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            problem = if (e is RemoteStatusException && e.statusCode == 404) "Update the computer or refresh the original chat."
                else e.message ?: "History unavailable on this computer."
        } finally { busy = null }
    }

    fun go(target: PaneKey, title: String) {
        onDismiss()
        open(target, title)
    }

    fun launchChat(resume: Boolean = false, check: Boolean = false) {
        if (busy != null) return
        val operation = if (check) {
            pending ?: return
        } else {
            if (pending != null) return
            PendingContinuation(plan?.ticket ?: return, resume, if (resume) previous?.title ?: "Chat" else name)
        }
        onPending(operation)
        busy = "Opening chat…"
        problem = null
        scope.launch {
            try {
                val status = operation.status()
                var result = ask(if (check) status else ContinueRequest("open", ticket = operation.ticket,
                    mode = if (operation.resume) "resume" else mode, agent = if (operation.resume) plan?.agent else agent))
                for (step in 1..40) {
                    if (result.state != "opening") break
                    delay(500)
                    busy = "Opening chat… ${step / 2}s"
                    result = ask(status)
                }
                val target = result.pane
                if (target == null) {
                    val opening = result.state == "opening"
                    if (!opening) onPending(null)
                    problem = result.error ?: if (opening) "Check status before trying again." else "The request has not started."
                    if (result.state == "failed") plan = null
                } else {
                    val key = PaneKey(workspace.device, target)
                    launched = key
                    if (!operation.resume) {
                        val (client, token) = fleet.sessionFor(workspace.device)
                        client.renamePane(operation.title, target, token)
                    }
                    go(key, operation.title)
                }
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                expired = launched == null && e is RemoteStatusException && e.statusCode == 404
                problem = when {
                    launched != null -> "Chat opened. Could not save the name."
                    expired -> "Request unavailable. Check the workspace for an open chat before starting again."
                    else -> "Opening unconfirmed. Check status after reconnecting."
                }
            } finally { busy = null }
        }
    }

    fun back() {
        if (busy != null && uncertain) return
        if (previous != null && !uncertain) previous = null else onDismiss()
    }
    Dialog(onDismissRequest = ::back, properties = DialogProperties(usePlatformDefaultWidth = false)) {
        Surface(Modifier.fillMaxSize()) {
            Column(Modifier.safeDrawingPadding().imePadding().padding(horizontal = 16.dp)) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    IconButton(onClick = ::back) { Icon(Icons.Default.Close, "Close") }
                    Text(if (initial.action == "response") "Fork from response" else "Agent history", style = MaterialTheme.typography.titleLarge)
                }
                busy?.let {
                    LinearProgressIndicator(Modifier.fillMaxWidth())
                    Text(it, Modifier.padding(vertical = 8.dp))
                }
                problem?.let {
                    Text(it, color = MaterialTheme.colorScheme.error)
                    when {
                        launched != null -> TextButton(onClick = { launched?.let { key -> go(key, pending?.title ?: name) } }) { Text("Open chat") }
                        expired -> Unit
                        uncertain -> TextButton(onClick = { launchChat(check = true) }) { Text("Check request status") }
                        else -> TextButton(onClick = { refresh++ }) { Text("Try again") }
                    }
                }
                val preview = plan
                if (!uncertain && preview == null && previous == null && initial.action == "history") {
                    OutlinedTextField(query, { query = it }, label = { Text("Title, branch or agent") }, modifier = Modifier.fillMaxWidth())
                    val matches = rows.filter { row -> listOf(row.title, row.branch.orEmpty(), row.agent, row.folder).any { it.contains(query, true) } }
                    LazyColumn {
                        if (sourceUnavailable) item { Text("The original chat is closed or unavailable.") }
                        items(links, key = { "link:${it.pane}" }) { link ->
                            TextButton(onClick = {
                                val target = PaneKey(workspace.device, link.pane)
                                if (link.parent) fleet.responseJump = target to link.through
                                go(target, link.title)
                            }) { Text((if (link.parent) "From " else "Fork · ") + link.title) }
                        }
                        if (matches.isEmpty() && busy == null && problem == null) item {
                            Text(if (query.isBlank()) "No indexed Claude or Codex sessions for this project." else "No matching sessions.")
                        }
                        items(matches, key = { it.id }) { row ->
                            Card(onClick = {
                                val existing = row.open
                                if (existing == null) previous = row else go(PaneKey(workspace.device, existing), row.title)
                            }, modifier = Modifier.fillMaxWidth().padding(vertical = 4.dp)) {
                                ListItem(
                                    leadingContent = { AgentIcon(agent = row.agent, size = AgentIconSize.MEDIUM) },
                                    headlineContent = { Text(row.title) },
                                    supportingContent = {
                                        Text("${row.agent} · ${row.branch ?: row.folder} · ${row.messages} messages")
                                        row.updated?.let { Text(java.text.DateFormat.getDateInstance().format(java.util.Date(it))) }
                                    },
                                    trailingContent = { Text(if (row.open != null) "Open" else if (row.missing) "Folder missing" else "") },
                                )
                            }
                        }
                    }
                } else if (preview != null && !uncertain) {
                    val provider = mode == "provider"
                    val text = if (mode == "status") preview.latest else preview.text
                    LazyColumn(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                        previous?.let { row ->
                            item {
                                Text("${row.title} · ${row.branch ?: row.folder}", style = MaterialTheme.typography.titleMedium)
                                Button(onClick = { launchChat(resume = true) }, enabled = !row.missing) { Text("Resume session") }
                                Text("Original folder. Check for partial edits. No prompt or tool will be retried.")
                            }
                        }
                        item {
                            Text(if (previous == null) "New chat" else "Hand off in a new chat", style = MaterialTheme.typography.titleMedium)
                            OutlinedTextField(name, { name = it.take(120) }, label = { Text("Chat name") }, singleLine = true)
                        }
                        item { Text("Agent", style = MaterialTheme.typography.titleSmall) }
                        items(preview.agents) { choice ->
                            Choice(choice, choice == agent) {
                                if (provider && choice != preview.agent) mode = "context"
                                agent = choice
                            }
                        }
                        item {
                            Text("Context", style = MaterialTheme.typography.titleSmall)
                            Choice(if (previous == null) "Visible transcript" else "Indexed transcript", mode == "context") { mode = "context" }
                            Choice("Last recorded reply", mode == "status") { mode = "status" }
                            if (preview.native && agent == "codex") {
                                Choice("Codex session fork", provider) { mode = "provider" }
                            }
                            if (provider) Text("Codex keeps provider history through this turn, including private tool data or media absent from the preview. Usage may count toward your plan. Requires a compatible Codex version.")
                        }
                        item {
                            if (previous == null) Text("Through this response only. Later messages, drafts and pending sends stay in the original.")
                            if (agent != preview.agent) Text("A different provider will receive this text. Review private details first.")
                            Text("Shared files · ${preview.folder}. The original agent may still be editing these files. Nothing rolls back.")
                            Text(if (provider) "Visible excerpt only" else "Preview · About ${text.toByteArray().size / 4} tokens", style = MaterialTheme.typography.titleMedium)
                            Text(text.ifBlank { "No transferable text available." })
                            if (mode == "status" && preview.latestTruncated) {
                                Text("This reply was shortened. Only the text shown will be included.")
                            }
                            if (mode == "context" && preview.omitted > 0) Text("Earlier text was trimmed to fit. Only the text shown will be included.")
                            if (!provider) Text("Text only. No media, tools or hidden notes. Usage may count toward your plan on first send.")
                        }
                        item {
                            Button(onClick = { launchChat() }, enabled = text.isNotBlank() && agent.isNotBlank() && name.isNotBlank(),
                                modifier = Modifier.fillMaxWidth()) { Text(if (provider) "Fork Codex session" else "Create new chat") }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun Choice(label: String, selected: Boolean, choose: () -> Unit) {
    TextButton(onClick = choose, modifier = Modifier.fillMaxWidth()) {
        RadioButton(selected = selected, onClick = null)
        Text(label, Modifier.weight(1f).padding(start = 12.dp))
    }
}
