package org.sheprd.remote.ui.design

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch
import org.sheprd.model.ComposerChoice
import org.sheprd.model.ComposerChoice.Tab
import org.sheprd.model.DraftContext.Kind

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun ComposerPalette(
    agent: String,
    choices: List<ComposerChoice>,
    tab: Tab,
    busy: Boolean,
    full: Boolean,
    onTab: (Tab) -> Unit,
    onDismiss: () -> Unit,
    onPick: (ComposerChoice) -> Unit,
    onPhotos: () -> Unit,
    onCamera: (() -> Unit)?,
    onPaste: (() -> Unit)?,
    onContext: ((Kind) -> Unit)?,
    onManage: () -> Unit,
) {
    val sheet = rememberModalBottomSheetState()
    val scope = rememberCoroutineScope()
    var query by remember(tab) { mutableStateOf("") }
    var searching by remember { mutableStateOf(false) }
    val rows = remember(choices, tab, query) { choices.filter { it.tab == tab && it.matches(query, inline = false) } }
    fun choose(action: () -> Unit) {
        onDismiss()
        action()
    }
    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = sheet) {
        LazyColumn(
            Modifier.fillMaxWidth().fillMaxHeight(0.94f).imePadding(),
            contentPadding = PaddingValues(horizontal = Tokens.Space.xl),
        ) {
            if (!searching) item {
                Row(Modifier.fillMaxWidth().padding(bottom = Tokens.Space.xl), horizontalArrangement = Arrangement.SpaceEvenly) {
                    QuickAction("Photos", Icons.Outlined.PhotoLibrary, !full) { choose(onPhotos) }
                    if (onCamera != null) QuickAction("Camera", Icons.Outlined.PhotoCamera, !full) { choose(onCamera) }
                    if (onContext != null) {
                        QuickAction("Files", Icons.Outlined.Folder) { choose { onContext(Kind.FILE) } }
                        Box {
                            var open by remember { mutableStateOf(false) }
                            QuickAction("Context", Icons.Outlined.Layers) { open = true }
                            DropdownMenu(expanded = open, onDismissRequest = { open = false }) {
                                Kind.entries.filter { it != Kind.FILE }.forEach { kind ->
                                    DropdownMenuItem(text = { Text(kind.title) }, onClick = { choose { onContext(kind) } })
                                }
                            }
                        }
                    }
                }
                if (onPaste != null) TextButton(onClick = { choose(onPaste) }, enabled = !full) { Text("Paste Photo") }
            }
            item(key = "tabs") {
                SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth()) {
                    Tab.entries.forEachIndexed { index, page ->
                        SegmentedButton(
                            selected = tab == page,
                            onClick = { onTab(page) },
                            shape = SegmentedButtonDefaults.itemShape(index, Tab.entries.size),
                            icon = {},
                            label = { Text(page.name) },
                        )
                    }
                }
            }
            item(key = "search") {
                SearchField(query, { query = it }, "Search " + tab.name.lowercase(),
                    Modifier.padding(vertical = Tokens.Space.m).onFocusChanged {
                        searching = it.hasFocus
                        if (searching) scope.launch { sheet.expand() }
                    })
            }
            item {
                Row(Modifier.fillMaxWidth().heightIn(min = Tokens.Size.tapTargetAndroid), verticalAlignment = Alignment.CenterVertically) {
                    Text(when (tab) {
                        Tab.Commands -> agent
                        Tab.Shortcuts -> "Text shortcuts"
                        Tab.Skills -> "Available to $agent"
                    }, Modifier.weight(1f), style = MaterialTheme.typography.titleSmall)
                    if (tab == Tab.Shortcuts) TextButton(onClick = { choose(onManage) }) { Text("Manage") }
                }
                if (rows.isEmpty()) Text(if (query.isBlank()) "No " + tab.name.lowercase() + " available" else "No results")
            }
            items(rows) { row ->
                PaletteRow(row, busy) { choose { onPick(row) } }
                HorizontalDivider()
            }
        }
    }
}

@Composable
private fun QuickAction(label: String, icon: ImageVector, enabled: Boolean = true, action: () -> Unit) {
    Column(Modifier.clickable(enabled = enabled, onClick = action), horizontalAlignment = Alignment.CenterHorizontally) {
        Surface(shape = androidx.compose.foundation.shape.CircleShape, color = MaterialTheme.colorScheme.surfaceContainerHighest) {
            Icon(icon, null, Modifier.padding(Tokens.Space.xl), tint = if (enabled) MaterialTheme.colorScheme.onSurface else MaterialTheme.colorScheme.outline)
        }
        Text(label, style = MaterialTheme.typography.labelLarge)
    }
}

@Composable
private fun PaletteRow(row: ComposerChoice, busy: Boolean, onClick: () -> Unit) {
    val waiting = busy && row.tab == Tab.Commands && !row.opensSession
    val icon = when (row.tab) {
        Tab.Skills -> Icons.Outlined.Extension
        Tab.Shortcuts -> if (row.shortcut?.pinned == true) Icons.Outlined.PushPin else Icons.Outlined.Bolt
        Tab.Commands -> when (row.title) {
            "/review" -> Icons.Outlined.Search
            "/compact" -> Icons.Outlined.Compress
            "/model" -> Icons.Outlined.ViewInAr
            "/status" -> Icons.Outlined.BarChart
            else -> Icons.Outlined.Terminal
        }
    }
    Row(Modifier.fillMaxWidth().heightIn(min = Tokens.Size.tapTargetAndroid).clickable(enabled = !waiting, onClick = onClick)
        .padding(vertical = Tokens.Space.m), verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Tokens.Space.l)) {
        Icon(icon, null, tint = if (waiting) MaterialTheme.colorScheme.outline else MaterialTheme.colorScheme.primary)
        Column(Modifier.weight(1f)) {
            Text(row.title, fontWeight = FontWeight.SemiBold, fontFamily = if (row.tab == Tab.Commands) FontFamily.Monospace else null)
            if (waiting || row.detail.isNotBlank()) Text(
                if (waiting) "Available when this turn finishes" else row.detail, maxLines = 2,
                overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        Icon(if (row.opensSession) Icons.Outlined.ChevronRight else Icons.Outlined.NorthWest, null)
    }
}

@Composable
internal fun SlashResults(choices: List<ComposerChoice>, query: String, busy: Boolean, browse: (Tab) -> Unit, pick: (ComposerChoice) -> Unit) {
    val matches = remember(choices, query) { choices.filter { it.matches(query, inline = true) }.groupBy { it.tab } }
    if (matches.isEmpty()) return
    Surface(Modifier.padding(horizontal = Tokens.Space.l), shape = MaterialTheme.shapes.large, tonalElevation = Tokens.Space.xs) {
        LazyColumn(Modifier.heightIn(max = 240.dp).padding(horizontal = Tokens.Space.l)) {
            for (tab in Tab.entries) {
                val rows = matches[tab] ?: continue
                item {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text(tab.name, Modifier.weight(1f), style = MaterialTheme.typography.titleSmall)
                        TextButton(onClick = { browse(tab) }) { Text("See All") }
                    }
                }
                items(rows.take(2)) { row -> PaletteRow(row, busy) { pick(row) } }
            }
        }
    }
}

@Composable
internal fun ComposerPaletteSample() {
    var open by remember { mutableStateOf(false) }
    var tab by remember { mutableStateOf(Tab.Commands) }
    TextButton(onClick = { open = true }) { Text("Browse composer actions") }
    if (open) ComposerPalette(
        "Codex", ComposerChoice.choices(listOf(org.sheprd.model.SlashCommand("skill:pdf", "Read PDFs")),
            listOf(org.sheprd.model.TextShortcut("a", "Commit", "Commit the changes")), true, true),
        tab, false, false, { tab = it }, { open = false }, {}, {}, {}, {}, {}, {},
    )
}
