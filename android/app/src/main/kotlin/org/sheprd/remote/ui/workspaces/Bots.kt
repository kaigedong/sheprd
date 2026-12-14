package org.sheprd.remote.ui.workspaces

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.widget.Toast
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Groups
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import java.util.Date
import java.util.UUID
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonObjectBuilder
import kotlinx.serialization.json.add
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import kotlinx.serialization.json.putJsonArray
import org.sheprd.model.Created
import org.sheprd.model.NewOptions
import org.sheprd.model.NewWorkspaceRequest
import org.sheprd.model.PaneKey
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.net.BotBackend
import org.sheprd.remote.net.BotPage
import org.sheprd.remote.net.DeviceKey
import org.sheprd.remote.net.RemoteStatusException
import org.sheprd.remote.net.formatCommandTokens
import org.sheprd.remote.net.parseCommandTokens
import org.sheprd.remote.net.sharedBot
import org.sheprd.remote.ui.chat.ChatDrafts
import org.sheprd.remote.ui.design.ComposerAction
import org.sheprd.remote.ui.design.ComposerBar
import org.sheprd.remote.ui.design.FilledField
import org.sheprd.remote.ui.design.Tokens

@Composable
internal fun BotsEntry(
    fleet: FleetController? = null,
    device: String? = null,
    onOpen: ((org.sheprd.model.PaneKey, String) -> Unit)? = null,
) {
    var show by remember(device) { mutableStateOf(false) }
    val title = if (device == null) "Shared bots" else "Bots"
    Card {
        ListItem(
            headlineContent = { Text(title) },
            leadingContent = { Icon(Icons.Rounded.Groups, null) },
            supportingContent = { Text(if (device == null) "Use an invitation" else "Profiles, chats and invitations") },
            modifier = Modifier.clickable { show = true },
        )
    }
    if (show) Dialog(onDismissRequest = { show = false }, properties = DialogProperties(usePlatformDefaultWidth = false)) {
        Surface(Modifier.fillMaxSize()) {
            BotsPanel(title, fleet, device, onOpen) { show = false }
        }
    }
}

/** A created pane can still have refused its first prompt. Stage the exact
 * confirmed text before navigating. Keep the form open if there is no safe
 * place for it, including when the user already typed in the new chat. */
internal fun Created.prepareBotChat(device: String, prompt: String): PaneKey? {
    val key = PaneKey(device, pane?.takeIf { it.isNotBlank() } ?: return null)
    if (!prompted) {
        if (!ChatDrafts[key].isEmpty) return null
        ChatDrafts.update(key) { it.copy(text = prompt) }
    }
    return key
}

private fun operation(op: String, fields: JsonObjectBuilder.() -> Unit = {}): JsonObject =
    buildJsonObject { put("op", op); fields() }

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun BotsPanel(
    title: String,
    fleet: FleetController?,
    device: String?,
    onOpen: ((org.sheprd.model.PaneKey, String) -> Unit)?,
    close: () -> Unit,
) {
    val scope = rememberCoroutineScope()
    val context = LocalContext.current
    val prefs = remember { context.getSharedPreferences("bot-invitations", Context.MODE_PRIVATE) }
    var page by remember { mutableStateOf<BotPage?>(null) }
    var selected by remember { mutableStateOf<String?>(null) }
    var thread by remember { mutableStateOf<String?>(null) }
    var editing by remember { mutableStateOf(false) }
    var profile by remember { mutableStateOf(BotPage.Profile("")) }
    var acpCommandText by remember { mutableStateOf("") }
    var providerKeyDraft by remember { mutableStateOf("") }
    var inviting by remember { mutableStateOf(false) }
    var label by remember { mutableStateOf("") }
    var key by remember { mutableStateOf("") }
    var brief by remember { mutableStateOf("") }
    var taskText by remember { mutableStateOf("") }
    var draft by remember { mutableStateOf("") }
    var paused by remember { mutableStateOf(false) }
    var busy by remember { mutableStateOf(false) }
    var problem by remember { mutableStateOf<String?>(null) }
    var confirmation by remember { mutableStateOf<Pair<String, () -> Unit>?>(null) }
    var invite by remember { mutableStateOf(prefs.getString("last", "").orEmpty()) }
    var myKey by remember { mutableStateOf("") }
    var options by remember { mutableStateOf<NewOptions?>(null) }
    var agent by remember { mutableStateOf("") }
    var folder by remember { mutableStateOf("") }
    val data = page
    val bot = data?.bots?.firstOrNull { it.id == selected }
    val rev = data?.revision ?: 0L
    val owner = fleet != null && device != null
    val runtimeLocked = bot != null && !data?.chats.isNullOrEmpty()

    fun clear() {
        paused = false
        selected = null
        thread = null
        page = null
        editing = false
        inviting = false
        options = null
        folder = ""
        agent = ""
        draft = ""
        taskText = ""
        key = ""
        brief = ""
        label = ""
        acpCommandText = ""
        providerKeyDraft = ""
        problem = null
    }

    fun copy(value: String) {
        context.getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newPlainText(title, value))
        Toast.makeText(context, "Copied", Toast.LENGTH_SHORT).show()
    }

    fun work(block: suspend () -> Unit) {
        if (busy) return
        busy = true
        problem = null
        scope.launch {
            try {
                block()
            } catch (e: CancellationException) {
                throw e
            } catch (e: RemoteStatusException) {
                problem = when (e.statusCode) {
                    403 -> {
                        clear()
                        if (!owner) prefs.edit().remove("last").apply()
                        "Access expired or was revoked."
                    }
                    404 -> "Update Sheprd on the computer to use bots."
                    else -> e.message
                }
            } catch (e: Exception) {
                problem = (e.message ?: "Computer unavailable") + " · Refresh to check delivery."
            } finally {
                busy = false
            }
        }
    }

    fun run(op: String, body: JsonObject) = work {
        val next = if (fleet != null && device != null) fleet.bots(device, body.toString()) else sharedBot(invite, body.toString())
        if (!owner && next.accepted) prefs.edit().putString("last", invite).apply()
        if (op == "list" || op == "delete") clear()
        else if (op != "set_key") selected = next.bots.firstOrNull()?.id
        paused = false
        page = next
        if (op != "set_key") editing = false else providerKeyDraft = ""
        if (op == "edit" || op == "create") {
            folder = profile.folder
            agent = profile.agent
        }
        if (op == "invite") {
            inviting = false
            key = ""
            label = ""
            brief = ""
        }
        if (op == "new" || next.chats.none { it.id == thread }) thread = next.chats.firstOrNull()?.id
        if (op in listOf("new", "send", "forget")) draft = ""
    }

    fun refresh() {
        val id = selected
        if (owner && id == null) run("list", operation("list"))
        else run("read", operation("read") { if (owner) put("bot", id) })
    }

    fun chat(op: String) {
        val request = operation(op) {
            put("revision", rev)
            if (op == "send" || op == "forget") put("chat", thread)
            if (op == "send") {
                put("id", UUID.randomUUID().toString())
                put("text", draft)
            }
        }
        run(op, if (!owner) request else operation("chat") { put("bot", selected); put("request", request) })
    }

    LaunchedEffect(device) {
        if (owner) refresh()
        else work { myKey = withContext(Dispatchers.IO) { DeviceKey.botKey().publicKeyBase64Url } }
    }
    LaunchedEffect(selected) {
        if (owner || selected == null) return@LaunchedEffect
        while (true) {
            kotlinx.coroutines.delay(15_000)
            if (busy || paused) continue
            try {
                sharedBot(invite, operation("check").toString())
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                if (e is RemoteStatusException && e.statusCode == 403) {
                    clear()
                    prefs.edit().remove("last").apply()
                    invite = ""
                    problem = "Access expired or was revoked."
                    return@LaunchedEffect
                }
                paused = true
                problem = "Access paused. Refresh to reconnect. Your draft is unsent."
            }
        }
    }
    val scroll = rememberScrollState()
    LaunchedEffect(selected, editing) { scroll.scrollTo(0) }
    Column(Modifier.fillMaxSize().systemBarsPadding().imePadding().padding(Tokens.Space.l)) {
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
            Text(title, style = MaterialTheme.typography.headlineMedium)
            if (data != null && !editing) TextButton(enabled = !busy, onClick = { refresh() }) { Text("Refresh") }
            IconButton(onClick = close) { Icon(Icons.Rounded.Close, "Close") }
        }
        problem?.let { Text(it, color = MaterialTheme.colorScheme.error) }
        if (paused && !busy) {
            TextButton(onClick = { clear() }) { Text("All bots") }
            return@Column
        }
        if (busy) {
            LinearProgressIndicator(Modifier.fillMaxWidth())
            Text("Waiting for computer…")
            return@Column
        }
        Column(Modifier.weight(1f).verticalScroll(scroll), verticalArrangement = Arrangement.spacedBy(Tokens.Space.m)) {
            if (editing) {
                val backend = profile.backendKind
                Text("Private profile", style = MaterialTheme.typography.titleMedium)
                FilledField(profile.name, { profile = profile.copy(name = it) }, "Name")
                FilledField(profile.instructions, { profile = profile.copy(instructions = it) }, "Instructions")
                FilledField(profile.skill, { profile = profile.copy(skill = it) }, "Skill instructions")
                FilledField(profile.memory, { profile = profile.copy(memory = it) }, "Private memory")
                Text("Clear memory to stop including it in new prompts. Earlier messages remain.")
                Text("Text & shared bot backend", style = MaterialTheme.typography.titleMedium)
                FlowRow(horizontalArrangement = Arrangement.spacedBy(Tokens.Space.s)) {
                    BotBackend.entries.forEach { choice ->
                        FilterChip(
                            selected = backend == choice,
                            enabled = !runtimeLocked,
                            onClick = {
                                profile = profile.copy(
                                    backend = choice.wire,
                                    endpoint = if (choice.usesEndpoint) profile.endpoint else "",
                                )
                                if (choice != BotBackend.ACP) acpCommandText = ""
                                providerKeyDraft = ""
                            },
                            label = { Text(choice.label) },
                        )
                    }
                }
                if (runtimeLocked) {
                    Text("Delete existing text conversations before changing backend or model.")
                } else if (backend == BotBackend.ACP) {
                    val hostAgents = data?.agents.orEmpty()
                    if (hostAgents.isNotEmpty()) {
                        Text("Built-in ACP agent (or enter a custom command below)")
                        FlowRow(horizontalArrangement = Arrangement.spacedBy(Tokens.Space.s)) {
                            hostAgents.forEach { a ->
                                FilterChip(
                                    selected = profile.agent == a.id,
                                    onClick = {
                                        val next = if (profile.agent == a.id) "" else a.id
                                        profile = profile.copy(agent = next)
                                        if (next.isNotEmpty()) acpCommandText = ""
                                    },
                                    label = { Text(if (a.installed) a.name else "${a.name} (not installed)") },
                                )
                            }
                        }
                    } else {
                        FilledField(profile.agent, { profile = profile.copy(agent = it) }, "ACP agent ID (e.g. claude, codex, gemini)")
                    }
                    FilledField(acpCommandText, { acpCommandText = it }, "Custom ACP command (optional, e.g. my-acp --acp)")
                    FilledField(profile.model, { profile = profile.copy(model = it) }, backend.modelPlaceholder)
                    Text("Runs in an isolated empty directory with no MCP servers and all tool permissions denied.")
                } else {
                    FilledField(profile.model, { profile = profile.copy(model = it) }, backend.modelPlaceholder)
                    if (backend.usesEndpoint) {
                        val endpointLabel = if (backend == BotBackend.OLLAMA) {
                            "Optional Ollama URL (default http://127.0.0.1:11434)"
                        } else {
                            "Endpoint URL (HTTPS or local HTTP)"
                        }
                        FilledField(profile.endpoint, { profile = profile.copy(endpoint = it) }, endpointLabel)
                    }
                    if (backend.acceptsKey) {
                        val status = data?.providers?.firstOrNull { it.backend == backend.wire }
                        val keyStatus = when {
                            status?.saved == true -> "${backend.label} API key saved in ~/.config/sheprd on this computer."
                            status?.configured == true && backend.requiresKey -> "${backend.label} API key detected from host environment."
                            backend.requiresKey -> "Save an API key below or set the host environment variable."
                            else -> "Optional ${backend.label} API key (stored privately on host)."
                        }
                        Text(keyStatus)
                        FilledField(providerKeyDraft, { providerKeyDraft = it }, "Provider API key (stored privately on host)")
                        Row(horizontalArrangement = Arrangement.spacedBy(Tokens.Space.s)) {
                            Button(
                                enabled = providerKeyDraft.isNotBlank(),
                                onClick = {
                                    run("set_key", operation("set_key") {
                                        put("provider", backend.wire)
                                        put("key", providerKeyDraft.trim())
                                        if (bot != null) put("bot", bot.id)
                                    })
                                },
                            ) { Text("Save ${backend.label} key") }
                            if (status?.saved == true) {
                                TextButton(onClick = {
                                    run("set_key", operation("set_key") {
                                        put("provider", backend.wire)
                                        put("key", "")
                                        if (bot != null) put("bot", bot.id)
                                    })
                                }) { Text("Clear key") }
                            }
                        }
                    }
                    if (backend == BotBackend.OLLAMA) {
                        Text("Leave the model blank to use workspace agents only.")
                    }
                }
                if (fleet != null && device != null) {
                    TextButton(onClick = { work { options = fleet.newOptions(device).getOrThrow() } }) {
                        Text("Workspace defaults")
                    }
                    options?.let { opt ->
                        Text("Choose an agent and folder, or leave them open until launch.")
                        opt.agents.forEach { choice ->
                            FilterChip(profile.agent == choice.id, {
                                profile = profile.copy(agent = if (profile.agent == choice.id) "" else choice.id)
                            }, { Text(choice.name) })
                        }
                        opt.folders.forEach { path ->
                            FilterChip(profile.folder == path, {
                                profile = profile.copy(folder = if (profile.folder == path) "" else path)
                            }, { Text(path) })
                        }
                    }
                }
                Button(enabled = profile.name.isNotBlank(), onClick = {
                    val action = if (bot == null) "create" else "edit"
                    val tokens = if (backend == BotBackend.ACP) parseCommandTokens(acpCommandText) else emptyList()
                    val endpoint = if (backend.usesEndpoint) profile.endpoint.trim() else ""
                    run(action, operation(action) {
                        if (bot != null) put("bot", bot.id)
                        put("revision", rev)
                        put("profile", buildJsonObject {
                            put("name", profile.name)
                            put("backend", backend.wire)
                            put("agent", profile.agent)
                            put("folder", profile.folder)
                            put("model", profile.model)
                            put("endpoint", endpoint)
                            putJsonArray("acp_command") { tokens.forEach { add(it) } }
                            put("instructions", profile.instructions)
                            put("skill", profile.skill)
                            put("memory", profile.memory)
                        })
                    })
                }) { Text("Save bot") }
                TextButton(onClick = { editing = false }) { Text("Cancel") }
                if (bot != null) TextButton(onClick = {
                    confirmation = "Delete this bot, chats and all grants?" to {
                        run("delete", operation("delete") { put("bot", bot.id); put("revision", rev) })
                    }
                }) { Text("Delete bot") }
            } else if (bot == null) {
                if (owner) {
                    if (data == null) Button(onClick = { refresh() }) { Text("Retry") }
                    else {
                        if (data.bots.isEmpty()) Text("No bots on this computer yet.")
                        data.bots.forEach { b ->
                            ListItem(headlineContent = { Text(b.profile.name) }, modifier = Modifier.clickable {
                                run("read", operation("read") { put("bot", b.id) })
                            })
                        }
                        Button(onClick = {
                            profile = BotPage.Profile("")
                            acpCommandText = ""
                            providerKeyDraft = ""
                            editing = true
                        }) { Text("New bot") }
                    }
                } else {
                    Text("Send this public key directly to the owner and verify it with them.")
                    Button(enabled = myKey.isNotEmpty(), onClick = { copy(myKey) }) { Text("Copy device key") }
                    FilledField(invite, { invite = it }, "Paste invitation")
                    Button(enabled = invite.isNotBlank(), onClick = { refresh() }) { Text("Review invitation or reconnect") }
                    TextButton(onClick = { prefs.edit().remove("last").apply(); invite = "" }) { Text("Forget invitation") }
                }
            } else {
                TextButton(onClick = { clear(); if (owner) run("list", operation("list")) }) { Text("All bots") }
                Text(bot.profile.name, style = MaterialTheme.typography.headlineMedium)
                if (bot.profile.hasTextBackend || bot.profile.model.isNotBlank()) {
                    Text("${bot.profile.backendSummary} · ${data.remaining} requests left · Resets at 00:00 UTC")
                }
                if (!owner) {
                    Text(bot.profile.instructions)
                    Text("The owner could read messages. Text only. No files or tools. Expires ${Date(data.expires * 1000)}.")
                    if (!data.accepted) Button(onClick = { chat("accept") }) { Text("Accept invitation") }
                } else TextButton(onClick = {
                    profile = bot.profile
                    acpCommandText = formatCommandTokens(bot.profile.acpCommand)
                    providerKeyDraft = ""
                    editing = true
                }) { Text("Edit profile, backend and memory") }
                if (data.accepted && (bot.profile.hasTextBackend || bot.profile.model.isNotBlank())) {
                    Text("Your conversations", style = MaterialTheme.typography.titleMedium)
                    data.chats.forEach { c ->
                        ListItem(
                            headlineContent = { Text(c.turns.firstOrNull()?.question ?: "New conversation", maxLines = 1) },
                            leadingContent = { RadioButton(selected = c.id == thread, onClick = null) },
                            modifier = Modifier.clickable { if (thread != c.id) { thread = c.id; draft = "" } },
                        )
                    }
                    Button(onClick = { chat("new") }) { Text("New conversation") }
                    data.chats.find { it.id == thread }?.let { c ->
                        c.turns.forEach { turn ->
                            Card { Text(turn.question, Modifier.padding(Tokens.Space.m)) }
                            Text(turn.answer)
                        }
                        ComposerBar(
                            draft, { draft = it }, "Message", if (data.busy) ComposerAction.STOP else ComposerAction.SEND,
                            onAction = { chat(if (data.busy) "stop" else "send") },
                            actionEnabled = data.busy || (data.remaining > 0 && draft.isNotBlank()), attach = {},
                        )
                        TextButton(onClick = { confirmation = "Delete this conversation?" to { chat("forget") } }) { Text("Delete conversation") }
                    }
                }
                if (fleet != null && device != null) {
                    Text("Workspace agent", style = MaterialTheme.typography.titleMedium)
                    TextButton(onClick = {
                        work {
                            options = fleet.newOptions(device).getOrThrow()
                            agent = bot.profile.agent
                            folder = bot.profile.folder
                        }
                    }) { Text("Choose agent and folder") }
                    options?.let { opt ->
                        opt.agents.forEach { choice ->
                            FilterChip(agent == choice.id, { agent = choice.id }, { Text(choice.name) })
                        }
                        opt.folders.forEach { path -> FilterChip(folder == path, { folder = path }, { Text(path) }) }
                        FilledField(taskText, { taskText = it }, "Workspace task")
                        Button(enabled = folder in opt.folders && opt.agents.any { it.id == agent } && taskText.isNotBlank(), onClick = {
                            confirmation = "Send this profile, memory and task to $agent in $folder with normal agent permissions?" to {
                                work {
                                    val p = bot.profile
                                    val req = NewWorkspaceRequest(
                                        cwd = folder, agent = agent, title = p.name, separate = true,
                                        prompt = "You are ${p.name}. ${p.instructions}\n${p.skill}\n${p.memory}\n\n$taskText",
                                    )
                                    val created = fleet.createWorkspaceResult(device, req).getOrThrow()
                                    val pane = created.prepareBotChat(device, req.prompt)
                                    if (pane == null) {
                                        problem = if (created.prompted) "Workspace created. Check Home for the chat."
                                        else "Workspace created, but the prompt was not sent. Your task is still here. Check Home before retrying."
                                    } else {
                                        if (!created.prompted) {
                                            Toast.makeText(context, "Prompt not sent. Review the draft and send it when ready.", Toast.LENGTH_LONG).show()
                                        }
                                        close()
                                        onOpen?.invoke(pane, p.name)
                                    }
                                }
                            }
                        }) { Text("Start workspace chat…") }
                    }
                    Text("People & access", style = MaterialTheme.typography.titleMedium)
                    data.invitations.forEach { g ->
                        Card(Modifier.fillMaxWidth()) {
                            Column(Modifier.padding(Tokens.Space.l)) {
                                Text("${g.label} · ${if (g.accepted) "Active" else "Invited"} · ${g.remaining} left")
                                Text(g.brief)
                                Text("Expires ${Date(g.expires * 1000)}")
                                if (data.address.isNotEmpty()) TextButton(onClick = { copy("${data.address} ${g.id}") }) { Text("Copy invitation") }
                                TextButton(onClick = {
                                    confirmation = "End ${g.label}’s access and delete their chats?" to {
                                        run("revoke", operation("revoke") { put("bot", bot.id); put("grant", g.id) })
                                    }
                                }) { Text("Revoke") }
                            }
                        }
                    }
                    if (bot.profile.hasTextBackend) {
                        if (data.address.isEmpty()) Text("Enable direct access on the computer to share.")
                        else TextButton(onClick = { inviting = !inviting }) { Text("Invite a trusted device") }
                        if (inviting) {
                            FilledField(label, { label = it }, "Person")
                            FilledField(key, { key = it.trim() }, "Their verified public key")
                            FilledField(brief, { brief = it }, "Exact shared instructions")
                            Button(enabled = label.isNotBlank() && key.isNotBlank() && brief.isNotBlank(), onClick = {
                                confirmation = "Give $label four requests per day for seven days? Only name, backend label and shared instructions are included." to {
                                    run("invite", operation("invite") {
                                        put("bot", bot.id); put("revision", rev); put("key", key)
                                        put("label", label); put("brief", brief)
                                    })
                                }
                            }) { Text("Review access") }
                        }
                    }
                }
            }
        }
    }
    confirmation?.let { (message, action) ->
        AlertDialog(
            onDismissRequest = { confirmation = null },
            text = { Text(message) },
            confirmButton = { TextButton(onClick = { confirmation = null; action() }) { Text("Confirm") } },
            dismissButton = { TextButton(onClick = { confirmation = null }) { Text("Cancel") } },
        )
    }
}
