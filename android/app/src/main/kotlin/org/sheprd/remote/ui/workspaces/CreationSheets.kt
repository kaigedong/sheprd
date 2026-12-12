package org.sheprd.remote.ui.workspaces

import android.net.Uri
import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.filled.AccountTree
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.filled.ChevronRight
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.FolderOpen
import androidx.compose.material.icons.filled.Layers
import androidx.compose.material.icons.filled.Search
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.launch
import org.sheprd.model.AgentChoice
import org.sheprd.model.Home
import org.sheprd.model.NewOptions
import org.sheprd.model.NewProjectRequest
import org.sheprd.model.NewWorkspaceRequest
import org.sheprd.remote.system.prepareSharedImage
import org.sheprd.remote.ui.chat.ClipboardPictures
import org.sheprd.model.RecentWorkspace
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.data.MachineLinkState
import org.sheprd.remote.data.MachineState
import org.sheprd.remote.ui.design.AgentIcon
import org.sheprd.remote.ui.design.RepositoryAvatar
import org.sheprd.remote.ui.design.SettingsItemPosition
import org.sheprd.remote.ui.design.SettingsSwitchRow
import org.sheprd.remote.ui.design.Tokens

internal data class FolderDisplay(
    val path: String,
    val name: String,
    val shortPath: String,
    val isWorktree: Boolean,
    val worktreeRepo: String? = null,
)

internal object FolderPaths {
    private val homePrefix = Regex("^/(Users|home)/[^/]+")
    private val worktreeDir = Regex("""/(\.herdr|\.sheprd)/worktrees/(.+)$""")

    fun shorten(path: String): String {
        val trimmed = path.trimEnd('/')
        if (trimmed.isEmpty()) return path
        return homePrefix.replaceFirst(trimmed, "~")
    }

    fun describe(path: String): FolderDisplay {
        val trimmed = path.trimEnd('/')
        val name = trimmed.substringAfterLast('/').ifEmpty { trimmed.ifEmpty { "/" } }
        val wtMatch = worktreeDir.find(trimmed)
        val wtRest = wtMatch?.groupValues?.getOrNull(2)?.split('/')?.filter { it.isNotEmpty() }
        val isWorktree = wtMatch != null ||
            name.startsWith("worktree-") ||
            (name.startsWith("agent-") && name.length > 32)
        val repo = if (wtRest != null && wtRest.size >= 2) wtRest.first() else null
        return FolderDisplay(
            path = path,
            name = name,
            shortPath = shorten(trimmed),
            isWorktree = isWorktree,
            worktreeRepo = repo,
        )
    }

    /** Picks the cleanest initial project folder (preferring real repositories over linked worktree slugs). */
    fun defaultFolder(options: NewOptions): String {
        val recentClean = options.recent.firstOrNull { !describe(it).isWorktree }
        if (recentClean != null) return recentClean
        val rootFirst = options.roots.asSequence().flatMap { it.folders.asSequence() }.firstOrNull()
        if (rootFirst != null) return rootFirst
        return options.folders.firstOrNull().orEmpty()
    }
}

/**
 * The computer a new workspace starts on: the one asked for, else the last one used while it is
 * online, else one that is. [waits] keeps the last one while it still connects, as on a fresh launch,
 * where another may only have been quicker.
 */
internal fun defaultComputer(
    initial: String?,
    recent: RecentWorkspace.Made?,
    machines: List<MachineState>,
    waits: Boolean = false,
): String {
    if (initial != null) return initial
    val last = machines.firstOrNull { it.computer.device == recent?.device }
    if (waits && last?.status == MachineLinkState.CONNECTING) return last.computer.device
    val candidates = machines.filter { it.status == MachineLinkState.ONLINE }.ifEmpty { machines }
    val chosen = candidates.firstOrNull { it.computer.device == recent?.device } ?: candidates.firstOrNull()
    return chosen?.computer?.device.orEmpty()
}

/** How long the form waits for the last computer to connect before it starts on another. */
private const val LAST_COMPUTER_WAIT_MS = 4_000L

private enum class WorkspaceStartMode(val label: String) {
    WORKTREE("New worktree"),
    FOLDER("Open folder"),
}

private enum class NewWorkspaceStep {
    FORM,
    COMPUTER,
    PROJECT,
}

/** The new workspace form, which opens as the last workspace was created, from this phone or another ([RecentWorkspace]). */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
fun NewWorkspaceSheet(
    fleet: FleetController,
    initialDevice: String? = null,
    initialFolder: String? = null,
    /** Where the person stands, so the workspace opens by itself only if they stay. */
    origin: String = "",
    onDismiss: () -> Unit,
) {
    val state by fleet.state.collectAsState()
    var createInBackground by remember { mutableStateOf(fleet.repository.createWorkspaceInBackground) }
    val scope = rememberCoroutineScope()
    val context = LocalContext.current

    val recent = remember { fleet.recentWorkspace() }

    var selectedDevice by remember { mutableStateOf(defaultComputer(initialDevice, recent, state.machines)) }
    var options by remember { mutableStateOf<NewOptions?>(null) }
    // The computer [options] came from, which has proven it answers.
    var loadedFrom by remember { mutableStateOf<String?>(null) }
    var loadingOptions by remember { mutableStateOf(false) }
    // The person picked a computer or folder, which the form then never changes by itself.
    var picked by remember { mutableStateOf(false) }
    // On a fresh launch no computer is online yet, so the last one gets a moment to connect.
    var waits by remember { mutableStateOf(state.machines.none { it.status == MachineLinkState.ONLINE }) }
    var folder by remember { mutableStateOf(initialFolder.orEmpty()) }
    var step by remember { mutableStateOf(NewWorkspaceStep.FORM) }
    // Always a new worktree when the form opens, whatever the last one started from: a
    // workspace in the folder itself shares its checkout, which is rarely what was meant.
    var startMode by remember { mutableStateOf(WorkspaceStartMode.WORKTREE) }
    var branchOrTitle by remember { mutableStateOf("") }
    val proposedBranch = remember { NewWorkspaceRequest.proposedBranch() }
    var selectedAgent by remember { mutableStateOf("") }
    var prompt by remember { mutableStateOf("") }
    // Sent with the first prompt; uploaded when Create is tapped.
    var pictures by remember { mutableStateOf<List<Uri>>(emptyList()) }
    var uploading by remember { mutableStateOf(false) }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }

    // Pasted pictures are the app's own copies: once the sheet goes, sent or
    // cancelled, they are read or abandoned, so they go too.
    val leftPictures by rememberUpdatedState(pictures)
    DisposableEffect(Unit) {
        onDispose { ClipboardPictures.discard(context, leftPictures) }
    }

    LaunchedEffect(Unit) {
        delay(LAST_COMPUTER_WAIT_MS)
        waits = false
    }

    // Follows the computers as they connect, until the form has one that answers.
    LaunchedEffect(state.machines, waits) {
        if (picked || busy || loadedFrom != null) return@LaunchedEffect
        selectedDevice = defaultComputer(initialDevice, recent, state.machines, waits)
    }

    val selectedOnline = state.machines.any {
        it.computer.device == selectedDevice && it.status == MachineLinkState.ONLINE
    }
    // Read again once the computer connects, if it did not answer before.
    LaunchedEffect(selectedDevice, selectedOnline) {
        if (selectedDevice.isNotEmpty() && loadedFrom != selectedDevice) {
            loadingOptions = true
            error = null
            val loaded = fleet.newOptions(selectedDevice)
            // Another computer was chosen meanwhile: this answer is not for the form.
            ensureActive()
            loaded
                .onSuccess { opt ->
                    options = opt
                    loadedFrom = selectedDevice
                    if (folder.isEmpty() || (initialFolder == null && folder !in opt.folders)) {
                        val home = fleet.state.value.machines.firstOrNull { it.computer.device == selectedDevice }?.home
                        folder = recent?.folder(selectedDevice, opt, home) ?: FolderPaths.defaultFolder(opt)
                    }
                    selectedAgent = opt.startingAgent(selectedAgent, recent, fleet.settings.value.recentAgent)?.id.orEmpty()
                }
                .onFailure { err ->
                    error = err.message
                }
            loadingOptions = false
        }
    }

    fun submit() {
        if (busy || selectedDevice.isEmpty() || folder.isBlank()) return
        val autoOpenFrom = origin.takeUnless { createInBackground }
        busy = true
        error = null
        scope.launch {
            val trimmed = branchOrTitle.trim()
            val worktree = startMode == WorkspaceStartMode.WORKTREE
            val branchName = when {
                !worktree -> ""
                trimmed.isNotEmpty() -> trimmed
                else -> proposedBranch
            }
            val device = selectedDevice
            // The composer is locked while busy, so these are the pictures sent.
            val sent = pictures
            val ids = if (sent.isEmpty()) {
                emptyList()
            } else {
                uploading = true
                val jpegs = sent.map { prepareSharedImage(context, it)?.jpegBytes }
                if (jpegs.any { it == null }) {
                    // Never a workspace with fewer pictures than were chosen.
                    uploading = false
                    error = "A picture could not be read. Remove it, or choose it again."
                    busy = false
                    return@launch
                }
                val uploaded = fleet.uploadImages(device, jpegs.filterNotNull())
                uploading = false
                uploaded.getOrElse {
                    error = it.message ?: "Could not upload the pictures"
                    busy = false
                    return@launch
                }
            }
            val request = NewWorkspaceRequest(
                cwd = folder.trim(),
                branch = branchName,
                agent = selectedAgent.ifBlank { fleet.settings.value.recentAgent.ifBlank { "claude" } },
                prompt = prompt.trim(),
                attachments = ids,
                title = trimmed.takeIf { !worktree && it.isNotEmpty() },
            )
            // Kept only once the workspace exists.
            val remember = {
                val home = fleet.state.value.machines.firstOrNull { it.computer.device == device }?.home
                fleet.rememberWorkspace(
                    RecentWorkspace.Made(
                        device,
                        RecentWorkspace(
                            folder = request.cwd,
                            project = RecentWorkspace.project(request.cwd, home),
                            start = if (worktree) RecentWorkspace.START_NEW_BRANCH else RecentWorkspace.START_FOLDER,
                            opens = RecentWorkspace.OPENS_CHAT,
                            agent = request.agent,
                            updatedMs = System.currentTimeMillis(),
                        ),
                    ),
                )
            }
            // The form closes once the computer accepts it; a toast follows
            // each step and offers Open when staying on the current screen.
            val accepted = fleet.startCreation(device, request, autoOpenFrom, onMade = remember)
            if (accepted.getOrNull() == true) {
                onDismiss()
                return@launch
            }
            accepted.exceptionOrNull()?.let {
                error = it.message ?: "Could not create workspace"
                busy = false
                return@launch
            }
            // An older computer: wait for it here, as before.
            fleet.createWorkspaceResult(device, request).onSuccess { created ->
                remember()
                onDismiss()
                fleet.creations.made(device, request, autoOpenFrom, created)
            }.onFailure {
                error = it.message ?: "Could not create workspace"
                busy = false
            }
        }
    }

    val computerOptions = remember(state.machines) {
        state.machines.map { it.toSelectOption() }
    }

    BackHandler(enabled = !busy) {
        if (step != NewWorkspaceStep.FORM) {
            step = NewWorkspaceStep.FORM
        } else {
            onDismiss()
        }
    }

    Surface(
        modifier = Modifier.fillMaxSize(),
        color = MaterialTheme.colorScheme.surface,
    ) {
        AnimatedContent(
            targetState = step,
            transitionSpec = {
                val forward = targetState != NewWorkspaceStep.FORM && initialState == NewWorkspaceStep.FORM
                val enter = slideInHorizontally(animationSpec = tween(220)) { if (forward) it / 6 else -it / 6 } +
                    fadeIn(animationSpec = tween(160, delayMillis = 40))
                val exit = slideOutHorizontally(animationSpec = tween(140)) { if (forward) -it / 10 else it / 10 } +
                    fadeOut(animationSpec = tween(100))
                enter togetherWith exit
            },
            label = "new_workspace_nav",
            modifier = Modifier.fillMaxSize(),
        ) { activeStep ->
            when (activeStep) {
                NewWorkspaceStep.COMPUTER -> ComputerPickerView(
                    options = computerOptions,
                    selectedId = selectedDevice,
                    fullScreen = true,
                    onSelect = { chosen ->
                        picked = true
                        if (selectedDevice != chosen) {
                            selectedDevice = chosen
                            loadedFrom = null
                            if (initialFolder == null) folder = ""
                        }
                        step = NewWorkspaceStep.FORM
                    },
                    onBack = { step = NewWorkspaceStep.FORM },
                )

                NewWorkspaceStep.PROJECT -> FolderPickerView(
                    options = options,
                    selectedFolder = folder,
                    onSelect = { chosen ->
                        folder = chosen
                        picked = true
                        step = NewWorkspaceStep.FORM
                    },
                    onBack = { step = NewWorkspaceStep.FORM },
                )

                NewWorkspaceStep.FORM -> Column(
                    modifier = Modifier
                        .fillMaxSize()
                        .statusBarsPadding()
                        .navigationBarsPadding()
                        .imePadding(),
                ) {
                    // Full-screen creation top bar matching Material 3 full-screen dialog & iOS modal nav
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(start = 4.dp, end = 14.dp, top = 4.dp, bottom = 4.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        IconButton(onClick = onDismiss, enabled = !busy) {
                            Icon(Icons.Default.Close, contentDescription = "Close")
                        }
                        Text(
                            "New Workspace",
                            style = MaterialTheme.typography.titleMedium,
                            fontWeight = FontWeight.SemiBold,
                            modifier = Modifier.weight(1f).padding(start = 4.dp),
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                        Button(
                            enabled = !busy && selectedDevice.isNotEmpty() && folder.isNotBlank(),
                            onClick = ::submit,
                            shape = RoundedCornerShape(50),
                        ) {
                            if (busy) {
                                CircularProgressIndicator(
                                    modifier = Modifier.size(16.dp),
                                    strokeWidth = 2.dp,
                                    color = MaterialTheme.colorScheme.onPrimary,
                                )
                                Spacer(Modifier.width(6.dp))
                            }
                            Text(
                                when {
                                    uploading -> "Uploading…"
                                    busy -> "Starting…"
                                    else -> "Create"
                                },
                            )
                        }
                    }

                    HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.45f))

                    // The composer floats over the form's end, which shows through it.
                    Box(modifier = Modifier.fillMaxWidth().weight(1f)) {
                        Column(
                            modifier = Modifier
                                .fillMaxSize()
                                .verticalScroll(rememberScrollState())
                                .padding(horizontal = 20.dp, vertical = 14.dp)
                                .padding(bottom = 96.dp),
                            verticalArrangement = Arrangement.spacedBy(16.dp),
                        ) {
                            // Computer section — pushes onto stack nav (works identically for 2 or 50+ hosts)
                            if (computerOptions.size > 1) {
                                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                                    SectionCaption("Computer")
                                    ComputerSelectField(
                                        options = computerOptions,
                                        selectedId = selectedDevice,
                                        enabled = !busy,
                                        onSelect = { chosen ->
                                            picked = true
                                            if (selectedDevice != chosen) {
                                                selectedDevice = chosen
                                                loadedFrom = null
                                                if (initialFolder == null) folder = ""
                                            }
                                        },
                                        onOpenFullPicker = { step = NewWorkspaceStep.COMPUTER },
                                    )
                                }
                            }

                            // Project section — single clean tappable card pushing the searchable FolderPicker
                            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                                SectionCaption("Project")
                                Card(
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .clickable(enabled = !busy) { step = NewWorkspaceStep.PROJECT },
                                    shape = MaterialTheme.shapes.large,
                                    colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerLow),
                                ) {
                                    Row(
                                        modifier = Modifier
                                            .fillMaxWidth()
                                            .padding(14.dp),
                                        verticalAlignment = Alignment.CenterVertically,
                                        horizontalArrangement = Arrangement.spacedBy(12.dp),
                                    ) {
                                        when {
                                            folder.isNotBlank() -> {
                                                val display = remember(folder) { FolderPaths.describe(folder) }
                                                RepositoryAvatar(label = display.worktreeRepo ?: display.name, size = 36.dp)
                                                Column(modifier = Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                                                    Row(
                                                        verticalAlignment = Alignment.CenterVertically,
                                                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                                                    ) {
                                                        Text(
                                                            display.name,
                                                            style = MaterialTheme.typography.titleSmall,
                                                            fontWeight = FontWeight.SemiBold,
                                                            maxLines = 1,
                                                            overflow = TextOverflow.Ellipsis,
                                                            modifier = Modifier.weight(1f, fill = false),
                                                        )
                                                        if (display.isWorktree) {
                                                            WorktreeTagPill()
                                                        }
                                                    }
                                                    Text(
                                                        display.shortPath,
                                                        style = MaterialTheme.typography.labelSmall.copy(fontFamily = FontFamily.Monospace),
                                                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                                                        maxLines = 1,
                                                        overflow = TextOverflow.Ellipsis,
                                                    )
                                                }
                                            }

                                            loadingOptions -> {
                                                CircularProgressIndicator(modifier = Modifier.size(20.dp), strokeWidth = 2.dp)
                                                Text(
                                                    "Loading folders…",
                                                    style = MaterialTheme.typography.bodyMedium,
                                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                                    modifier = Modifier.weight(1f),
                                                )
                                            }

                                            else -> {
                                                Icon(
                                                    Icons.Default.FolderOpen,
                                                    contentDescription = null,
                                                    tint = MaterialTheme.colorScheme.primary,
                                                    modifier = Modifier.size(24.dp),
                                                )
                                                Text(
                                                    "Choose a project or folder",
                                                    style = MaterialTheme.typography.bodyMedium,
                                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                                    modifier = Modifier.weight(1f),
                                                )
                                            }
                                        }
                                        Icon(
                                            Icons.Default.ChevronRight,
                                            contentDescription = "Choose folder",
                                            tint = MaterialTheme.colorScheme.onSurfaceVariant,
                                        )
                                    }
                                }

                                SingleChoiceSegmentedButtonRow(modifier = Modifier.fillMaxWidth()) {
                                    WorkspaceStartMode.entries.forEachIndexed { idx, mode ->
                                        SegmentedButton(
                                            selected = startMode == mode,
                                            onClick = { startMode = mode },
                                            shape = SegmentedButtonDefaults.itemShape(idx, WorkspaceStartMode.entries.size),
                                            icon = {},
                                        ) {
                                            Text(mode.label, maxLines = 1)
                                        }
                                    }
                                }

                                OutlinedTextField(
                                    value = branchOrTitle,
                                    onValueChange = { branchOrTitle = it },
                                    label = {
                                        Text(
                                            if (startMode == WorkspaceStartMode.WORKTREE) "Branch name (optional)"
                                            else "Workspace title (optional)",
                                        )
                                    },
                                    placeholder = {
                                        Text(
                                            if (startMode == WorkspaceStartMode.WORKTREE) proposedBranch
                                            else "Auto-named from folder",
                                            maxLines = 1,
                                            overflow = TextOverflow.Ellipsis,
                                        )
                                    },
                                    singleLine = true,
                                    textStyle = if (startMode == WorkspaceStartMode.WORKTREE) {
                                        MaterialTheme.typography.bodyMedium.copy(fontFamily = FontFamily.Monospace)
                                    } else {
                                        MaterialTheme.typography.bodyMedium
                                    },
                                    shape = MaterialTheme.shapes.medium,
                                    modifier = Modifier.fillMaxWidth(),
                                )
                            }

                            SettingsSwitchRow(
                                icon = Icons.Default.Layers,
                                tint = MaterialTheme.colorScheme.primary,
                                title = "Create in background",
                                checked = createInBackground,
                                position = SettingsItemPosition.SINGLE,
                                enabled = !busy,
                                onCheckedChange = { enabled ->
                                    createInBackground = enabled
                                    fleet.repository.createWorkspaceInBackground = enabled
                                },
                            )

                            // Agent section — branded icon tiles matching iOS AgentGrid
                            options?.agents?.takeIf { it.isNotEmpty() }?.let { agents ->
                                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                                    SectionCaption("Agent")
                                    AgentChoiceGrid(
                                        agents = agents,
                                        selectedId = selectedAgent,
                                        onSelect = { selectedAgent = it },
                                    )
                                }
                            }

                            if (error != null) {
                                Text(error!!, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall)
                            }

                            Spacer(Modifier.height(12.dp))
                        }

                        // Pinned at the bottom, as the chat's composer is below the chat.
                        FirstPromptComposer(
                            modifier = Modifier.align(Alignment.BottomCenter),
                            prompt = prompt,
                            onPromptChange = { prompt = it },
                            pictures = pictures,
                            onPicturesChange = { pictures = it },
                            ready = !busy && selectedDevice.isNotEmpty() && folder.isNotBlank(),
                            enabled = !busy,
                            onCreate = ::submit,
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun SectionCaption(text: String) {
    Text(
        text,
        style = MaterialTheme.typography.labelLarge,
        color = MaterialTheme.colorScheme.primary,
        fontWeight = FontWeight.SemiBold,
    )
}

@Composable
private fun WorktreeTagPill(repo: String? = null) {
    Surface(
        color = MaterialTheme.colorScheme.surfaceContainerHigh,
        shape = RoundedCornerShape(50),
    ) {
        Row(
            modifier = Modifier.padding(horizontal = 6.dp, vertical = 2.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(3.dp),
        ) {
            Icon(
                Icons.Default.AccountTree,
                contentDescription = null,
                tint = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.size(Tokens.Icon.xs),
            )
            Text(
                repo ?: "worktree",
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun AgentChoiceGrid(
    agents: List<AgentChoice>,
    selectedId: String,
    onSelect: (String) -> Unit,
) {
    val rows = remember(agents) { agents.chunked(3) }
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        rows.forEach { row ->
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                row.forEach { agent ->
                    val selected = agent.id == selectedId
                    Card(
                        modifier = Modifier
                            .weight(1f)
                            .clickable { onSelect(agent.id) },
                        shape = MaterialTheme.shapes.medium,
                        colors = CardDefaults.cardColors(
                            containerColor = if (selected) {
                                MaterialTheme.colorScheme.primaryContainer.copy(alpha = 0.55f)
                            } else {
                                MaterialTheme.colorScheme.surfaceContainerLow
                            },
                        ),
                        border = if (selected) {
                            BorderStroke(1.5.dp, MaterialTheme.colorScheme.primary)
                        } else {
                            null
                        },
                    ) {
                        Column(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(horizontal = 8.dp, vertical = 10.dp),
                            horizontalAlignment = Alignment.CenterHorizontally,
                            verticalArrangement = Arrangement.spacedBy(6.dp),
                        ) {
                            AgentIcon(agent = agent.id)
                            Text(
                                agent.name,
                                style = MaterialTheme.typography.labelMedium,
                                fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Medium,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                    }
                }
                repeat(3 - row.size) {
                    Spacer(modifier = Modifier.weight(1f))
                }
            }
        }
    }
}

/**
 * Clean searchable project & folder picker mirroring iOS `FolderPicker`:
 * separates primary repositories from linked worktrees so long worktree slugs
 * never clutter the New Workspace screen.
 */
@Composable
private fun FolderPickerView(
    options: NewOptions?,
    selectedFolder: String,
    onSelect: (String) -> Unit,
    onBack: () -> Unit,
) {
    var query by remember { mutableStateOf("") }
    var customPath by remember { mutableStateOf(selectedFolder) }
    var showWorktrees by remember { mutableStateOf(false) }

    val q = query.trim().lowercase()
    fun matches(path: String): Boolean = q.isEmpty() || path.lowercase().contains(q)

    val recentDescribed = remember(options) {
        options?.recent.orEmpty().map(FolderPaths::describe)
    }
    val recentProjects = remember(recentDescribed, q) {
        recentDescribed.filter { !it.isWorktree && matches(it.path) }
    }
    val recentWorktrees = remember(recentDescribed, q) {
        recentDescribed.filter { it.isWorktree && matches(it.path) }
    }
    val filteredRoots = remember(options, q) {
        options?.roots.orEmpty().mapNotNull { root ->
            val items = root.folders.filter(::matches).map(FolderPaths::describe)
            if (items.isEmpty()) null else FolderPaths.shorten(root.path) to items
        }
    }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .statusBarsPadding()
            .navigationBarsPadding()
            .imePadding(),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 8.dp, vertical = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            IconButton(onClick = onBack) {
                Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = "Back")
            }
            Text(
                "Choose Project",
                style = MaterialTheme.typography.titleMedium,
                fontWeight = FontWeight.SemiBold,
                modifier = Modifier.weight(1f),
            )
        }

        HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.45f))

        OutlinedTextField(
            value = query,
            onValueChange = { query = it },
            placeholder = { Text("Search projects and folders") },
            leadingIcon = { Icon(Icons.Default.Search, contentDescription = null) },
            trailingIcon = if (query.isNotEmpty()) {
                {
                    IconButton(onClick = { query = "" }) {
                        Icon(Icons.Default.Close, contentDescription = "Clear search")
                    }
                }
            } else null,
            singleLine = true,
            shape = MaterialTheme.shapes.large,
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 16.dp, vertical = 10.dp),
        )

        Column(
            modifier = Modifier
                .fillMaxWidth()
                .weight(1f)
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 16.dp, vertical = 8.dp),
            verticalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            if (recentProjects.isNotEmpty()) {
                FolderGroupSection(
                    title = "Recent",
                    items = recentProjects,
                    selectedPath = selectedFolder,
                    onSelect = onSelect,
                )
            }

            filteredRoots.forEach { (rootLabel, items) ->
                FolderGroupSection(
                    title = rootLabel,
                    items = items,
                    selectedPath = selectedFolder,
                    onSelect = onSelect,
                )
            }

            if (recentWorktrees.isNotEmpty()) {
                val expanded = showWorktrees || q.isNotEmpty()
                Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .clickable { showWorktrees = !showWorktrees }
                            .padding(vertical = 2.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(
                            "Recent Worktrees (${recentWorktrees.size})",
                            style = MaterialTheme.typography.labelLarge,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            modifier = Modifier.weight(1f),
                        )
                        Text(
                            if (expanded) "Hide" else "Show",
                            style = MaterialTheme.typography.labelMedium,
                            color = MaterialTheme.colorScheme.primary,
                        )
                    }
                    if (expanded) {
                        FolderGroupCard(
                            items = recentWorktrees,
                            selectedPath = selectedFolder,
                            onSelect = onSelect,
                        )
                    }
                }
            }

            if (recentProjects.isEmpty() && filteredRoots.isEmpty() && recentWorktrees.isEmpty() && q.isNotEmpty()) {
                Text(
                    "No folders match \"$query\".",
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(vertical = 12.dp),
                )
            }

            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(
                    "Custom path",
                    style = MaterialTheme.typography.labelLarge,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    OutlinedTextField(
                        value = customPath,
                        onValueChange = { customPath = it },
                        placeholder = { Text("/path/to/repository") },
                        singleLine = true,
                        textStyle = MaterialTheme.typography.bodySmall.copy(fontFamily = FontFamily.Monospace),
                        shape = MaterialTheme.shapes.medium,
                        modifier = Modifier.weight(1f),
                    )
                    Button(
                        enabled = customPath.isNotBlank(),
                        onClick = { onSelect(customPath.trim()) },
                    ) { Text("Use") }
                }
            }

            Spacer(Modifier.height(16.dp))
        }
    }
}

@Composable
private fun FolderGroupSection(
    title: String,
    items: List<FolderDisplay>,
    selectedPath: String,
    onSelect: (String) -> Unit,
) {
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        SectionCaption(title)
        FolderGroupCard(items = items, selectedPath = selectedPath, onSelect = onSelect)
    }
}

@Composable
private fun FolderGroupCard(
    items: List<FolderDisplay>,
    selectedPath: String,
    onSelect: (String) -> Unit,
) {
    Surface(
        shape = MaterialTheme.shapes.large,
        color = MaterialTheme.colorScheme.surfaceContainerLow,
    ) {
        Column {
            items.forEachIndexed { idx, item ->
                val selected = item.path == selectedPath
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .clickable { onSelect(item.path) }
                        .padding(horizontal = 14.dp, vertical = 11.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    if (item.isWorktree) {
                        Box(
                            modifier = Modifier
                                .size(30.dp)
                                .clip(RoundedCornerShape(9.dp))
                                .background(MaterialTheme.colorScheme.surfaceContainerHigh),
                            contentAlignment = Alignment.Center,
                        ) {
                            Icon(
                                Icons.Default.AccountTree,
                                contentDescription = null,
                                tint = MaterialTheme.colorScheme.onSurfaceVariant,
                                modifier = Modifier.size(16.dp),
                            )
                        }
                    } else {
                        RepositoryAvatar(label = item.name, size = 30.dp)
                    }
                    Column(modifier = Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(1.dp)) {
                        Text(
                            item.name,
                            style = MaterialTheme.typography.bodyMedium,
                            fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Medium,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                        Text(
                            item.worktreeRepo?.let { "$it · ${item.shortPath}" } ?: item.shortPath,
                            style = MaterialTheme.typography.labelSmall.copy(fontFamily = FontFamily.Monospace),
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                    if (selected) {
                        Icon(
                            Icons.Default.Check,
                            contentDescription = "Selected",
                            tint = MaterialTheme.colorScheme.primary,
                            modifier = Modifier.size(18.dp),
                        )
                    }
                }
                if (idx < items.lastIndex) {
                    HorizontalDivider(
                        modifier = Modifier.padding(horizontal = 14.dp),
                        color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.4f),
                    )
                }
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun NewProjectSheet(
    fleet: FleetController,
    device: String,
    issueRepository: String? = null,
    onCloned: ((String) -> Unit)? = null,
    onDismiss: () -> Unit,
) {
    val scope = rememberCoroutineScope()
    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    var parent by remember { mutableStateOf("") }
    var name by remember { mutableStateOf(issueRepository?.substringAfterLast('/').orEmpty()) }
    var cloneUrl by remember { mutableStateOf(issueRepository?.let { "https://github.com/$it.git" }.orEmpty()) }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }

    LaunchedEffect(device) {
        fleet.newOptions(device).onSuccess { opt ->
            if (parent.isEmpty()) parent = opt.rootPaths.firstOrNull().orEmpty()
        }
    }

    ModalBottomSheet(onDismissRequest = { if (!busy) onDismiss() }, sheetState = sheetState) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .verticalScroll(rememberScrollState())
                .navigationBarsPadding()
                .imePadding()
                .padding(horizontal = 20.dp, vertical = 8.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Text("New Project", style = MaterialTheme.typography.titleLarge)
            OutlinedTextField(value = parent, onValueChange = { parent = it }, label = { Text("Project root folder") }, singleLine = true, modifier = Modifier.fillMaxWidth())
            OutlinedTextField(value = name, onValueChange = { name = it }, label = { Text("Repository name") }, singleLine = true, modifier = Modifier.fillMaxWidth())
            if (issueRepository != null) {
                Text("Clone $issueRepository using this computer’s Git credentials.")
            } else {
                OutlinedTextField(value = cloneUrl, onValueChange = { cloneUrl = it }, label = { Text("Clone URL (optional — leave blank for empty Git repo)") }, singleLine = true, modifier = Modifier.fillMaxWidth())
            }
            if (error != null) Text(error!!, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall)
            Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End) {
                TextButton(enabled = !busy, onClick = onDismiss) { Text("Cancel") }
                Button(
                    enabled = !busy && parent.isNotBlank() && name.isNotBlank(),
                    onClick = {
                        busy = true
                        scope.launch {
                            fleet.createProject(
                                device,
                                NewProjectRequest(
                                    root = parent.trim(),
                                    name = name.trim(),
                                    clone = cloneUrl.trim().takeIf { it.isNotEmpty() },
                                ),
                            ).onSuccess { path ->
                                onCloned?.invoke(path)
                                onDismiss()
                            }.onFailure { error = it.message; busy = false }
                        }
                    },
                ) { Text(if (busy) "Creating…" else if (issueRepository != null) "Clone" else "Create Project") }
            }
            Spacer(Modifier.height(16.dp))
        }
    }
}
