package org.sheprd.remote.ui.chat

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.material3.Button
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay
import org.sheprd.model.ActionButton

/**
 * A row of an agent's action buttons as Material 3 pills: the first filled (primary), the rest
 * tonal. A tap opens the link through [onOpenLink], the same handler a link in the reply's prose uses.
 * A button whose link has expired draws as a disabled pill with a dashed outline, as on the other
 * clients; the row redraws the moment one does.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun ActionButtonRow(buttons: List<ActionButton>, onOpenLink: (String) -> Unit) {
    var now by remember { mutableLongStateOf(System.currentTimeMillis() / 1000) }
    LaunchedEffect(buttons) {
        while (true) {
            // Read the clock afresh each time: the buttons can change long
            // after the row first drew, and a stale `now` would wait too long.
            now = System.currentTimeMillis() / 1000
            val next = buttons.mapNotNull { it.expires }.filter { it > now }.minOrNull() ?: break
            delay((next - now) * 1000)
        }
    }
    val outline = MaterialTheme.colorScheme.outline.copy(alpha = 0.6f)
    FlowRow(
        modifier = Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        buttons.forEachIndexed { index, button ->
            val modifier = Modifier.heightIn(min = 48.dp)
            val onClick = { onOpenLink(button.url) }
            val label: @Composable () -> Unit = {
                Text(button.label, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            if (button.expired(now)) {
                OutlinedButton(
                    onClick = {},
                    enabled = false,
                    border = null,
                    modifier = modifier
                        .dashedPillOutline(outline)
                        .semantics { stateDescription = "Expired" },
                ) { label() }
            } else if (index == 0) {
                Button(onClick = onClick, modifier = modifier) { label() }
            } else {
                FilledTonalButton(onClick = onClick, modifier = modifier) { label() }
            }
        }
    }
}

/** A dashed pill outline, drawn over the button's own (removed) solid border. */
private fun Modifier.dashedPillOutline(color: Color): Modifier = drawWithContent {
    drawContent()
    val stroke = 1.dp.toPx()
    val inset = stroke / 2
    drawRoundRect(
        color = color,
        topLeft = Offset(inset, inset),
        size = Size(size.width - stroke, size.height - stroke),
        cornerRadius = CornerRadius((size.height - stroke) / 2),
        style = Stroke(
            width = stroke,
            pathEffect = PathEffect.dashPathEffect(floatArrayOf(4.dp.toPx(), 3.dp.toPx())),
        ),
    )
}
