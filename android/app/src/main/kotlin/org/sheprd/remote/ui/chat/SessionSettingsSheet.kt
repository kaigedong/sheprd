package org.sheprd.remote.ui.chat

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Bolt
import androidx.compose.material.icons.filled.ExpandLess
import androidx.compose.material.icons.filled.ExpandMore
import androidx.compose.material.icons.filled.Psychology
import androidx.compose.material.icons.filled.Star
import androidx.compose.material.icons.filled.StarOutline
import androidx.compose.material.icons.filled.Tune
import androidx.compose.material.icons.outlined.Computer
import androidx.compose.material.icons.outlined.Terminal
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.RadioButton
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import org.sheprd.model.AgentMark
import org.sheprd.model.ChatCommand
import org.sheprd.model.ChatCredit
import org.sheprd.model.ConfigOption
import org.sheprd.model.Harnesses
import org.sheprd.model.OptionCategory
import org.sheprd.model.OptionKind
import org.sheprd.model.Transcript
import org.sheprd.remote.ui.design.AgentIcon
import org.sheprd.remote.ui.design.AgentIconSize
import org.sheprd.remote.ui.theme.SheprdColors

/** Segmented rows hold this many choices at most; longer lists become radio lists. */
private const val MAX_SEGMENTS = 4

/**
 * The chat's settings as a Material list: the context in use, then the
 * model and other settings, the agent, the mode, the thinking level, and
 * auto-accept, each in its own labelled section.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun SessionSettingsSheet(
    transcript: Transcript,
    hostName: String?,
    backend: String?,
    canFavorite: Boolean,
    isFavorite: Boolean,
    onToggleFavorite: () -> Unit,
    onDismiss: () -> Unit,
    onCommand: (ChatCommand) -> Unit,
    nextAgent: String? = null,
    onPickAgent: (String) -> Unit = { onCommand(ChatCommand.SetAgent(it)) },
    credit: ChatCredit? = null,
    onHistory: (() -> Unit)? = null,
) {
    ModalBottomSheet(onDismissRequest = onDismiss) {
        SessionSettingsContent(transcript, hostName, backend, canFavorite, isFavorite, onToggleFavorite, onCommand, nextAgent, onPickAgent, credit, onHistory)
    }
}

/** The sheet's content, apart from the sheet itself so previews can draw it. */
@Composable
internal fun SessionSettingsContent(
    transcript: Transcript,
    hostName: String?,
    backend: String?,
    canFavorite: Boolean,
    isFavorite: Boolean,
    onToggleFavorite: () -> Unit,
    onCommand: (ChatCommand) -> Unit,
    nextAgent: String? = null,
    onPickAgent: (String) -> Unit = { onCommand(ChatCommand.SetAgent(it)) },
    // Each other choice's plan credit against the current one, beside the model and thinking choices.
    credit: ChatCredit? = null,
    onHistory: (() -> Unit)? = null,
) {
    val layout = SessionSettingsLayout.of(transcript)
    // The one setting row whose choices are open; tapping another closes it.
    var expanded by remember { mutableStateOf<String?>(null) }
    val toggle: (String) -> Unit = { id -> expanded = if (expanded == id) null else id }

    Column(
        modifier = Modifier
            .fillMaxWidth()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 16.dp),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth().padding(start = 4.dp, bottom = 12.dp),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text("Session", style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.SemiBold)
            if (canFavorite) {
                IconButton(onClick = onToggleFavorite) {
                    Icon(
                        if (isFavorite) Icons.Default.Star else Icons.Default.StarOutline,
                        contentDescription = if (isFavorite) "Remove from Favorites" else "Add to Favorites",
                        tint = if (isFavorite) SheprdColors.PrWaiting else MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
        }

        ContextCard(transcript, hostName, transcript.runsOn(backend))
        if (onHistory != null && !transcript.readOnly) {
            androidx.compose.material3.TextButton(onClick = onHistory) { Text("Agent history and related chats") }
        }

        val harnesses = transcript.harnesses?.takeIf { it.available.size > 1 }
        if (layout.rows.isNotEmpty() || harnesses != null) {
            SectionLabel("Conversation")
            SettingsCard {
                layout.rows.forEachIndexed { index, option ->
                    if (index > 0) RowDivider()
                    OptionRow(option, expanded == option.id, { toggle(option.id) }, onCommand, credit?.factors?.get(option.id))
                }
                harnesses?.let {
                    if (layout.rows.isNotEmpty()) RowDivider()
                    AgentRow(it, !transcript.answering, nextAgent, expanded == AGENT_ROW, { toggle(AGENT_ROW) }, onPickAgent)
                }
            }
        }

        layout.mode?.let { mode ->
            SectionLabel("Mode")
            ChoicePicker(
                names = mode.choices.map { it.id to it.name },
                current = mode.current,
                onPick = { onCommand(mode.command(it)) },
            )
            mode.choices.firstOrNull { it.id == mode.current }?.description?.let {
                Text(
                    it,
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(start = 4.dp, top = 6.dp),
                )
            }
        }

        layout.thinking?.let { thinking ->
            SectionLabel(thinking.option.name)
            ChoicePicker(
                names = thinking.choices.map { it.id to it.name },
                current = thinking.current,
                onPick = { if (it != thinking.current) onCommand(ChatCommand.SetOptionChoice(thinking.option.id, it)) },
                factors = credit?.factors?.get(thinking.option.id),
            )
        }

        SectionLabel("Permissions")
        AutoAcceptCard(transcript.autoAccept) { onCommand(ChatCommand.SetAutoAccept(it)) }

        Spacer(Modifier.height(24.dp))
    }
}

private const val AGENT_ROW = "\u0000agent"

@Composable
private fun SectionLabel(text: String) {
    Text(
        text.uppercase(),
        style = MaterialTheme.typography.labelMedium,
        fontWeight = FontWeight.Bold,
        color = MaterialTheme.colorScheme.primary,
        modifier = Modifier.padding(start = 4.dp, top = 20.dp, bottom = 8.dp),
    )
}

@Composable
private fun SettingsCard(tint: Color? = null, content: @Composable ColumnScope.() -> Unit) {
    Surface(
        shape = RoundedCornerShape(20.dp),
        color = tint ?: MaterialTheme.colorScheme.surfaceContainerHigh,
        modifier = Modifier.fillMaxWidth(),
    ) {
        Column(content = content)
    }
}

@Composable
private fun RowDivider() {
    HorizontalDivider(
        modifier = Modifier.padding(start = 60.dp),
        color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.5f),
    )
}

/** The context in use, as a ring, with the model and the tokens behind it. */
@Composable
private fun ContextCard(transcript: Transcript, hostName: String?, runsOn: String?) {
    val usage = transcript.usage
    val percent = usage?.percent ?: 0
    val model = transcript.options.firstOrNull { it.category == OptionCategory.MODEL }?.let(::currentChoiceName)
    SettingsCard {
        Row(
            modifier = Modifier.padding(16.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            Box(contentAlignment = Alignment.Center) {
                CircularProgressIndicator(
                    progress = { percent / 100f },
                    modifier = Modifier.size(60.dp),
                    strokeWidth = 6.dp,
                    trackColor = MaterialTheme.colorScheme.surfaceVariant,
                )
                Text("$percent%", style = MaterialTheme.typography.labelLarge, fontWeight = FontWeight.SemiBold)
            }
            Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Text(
                    model ?: AgentMark.displayName(transcript.agent),
                    style = MaterialTheme.typography.titleMedium,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(
                    usage?.let { "${compactTokens(it.used)} of ${compactTokens(it.size)} tokens" } ?: "No usage reported yet",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                // Which computer the chat runs on, and on what there, as on iOS.
                hostName?.let { DetailLine(Icons.Outlined.Computer, it, "Computer: $it") }
                runsOn?.let { DetailLine(Icons.Outlined.Terminal, it, "Runs on: $it") }
            }
        }
    }
}

/** One small grey fact under the context card's usage, with its icon. */
@Composable
private fun DetailLine(icon: ImageVector, text: String, description: String) {
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
        Icon(icon, contentDescription = null, tint = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.size(14.dp))
        Text(
            text,
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.semantics { contentDescription = description },
        )
    }
}

/** A row that shows a setting's value, and opens its choices as a radio list below. */
@Composable
private fun ExpandableRow(
    icon: ImageVector?,
    leading: (@Composable () -> Unit)? = null,
    title: String,
    value: String,
    expanded: Boolean,
    enabled: Boolean = true,
    onToggle: () -> Unit,
    choices: @Composable ColumnScope.() -> Unit,
) {
    Column(Modifier.alpha(if (enabled) 1f else 0.5f)) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .clickable(enabled = enabled, role = Role.Button, onClick = onToggle)
                .semantics { stateDescription = if (expanded) "Expanded" else "Collapsed" }
                .padding(horizontal = 14.dp, vertical = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            if (leading != null) leading() else icon?.let { RowIcon(it) }
            Spacer(Modifier.width(14.dp))
            Column(Modifier.weight(1f)) {
                Text(title, style = MaterialTheme.typography.bodyLarge)
                Text(
                    value,
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            Icon(
                if (expanded) Icons.Default.ExpandLess else Icons.Default.ExpandMore,
                // The row says whether it is open; the chevron only draws it.
                contentDescription = null,
                tint = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        AnimatedVisibility(visible = expanded) {
            Column(Modifier.selectableGroup().padding(start = 46.dp, end = 8.dp, bottom = 8.dp), content = choices)
        }
    }
}

@Composable
private fun RowIcon(icon: ImageVector) {
    Box(
        modifier = Modifier
            .size(32.dp)
            .background(MaterialTheme.colorScheme.surfaceVariant, RoundedCornerShape(10.dp)),
        contentAlignment = Alignment.Center,
    ) {
        Icon(icon, contentDescription = null, modifier = Modifier.size(18.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

@Composable
private fun RadioChoice(name: String, description: String?, selected: Boolean, factor: String? = null, onClick: () -> Unit) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .selectable(selected = selected, role = Role.RadioButton, onClick = onClick)
            .padding(vertical = 2.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        RadioButton(selected = selected, onClick = null, modifier = Modifier.padding(8.dp))
        Column(Modifier.weight(1f)) {
            Text(name, style = MaterialTheme.typography.bodyMedium)
            description?.let {
                Text(it, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
        // The current choice is what the others are measured against, so it has none.
        if (factor != null && !selected) CreditFactorPill(factor, Modifier.padding(start = 8.dp, end = 4.dp))
    }
}

@Composable
private fun OptionRow(
    option: ConfigOption,
    expanded: Boolean,
    onToggle: () -> Unit,
    onCommand: (ChatCommand) -> Unit,
    factors: Map<String, String>? = null,
) {
    val icon = when (option.category) {
        OptionCategory.MODEL -> Icons.Default.Psychology
        else -> Icons.Default.Tune
    }
    when (val kind = option.kind) {
        is OptionKind.Select -> ExpandableRow(
            icon = icon,
            title = option.name,
            value = currentChoiceName(option) ?: kind.current,
            expanded = expanded,
            onToggle = onToggle,
        ) {
            kind.choices.forEach { choice ->
                RadioChoice(choice.name, choice.description, choice.id == kind.current, factors?.get(choice.id)) {
                    if (choice.id != kind.current) onCommand(ChatCommand.SetOptionChoice(option.id, choice.id))
                    onToggle()
                }
            }
        }

        is OptionKind.Toggle -> Row(
            modifier = Modifier
                .fillMaxWidth()
                .toggleable(value = kind.current, role = Role.Switch) { onCommand(ChatCommand.SetOptionToggle(option.id, it)) }
                .padding(horizontal = 14.dp, vertical = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            RowIcon(icon)
            Spacer(Modifier.width(14.dp))
            Text(option.name, style = MaterialTheme.typography.bodyLarge, modifier = Modifier.weight(1f))
            Switch(checked = kind.current, onCheckedChange = null)
        }
    }
}

/**
 * The agents the chat may hand its conversation to. While the agent answers,
 * a pick waits for the turn to end and is marked for the next prompt.
 */
@Composable
private fun AgentRow(
    harnesses: Harnesses,
    idle: Boolean,
    next: String?,
    expanded: Boolean,
    onToggle: () -> Unit,
    onPick: (String) -> Unit,
) {
    val chosen = next ?: harnesses.current
    ExpandableRow(
        icon = null,
        leading = { AgentIcon(agent = chosen, size = AgentIconSize.MEDIUM) },
        title = "Agent",
        value = if (next != null) "${AgentMark.displayName(next)} · next prompt" else AgentMark.displayName(harnesses.current),
        expanded = expanded,
        enabled = true,
        onToggle = onToggle,
    ) {
        harnesses.available.forEach { agent ->
            RadioChoice(AgentMark.displayName(agent), if (agent == next) "Next prompt" else null, agent == chosen) {
                // Mid-turn every pick is sent: another client may have changed the scheduled switch since.
                if (agent != chosen || !idle) onPick(agent)
                onToggle()
            }
        }
        Text(
            when {
                next != null -> "Switches to ${AgentMark.displayName(next)} when this response finishes, for your next prompt."
                idle -> "The new agent picks up this conversation with your next message."
                else -> "A new pick applies to your next prompt, once this response finishes."
            },
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.padding(start = 8.dp, top = 4.dp),
        )
    }
}

/** A segmented row for a few choices, or a radio list in a card for more, each other choice with its credit [factors]. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun ChoicePicker(
    names: List<Pair<String, String>>,
    current: String,
    onPick: (String) -> Unit,
    factors: Map<String, String>? = null,
) {
    if (names.size <= MAX_SEGMENTS) {
        SingleChoiceSegmentedButtonRow(modifier = Modifier.fillMaxWidth()) {
            names.forEachIndexed { index, (id, name) ->
                SegmentedButton(
                    selected = id == current,
                    onClick = { onPick(id) },
                    shape = SegmentedButtonDefaults.itemShape(index, names.size),
                    icon = {},
                    label = {
                        val factor = factors?.get(id)?.takeIf { id != current }
                        // One line: the factor as tinted text after the name;
                        // a pill would make the segment taller and crowd it.
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Text(
                                name,
                                modifier = Modifier.weight(1f, fill = false),
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                                style = MaterialTheme.typography.labelMedium,
                            )
                            if (factor != null) CreditFactorText(factor, Modifier.padding(start = 5.dp))
                        }
                    },
                )
            }
        }
    } else {
        SettingsCard {
            Column(Modifier.selectableGroup().padding(horizontal = 6.dp, vertical = 4.dp)) {
                names.forEach { (id, name) -> RadioChoice(name, null, id == current, factors?.get(id)) { onPick(id) } }
            }
        }
    }
}

@Composable
private fun AutoAcceptCard(on: Boolean, onChange: (Boolean) -> Unit) {
    val red = SheprdColors.StatusBlocked
    SettingsCard(tint = if (on) red.copy(alpha = 0.14f) else null) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .toggleable(value = on, role = Role.Switch, onValueChange = onChange)
                .padding(horizontal = 14.dp, vertical = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Box(
                modifier = Modifier.size(32.dp).background(red.copy(alpha = if (on) 0.25f else 0.12f), RoundedCornerShape(10.dp)),
                contentAlignment = Alignment.Center,
            ) {
                Icon(Icons.Default.Bolt, contentDescription = null, tint = red, modifier = Modifier.size(18.dp))
            }
            Spacer(Modifier.width(14.dp))
            Column(Modifier.weight(1f)) {
                Text("Auto-accept", style = MaterialTheme.typography.bodyLarge, fontWeight = FontWeight.Medium)
                Text(
                    "Allows every tool call without asking.",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            Switch(
                checked = on,
                onCheckedChange = null,
                colors = SwitchDefaults.colors(checkedTrackColor = red, checkedThumbColor = Color.White),
            )
        }
    }
}

private fun currentChoiceName(option: ConfigOption): String? {
    val kind = option.kind as? OptionKind.Select ?: return null
    return kind.choices.firstOrNull { it.id == kind.current }?.name ?: kind.current
}

private fun compactTokens(count: Long): String = if (count >= 1000) "${count / 1000}k" else "$count"
