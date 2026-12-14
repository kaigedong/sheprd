package org.sheprd.remote.ui.components

import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.browser.customtabs.CustomTabsIntent
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.ErrorOutline
import androidx.compose.material.icons.filled.WifiOff
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import org.sheprd.model.AppFeedback
import org.sheprd.model.LinkOpening
import org.sheprd.model.ReplyLink
import org.sheprd.model.RowText
import org.sheprd.model.VideoSource
import org.sheprd.remote.data.MachineLinkState
import org.sheprd.remote.ui.theme.SheprdColors

/** Opens Sheprd's page in the Play Store app, or on the web without one. */
fun openStorePage(context: Context) {
    val store = Intent(Intent.ACTION_VIEW, Uri.parse("market://details?id=${AppFeedback.PLAY_PACKAGE}"))
        .setPackage("com.android.vending")
        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
    runCatching { context.startActivity(store) }
        .onFailure { openWebLink(context, AppFeedback.STORE_URL, LinkOpening.IN_APP) }
}

/** Opens a web URL either in an Android Custom Tab or the system browser per Settings. */
fun openWebLink(context: Context, url: String, opening: LinkOpening) {
    if (!ReplyLink.isWeb(url)) return
    val uri = runCatching { Uri.parse(url) }.getOrNull() ?: return
    if (opening == LinkOpening.IN_APP) {
        if (VideoSource.isStream(url)) {
            VideoActivity.open(context, uri)
            return
        }
        runCatching {
            CustomTabsIntent.Builder().setShowTitle(true).build().launchUrl(context, uri)
            return
        }
    }
    runCatching {
        context.startActivity(Intent(Intent.ACTION_VIEW, uri).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
    }
}

@Composable
fun LoadGauge(label: String, percent: Int) {
    val clamped = percent.coerceIn(0, 100)
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(5.dp)) {
        Text(label, style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        LinearProgressIndicator(
            progress = { clamped / 100f },
            modifier = Modifier.width(36.dp).height(5.dp).clip(RoundedCornerShape(50)),
            color = if (clamped >= 80) SheprdColors.PrHeld else MaterialTheme.colorScheme.primary,
            trackColor = MaterialTheme.colorScheme.surfaceVariant,
        )
        Text(
            "$clamped%",
            style = MaterialTheme.typography.labelSmall.copy(fontFamily = FontFamily.Monospace),
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}

@Composable
fun MachineStatusBadge(status: MachineLinkState, waiting: Int = 0) {
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        when (status) {
            MachineLinkState.ONLINE -> {
                if (waiting > 0) {
                    Surface(color = SheprdColors.StatusBlocked, shape = RoundedCornerShape(50)) {
                        Text(
                            text = if (waiting == 1) "1 needs you" else "$waiting need you",
                            color = Color.White,
                            style = MaterialTheme.typography.labelSmall.copy(fontWeight = FontWeight.SemiBold),
                            modifier = Modifier.padding(horizontal = 8.dp, vertical = 2.dp),
                        )
                    }
                }
                Box(Modifier.size(9.dp).clip(CircleShape).background(SheprdColors.StatusIdle))
            }
            MachineLinkState.CONNECTING -> CircularProgressIndicator(Modifier.size(14.dp), strokeWidth = 2.dp)
            MachineLinkState.OFFLINE -> Icon(Icons.Default.WifiOff, contentDescription = "Offline", tint = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.size(16.dp))
            MachineLinkState.REVOKED -> Icon(Icons.Default.ErrorOutline, contentDescription = "Unpaired", tint = SheprdColors.StatusBlocked, modifier = Modifier.size(16.dp))
            MachineLinkState.OUTDATED -> Surface(color = SheprdColors.PrHeld.copy(alpha = 0.18f), shape = RoundedCornerShape(50)) {
                Text("Update", color = SheprdColors.PrHeld, style = MaterialTheme.typography.labelSmall, modifier = Modifier.padding(horizontal = 6.dp, vertical = 2.dp))
            }
        }
    }
}

@Composable
fun ContextRing(percent: Int?, enabled: Boolean, onClick: () -> Unit) {
    val ring = ContextRingState(percent)
    val track = MaterialTheme.colorScheme.onSurface.copy(alpha = 0.22f)
    val color = if (ring.warning) SheprdColors.PrHeld else MaterialTheme.colorScheme.primary
    IconButton(onClick = onClick, enabled = enabled) {
        Canvas(Modifier.size(20.dp).semantics { contentDescription = ring.description }) {
            val stroke = Stroke(width = 3.dp.toPx(), cap = StrokeCap.Round)
            drawCircle(color = track, style = stroke)
            if (ring.sweep > 0f) {
                drawArc(color = color, startAngle = -90f, sweepAngle = ring.sweep, useCenter = false, style = stroke)
            }
        }
    }
}

/**
 * Styled location metadata (`host · workspace`) shared across agent rows and answer cards:
 * - Host computer name in muted *italic* so it reads as quiet context.
 * - Workspace title in crisp Medium weight (or merged purple once its PR has merged).
 */
@Composable
fun PlaceLabel(
    computerName: String?,
    workspaceLabel: String?,
    workspaceMerged: Boolean = false,
    modifier: Modifier = Modifier,
    style: TextStyle = MaterialTheme.typography.labelMedium,
) {
    val hostColor = MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.78f)
    val sepColor = MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.45f)
    val workspaceColor = if (workspaceMerged) {
        SheprdColors.PrMerged
    } else {
        MaterialTheme.colorScheme.onSurface.copy(alpha = 0.80f)
    }
    val hasHost = !computerName.isNullOrBlank()
    val hasWorkspace = !workspaceLabel.isNullOrBlank()
    if (!hasHost && !hasWorkspace) return

    val annotated = buildAnnotatedString {
        if (hasHost) {
            withStyle(
                SpanStyle(
                    fontStyle = FontStyle.Italic,
                    fontWeight = FontWeight.Normal,
                    color = hostColor,
                ),
            ) {
                append(computerName)
            }
        }
        if (hasHost && hasWorkspace) {
            withStyle(SpanStyle(color = sepColor)) {
                append(" · ")
            }
        }
        if (hasWorkspace) {
            withStyle(
                SpanStyle(
                    fontWeight = FontWeight.Medium,
                    color = workspaceColor,
                ),
            ) {
                append(workspaceLabel)
            }
        }
    }
    Text(
        text = annotated,
        style = style,
        maxLines = 1,
        overflow = TextOverflow.Ellipsis,
        modifier = modifier,
    )
}

fun relativeTimeLabel(timestampMs: Long, nowMs: Long = System.currentTimeMillis()): String =
    RowText.age(timestampMs, nowMs)
