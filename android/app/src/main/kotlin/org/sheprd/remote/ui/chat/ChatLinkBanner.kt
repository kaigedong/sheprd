package org.sheprd.remote.ui.chat

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.LinkOff
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.compositeOver
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay
import org.sheprd.remote.data.MachineLinkState
import org.sheprd.remote.ui.design.Tokens
import org.sheprd.remote.ui.design.current

internal data class ChatLinkNotice(val kind: Kind, val title: String, val detail: String?) {
    enum class Kind { RECONNECTING, UNPAIRED }

    fun visible(afterGrace: Boolean) = kind != Kind.RECONNECTING || afterGrace

    companion object {
        const val GRACE_MS = 1_500L

        fun of(status: MachineLinkState?, computer: String): ChatLinkNotice? = when (status) {
            MachineLinkState.CONNECTING, MachineLinkState.OFFLINE ->
                ChatLinkNotice(Kind.RECONNECTING, "Reconnecting to $computer…", null)
            MachineLinkState.REVOKED -> ChatLinkNotice(Kind.UNPAIRED, "$computer unpaired this phone", "Pair it again from Settings.")
            MachineLinkState.ONLINE, MachineLinkState.OUTDATED, null -> null
        }
    }
}

/** Keep a single grace period while the link cycles between connecting and offline. */
@Composable
internal fun ChatLinkBanner(status: MachineLinkState?, computer: String, retry: () -> Unit) {
    val notice = ChatLinkNotice.of(status, computer)
    val reconnecting = notice?.kind == ChatLinkNotice.Kind.RECONNECTING
    var patient by remember(reconnecting) { mutableStateOf(false) }
    LaunchedEffect(reconnecting) {
        if (reconnecting) {
            delay(ChatLinkNotice.GRACE_MS)
            patient = true
        }
    }
    var shown by remember { mutableStateOf(notice) }
    if (notice != null) shown = notice
    AnimatedVisibility(
        visible = notice?.visible(patient) == true,
        enter = expandVertically() + fadeIn(),
        exit = shrinkVertically() + fadeOut(),
    ) {
        shown?.let { LinkStrip(it, retryEnabled = reconnecting, retry) }
    }
}

@Composable
private fun LinkStrip(notice: ChatLinkNotice, retryEnabled: Boolean, retry: () -> Unit) {
    val reconnecting = notice.kind == ChatLinkNotice.Kind.RECONNECTING
    val tint = if (reconnecting) Tokens.Tone.waiting.current else Tokens.Tone.attention.current
    val ink = if (reconnecting) Tokens.ToneInk.waiting.current else Tokens.ToneInk.attention.current
    Surface(
        color = tint.copy(alpha = 0.12f).compositeOver(MaterialTheme.colorScheme.surface),
        contentColor = ink,
        shape = RoundedCornerShape(Tokens.Radius.md),
        modifier = Modifier
            .padding(horizontal = Tokens.Space.l)
            .fillMaxWidth()
            .testTag("chat-link-banner")
            .semantics { liveRegion = LiveRegionMode.Polite },
    ) {
        Row(
            modifier = Modifier.padding(start = Tokens.Space.xl, end = Tokens.Space.xs),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(Tokens.Space.m),
        ) {
            if (reconnecting) {
                CircularProgressIndicator(Modifier.size(16.dp), strokeWidth = 2.dp, color = ink)
            } else {
                Icon(Icons.Default.LinkOff, contentDescription = null, modifier = Modifier.size(18.dp))
            }
            Column(Modifier.weight(1f).padding(vertical = Tokens.Space.m)) {
                Text(notice.title, style = MaterialTheme.typography.labelLarge.copy(fontWeight = FontWeight.Medium), maxLines = 2, overflow = TextOverflow.Ellipsis)
                notice.detail?.let { Text(it, style = MaterialTheme.typography.labelSmall) }
            }
            if (reconnecting) {
                var retrying by remember { mutableStateOf(false) }
                LaunchedEffect(retrying) {
                    if (retrying) {
                        delay(ChatLinkNotice.GRACE_MS)
                        retrying = false
                    }
                }
                TextButton(enabled = retryEnabled && !retrying, onClick = {
                    retrying = true
                    retry()
                }) {
                    Text(if (retrying) "Retrying…" else "Retry")
                }
            }
        }
    }
}
