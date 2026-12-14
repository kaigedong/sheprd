package org.sheprd.remote.ui.workspaces

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.AutoAwesome
import androidx.compose.material.icons.rounded.Bolt
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.ExpandMore
import androidx.compose.material.icons.rounded.Psychology
import androidx.compose.material.icons.rounded.Tune
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import org.sheprd.model.AgentChoice
import org.sheprd.model.OptionChoice
import org.sheprd.remote.data.AgentStartSetting
import org.sheprd.remote.data.AppRepository
import org.sheprd.remote.ui.design.AgentIcon
import org.sheprd.remote.ui.design.SettingsCardItem
import org.sheprd.remote.ui.design.SettingsExpressiveGroup
import org.sheprd.remote.ui.design.SettingsItemPosition
import org.sheprd.remote.ui.design.SettingsNavRow
import org.sheprd.remote.ui.design.SettingsSwitchRow
import org.sheprd.remote.ui.design.Tokens
import org.sheprd.remote.ui.design.settingsPositionFor

private class StartMenu(
    val label: String,
    val icon: ImageVector,
    val choices: List<OptionChoice>,
    defaultId: String?,
    selection: String?,
    val select: (String?) -> Unit,
) {
    private val default = choices.firstOrNull { it.id == defaultId }?.name
    val picked = choices.firstOrNull { it.id == selection }
    val defaultLabel = default?.let { "Default ($it)" } ?: "Agent default"
    val summary = picked?.name ?: default
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun AgentSettingsCard(
    agent: AgentChoice,
    device: String,
    repository: AppRepository,
    enabled: Boolean,
) = key(device, agent.id) {
    var settings by remember { mutableStateOf(repository.agentStart(device, agent.id)) }
    var editing by remember { mutableStateOf(false) }
    fun save(next: AgentStartSetting) {
        settings = next
        repository.saveAgentStart(device, agent.id, next)
    }

    val model = StartMenu("Model", Icons.Rounded.AutoAwesome, agent.models, agent.defaultModel, settings.model) {
        save(settings.copy(model = it))
    }
    val thinking = StartMenu(
        "Thinking", Icons.Rounded.Psychology, agent.thoughtLevels, agent.defaultThought, settings.thoughtLevel,
    ) {
        save(settings.copy(thoughtLevel = it))
    }
    val mode = StartMenu("Mode", Icons.Rounded.Tune, agent.modes, agent.defaultMode, settings.mode) {
        save(settings.copy(mode = it))
    }
    val menus = listOf(model, thinking, mode).filter { it.choices.isNotEmpty() }
    val colors = MaterialTheme.colorScheme
    SettingsExpressiveGroup {
        if (menus.isNotEmpty()) {
            val details = listOfNotNull(
                thinking.summary?.let { "$it thinking" },
                mode.summary?.let { if (it.endsWith("mode", ignoreCase = true)) it else "$it mode" },
            )
            SettingsNavRow(
                icon = Icons.Rounded.Tune,
                tint = colors.primary,
                title = model.summary ?: "${agent.name} defaults",
                subtitle = details.joinToString("  ·  ").ifEmpty { menus.joinToString("  ·  ") { it.label } },
                position = SettingsItemPosition.FIRST,
                enabled = enabled,
                onClick = { editing = true },
            )
        }
        SettingsSwitchRow(
            icon = Icons.Rounded.Bolt,
            tint = if (settings.autoAccept) colors.error else colors.onSurfaceVariant,
            title = "Auto-accept",
            position = if (menus.isEmpty()) SettingsItemPosition.SINGLE else SettingsItemPosition.LAST,
            checked = settings.autoAccept,
            enabled = enabled,
            onCheckedChange = { save(settings.copy(autoAccept = it)) },
        )
    }

    if (editing && enabled && menus.isNotEmpty()) {
        ModalBottomSheet(
            onDismissRequest = { editing = false },
            sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
            containerColor = colors.surface,
        ) {
            Column(
                modifier = Modifier.verticalScroll(rememberScrollState())
                    .padding(horizontal = Tokens.Space.xxl).padding(bottom = Tokens.Space.xxxl),
                verticalArrangement = Arrangement.spacedBy(Tokens.Space.l),
            ) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Tokens.Space.l)) {
                    AgentIcon(agent.id)
                    Text("${agent.name} defaults", Modifier.weight(1f), style = MaterialTheme.typography.titleLarge)
                    TextButton(onClick = { editing = false }) { Text("Done") }
                }
                SettingsExpressiveGroup {
                    menus.forEachIndexed { index, menu ->
                        key(menu.label) { StartMenuRow(menu, settingsPositionFor(index, menus.size)) }
                    }
                }
                Text(
                    "Applies to new ${agent.name} workspaces on this computer.",
                    modifier = Modifier.padding(horizontal = Tokens.Space.m),
                    style = MaterialTheme.typography.bodySmall,
                    color = colors.onSurfaceVariant,
                )
            }
        }
    }
}

@Composable
private fun StartMenuRow(menu: StartMenu, position: SettingsItemPosition) {
    var expanded by remember { mutableStateOf(false) }
    val secondary = MaterialTheme.colorScheme.onSurfaceVariant
    Box {
        SettingsCardItem(position = position, onClick = { expanded = true }) {
            Row(
                modifier = Modifier.fillMaxWidth().heightIn(min = Tokens.Size.tapTargetAndroid)
                    .padding(horizontal = Tokens.Space.xl, vertical = Tokens.Space.xl),
                horizontalArrangement = Arrangement.spacedBy(Tokens.Space.l),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Icon(menu.icon, null, Modifier.size(Tokens.Icon.md), tint = secondary)
                Text(menu.label, style = MaterialTheme.typography.bodyMedium, fontWeight = FontWeight.Medium)
                Text(
                    menu.picked?.name ?: menu.defaultLabel,
                    modifier = Modifier.weight(1f),
                    textAlign = TextAlign.End,
                    style = MaterialTheme.typography.bodyMedium,
                    color = secondary,
                )
                Icon(Icons.Rounded.ExpandMore, null, Modifier.size(Tokens.Icon.md), tint = secondary)
            }
        }
        DropdownMenu(expanded = expanded, onDismissRequest = { expanded = false }) {
            (listOf(null) + menu.choices).forEach { choice ->
                DropdownMenuItem(
                    text = { Text(choice?.name ?: menu.defaultLabel) },
                    trailingIcon = {
                        if (choice == menu.picked) Icon(Icons.Rounded.Check, contentDescription = "Selected")
                    },
                    onClick = {
                        menu.select(choice?.id)
                        expanded = false
                    },
                )
            }
        }
    }
}
