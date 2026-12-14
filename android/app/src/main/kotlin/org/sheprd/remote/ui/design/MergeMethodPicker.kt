package org.sheprd.remote.ui.design

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import org.sheprd.github.MergeMethod

private fun MergeMethod.explanation(count: Int?, base: String): String {
    val commits = when (count) {
        null -> "the commits"
        1 -> "1 commit"
        else -> "$count commits"
    }
    return when (this) {
        MergeMethod.MERGE -> "Keep $commits and add a merge commit on $base."
        MergeMethod.SQUASH -> if (count == 1) "Create one new commit on $base." else "Combine $commits into one new commit on $base."
        MergeMethod.REBASE -> "Replay $commits on $base with new commit IDs and no merge commit."
    }
}

@Composable
internal fun MergeMethodPicker(
    methods: List<MergeMethod>,
    last: MergeMethod?,
    count: Int?,
    base: String,
    enabled: Boolean,
    confirm: (MergeMethod) -> Unit,
) {
    val initial = last?.takeIf { it in methods } ?: methods.firstOrNull() ?: return
    var selected by remember(methods, last) { mutableStateOf(initial) }
    val ready = Tokens.Tone.ready.current
    Column(Modifier.selectableGroup(), verticalArrangement = Arrangement.spacedBy(Tokens.Space.l)) {
        listOf(MergeMethod.MERGE, MergeMethod.SQUASH, MergeMethod.REBASE).filter { it in methods }.forEach { method ->
            val active = selected == method
            Surface(
                shape = RoundedCornerShape(Tokens.Radius.md),
                color = if (active) ready.copy(alpha = 0.15f) else MaterialTheme.colorScheme.surfaceContainerHigh,
                border = if (active) androidx.compose.foundation.BorderStroke(1.dp, ready) else null,
            ) {
                Row(
                    Modifier.fillMaxWidth().selectable(active, role = Role.RadioButton) { selected = method }
                        .padding(Tokens.Space.l),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(Tokens.Space.l),
                ) {
                    if (LocalDensity.current.fontScale < 1.4f) {
                        MergeDiagram(method, count, if (active) ready else MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                    Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(Tokens.Space.xs)) {
                        Text(method.label, style = MaterialTheme.typography.titleMedium)
                        if (method == last) Text("Last used here", color = Tokens.ToneInk.ready.current,
                            style = MaterialTheme.typography.labelMedium)
                        Text(method.explanation(count, base), style = MaterialTheme.typography.bodyMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                    RadioButton(active, onClick = null, colors = RadioButtonDefaults.colors(selectedColor = ready))
                }
            }
        }
    }
    Text("We’ll remember your choice for this repository.", style = MaterialTheme.typography.bodySmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant)
    Button(
        onClick = { confirm(selected) }, enabled = enabled, modifier = Modifier.fillMaxWidth(),
        colors = ButtonDefaults.buttonColors(containerColor = Tokens.ToneSolid.ready, contentColor = Color.White),
    ) { Text(selected.label) }
}

@Composable
private fun MergeDiagram(method: MergeMethod, count: Int?, ink: Color) {
    Canvas(Modifier.size(60.dp, 32.dp)) {
        val branch = method == MergeMethod.MERGE
        val n = if (method == MergeMethod.SQUASH) 1 else (count ?: 3).coerceIn(1, 4)
        val y = 26.dp.toPx()
        val stroke = 2.dp.toPx()
        val radius = 3.5.dp.toPx()
        drawLine(ink, Offset(0f, y), Offset(size.width, y), stroke)
        drawCircle(ink, radius, Offset(5.dp.toPx(), y), style = Stroke(stroke))
        if (branch) {
            val path = Path().apply {
                moveTo(5.dp.toPx(), y)
                cubicTo(14.dp.toPx(), y, 7.dp.toPx(), 6.dp.toPx(), 16.dp.toPx(), 6.dp.toPx())
                lineTo(44.dp.toPx(), 6.dp.toPx())
                cubicTo(53.dp.toPx(), 6.dp.toPx(), 46.dp.toPx(), y, 55.dp.toPx(), y)
            }
            drawPath(path, ink, style = Stroke(stroke))
            drawCircle(ink, radius, Offset(55.dp.toPx(), y))
        }
        repeat(n) { index ->
            val fraction = if (n == 1) 0.5f else index.toFloat() / (n - 1)
            val x = 16.dp.toPx() + fraction * (if (branch) 28.dp else 38.dp).toPx()
            drawCircle(ink, radius, Offset(x, if (branch) 6.dp.toPx() else y))
        }
    }
}
