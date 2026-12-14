package org.sheprd.remote.ui.design

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.keyframes
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.KeyboardArrowRight
import androidx.compose.material.icons.outlined.Lightbulb
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.graphicsLayer
import kotlinx.coroutines.delay

@Composable
internal fun MorningBulb(
    summary: String,
    seen: Boolean,
    animate: Boolean,
    markAnimated: () -> Unit,
    open: () -> Unit,
) {
    val angle = remember { Animatable(0f) }
    val still = rememberReduceMotion()
    LaunchedEffect(seen, still) {
        angle.snapTo(0f)
        if (!animate || seen) return@LaunchedEffect
        delay(Tokens.Motion.arriveMillis.toLong())
        markAnimated()
        if (still) return@LaunchedEffect
        angle.animateTo(0f, keyframes {
            durationMillis = Tokens.Motion.arriveMillis * 2
            -18f at durationMillis / 10
            15f at durationMillis * 3 / 10
            -10f at durationMillis / 2
            6f at durationMillis * 7 / 10
            -2f at durationMillis * 9 / 10
        })
    }
    val tint = if (seen) MaterialTheme.colorScheme.onSurfaceVariant else Tokens.Tone.waiting.current
    Surface(onClick = open, shape = RoundedCornerShape(Tokens.Radius.md), color = MaterialTheme.colorScheme.surfaceContainer) {
        Row(
            Modifier.padding(Tokens.Space.l),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(Tokens.Space.l),
        ) {
            Icon(
                Icons.Outlined.Lightbulb, null,
                Modifier.background(tint.copy(alpha = Tokens.Opacity.tint), CircleShape)
                    .padding(Tokens.Space.m).size(Tokens.Icon.md)
                    .graphicsLayer {
                        transformOrigin = TransformOrigin(.5f, .85f)
                        rotationZ = angle.value
                    },
                tint = tint,
            )
            Column(Modifier.weight(1f)) {
                Text("While you were away", style = MaterialTheme.typography.titleSmall)
                Text(summary, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            Icon(Icons.AutoMirrored.Rounded.KeyboardArrowRight, null, Modifier.size(Tokens.Icon.md))
        }
    }
}
