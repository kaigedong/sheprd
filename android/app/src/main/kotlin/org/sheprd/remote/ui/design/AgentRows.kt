package org.sheprd.remote.ui.design

import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.text.InlineTextContent
import androidx.compose.foundation.text.appendInlineContent
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.AutoAwesome
import androidx.compose.material.icons.rounded.Layers
import androidx.compose.material.icons.rounded.MarkChatRead
import androidx.compose.material.icons.rounded.MarkChatUnread
import androidx.compose.material.icons.rounded.Star
import androidx.compose.material.icons.rounded.StarOutline
import androidx.compose.material.icons.rounded.Terminal
import androidx.compose.material.icons.rounded.Warning
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.Placeholder
import androidx.compose.ui.text.PlaceholderVerticalAlign
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import org.sheprd.model.ChatDetailKind
import org.sheprd.model.ChatItem
import org.sheprd.model.ChatRowState
import org.sheprd.model.ChatRowStatus
import org.sheprd.model.Home
import org.sheprd.model.PlacePart
import org.sheprd.model.RowText
import org.sheprd.model.TerminalItem
import org.sheprd.remote.ui.components.relativeTimeLabel
import org.sheprd.remote.ui.components.rememberRowMarkdown
import org.sheprd.remote.ui.theme.SheprdColors

/** Quiet `worktree · host` text with merged worktrees tinted in merged purple. */
@Composable
fun PlaceText(
    parts: List<PlacePart>,
    modifier: Modifier = Modifier,
) {
    if (parts.isEmpty()) return
    val mergedColor = Tokens.ToneInk.merged.current
    val text = buildAnnotatedString {
        parts.forEachIndexed { index, part ->
            if (index > 0) append(" · ")
            if (part.merged) {
                withStyle(SpanStyle(color = mergedColor)) { append(part.text) }
            } else {
                append(part.text)
            }
        }
    }
    Text(
        text = text,
        style = MaterialTheme.typography.labelSmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        maxLines = 1,
        overflow = TextOverflow.Ellipsis,
        modifier = modifier,
    )
}

/**
 * Quiet metadata footer below an agent row's preview: worktree and host
 * (collapsed when grouped), optional pull request badge, and optional tags.
 * Takes zero space when nothing needs to be shown.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun AgentRowFooter(
    computerName: String,
    workspace: Home.Workspace,
    tags: List<String>,
    showsComputer: Boolean,
    showsWorkspace: Boolean,
    showsPullRequest: Boolean,
    chat: Home.ChatRow? = null,
) {
    val placeParts = RowText.placeParts(computerName, workspace, showsWorkspace, showsComputer)
    val pr = if (showsPullRequest) workspace.pullRequest else null
    val unopened = if (showsPullRequest && pr == null) workspace.unopenedCommits?.takeIf { it > 0 } else null
    val hasBadge = pr != null || unopened != null

    if (placeParts.isNotEmpty() || hasBadge || chat != null) {
        val labelSize = MaterialTheme.typography.labelSmall.fontSize
        Layout(
            modifier = Modifier.fillMaxWidth().padding(top = Tokens.Space.xxs),
            content = {
                Box { PlaceText(parts = placeParts.take(1)) }
                Box {
                    if (placeParts.size == 2) {
                        Text(
                            text = " · ${placeParts.last().text}",
                            style = MaterialTheme.typography.labelSmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
                Box {
                    if (pr != null) PullRequestPill(pr)
                    else if (unopened != null) UnopenedPrPill(unopened)
                }
                Box { if (chat != null) StatusLine(chat) }
            },
        ) { children, constraints ->
            val loose = constraints.copy(minWidth = 0, minHeight = 0)
            val gap = Tokens.Space.s.roundToPx()
            val width = constraints.maxWidth
            val status = children[3].measure(loose)
            val badge = children[2].measure(loose)
            val badgeSpace = badge.width + if (hasBadge && placeParts.isNotEmpty()) gap else 0
            val host = children[1].measure(loose.copy(maxWidth = (width - badgeSpace).coerceAtLeast(0)))
            val minimumName = if (placeParts.isEmpty()) 0 else (labelSize * 3).roundToPx()
            val room = footerRoom(width, status.width, badgeSpace, host.width, minimumName, gap)
            val name = children[0].measure(loose.copy(maxWidth = room.name))
            val top = maxOf(name.height, host.height, badge.height, if (room.stacked) 0 else status.height)
            val height = if (room.stacked) top + Tokens.Space.xxs.roundToPx() + status.height else top
            layout(width, height) {
                name.placeRelative(0, (top - name.height) / 2)
                host.placeRelative(name.width, (top - host.height) / 2)
                badge.placeRelative(room.end - badge.width, (top - badge.height) / 2)
                status.placeRelative(width - status.width, if (room.stacked) height - status.height else (top - status.height) / 2)
            }
        }
    }

    if (tags.isNotEmpty()) {
        FlowRow(
            modifier = Modifier.fillMaxWidth().padding(top = 3.dp),
            horizontalArrangement = Arrangement.spacedBy(4.dp),
            verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            tags.forEach { TagPill(it) }
        }
    }
}

internal data class FooterRoom(val end: Int, val name: Int, val stacked: Boolean)

/** Protect the host and badge. Only the workspace gives up width to the clock. */
internal fun footerRoom(width: Int, status: Int, badge: Int, host: Int, minimumName: Int, gap: Int): FooterRoom {
    val metadata = badge + host + minimumName
    val stacked = status > 0 && metadata > 0 && metadata + gap + status > width
    val end = if (stacked || status == 0) width else (width - status - gap).coerceAtLeast(0)
    return FooterRoom(end, (end - badge - host).coerceAtLeast(0), stacked)
}

/** Full-width preview line with an optional leading inline icon so wrapped lines use the full row width. */
@Composable
private fun IconPrefixedPreview(
    icon: ImageVector?,
    text: String,
    color: Color,
    maxLines: Int,
    spokenPrefix: String? = null,
    markdown: Boolean = false,
) {
    val shown = if (markdown) rememberRowMarkdown(text) else AnnotatedString(text)
    val modifier = if (spokenPrefix != null) {
        Modifier.fillMaxWidth().semantics { contentDescription = "$spokenPrefix: ${shown.text}" }
    } else {
        Modifier.fillMaxWidth()
    }
    if (icon == null) {
        Text(
            text = shown,
            style = MaterialTheme.typography.bodySmall,
            color = color,
            maxLines = maxLines,
            overflow = TextOverflow.Ellipsis,
            modifier = modifier,
        )
        return
    }
    val annotated = buildAnnotatedString {
        appendInlineContent("icon", "[icon]")
        append(" ")
        append(shown)
    }
    val inlineContent = mapOf(
        "icon" to InlineTextContent(
            Placeholder(width = 14.sp, height = 14.sp, placeholderVerticalAlign = PlaceholderVerticalAlign.TextCenter),
        ) {
            Icon(
                imageVector = icon,
                contentDescription = null,
                tint = color,
                modifier = Modifier.size(Tokens.Icon.xs),
            )
        },
    )
    Text(
        text = annotated,
        inlineContent = inlineContent,
        style = MaterialTheme.typography.bodySmall,
        color = color,
        maxLines = maxLines,
        overflow = TextOverflow.Ellipsis,
        modifier = modifier,
    )
}

/** Shared compact card container with a leading status rail and uniform text edge across active and idle rows. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
internal fun AgentRowCard(
    status: Home.AgentStatus,
    asking: Boolean,
    onClick: () -> Unit,
    onLongClick: (() -> Unit)? = null,
    shape: Shape = MaterialTheme.shapes.medium,
    containerColor: Color = MaterialTheme.colorScheme.surfaceContainerLow,
    modifier: Modifier = Modifier,
    /** Draws the rail dashed: only work left behind by the turn still runs. */
    dashedRail: Boolean = false,
    content: @Composable ColumnScope.() -> Unit,
) {
    val differentiateWithoutColor = rememberDifferentiateWithoutColor()
    val railStatus = RowText.railStatus(status, asking)
    val haptics = LocalHapticFeedback.current
    val clickModifier = if (onLongClick != null) {
        Modifier.combinedClickable(
            onClick = onClick,
            onLongClick = {
                haptics.performHapticFeedback(HapticFeedbackType.LongPress)
                onLongClick()
            },
        )
    } else {
        Modifier.combinedClickable(onClick = onClick)
    }

    Card(
        modifier = modifier.fillMaxWidth().clip(shape).then(clickModifier),
        shape = shape,
        colors = CardDefaults.cardColors(containerColor = containerColor),
    ) {
        Box(modifier = Modifier.fillMaxWidth()) {
            if (railStatus != null) {
                if (differentiateWithoutColor) {
                    StatusRail(
                        status = status,
                        asking = asking,
                        dashed = dashedRail,
                        differentiateWithoutColor = true,
                        modifier = Modifier
                            .align(Alignment.TopStart)
                            .padding(start = 5.dp, top = 12.dp),
                    )
                } else {
                    Box(
                        modifier = Modifier
                            .matchParentSize()
                            .padding(start = 6.dp, top = 10.dp, bottom = 10.dp),
                    ) {
                        StatusRail(
                            status = status,
                            asking = asking,
                            dashed = dashedRail,
                            differentiateWithoutColor = false,
                            modifier = Modifier
                                .align(Alignment.CenterStart)
                                .fillMaxHeight(),
                        )
                    }
                }
            }

            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(
                        start = if (differentiateWithoutColor) 21.dp else 15.dp,
                        end = 12.dp,
                        top = 10.dp,
                        bottom = 10.dp,
                    ),
                verticalArrangement = Arrangement.spacedBy(2.dp),
                content = content,
            )
        }
    }
}

/**
 * Compact chat row without a leading LLM logo: slim leading status rail,
 * title + inline unread dot + timestamp, full-width preview, and a footer
 * ending in [StatusLine]. Grouping by workspace hides the place labels. A
 * chat that waits for a sign-in, or whose agent can be restarted, has the
 * button for it: signing in is done in the chat, and [onRestart] restarts.
 */
@Composable
fun ChatAgentRow(
    item: ChatItem,
    titleLines: Int,
    detailLines: Int,
    showsComputer: Boolean = true,
    showsWorkspace: Boolean = true,
    showsPullRequest: Boolean = true,
    onClick: () -> Unit,
    onToggleFavorite: (() -> Unit)? = null,
    onSummarize: (() -> Unit)? = null,
    onToggleRead: (() -> Unit)? = null,
    onOpenWorkspace: (() -> Unit)? = null,
    /** Restarts the agent; returns why it could not, or null. */
    onRestart: (suspend () -> String?)? = null,
    shape: Shape = MaterialTheme.shapes.medium,
    containerColor: Color = MaterialTheme.colorScheme.surfaceContainerLow,
    modifier: Modifier = Modifier,
    /** Applied to the clickable card itself, which TalkBack reads as the row. */
    cardModifier: Modifier = Modifier,
) {
    var menuOpen by remember { mutableStateOf(false) }
    val hasMenu = onToggleFavorite != null || onSummarize != null || onToggleRead != null || (showsWorkspace && onOpenWorkspace != null)
    // Only the line's words follow the clock, and it reads that itself.
    val status = remember(item.chat) { ChatRowStatus.of(item.chat, System.currentTimeMillis()) }
    val detail = RowText.chatDetail(item)
    val detailIcon = when (detail.kind) {
        ChatDetailKind.SUMMARY -> Icons.Rounded.AutoAwesome
        ChatDetailKind.SUMMARY_FAILED -> Icons.Rounded.Warning
        ChatDetailKind.PLAIN -> null
    }
    val previewColor = if (item.unread) MaterialTheme.colorScheme.onSurface else MaterialTheme.colorScheme.onSurfaceVariant

    Box(modifier = modifier.fillMaxWidth()) {
        AgentRowCard(
            status = status.rail ?: Home.AgentStatus.IDLE,
            asking = false,
            dashedRail = status.dashedRail,
            onClick = onClick,
            onLongClick = if (hasMenu) ({ menuOpen = true }) else null,
            shape = shape,
            containerColor = containerColor,
            modifier = cardModifier,
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.Top,
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                Text(
                    text = rememberRowMarkdown(RowText.title(item)),
                    style = MaterialTheme.typography.titleSmall.copy(
                        fontWeight = if (item.unread) FontWeight.SemiBold else FontWeight.Medium,
                    ),
                    maxLines = titleLines,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f),
                )
                Row(
                    // As tall as the time, so an unread dot alone stays level with the title.
                    modifier = Modifier.padding(top = 2.dp).heightIn(min = Tokens.Icon.sm),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(4.dp),
                ) {
                    if (item.unread) InlineUnreadDot()
                    if (!status.tellsTime && status.state != ChatRowState.WORKING) {
                        val time = relativeTimeLabel(item.lastActivityMs)
                        if (time.isNotEmpty()) {
                            Text(
                                text = time,
                                style = MaterialTheme.typography.labelSmall.copy(
                                    fontWeight = if (item.unread) FontWeight.SemiBold else FontWeight.Normal,
                                    fontFeatureSettings = "tnum",
                                ),
                                color = if (item.unread) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant,
                                maxLines = 1,
                            )
                        }
                    }
                }
            }

            IconPrefixedPreview(
                icon = detailIcon,
                text = detail.text,
                color = previewColor,
                maxLines = detailLines,
                markdown = true,
            )

            AgentRowFooter(
                computerName = item.computer.name,
                workspace = item.workspace,
                tags = item.workspace.rowLabels(item.chat.labels),
                showsComputer = showsComputer,
                showsWorkspace = showsWorkspace,
                showsPullRequest = showsPullRequest,
                chat = item.chat,
            )

            val below = Modifier.padding(top = Tokens.Space.s)
            when {
                status.state == ChatRowState.SIGN_IN -> SheprdButton("Sign in", onClick = onClick, modifier = below, role = ButtonRole.SECONDARY)
                status.restarts && onRestart != null -> key(item.id) { RestartButton(onRestart, below) }
            }
        }

        if (hasMenu) {
            DropdownMenu(expanded = menuOpen, onDismissRequest = { menuOpen = false }) {
                if (onToggleFavorite != null) {
                    DropdownMenuItem(
                        text = { Text(if (item.favorite) "Remove from Favorites" else "Add to Favorites") },
                        leadingIcon = {
                            Icon(
                                if (item.favorite) Icons.Rounded.Star else Icons.Rounded.StarOutline,
                                contentDescription = null,
                                tint = if (item.favorite) SheprdColors.PrWaiting else MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        },
                        onClick = {
                            menuOpen = false
                            onToggleFavorite()
                        },
                    )
                }
                if (onSummarize != null) {
                    DropdownMenuItem(
                        text = { Text("Summarize") },
                        leadingIcon = { Icon(Icons.Rounded.AutoAwesome, contentDescription = null) },
                        onClick = {
                            menuOpen = false
                            onSummarize()
                        },
                    )
                }
                if (onToggleRead != null) {
                    DropdownMenuItem(
                        text = { Text(if (item.unread) "Mark as Read" else "Mark as Unread") },
                        leadingIcon = {
                            Icon(
                                if (item.unread) Icons.Rounded.MarkChatRead else Icons.Rounded.MarkChatUnread,
                                contentDescription = null,
                            )
                        },
                        onClick = {
                            menuOpen = false
                            onToggleRead()
                        },
                    )
                }
                if (showsWorkspace && onOpenWorkspace != null) {
                    DropdownMenuItem(
                        text = { Text("Open workspace") },
                        leadingIcon = { Icon(Icons.Rounded.Layers, contentDescription = null) },
                        onClick = {
                            menuOpen = false
                            onOpenWorkspace()
                        },
                    )
                }
            }
        }
    }
}

/**
 * Compact terminal-agent row without a leading LLM logo: slim leading status
 * rail, inline unread dot + timestamp, terminal-prefixed full-width preview,
 * and a quiet metadata footer that collapses when grouped by workspace.
 */
@Composable
fun TerminalAgentRow(
    item: TerminalItem,
    titleLines: Int,
    detailLines: Int,
    showsComputer: Boolean = true,
    showsWorkspace: Boolean = true,
    showsPullRequest: Boolean = true,
    onClick: () -> Unit,
    onToggleFavorite: (() -> Unit)? = null,
    onOpenWorkspace: (() -> Unit)? = null,
    shape: Shape = MaterialTheme.shapes.medium,
    containerColor: Color = MaterialTheme.colorScheme.surfaceContainerLow,
    modifier: Modifier = Modifier,
    /** Applied to the clickable card itself, which TalkBack reads as the row. */
    cardModifier: Modifier = Modifier,
) {
    var menuOpen by remember { mutableStateOf(false) }
    val hasMenu = onToggleFavorite != null || (showsWorkspace && onOpenWorkspace != null)
    val preview = RowText.terminalPreview(item, showsWorkspace = showsWorkspace)
    val previewColor = if (item.unread) MaterialTheme.colorScheme.onSurface else MaterialTheme.colorScheme.onSurfaceVariant

    Box(modifier = modifier.fillMaxWidth()) {
        AgentRowCard(
            status = item.agent?.status ?: Home.AgentStatus.UNKNOWN,
            asking = item.needsYou,
            onClick = onClick,
            onLongClick = if (hasMenu) ({ menuOpen = true }) else null,
            shape = shape,
            containerColor = containerColor,
            modifier = cardModifier,
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.Top,
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                Text(
                    text = item.title,
                    style = MaterialTheme.typography.titleSmall.copy(
                        fontWeight = if (item.unread) FontWeight.SemiBold else FontWeight.Medium,
                    ),
                    maxLines = titleLines,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f),
                )
                Row(
                    modifier = Modifier.padding(top = 2.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(4.dp),
                ) {
                    if (item.unread) InlineUnreadDot()
                    if (!item.needsYou && !item.working) {
                        val time = relativeTimeLabel(item.changedMs)
                        if (time.isNotEmpty()) {
                            Text(
                                text = time,
                                style = MaterialTheme.typography.labelSmall.copy(
                                    fontWeight = if (item.unread) FontWeight.SemiBold else FontWeight.Normal,
                                    fontFeatureSettings = "tnum",
                                ),
                                color = if (item.unread) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant,
                                maxLines = 1,
                            )
                        }
                    }
                }
            }

            IconPrefixedPreview(
                icon = Icons.Rounded.Terminal,
                text = preview,
                color = previewColor,
                maxLines = detailLines,
                spokenPrefix = "Terminal",
            )

            AgentRowFooter(
                computerName = item.computer.name,
                workspace = item.workspace,
                tags = item.workspace.rowLabels(item.agent?.labels),
                showsComputer = showsComputer,
                showsWorkspace = showsWorkspace,
                showsPullRequest = showsPullRequest,
            )
        }

        if (hasMenu) {
            DropdownMenu(expanded = menuOpen, onDismissRequest = { menuOpen = false }) {
                if (onToggleFavorite != null) {
                    DropdownMenuItem(
                        text = { Text(if (item.favorite) "Remove from Favorites" else "Add to Favorites") },
                        leadingIcon = {
                            Icon(
                                if (item.favorite) Icons.Rounded.Star else Icons.Rounded.StarOutline,
                                contentDescription = null,
                                tint = if (item.favorite) SheprdColors.PrWaiting else MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        },
                        onClick = {
                            menuOpen = false
                            onToggleFavorite()
                        },
                    )
                }
                if (showsWorkspace && onOpenWorkspace != null) {
                    DropdownMenuItem(
                        text = { Text("Open workspace") },
                        leadingIcon = { Icon(Icons.Rounded.Layers, contentDescription = null) },
                        onClick = {
                            menuOpen = false
                            onOpenWorkspace()
                        },
                    )
                }
            }
        }
    }
}
