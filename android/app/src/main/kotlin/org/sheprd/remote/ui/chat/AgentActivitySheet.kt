package org.sheprd.remote.ui.chat

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.sizeIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.CallMerge
import androidx.compose.material.icons.rounded.CheckCircle
import androidx.compose.material.icons.rounded.Checklist
import androidx.compose.material.icons.rounded.ChevronRight
import androidx.compose.material.icons.rounded.Description
import androidx.compose.material.icons.rounded.Error
import androidx.compose.material.icons.rounded.ExpandMore
import androidx.compose.material.icons.rounded.Groups
import androidx.compose.material.icons.rounded.Layers
import androidx.compose.material.icons.rounded.MonitorHeart
import androidx.compose.material.icons.rounded.RadioButtonUnchecked
import androidx.compose.material.icons.rounded.Stop
import androidx.compose.material.icons.rounded.StopCircle
import androidx.compose.material.icons.rounded.Terminal
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.style.TextOverflow
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import org.sheprd.github.GitHubPullSummary
import org.sheprd.github.GitHubTextSanitizer
import org.sheprd.github.PullRequestLists
import org.sheprd.model.AgentActivity
import org.sheprd.model.AgentActivityGroup
import org.sheprd.model.AgentActivityKind
import org.sheprd.model.AgentActivityState
import org.sheprd.model.ChangedText
import org.sheprd.model.ChatPullRequest
import org.sheprd.model.DiffLine
import org.sheprd.model.Home
import org.sheprd.model.PlanEntry
import org.sheprd.model.PlanStatus
import org.sheprd.model.RowText
import org.sheprd.model.Transcript
import org.sheprd.remote.ui.design.EmptyState
import org.sheprd.remote.ui.design.IconCircleButton
import org.sheprd.remote.ui.design.PullRequestPill
import org.sheprd.remote.ui.design.SectionHeader
import org.sheprd.remote.ui.design.SectionLead
import org.sheprd.remote.ui.design.Tokens
import org.sheprd.remote.ui.design.WorkingOrbit
import org.sheprd.remote.ui.design.current
import org.sheprd.remote.ui.theme.LocalCodeFontFamily

/** Ended activities listed per section at most; the rest are counted. */
private const val ENDED_ROWS = 24

/** Lines of a file's change shown at most; the rest are counted. */
private const val DIFF_LINES = 60

/**
 * How long a Stop the chat accepted may take to end its activity. An agent
 * that refuses says so only in a notice, so after this the button comes back.
 */
private const val STOP_WAIT_MS = 10_000L

/** The sheet's sections, in the order iOS's `AgentPanel` shows them. */
internal enum class ActivitySection(val title: String, val kind: AgentActivityKind? = null) {
    PULL_REQUESTS("Pull requests"),
    SUBAGENTS("Sub-agents", AgentActivityKind.SUBAGENT),
    SHELLS("Shells", AgentActivityKind.SHELL),
    MONITORS("Monitors", AgentActivityKind.MONITOR),
    PLAN("Plan"),
    CHANGED("Changed"),
    ;

    /** How many rows the section has; a section with none stays away. */
    fun count(transcript: Transcript): Int = when (this) {
        PULL_REQUESTS -> transcript.pullRequests.size
        SUBAGENTS, SHELLS, MONITORS -> kind?.let { transcript.activityGroup(it) }?.let { it.running.size + it.ended.size } ?: 0
        PLAN -> transcript.plan.size
        CHANGED -> transcript.changedFiles.size
    }

    companion object {
        /** The sections `transcript` has something for. */
        fun shown(transcript: Transcript): List<ActivitySection> = entries.filter { it.count(transcript) > 0 }
    }
}

/** What the phone's own lists know of [this], or null for a pull request in none of them. */
internal fun ChatPullRequest.listed(lists: PullRequestLists?): GitHubPullSummary? =
    (lists?.mine.orEmpty() + lists?.reviewRequested.orEmpty()).firstOrNull {
        it.host == "github.com" && it.number == number && it.fullRepo.equals(repo, ignoreCase = true)
    }

/**
 * The pull request to open for [this], or null when its repository name is
 * malformed. Merged once the agent merged it, as a merge is never undone and
 * the phone's lists may predate it; else as those lists know it; else unknown.
 */
internal fun ChatPullRequest.summary(lists: PullRequestLists?): GitHubPullSummary? {
    val (rawOwner, rawName) = ownerAndName ?: return null
    val owner = GitHubTextSanitizer.validName(rawOwner) ?: return null
    val name = GitHubTextSanitizer.validName(rawName) ?: return null
    val known = listed(lists) ?: GitHubPullSummary(
        owner = owner,
        repo = name,
        number = number,
        title = "Pull request #$number",
        // Never the chat's own `url`, which could lead elsewhere than the name shown.
        url = "https://github.com/$owner/$name/pull/$number",
        tone = Home.PullRequest.Tone.OTHER,
    )
    return if (ChatPullRequest.Action.MERGED in actions) known.copy(state = "MERGED", tone = Home.PullRequest.Tone.MERGED) else known
}

/** The repository, then what the agent did to the pull request. */
internal fun ChatPullRequest.caption(): String {
    // A read goes without saying once the agent did more.
    val did = actions.filter { it != ChatPullRequest.Action.OTHER && (it != ChatPullRequest.Action.VIEWED || actions.size == 1) }
        .joinToString(", ") { if (it == ChatPullRequest.Action.READY) "marked ready" else it.wire }
    return if (did.isEmpty()) repo else "$repo · $did"
}

/**
 * What runs beside a chat: its pull requests, sub-agents, background shells,
 * monitors, the agent's plan, and the files it changed
 * (`ios/SheprdRemote/Views/AgentPanel.swift`).
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun AgentActivitySheet(
    transcript: Transcript,
    branchPullRequest: String?,
    pullRequests: PullRequestLists?,
    onDismiss: () -> Unit,
    onOpenPullRequest: (GitHubPullSummary) -> Unit,
    onStopActivity: suspend (String) -> String?,
) {
    ModalBottomSheet(onDismissRequest = onDismiss) {
        AgentActivityContent(transcript, pullRequests, onOpenPullRequest, onStopActivity, branchPullRequest = branchPullRequest)
    }
}

/**
 * The sheet's scrolling content, apart from the sheet so it can be previewed.
 * [branchPullRequest] is the page of the pull request of the branch the
 * chat's workspace has out; every other one is only mentioned.
 */
@Composable
internal fun AgentActivityContent(
    transcript: Transcript,
    pullRequests: PullRequestLists?,
    onOpenPullRequest: (GitHubPullSummary) -> Unit,
    onStopActivity: suspend (String) -> String?,
    modifier: Modifier = Modifier,
    branchPullRequest: String? = null,
) {
    val scope = rememberCoroutineScope()
    val shown = remember(transcript, branchPullRequest) { transcript.withPullRequest(branchPullRequest) }
    var folded by remember { mutableStateOf(emptySet<ActivitySection>()) }
    var stopping by remember { mutableStateOf(emptySet<String>()) }
    var problem by remember { mutableStateOf<String?>(null) }
    val changed = remember(transcript.entries) { transcript.changedFiles }
    val sections = remember(transcript.activities, transcript.plan, shown.pullRequests, changed) {
        ActivitySection.shown(shown)
    }
    LaunchedEffect(transcript.activities) {
        val running = transcript.activities.filter { it.isRunning }.map { it.callId }.toSet()
        stopping = stopping intersect running
    }

    fun stop(callId: String) {
        if (callId in stopping) return
        stopping = stopping + callId
        scope.launch {
            problem = onStopActivity(callId)
            if (problem == null) delay(STOP_WAIT_MS)
            stopping = stopping - callId
        }
    }

    LazyColumn(
        modifier = modifier.fillMaxWidth(),
        contentPadding = PaddingValues(start = Tokens.Space.xl, end = Tokens.Space.xl, bottom = Tokens.Space.xxxl),
        verticalArrangement = Arrangement.spacedBy(Tokens.Space.xs),
    ) {
        item(key = "title") { Text("Activity", style = MaterialTheme.typography.titleLarge) }
        problem?.let { message ->
            item(key = "problem") {
                Text(message, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.error)
            }
        }
        if (sections.isEmpty()) {
            item(key = "empty") {
                EmptyState(
                    icon = Icons.Rounded.Layers,
                    title = "Nothing running",
                    message = "Pull requests, sub-agents, shells, the plan, and changed files show here when the agent reports them.",
                )
            }
        }
        sections.forEach { section ->
            val open = section !in folded
            item(key = section.name) {
                SectionHeader(
                    title = section.title,
                    count = section.count(shown),
                    lead = SectionLead.Glyph(section.icon, section.tint()),
                    folded = !open,
                    onToggle = { folded = if (open) folded + section else folded - section },
                )
            }
            if (open) {
                when (section) {
                    ActivitySection.PULL_REQUESTS -> {
                        val (own, mentioned) = shown.pullRequests(branchPullRequest)
                        if (own != null) {
                            item(key = "pulls") { PullRequestCard(listOf(own), pullRequests, mentioned = false, onOpenPullRequest) }
                        }
                        if (mentioned.isNotEmpty()) {
                            item(key = "mentioned") {
                                Text(
                                    "Mentioned",
                                    style = MaterialTheme.typography.labelMedium,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                )
                            }
                            item(key = "mentioned-pulls") {
                                PullRequestCard(mentioned, pullRequests, mentioned = true, onOpenPullRequest)
                            }
                        }
                    }
                    ActivitySection.SUBAGENTS, ActivitySection.SHELLS, ActivitySection.MONITORS -> section.kind?.let { kind ->
                        activityRows(section, transcript.activityGroup(kind), !transcript.readOnly, stopping, ::stop)
                    }
                    ActivitySection.PLAN -> item(key = "plan") { PlanCard(transcript.plan) }
                    ActivitySection.CHANGED -> changed.forEach { file ->
                        item(key = "file-${file.path}") { ChangedFileCard(file) }
                    }
                }
            }
        }
    }
}

private val ActivitySection.icon: ImageVector
    get() = when (this) {
        ActivitySection.PULL_REQUESTS -> Icons.AutoMirrored.Rounded.CallMerge
        ActivitySection.SUBAGENTS -> Icons.Rounded.Groups
        ActivitySection.SHELLS -> Icons.Rounded.Terminal
        ActivitySection.MONITORS -> Icons.Rounded.MonitorHeart
        ActivitySection.PLAN -> Icons.Rounded.Checklist
        ActivitySection.CHANGED -> Icons.Rounded.Description
    }

@Composable
private fun ActivitySection.tint(): Color = when (this) {
    ActivitySection.PULL_REQUESTS -> Tokens.Tone.ready.current
    ActivitySection.SUBAGENTS -> Tokens.Tone.merged.current
    ActivitySection.SHELLS -> Tokens.Status.done.current
    ActivitySection.MONITORS -> Tokens.Tone.held.current
    ActivitySection.PLAN -> Tokens.Tone.waiting.current
    ActivitySection.CHANGED -> MaterialTheme.colorScheme.primary
}

@Composable
private fun SheetCard(modifier: Modifier = Modifier, content: @Composable () -> Unit) {
    Surface(
        modifier = modifier.fillMaxWidth(),
        shape = RoundedCornerShape(Tokens.Radius.sm),
        color = MaterialTheme.colorScheme.surfaceContainerHigh,
        content = content,
    )
}

/** [pulls] in their order, dimmed when the chat only mentions them; each pill keeps its state color. */
@Composable
private fun PullRequestCard(
    pulls: List<ChatPullRequest>,
    lists: PullRequestLists?,
    mentioned: Boolean,
    onOpen: (GitHubPullSummary) -> Unit,
) {
    SheetCard {
        Column {
            pulls.forEach { pull ->
                val summary = pull.summary(lists)
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .then(if (summary != null) Modifier.clickable(role = Role.Button) { onOpen(summary) } else Modifier)
                        .sizeIn(minHeight = Tokens.Size.tapTargetAndroid)
                        .padding(horizontal = Tokens.Space.l, vertical = Tokens.Space.m),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(Tokens.Space.m),
                ) {
                    Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(Tokens.Space.xxs)) {
                        Text(
                            pull.listed(lists)?.title ?: "Pull request #${pull.number}",
                            style = MaterialTheme.typography.bodyMedium,
                            fontWeight = if (mentioned) FontWeight.Normal else FontWeight.Medium,
                            color = if (mentioned) MaterialTheme.colorScheme.onSurfaceVariant else Color.Unspecified,
                            maxLines = 2,
                            overflow = TextOverflow.Ellipsis,
                        )
                        Text(
                            pull.caption(),
                            style = MaterialTheme.typography.labelSmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                    val tone = summary?.tone ?: Home.PullRequest.Tone.OTHER
                    PullRequestPill(Home.PullRequest(pull.number, pull.url, tone))
                    if (summary != null) Chevron()
                }
            }
        }
    }
}

@Composable
private fun Chevron(expanded: Boolean = false) {
    Icon(
        if (expanded) Icons.Rounded.ExpandMore else Icons.Rounded.ChevronRight,
        contentDescription = null,
        tint = MaterialTheme.colorScheme.onSurfaceVariant,
        modifier = Modifier.size(Tokens.Icon.md),
    )
}

private fun LazyListScope.activityRows(
    section: ActivitySection,
    group: AgentActivityGroup,
    canStop: Boolean,
    stopping: Set<String>,
    onStop: (String) -> Unit,
) {
    group.running.forEach { activity ->
        item(key = "run-${activity.callId}") {
            RunningActivityCard(
                activity = activity,
                mono = section == ActivitySection.SHELLS,
                canStop = canStop && activity.stoppable,
                stopping = activity.callId in stopping,
                onStop = { onStop(activity.callId) },
            )
        }
    }
    if (group.ended.isNotEmpty()) {
        item(key = "ended-${section.name}") { EndedActivitiesCard(group.ended, mono = section == ActivitySection.SHELLS) }
    }
}

@Composable
private fun RunningActivityCard(activity: AgentActivity, mono: Boolean, canStop: Boolean, stopping: Boolean, onStop: () -> Unit) {
    var nowMs by remember { mutableLongStateOf(System.currentTimeMillis()) }
    LaunchedEffect(activity.callId) {
        while (true) {
            nowMs = System.currentTimeMillis()
            delay(1_000L)
        }
    }
    SheetCard {
        Row(
            modifier = Modifier.padding(Tokens.Space.l),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(Tokens.Space.l),
        ) {
            WorkingOrbit(size = Tokens.Icon.sm)
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(Tokens.Space.xxs)) {
                ActivityLabel(activity, mono, maxLines = 3)
                activity.detail?.takeIf { it.isNotBlank() }?.let {
                    Text(
                        it,
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                TimeText(RowText.elapsedTimerLabel(activity.startedMs, nowMs))
            }
            if (stopping) {
                Box(Modifier.size(Tokens.Size.tapTargetAndroid), contentAlignment = Alignment.Center) {
                    CircularProgressIndicator(Modifier.size(Tokens.Icon.md), strokeWidth = Tokens.Size.orbitStroke)
                }
            } else if (canStop) {
                IconCircleButton(Icons.Rounded.Stop, "Stop ${activity.label}", onClick = onStop)
            }
        }
    }
}

@Composable
private fun ActivityLabel(activity: AgentActivity, mono: Boolean, maxLines: Int, modifier: Modifier = Modifier) {
    Text(
        activity.label,
        modifier = modifier,
        style = if (mono) {
            MaterialTheme.typography.bodySmall.copy(fontFamily = LocalCodeFontFamily.current)
        } else {
            MaterialTheme.typography.bodyMedium
        },
        maxLines = maxLines,
        overflow = TextOverflow.Ellipsis,
    )
}

@Composable
private fun TimeText(text: String) {
    Text(
        text,
        style = MaterialTheme.typography.labelMedium.copy(fontFeatureSettings = "tnum"),
        color = MaterialTheme.colorScheme.onSurfaceVariant,
    )
}

/** What ended, folded to a count so it does not push what runs out of sight. */
@Composable
private fun EndedActivitiesCard(ended: List<AgentActivity>, mono: Boolean) {
    var expanded by remember { mutableStateOf(false) }
    SheetCard {
        Column {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .clickable(role = Role.Button) { expanded = !expanded }
                    .semantics { stateDescription = if (expanded) "Expanded" else "Collapsed" }
                    .sizeIn(minHeight = Tokens.Size.tapTargetAndroid)
                    .padding(horizontal = Tokens.Space.l),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    "${ended.size} ended",
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.weight(1f),
                )
                Chevron(expanded)
            }
            if (expanded) {
                ended.take(ENDED_ROWS).forEach { EndedActivityRow(it, mono) }
                if (ended.size > ENDED_ROWS) MoreText("${ended.size - ENDED_ROWS} more")
            }
        }
    }
}

@Composable
private fun EndedActivityRow(activity: AgentActivity, mono: Boolean) {
    val (icon, tint, word) = when (activity.state) {
        AgentActivityState.FAILED -> Triple(Icons.Rounded.Error, Tokens.Tone.attention.current, "Failed")
        AgentActivityState.KILLED -> Triple(Icons.Rounded.StopCircle, MaterialTheme.colorScheme.onSurfaceVariant, "Stopped")
        AgentActivityState.RUNNING, AgentActivityState.FINISHED -> Triple(Icons.Rounded.CheckCircle, Tokens.Tone.ready.current, "Done")
    }
    Row(
        modifier = Modifier.fillMaxWidth().padding(horizontal = Tokens.Space.l, vertical = Tokens.Space.m),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Tokens.Space.m),
    ) {
        Icon(icon, contentDescription = word, tint = tint, modifier = Modifier.size(Tokens.Icon.sm))
        ActivityLabel(activity, mono, maxLines = 2, modifier = Modifier.weight(1f))
        activity.finishedMs?.let { TimeText(RowText.elapsedTimerLabel(activity.startedMs, it)) }
    }
}

@Composable
private fun PlanCard(plan: List<PlanEntry>) {
    SheetCard {
        Column(Modifier.padding(Tokens.Space.l), verticalArrangement = Arrangement.spacedBy(Tokens.Space.m)) {
            plan.forEach { step ->
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Tokens.Space.m)) {
                    when (step.status) {
                        PlanStatus.COMPLETED ->
                            Icon(Icons.Rounded.CheckCircle, "Done", tint = Tokens.Status.done.current, modifier = Modifier.size(Tokens.Icon.sm))
                        PlanStatus.IN_PROGRESS -> WorkingOrbit(size = Tokens.Icon.sm)
                        PlanStatus.PENDING -> Icon(
                            Icons.Rounded.RadioButtonUnchecked,
                            "Pending",
                            tint = MaterialTheme.colorScheme.onSurfaceVariant,
                            modifier = Modifier.size(Tokens.Icon.sm),
                        )
                    }
                    Text(
                        step.content,
                        style = MaterialTheme.typography.bodyMedium,
                        fontWeight = if (step.status == PlanStatus.IN_PROGRESS) FontWeight.SemiBold else null,
                        color = if (step.status == PlanStatus.COMPLETED) MaterialTheme.colorScheme.onSurfaceVariant else MaterialTheme.colorScheme.onSurface,
                        textDecoration = if (step.status == PlanStatus.COMPLETED) TextDecoration.LineThrough else null,
                        modifier = Modifier.weight(1f),
                    )
                }
            }
        }
    }
}

/** A file the agent changed: its name and line counts, and its changed lines on a tap. */
@Composable
private fun ChangedFileCard(file: ChangedText) {
    var expanded by remember { mutableStateOf(false) }
    val lines = remember(file) { file.changedLines }
    val added = lines.count { it.kind == DiffLine.Kind.ADDED }
    val removed = lines.size - added
    val code = MaterialTheme.typography.bodySmall.copy(fontFamily = LocalCodeFontFamily.current)
    val muted = MaterialTheme.colorScheme.onSurfaceVariant
    SheetCard {
        Column {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .clickable(role = Role.Button) { expanded = !expanded }
                    .semantics { stateDescription = if (expanded) "Expanded" else "Collapsed" }
                    .sizeIn(minHeight = Tokens.Size.tapTargetAndroid)
                    .padding(horizontal = Tokens.Space.l),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(Tokens.Space.m),
            ) {
                Text(
                    file.path.substringAfterLast('/'),
                    style = code,
                    maxLines = 1,
                    overflow = TextOverflow.MiddleEllipsis,
                    modifier = Modifier.weight(1f),
                )
                if (added > 0) Text("+$added", style = code, color = Tokens.Tone.ready.current)
                if (removed > 0) Text("−$removed", style = code, color = Tokens.Tone.attention.current)
                Chevron(expanded)
            }
            if (expanded) {
                Text(
                    file.path,
                    style = code,
                    color = muted,
                    maxLines = 1,
                    overflow = TextOverflow.StartEllipsis,
                    modifier = Modifier.padding(horizontal = Tokens.Space.l, vertical = Tokens.Space.xs),
                )
                Column(Modifier.horizontalScroll(rememberScrollState()).padding(bottom = Tokens.Space.m)) {
                    lines.take(DIFF_LINES).forEach { line ->
                        val tone = if (line.kind == DiffLine.Kind.ADDED) Tokens.Tone.ready.current else Tokens.Tone.attention.current
                        Text(
                            "${line.mark} ${line.text}",
                            style = code,
                            softWrap = false,
                            modifier = Modifier
                                .background(tone.copy(alpha = Tokens.Opacity.tint))
                                .padding(horizontal = Tokens.Space.l),
                        )
                    }
                }
                if (lines.size > DIFF_LINES) MoreText("${lines.size - DIFF_LINES} more lines")
            }
        }
    }
}

@Composable
private fun MoreText(text: String) {
    Text(
        text,
        style = MaterialTheme.typography.labelSmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        modifier = Modifier.padding(horizontal = Tokens.Space.l, vertical = Tokens.Space.m),
    )
}
