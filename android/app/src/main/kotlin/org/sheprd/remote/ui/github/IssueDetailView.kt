package org.sheprd.remote.ui.github

import androidx.compose.foundation.BorderStroke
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
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.automirrored.filled.Label
import androidx.compose.material.icons.automirrored.filled.OpenInNew
import androidx.compose.material.icons.filled.AccountTree
import androidx.compose.material.icons.filled.AddReaction
import androidx.compose.material.icons.filled.CheckCircle
import androidx.compose.material.icons.filled.ChevronRight
import androidx.compose.material.icons.filled.DoNotDisturbOn
import androidx.compose.material.icons.filled.PersonAdd
import androidx.compose.material.icons.filled.RadioButtonChecked
import androidx.compose.material3.Badge
import androidx.compose.material3.BadgedBox
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.ReadOnlyComposable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch
import org.sheprd.github.ComputerWorkspaces
import org.sheprd.github.GitHubIssueLabel
import org.sheprd.github.GitHubIssueState
import org.sheprd.github.GitHubIssueStateReason
import org.sheprd.github.GitHubIssueSummary
import org.sheprd.github.IssueDetail
import org.sheprd.github.IssueTimelineItem
import org.sheprd.github.IssueWorktrees
import org.sheprd.github.ReactionContent
import org.sheprd.github.ReactionGroup
import org.sheprd.model.WorkspaceKey
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.ui.components.relativeTimeLabel
import org.sheprd.remote.ui.design.ThemedColor
import org.sheprd.remote.ui.design.Tokens
import org.sheprd.remote.ui.design.current
import org.sheprd.remote.ui.theme.SheprdColors
import java.time.Instant

internal data class IssueVisual(
    val label: String,
    val icon: ImageVector,
    val tone: ThemedColor,
    val filledOpen: Boolean = false,
)

/** The issue state's color for the current appearance. */
internal val IssueVisual.color: Color
    @Composable
    @ReadOnlyComposable
    get() = tone.current

internal fun issueVisual(
    state: GitHubIssueState,
    reason: GitHubIssueStateReason = GitHubIssueStateReason.NONE,
): IssueVisual = when (state) {
    GitHubIssueState.OPEN -> IssueVisual(
        label = "Open",
        icon = Icons.Default.RadioButtonChecked,
        tone = Tokens.Tone.ready,
        filledOpen = true,
    )

    GitHubIssueState.CLOSED -> when (reason) {
        GitHubIssueStateReason.NOT_PLANNED, GitHubIssueStateReason.DUPLICATE -> IssueVisual(
            label = "Not planned",
            icon = Icons.Default.DoNotDisturbOn,
            tone = Tokens.Tone.other,
        )

        else -> IssueVisual(
            label = "Closed",
            icon = Icons.Default.CheckCircle,
            tone = Tokens.Tone.merged,
        )
    }

    GitHubIssueState.UNKNOWN -> IssueVisual(
        label = "Issue",
        icon = Icons.Default.RadioButtonChecked,
        tone = Tokens.Tone.other,
    )
}

internal fun relativeIsoAge(iso: String): String {
    if (iso.isBlank()) return ""
    val ms = runCatching { Instant.parse(iso).toEpochMilli() }.getOrNull() ?: return ""
    return relativeTimeLabel(ms)
}

internal fun parseHexLabelColor(hex: String?): Color? {
    val clean = hex?.removePrefix("#") ?: return null
    if (clean.length != 6) return null
    val rgb = clean.toLongOrNull(16) ?: return null
    return Color(0xFF000000L or rgb)
}

@Composable
internal fun IssueStatePill(
    state: GitHubIssueState,
    reason: GitHubIssueStateReason = GitHubIssueStateReason.NONE,
) {
    val look = issueVisual(state, reason)
    val bg = if (look.filledOpen) look.color else look.color.copy(alpha = 0.16f)
    val fg = if (look.filledOpen) Color.White else look.color
    Surface(color = bg, shape = RoundedCornerShape(50)) {
        Row(
            modifier = Modifier.padding(horizontal = 9.dp, vertical = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            Icon(look.icon, contentDescription = null, tint = fg, modifier = Modifier.size(13.dp))
            Text(look.label, color = fg, style = MaterialTheme.typography.labelSmall, fontWeight = FontWeight.SemiBold)
        }
    }
}

@Composable
internal fun IssueLabelPill(label: GitHubIssueLabel) {
    val tint = parseHexLabelColor(label.validColor) ?: MaterialTheme.colorScheme.onSurfaceVariant
    Surface(
        color = tint.copy(alpha = 0.16f),
        shape = RoundedCornerShape(50),
    ) {
        Text(
            text = label.name,
            color = tint,
            style = MaterialTheme.typography.labelSmall,
            fontWeight = FontWeight.SemiBold,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.padding(horizontal = 8.dp, vertical = 2.dp),
        )
    }
}

/**
 * Issue detail screen mirroring iOS `IssueDetailScreen` + `IssueConversation`:
 * title card with labels & assignees, prominent Create Worktree card,
 * description with interactive reactions, and GitHub conversation timeline.
 */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
fun IssueDetailView(
    fleet: FleetController,
    issue: GitHubIssueSummary,
    computers: List<ComputerWorkspaces>,
    onBack: () -> Unit,
    onOpenWorkspace: (WorkspaceKey) -> Unit,
    place: () -> String,
    onOpenBrowser: (String) -> Unit,
) {
    val scope = rememberCoroutineScope()
    var detail by remember(issue.id) { mutableStateOf<IssueDetail?>(null) }
    var loading by remember(issue.id) { mutableStateOf(true) }
    var error by remember(issue.id) { mutableStateOf<String?>(null) }
    var pendingReactions by remember(issue.id) { mutableStateOf<Set<ReactionContent>>(emptySet()) }
    var reactionError by remember(issue.id) { mutableStateOf<String?>(null) }
    var sheetStartsInForm by remember { mutableStateOf<Boolean?>(null) }

    suspend fun reload() {
        loading = true
        error = null
        fleet.loadIssueDetail(issue.host, issue.owner, issue.repo, issue.number)
            .onSuccess { detail = it }
            .onFailure { error = it.message }
        loading = false
    }

    LaunchedEffect(issue.id) { reload() }

    val currentIssue = detail
    val login = currentIssue?.viewerLogin
    val updates = if (currentIssue != null && !login.isNullOrBlank() && currentIssue.id.isNotEmpty() &&
        issue.host == "github.com" && !fleet.state.value.demoMode
    ) {
        key(currentIssue.id, login) {
            rememberIssueUpdates(fleet, currentIssue.id, login) { reload() }
        }
    } else null
    val issueTitle = detail?.title ?: issue.title
    val issueUrl = detail?.url?.takeIf { it.isNotBlank() } ?: issue.webUrl
    val worktrees = remember(issue, issueTitle) {
        IssueWorktrees(issue.host, issue.owner, issue.repo, issue.number, issueTitle)
    }
    val activePlaces = remember(worktrees, computers) { worktrees.places(computers) }
    val activeCount = remember(activePlaces) { activePlaces.sumOf { it.workspaces.size } }
    val readyComputers = remember(worktrees, computers) { worktrees.repoComputers(computers) }

    fun onToggleReaction(content: ReactionContent) {
        val current = detail ?: return
        if (!current.canReact || content in pendingReactions) return
        val add = !(current.reactions.firstOrNull { it.content == content }?.viewerHasReacted ?: false)
        pendingReactions = pendingReactions + content
        reactionError = null
        detail = current.togglingReaction(content)
        scope.launch {
            fleet.toggleIssueReaction(issue.host, current.id, content, add)
                .onSuccess { serverGroups ->
                    val latest = detail
                    if (latest != null) {
                        val merged = latest.reactions.toMutableList()
                        val updated = serverGroups.firstOrNull { it.content == content }
                        val idx = merged.indexOfFirst { it.content == content }
                        when {
                            updated != null && idx >= 0 -> merged[idx] = updated
                            updated != null -> merged.add(updated)
                            idx >= 0 -> merged.removeAt(idx)
                        }
                        detail = latest.copy(reactions = merged)
                    }
                }
                .onFailure { err ->
                    detail = detail?.togglingReaction(content)
                    reactionError = err.message ?: "Could not update reaction."
                }
            pendingReactions = pendingReactions - content
        }
    }

    Column(Modifier.fillMaxSize()) {
        TopAppBar(
            title = { Text("#${issue.number} · ${issue.repo}", maxLines = 1, overflow = TextOverflow.Ellipsis) },
            navigationIcon = {
                IconButton(onClick = onBack) {
                    Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = "Back")
                }
            },
            actions = {
                IconButton(onClick = { sheetStartsInForm = activePlaces.isEmpty() }) {
                    if (activePlaces.isNotEmpty()) {
                        BadgedBox(badge = { Badge { Text("${activePlaces.size}") } }) {
                            Icon(Icons.Default.AccountTree, contentDescription = "Worktrees")
                        }
                    } else {
                        Icon(Icons.Default.AccountTree, contentDescription = "Create worktree")
                    }
                }
                IconButton(onClick = { onOpenBrowser(issueUrl) }) {
                    Icon(Icons.AutoMirrored.Filled.OpenInNew, contentDescription = "Open on GitHub")
                }
            },
        )

        PullToRefreshBox(
            isRefreshing = loading && detail != null,
            onRefresh = { scope.launch { reload() } },
            modifier = Modifier.fillMaxSize(),
        ) {
            LazyColumn(
                modifier = Modifier.fillMaxSize(),
                contentPadding = PaddingValues(16.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                item(key = "title-card") {
                    val d = detail
                    val state = d?.state ?: issue.state
                    val reason = d?.stateReason ?: issue.stateReason
                    val author = d?.author ?: issue.author
                    val labels = d?.labels ?: issue.labels
                    val assignees = d?.assignees ?: issue.assignees
                    val openedAge = d?.createdAt?.let(::relativeIsoAge).orEmpty()

                    Card(
                        modifier = Modifier.fillMaxWidth(),
                        shape = MaterialTheme.shapes.large,
                        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerLow),
                    ) {
                        Column(modifier = Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                IssueStatePill(state = state, reason = reason)
                                Text(
                                    d?.repository ?: issue.fullRepo,
                                    style = MaterialTheme.typography.labelMedium.copy(fontFamily = FontFamily.Monospace),
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                            }
                            Text(issueTitle, style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.Bold)
                            if (!author.isNullOrBlank()) {
                                val byline = if (openedAge.isNotEmpty()) "@$author · opened $openedAge ago" else "@$author"
                                Text(byline, style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                            }
                            if (labels.isNotEmpty() || assignees.isNotEmpty()) {
                                HorizontalDivider(modifier = Modifier.padding(vertical = 2.dp))
                                FlowRow(
                                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                                    verticalArrangement = Arrangement.spacedBy(6.dp),
                                ) {
                                    labels.forEach { label -> IssueLabelPill(label) }
                                    assignees.forEach { login ->
                                        Surface(
                                            color = MaterialTheme.colorScheme.surfaceContainerHigh,
                                            shape = RoundedCornerShape(50),
                                        ) {
                                            Text(
                                                "@$login",
                                                style = MaterialTheme.typography.labelSmall,
                                                fontWeight = FontWeight.Medium,
                                                modifier = Modifier.padding(horizontal = 8.dp, vertical = 2.dp),
                                            )
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                if (updates != null) item(key = "issue-updates") { updates() }

                item(key = "worktree-cta") {
                    val subtitle = when {
                        readyComputers.isEmpty() -> "${worktrees.defaultBranch} · No checkout on any computer"
                        readyComputers.size == 1 -> "${worktrees.defaultBranch} · ${readyComputers.first()}"
                        else -> "${worktrees.defaultBranch} · ${readyComputers.first()} +${readyComputers.size - 1}"
                    }
                    Card(
                        modifier = Modifier
                            .fillMaxWidth()
                            .clickable { sheetStartsInForm = true },
                        shape = MaterialTheme.shapes.large,
                        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.primaryContainer.copy(alpha = 0.45f)),
                        border = BorderStroke(1.dp, MaterialTheme.colorScheme.primary.copy(alpha = 0.30f)),
                    ) {
                        Row(
                            modifier = Modifier.fillMaxWidth().padding(14.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(12.dp),
                        ) {
                            Box(
                                modifier = Modifier
                                    .size(36.dp)
                                    .clip(RoundedCornerShape(10.dp))
                                    .background(MaterialTheme.colorScheme.primary),
                                contentAlignment = Alignment.Center,
                            ) {
                                Icon(
                                    Icons.Default.AccountTree,
                                    contentDescription = null,
                                    tint = MaterialTheme.colorScheme.onPrimary,
                                    modifier = Modifier.size(18.dp),
                                )
                            }
                            Column(modifier = Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                                    Text(
                                        "Create Worktree from #${issue.number}",
                                        style = MaterialTheme.typography.titleSmall,
                                        fontWeight = FontWeight.SemiBold,
                                    )
                                    if (activeCount > 0) {
                                        Surface(
                                            color = MaterialTheme.colorScheme.surfaceContainerHigh,
                                            shape = RoundedCornerShape(50),
                                        ) {
                                            Text(
                                                "$activeCount active",
                                                style = MaterialTheme.typography.labelSmall,
                                                modifier = Modifier.padding(horizontal = 6.dp, vertical = 1.dp),
                                            )
                                        }
                                    }
                                }
                                Text(
                                    subtitle,
                                    style = MaterialTheme.typography.labelSmall.copy(fontFamily = FontFamily.Monospace),
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                            }
                            Icon(
                                Icons.Default.ChevronRight,
                                contentDescription = null,
                                tint = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                    }
                }

                when {
                    loading && detail == null -> {
                        item(key = "loading") {
                            Box(Modifier.fillMaxWidth().padding(24.dp), contentAlignment = Alignment.Center) {
                                CircularProgressIndicator()
                            }
                        }
                    }

                    detail == null && error != null -> {
                        item(key = "error") {
                            Card(
                                modifier = Modifier.fillMaxWidth(),
                                colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerLow),
                            ) {
                                Column(
                                    modifier = Modifier.padding(16.dp),
                                    verticalArrangement = Arrangement.spacedBy(10.dp),
                                ) {
                                    Text("Could not load conversation", style = MaterialTheme.typography.titleSmall)
                                    Text(error!!, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                                    Button(onClick = { onOpenBrowser(issueUrl) }) { Text("Open on GitHub") }
                                }
                            }
                        }
                    }

                    detail != null -> {
                        val d = detail!!
                        item(key = "conv-hdr") {
                            Text("Conversation", style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.primary)
                        }
                        item(key = "opening-post") {
                            Card(
                                modifier = Modifier.fillMaxWidth(),
                                shape = MaterialTheme.shapes.large,
                                colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerLow),
                            ) {
                                Column(modifier = Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                                    Row(verticalAlignment = Alignment.CenterVertically) {
                                        Text(
                                            "${d.author ?: "Someone"} opened this",
                                            style = MaterialTheme.typography.labelMedium,
                                            fontWeight = FontWeight.SemiBold,
                                            modifier = Modifier.weight(1f),
                                        )
                                        val age = relativeIsoAge(d.createdAt)
                                        if (age.isNotEmpty()) {
                                            Text(age, style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                                        }
                                    }
                                    if (d.body.isBlank()) {
                                        Text(
                                            "No description provided.",
                                            style = MaterialTheme.typography.bodyMedium,
                                            fontStyle = FontStyle.Italic,
                                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                                        )
                                    } else {
                                        Text(d.body, style = MaterialTheme.typography.bodyMedium)
                                    }
                                    if (d.reactions.isNotEmpty() || d.canReact) {
                                        IssueReactionBar(
                                            reactions = d.reactions,
                                            canReact = d.canReact,
                                            pending = pendingReactions,
                                            error = reactionError,
                                            onToggle = ::onToggleReaction,
                                        )
                                    }
                                }
                            }
                        }

                        if (d.earlierItems > 0) {
                            item(key = "earlier") {
                                Text(
                                    if (d.earlierItems == 1) "1 earlier item is on GitHub"
                                    else "${d.earlierItems} earlier items are on GitHub",
                                    style = MaterialTheme.typography.labelMedium,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    modifier = Modifier.padding(horizontal = 4.dp),
                                )
                            }
                        }

                        items(d.timeline, key = { it.id }) { item ->
                            IssueTimelineCard(item)
                        }
                    }
                }
                item(key = "bottom-spacer") { Spacer(Modifier.height(48.dp)) }
            }
        }
    }

    sheetStartsInForm?.let { startsInForm ->
        IssueWorktreeSheet(
            fleet = fleet,
            worktrees = worktrees,
            computers = computers,
            title = issueTitle,
            issueUrl = issueUrl,
            startsInForm = startsInForm,
            onDismiss = { sheetStartsInForm = null },
            onOpenWorkspace = onOpenWorkspace,
            place = place,
        )
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun IssueReactionBar(
    reactions: List<ReactionGroup>,
    canReact: Boolean,
    pending: Set<ReactionContent>,
    error: String?,
    onToggle: (ReactionContent) -> Unit,
) {
    var showPicker by remember { mutableStateOf(false) }

    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        FlowRow(
            horizontalArrangement = Arrangement.spacedBy(6.dp),
            verticalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            reactions.forEach { group ->
                val busy = group.content in pending
                val bg = if (group.viewerHasReacted) MaterialTheme.colorScheme.primaryContainer
                else MaterialTheme.colorScheme.surfaceContainerHigh
                val border = if (group.viewerHasReacted) BorderStroke(1.dp, MaterialTheme.colorScheme.primary.copy(alpha = 0.55f)) else null
                Surface(
                    color = bg,
                    shape = RoundedCornerShape(50),
                    border = border,
                    modifier = Modifier.clickable(enabled = canReact && !busy) { onToggle(group.content) },
                ) {
                    Row(
                        modifier = Modifier.padding(horizontal = 10.dp, vertical = 4.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(4.dp),
                    ) {
                        Text(group.content.emoji, style = MaterialTheme.typography.labelMedium)
                        Text(
                            "${group.count}",
                            style = MaterialTheme.typography.labelSmall.copy(fontFamily = FontFamily.Monospace),
                            fontWeight = if (group.viewerHasReacted) FontWeight.Bold else FontWeight.Medium,
                        )
                    }
                }
            }
            if (canReact) {
                Box {
                    Surface(
                        color = MaterialTheme.colorScheme.surfaceContainerHigh,
                        shape = CircleShape,
                        modifier = Modifier.clickable { showPicker = true },
                    ) {
                        Icon(
                            Icons.Default.AddReaction,
                            contentDescription = "Add reaction",
                            tint = MaterialTheme.colorScheme.onSurfaceVariant,
                            modifier = Modifier.padding(6.dp).size(16.dp),
                        )
                    }
                    DropdownMenu(expanded = showPicker, onDismissRequest = { showPicker = false }) {
                        ReactionContent.entries.forEach { content ->
                            val reacted = reactions.any { it.content == content && it.viewerHasReacted }
                            DropdownMenuItem(
                                text = {
                                    Text(
                                        "${content.emoji}  ${content.name.lowercase().replace('_', ' ')}",
                                        fontWeight = if (reacted) FontWeight.Bold else null,
                                    )
                                },
                                onClick = {
                                    showPicker = false
                                    onToggle(content)
                                },
                            )
                        }
                    }
                }
            }
        }
        if (error != null) {
            Text(error, style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.error)
        }
    }
}

@Composable
private fun IssueTimelineCard(item: IssueTimelineItem) {
    val who = item.actor ?: "Someone"
    val age = relativeIsoAge(item.date)

    when (val kind = item.kind) {
        is IssueTimelineItem.Kind.Comment -> {
            Card(
                modifier = Modifier.fillMaxWidth(),
                shape = MaterialTheme.shapes.large,
                colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerLow),
            ) {
                Column(modifier = Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text(
                            "$who commented",
                            style = MaterialTheme.typography.labelMedium,
                            fontWeight = FontWeight.SemiBold,
                            modifier = Modifier.weight(1f),
                        )
                        if (age.isNotEmpty()) {
                            Text(age, style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                        }
                    }
                    Text(kind.body, style = MaterialTheme.typography.bodyMedium)
                }
            }
        }

        is IssueTimelineItem.Kind.Labeled -> {
            Row(
                modifier = Modifier.fillMaxWidth().padding(horizontal = 4.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Icon(Icons.AutoMirrored.Filled.Label, contentDescription = null, tint = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.size(16.dp))
                Text("$who added", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                IssueLabelPill(kind.label)
                Spacer(Modifier.weight(1f))
                if (age.isNotEmpty()) Text(age, style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }

        is IssueTimelineItem.Kind.Assigned -> {
            CompactTimelineEventRow(
                icon = Icons.Default.PersonAdd,
                tint = MaterialTheme.colorScheme.onSurfaceVariant,
                text = "$who assigned @${kind.login}",
                age = age,
            )
        }

        is IssueTimelineItem.Kind.CrossReferenced -> {
            val label = if (kind.title.isEmpty()) {
                val noun = if (kind.isPullRequest) "pull request" else "issue"
                "$who referenced $noun #${kind.number}"
            } else {
                "$who referenced #${kind.number} ${kind.title}"
            }
            CompactTimelineEventRow(
                icon = if (kind.isPullRequest) Icons.Default.AccountTree else Icons.Default.RadioButtonChecked,
                tint = if (kind.isPullRequest) SheprdColors.PrReady else MaterialTheme.colorScheme.onSurfaceVariant,
                text = label,
                age = age,
            )
        }

        is IssueTimelineItem.Kind.Closed -> {
            val look = issueVisual(GitHubIssueState.CLOSED, kind.reason)
            val suffix = when (kind.reason) {
                GitHubIssueStateReason.NOT_PLANNED -> " as not planned"
                GitHubIssueStateReason.DUPLICATE -> " as duplicate"
                else -> ""
            }
            CompactTimelineEventRow(
                icon = look.icon,
                tint = look.color,
                text = "$who closed this$suffix",
                age = age,
            )
        }

        IssueTimelineItem.Kind.Reopened -> {
            CompactTimelineEventRow(
                icon = Icons.Default.RadioButtonChecked,
                tint = SheprdColors.PrReady,
                text = "$who reopened this",
                age = age,
            )
        }
    }
}

@Composable
private fun CompactTimelineEventRow(
    icon: ImageVector,
    tint: Color,
    text: String,
    age: String,
) {
    Row(
        modifier = Modifier.fillMaxWidth().padding(horizontal = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Icon(icon, contentDescription = null, tint = tint, modifier = Modifier.size(16.dp))
        Text(
            text,
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.weight(1f),
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
        )
        if (age.isNotEmpty()) {
            Text(age, style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}
