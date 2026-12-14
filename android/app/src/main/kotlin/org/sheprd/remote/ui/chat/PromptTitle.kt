package org.sheprd.remote.ui.chat

import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.tween
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.ArrowUpward
import androidx.compose.material.icons.filled.ExpandMore
import androidx.compose.material.icons.filled.Star
import androidx.compose.material.icons.filled.StarOutline
import androidx.compose.material.icons.filled.Tune
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import org.sheprd.remote.ui.design.Tokens
import org.sheprd.remote.ui.design.rememberReduceMotion
import org.sheprd.remote.ui.theme.SheprdColors

/** Lines of a prompt the panel shows; "Go to prompt" has the rest. */
private const val PANEL_PROMPT_LINES = 12

/**
 * The title of a chat named after its latest prompt. One line that stays as it is while the
 * chat scrolls; a tap opens the [PromptPanel] with the whole prompt.
 */
@Composable
internal fun PromptTitle(title: String, open: Boolean, onToggle: () -> Unit, modifier: Modifier = Modifier) {
    Row(
        modifier = modifier
            .clickable(onClickLabel = if (open) "Hide the prompt" else "Show the prompt", role = Role.Button, onClick = onToggle)
            .heightIn(min = Tokens.Size.tapTargetAndroid)
            .semantics { stateDescription = if (open) "Expanded" else "Collapsed" }
            .testTag("chat-prompt-title"),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            title,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            style = MaterialTheme.typography.titleMedium,
            modifier = Modifier.weight(1f, fill = false),
        )
        Icon(
            Icons.Default.ExpandMore,
            contentDescription = null,
            tint = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.size(20.dp).rotate(if (open) 180f else 0f),
        )
    }
}

/**
 * The [PromptPanel] under the title bar, over a scrim on the chat and composer. A tap on the
 * scrim or Back closes it.
 */
@Composable
internal fun PromptPanelOverlay(open: Boolean, onClose: () -> Unit, modifier: Modifier = Modifier, panel: @Composable () -> Unit) {
    val still = rememberReduceMotion()
    val arriving = tween<Float>(Tokens.Motion.quickMillis, easing = Tokens.Easing.enter)
    val leaving = tween<Float>(Tokens.Motion.leaveMillis, easing = Tokens.Easing.exit)
    BackHandler(enabled = open, onBack = onClose)
    Box(modifier.fillMaxSize()) {
        AnimatedVisibility(open, enter = fadeIn(arriving), exit = fadeOut(leaving)) {
            Box(
                Modifier
                    .fillMaxSize()
                    .background(Color.Black.copy(alpha = 0.32f))
                    .pointerInput(onClose) { detectTapGestures { onClose() } },
            )
        }
        AnimatedVisibility(
            open,
            modifier = Modifier.align(Alignment.TopCenter),
            enter = if (still) fadeIn(arriving) else fadeIn(arriving) + expandVertically(tween(Tokens.Motion.quickMillis, easing = Tokens.Easing.enter)),
            exit = if (still) fadeOut(leaving) else fadeOut(leaving) + shrinkVertically(tween(Tokens.Motion.leaveMillis, easing = Tokens.Easing.exit)),
        ) {
            // Scrolls only when large text or a short window makes the panel taller than the chat.
            Box(Modifier.verticalScroll(rememberScrollState())) { panel() }
        }
    }
}

/**
 * What a chat named after its latest prompt shows under its title: the whole [prompt], a way back
 * to it, the [session] line (agent, model, mode), and the favorite star. A null action hides its
 * row, except [onSession], which leaves the line as plain text.
 */
@Composable
internal fun PromptPanel(
    prompt: String,
    session: String,
    favorite: Boolean,
    onReveal: () -> Unit,
    onSession: (() -> Unit)?,
    onFavorite: (() -> Unit)?,
    modifier: Modifier = Modifier,
) {
    Surface(
        color = MaterialTheme.colorScheme.surface,
        shape = RoundedCornerShape(bottomStart = Tokens.Radius.lg, bottomEnd = Tokens.Radius.lg),
        shadowElevation = 8.dp,
        modifier = modifier.widthIn(max = 720.dp).fillMaxWidth().testTag("chat-prompt-panel"),
    ) {
        Column(Modifier.padding(top = Tokens.Space.xs, bottom = Tokens.Space.m)) {
            Surface(
                color = MaterialTheme.colorScheme.primaryContainer,
                contentColor = MaterialTheme.colorScheme.onPrimaryContainer,
                shape = RoundedCornerShape(Tokens.Radius.md),
                modifier = Modifier.padding(horizontal = Tokens.Space.xl).fillMaxWidth(),
            ) {
                Text(
                    prompt,
                    style = MaterialTheme.typography.titleSmall.copy(fontWeight = FontWeight.SemiBold),
                    maxLines = PANEL_PROMPT_LINES,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.padding(horizontal = Tokens.Space.l, vertical = Tokens.Space.l),
                )
            }
            PanelRow(Icons.Default.ArrowUpward, "Go to prompt", onReveal)
            if (session.isNotEmpty()) PanelRow(Icons.Default.Tune, session, onSession, onClickLabel = "Show the session's settings")
            if (onFavorite != null) {
                PanelRow(
                    if (favorite) Icons.Default.Star else Icons.Default.StarOutline,
                    if (favorite) "Remove from Favorites" else "Add to Favorites",
                    onFavorite,
                    tint = if (favorite) SheprdColors.PrWaiting else MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
    }
}

@Composable
private fun PanelRow(
    icon: ImageVector,
    label: String,
    onClick: (() -> Unit)?,
    onClickLabel: String? = null,
    tint: Color = MaterialTheme.colorScheme.onSurfaceVariant,
) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .then(if (onClick != null) Modifier.clickable(onClickLabel = onClickLabel, role = Role.Button, onClick = onClick) else Modifier)
            .heightIn(min = Tokens.Size.tapTargetAndroid)
            .padding(horizontal = Tokens.Space.xxl, vertical = Tokens.Space.s),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Tokens.Space.xl),
    ) {
        Icon(icon, contentDescription = null, tint = tint, modifier = Modifier.size(20.dp))
        Text(label, style = MaterialTheme.typography.bodyLarge, modifier = Modifier.weight(1f))
    }
}
