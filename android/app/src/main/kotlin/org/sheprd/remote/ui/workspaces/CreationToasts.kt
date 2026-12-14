package org.sheprd.remote.ui.workspaces

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.MutableTransitionState
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.CheckCircle
import androidx.compose.material.icons.rounded.Warning
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import kotlinx.coroutines.delay
import org.sheprd.remote.data.CreationOutcome
import org.sheprd.remote.data.CreationTracker
import org.sheprd.remote.data.PendingCreation
import org.sheprd.remote.ui.design.Toast
import org.sheprd.remote.ui.design.ToastLead
import org.sheprd.remote.ui.design.Tokens
import org.sheprd.remote.ui.design.current

/**
 * New workspaces being made in the background, one capsule each: what the
 * computer is doing, for how long, and how far along; then Open when it was
 * made while the person was elsewhere, or why it failed with Retry.
 */
@Composable
fun CreationToasts(
    items: List<PendingCreation>,
    onOpen: (PendingCreation) -> Unit,
    onRetry: (PendingCreation) -> Unit,
    onDismiss: (PendingCreation) -> Unit,
    modifier: Modifier = Modifier,
) {
    Column(
        modifier.padding(horizontal = Tokens.Space.xl),
        verticalArrangement = Arrangement.spacedBy(Tokens.Space.m),
    ) {
        items.forEach { item ->
            key(item.id) {
                AnimatedVisibility(
                    visibleState = remember { MutableTransitionState(false).apply { targetState = true } },
                    enter = slideInVertically { it / 2 } + fadeIn(),
                    exit = slideOutVertically { it / 2 } + fadeOut(),
                ) {
                    CreationToast(item, onOpen, onRetry, onDismiss)
                }
            }
        }
    }
}

@Composable
private fun CreationToast(
    item: PendingCreation,
    onOpen: (PendingCreation) -> Unit,
    onRetry: (PendingCreation) -> Unit,
    onDismiss: (PendingCreation) -> Unit,
) {
    when (val outcome = item.outcome) {
        null -> {
            var nowMs by remember { mutableLongStateOf(System.currentTimeMillis()) }
            LaunchedEffect(item.id) {
                while (true) {
                    nowMs = System.currentTimeMillis()
                    delay(1_000L)
                }
            }
            val seconds = ((nowMs - item.startedAtMs) / 1_000L).coerceAtLeast(0L)
            Toast(
                title = item.name,
                lead = ToastLead.Progress,
                detail = "${CreationTracker.describe(item)} · $seconds s",
                progress = CreationTracker.fraction(item),
                // Kept while the computer answers; once it stops, the person may
                // put it away, as it may not answer again.
                actionLabel = if (item.waiting) "Hide" else null,
                onAction = if (item.waiting) ({ onDismiss(item) }) else null,
            )
        }
        is CreationOutcome.Ready -> Toast(
            title = item.name,
            lead = if (item.settingsWarning(outcome.created) != null) {
                ToastLead.Glyph(Icons.Rounded.Warning, Tokens.Status.blocked.current)
            } else ToastLead.Glyph(Icons.Rounded.CheckCircle, Tokens.Status.idle.current),
            detail = item.settingsWarning(outcome.created)
                ?: if (item.origin == null) "Workspace created" else "Ready",
            detailMaxLines = 3,
            actionLabel = if (outcome.created.pane != null || outcome.created.workspace != null) "Open" else null,
            onAction = { onOpen(item) },
            onClick = { onDismiss(item) },
        )
        is CreationOutcome.Failed -> Toast(
            title = item.name,
            lead = ToastLead.Glyph(Icons.Rounded.Warning, Tokens.Status.blocked.current),
            detail = "Not created: ${outcome.message}",
            detailMaxLines = 4,
            actionLabel = if (outcome.retryable) "Retry" else null,
            onAction = if (outcome.retryable) ({ onRetry(item) }) else null,
            onClick = { onDismiss(item) },
        )
    }
}
