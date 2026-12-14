package org.sheprd.remote.ui.settings

import android.text.format.Formatter
import androidx.compose.foundation.background
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.VolumeUp
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.ArrowDownward
import androidx.compose.material.icons.rounded.ArrowUpward
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.CleaningServices
import androidx.compose.material.icons.rounded.DeleteOutline
import androidx.compose.material.icons.rounded.Fingerprint
import androidx.compose.material.icons.rounded.PushPin
import androidx.compose.material.icons.rounded.RecordVoiceOver
import androidx.compose.material.icons.rounded.RestartAlt
import androidx.compose.material.icons.rounded.Storage
import androidx.compose.material.icons.rounded.Translate
import androidx.compose.material.icons.rounded.Vibration
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.fragment.app.FragmentActivity
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.sheprd.model.AgentHighlight
import org.sheprd.model.RowLines
import org.sheprd.model.ShortcutSort
import org.sheprd.model.TextShortcut
import org.sheprd.model.TextShortcuts
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.data.MobileCache
import org.sheprd.remote.data.UserSettings
import org.sheprd.remote.system.BiometricGuard
import org.sheprd.remote.ui.components.AgentHighlightScroll
import org.sheprd.remote.ui.components.AgentHighlighted
import org.sheprd.remote.ui.components.EmptyStateView
import org.sheprd.remote.ui.design.SettingsCardItem
import org.sheprd.remote.ui.design.SettingsChoiceRow
import org.sheprd.remote.ui.design.SettingsExpressiveGroup
import org.sheprd.remote.ui.design.SettingsFootnote
import org.sheprd.remote.ui.design.SettingsIconTile
import org.sheprd.remote.ui.design.SettingsItemPosition
import org.sheprd.remote.ui.design.SettingsSectionHeader
import org.sheprd.remote.ui.design.SettingsStatusPill
import org.sheprd.remote.ui.design.SettingsSwitchRow
import org.sheprd.remote.ui.design.settingsPositionFor
import org.sheprd.remote.ui.theme.SheprdColors
import org.sheprd.terminal.TermKeySpec
import org.sheprd.terminal.TermKeysLayout
import org.sheprd.voice.SpeechProvider
import java.util.UUID

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun ChatsSettingsPage(
    settings: UserSettings,
    shortcutsOnly: Boolean = false,
    onUpdate: ((UserSettings) -> UserSettings) -> Unit,
) {
    var trigger by remember { mutableStateOf("") }
    var expansion by remember { mutableStateOf("") }

    val listState = rememberLazyListState()
    AgentHighlightScroll(listState) { target ->
        when (target) {
            AgentHighlight.CHAT_ROWS -> "density"
            else -> null
        }
    }
    LazyColumn(
        state = listState,
        modifier = Modifier
            .fillMaxSize()
            .imePadding(),
        contentPadding = PaddingValues(horizontal = 16.dp, vertical = 8.dp),
        verticalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        if (!shortcutsOnly) item(key = "density") {
            SettingsSectionHeader(title = "Row Density")
            AgentHighlighted(AgentHighlight.CHAT_ROWS) {
                SettingsExpressiveGroup {
                    // Live preview of configured line clamps
                    SettingsCardItem(position = SettingsItemPosition.FIRST) {
                        Column(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(16.dp),
                            verticalArrangement = Arrangement.spacedBy(6.dp),
                        ) {
                            Text(
                                text = "PREVIEW",
                                style = MaterialTheme.typography.labelSmall,
                                color = MaterialTheme.colorScheme.primary,
                                fontWeight = FontWeight.SemiBold,
                            )
                            Surface(
                                shape = RoundedCornerShape(14.dp),
                                color = MaterialTheme.colorScheme.surfaceContainerHigh,
                            ) {
                                Column(
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .padding(12.dp),
                                    verticalArrangement = Arrangement.spacedBy(4.dp),
                                ) {
                                    Text(
                                        text = "Refactor Android settings screen with Material 3 Expressive segmented cards and semantic icon badges across all subpages",
                                        style = MaterialTheme.typography.titleSmall,
                                        fontWeight = FontWeight.SemiBold,
                                        maxLines = settings.titleLines,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                    Text(
                                        text = "Updated grouped cards, added live previews for chat row density and terminal keys, and fixed predictive back navigation on Android.",
                                        style = MaterialTheme.typography.bodySmall,
                                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                                        maxLines = settings.detailLines,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                }
                            }
                        }
                    }

                    SettingsCardItem(position = SettingsItemPosition.MIDDLE) {
                        Column(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(16.dp),
                            verticalArrangement = Arrangement.spacedBy(10.dp),
                        ) {
                            Text(
                                text = "Title Lines",
                                style = MaterialTheme.typography.bodyLarge,
                                fontWeight = FontWeight.Medium,
                            )
                            SingleChoiceSegmentedButtonRow(modifier = Modifier.fillMaxWidth()) {
                                RowLines.choices.forEachIndexed { idx, count ->
                                    SegmentedButton(
                                        selected = settings.titleLines == count,
                                        onClick = { onUpdate { it.copy(titleLines = count) } },
                                        shape = SegmentedButtonDefaults.itemShape(idx, RowLines.choices.size),
                                        label = { Text("$count") },
                                    )
                                }
                            }
                        }
                    }

                    SettingsCardItem(position = SettingsItemPosition.LAST) {
                        Column(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(16.dp),
                            verticalArrangement = Arrangement.spacedBy(10.dp),
                        ) {
                            Text(
                                text = "Detail Lines per Row",
                                style = MaterialTheme.typography.bodyLarge,
                                fontWeight = FontWeight.Medium,
                            )
                            SingleChoiceSegmentedButtonRow(modifier = Modifier.fillMaxWidth()) {
                                RowLines.choices.forEachIndexed { idx, count ->
                                    SegmentedButton(
                                        selected = settings.detailLines == count,
                                        onClick = { onUpdate { it.copy(detailLines = count) } },
                                        shape = SegmentedButtonDefaults.itemShape(idx, RowLines.choices.size),
                                        label = { Text("$count") },
                                    )
                                }
                            }
                        }
                    }
                }
            }
        }

        item(key = "shortcut_order") {
            SettingsSectionHeader(title = "Shortcut Order")
            SettingsCardItem(position = SettingsItemPosition.SINGLE) {
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(16.dp),
                    verticalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    SingleChoiceSegmentedButtonRow(modifier = Modifier.fillMaxWidth()) {
                        ShortcutSort.entries.forEachIndexed { idx, mode ->
                            SegmentedButton(
                                selected = settings.shortcuts.sort == mode,
                                onClick = {
                                    onUpdate { s ->
                                        s.copy(shortcuts = s.shortcuts.withSort(mode, System.currentTimeMillis()))
                                    }
                                },
                                shape = SegmentedButtonDefaults.itemShape(idx, ShortcutSort.entries.size),
                                label = { Text(mode.title) },
                            )
                        }
                    }
                    Text(
                        text = "Pinned shortcuts always stay at the top.",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
        }

        item(key = "add_shortcut") {
            SettingsSectionHeader(title = "New Text Shortcut")
            SettingsCardItem(position = SettingsItemPosition.SINGLE) {
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(16.dp),
                    verticalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    OutlinedTextField(
                        value = trigger,
                        onValueChange = { trigger = it },
                        label = { Text("Trigger") },
                        placeholder = { Text(";test") },
                        singleLine = true,
                        modifier = Modifier.fillMaxWidth(),
                    )
                    OutlinedTextField(
                        value = expansion,
                        onValueChange = { expansion = it },
                        label = { Text("Expansion") },
                        placeholder = { Text("Run the unit test suite and summarize any failures.") },
                        minLines = 2,
                        maxLines = 4,
                        modifier = Modifier.fillMaxWidth(),
                    )
                    FilledTonalButton(
                        enabled = trigger.isNotBlank() && expansion.isNotBlank() &&
                            settings.shortcuts.shortcuts.size < TextShortcuts.MAX_COUNT,
                        onClick = {
                            val sc = TextShortcut(UUID.randomUUID().toString(), trigger.trim(), expansion.trim())
                            onUpdate { s ->
                                s.copy(shortcuts = s.shortcuts.copy(shortcuts = s.shortcuts.shortcuts + sc, updatedMs = System.currentTimeMillis()))
                            }
                            trigger = ""
                            expansion = ""
                        },
                        modifier = Modifier.align(Alignment.End),
                    ) {
                        Icon(Icons.Rounded.Add, contentDescription = null, modifier = Modifier.size(18.dp))
                        Spacer(Modifier.width(6.dp))
                        Text("Add Shortcut")
                    }
                }
            }
        }

        item(key = "saved_shortcuts_hdr") {
            val count = settings.shortcuts.visible().size
            SettingsSectionHeader(
                title = "Saved Shortcuts",
                trailing = if (count > 0) "$count" else null,
            )
        }

        if (settings.shortcuts.visible().isEmpty()) {
            item(key = "no_shortcuts") {
                EmptyStateView(
                    title = "No text shortcuts yet",
                    subtitle = "Type a trigger like ;test in a chat composer and it expands automatically.",
                    icon = Icons.Rounded.Add,
                    accent = SettingsAccents.Chats,
                    compact = true,
                )
            }
        } else {
            val orderedShortcuts = settings.shortcuts.visible()
            val manualOrder = settings.shortcuts.sort == ShortcutSort.MANUAL
            itemsIndexed(orderedShortcuts, key = { _, sc -> sc.id }) { index, sc ->
                val canMoveUp = manualOrder && index > 0 && orderedShortcuts[index - 1].pinned == sc.pinned
                val canMoveDown = manualOrder && index + 1 < orderedShortcuts.size && orderedShortcuts[index + 1].pinned == sc.pinned
                SettingsCardItem(position = settingsPositionFor(index, orderedShortcuts.size)) {
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(horizontal = 16.dp, vertical = 12.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        Column(
                            modifier = Modifier.weight(1f),
                            verticalArrangement = Arrangement.spacedBy(4.dp),
                        ) {
                            Row(
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(6.dp),
                            ) {
                                if (sc.trigger.isNotBlank()) {
                                    SettingsStatusPill(
                                        text = sc.trigger,
                                        color = SettingsAccents.Chats,
                                        monospace = true,
                                    )
                                }
                                if (sc.pinned) {
                                    SettingsStatusPill(
                                        text = "Pinned",
                                        color = MaterialTheme.colorScheme.primary,
                                    )
                                }
                            }
                            Text(
                                text = sc.expansion,
                                style = MaterialTheme.typography.bodyMedium,
                                color = MaterialTheme.colorScheme.onSurface,
                            )
                        }
                        if (manualOrder) {
                            IconButton(
                                enabled = canMoveUp,
                                onClick = {
                                    onUpdate { s ->
                                        s.copy(shortcuts = s.shortcuts.moving(sc.id, up = true, nowMs = System.currentTimeMillis()))
                                    }
                                },
                            ) {
                                Icon(
                                    imageVector = Icons.Rounded.ArrowUpward,
                                    contentDescription = "Move shortcut up",
                                )
                            }
                            IconButton(
                                enabled = canMoveDown,
                                onClick = {
                                    onUpdate { s ->
                                        s.copy(shortcuts = s.shortcuts.moving(sc.id, up = false, nowMs = System.currentTimeMillis()))
                                    }
                                },
                            ) {
                                Icon(
                                    imageVector = Icons.Rounded.ArrowDownward,
                                    contentDescription = "Move shortcut down",
                                )
                            }
                        }
                        IconButton(
                            onClick = {
                                onUpdate { s ->
                                    s.copy(shortcuts = s.shortcuts.togglingPin(sc.id, System.currentTimeMillis()))
                                }
                            },
                        ) {
                            Icon(
                                imageVector = Icons.Rounded.PushPin,
                                contentDescription = if (sc.pinned) "Unpin shortcut" else "Pin shortcut",
                                tint = if (sc.pinned) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                        IconButton(
                            onClick = {
                                onUpdate { s ->
                                    s.copy(
                                        shortcuts = s.shortcuts.copy(
                                            shortcuts = s.shortcuts.shortcuts.filterNot { it.id == sc.id },
                                            updatedMs = System.currentTimeMillis(),
                                        ),
                                    )
                                }
                            },
                        ) {
                            Icon(
                                imageVector = Icons.Rounded.DeleteOutline,
                                contentDescription = "Delete shortcut",
                                tint = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                    }
                }
            }
        }

        item(key = "bottom_pad") { Spacer(Modifier.height(24.dp)) }
    }
}

@Composable
internal fun VoiceSettingsPage(
    settings: UserSettings,
    onUpdate: ((UserSettings) -> UserSettings) -> Unit,
) {
    val listState = rememberLazyListState()
    AgentHighlightScroll(listState) { target ->
        when (target) {
            AgentHighlight.SPEAK_RESULTS, AgentHighlight.VOICE_CONFIRMATION, AgentHighlight.VOICE_LANGUAGE -> "behavior"
            else -> null
        }
    }
    LazyColumn(
        state = listState,
        modifier = Modifier.fillMaxSize(),
        contentPadding = PaddingValues(horizontal = 16.dp, vertical = 8.dp),
        verticalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        item(key = "provider") {
            SettingsSectionHeader(title = "Speaking Voice Provider")
            SettingsExpressiveGroup {
                val providers = SpeechProvider.entries
                providers.forEachIndexed { index, provider ->
                    val subtitle = when (provider) {
                        SpeechProvider.ANDROID_ON_DEVICE -> "Uses Android Text-to-Speech locally on this device"
                        SpeechProvider.ELEVENLABS -> "Expressive neural cloud voices"
                        SpeechProvider.OPENAI -> "OpenAI TTS speech synthesis"
                        SpeechProvider.DEEPGRAM -> "Low-latency streaming voice"
                        SpeechProvider.OPENROUTER -> "Routed cloud speech provider"
                    }
                    SettingsChoiceRow(
                        title = provider.title,
                        subtitle = subtitle,
                        selected = settings.speechAccount.provider == provider,
                        position = settingsPositionFor(index, providers.size),
                        onClick = {
                            onUpdate { it.copy(speechAccount = it.speechAccount.copy(provider = provider)) }
                        },
                    )
                }
            }
        }

        item(key = "behavior") {
            SettingsSectionHeader(title = "Voice Behavior")
            SettingsExpressiveGroup {
                AgentHighlighted(AgentHighlight.SPEAK_RESULTS) {
                    SettingsSwitchRow(
                        icon = Icons.AutoMirrored.Rounded.VolumeUp,
                        tint = SettingsAccents.Voice,
                        title = "Speak Results",
                        subtitle = "Reads voice command outcomes aloud after running.",
                        checked = settings.voiceSpeaks,
                        position = SettingsItemPosition.FIRST,
                        onCheckedChange = { on -> onUpdate { it.copy(voiceSpeaks = on) } },
                    )
                }
                AgentHighlighted(AgentHighlight.VOICE_CONFIRMATION) {
                    SettingsSwitchRow(
                        icon = Icons.Rounded.RecordVoiceOver,
                        tint = SettingsAccents.Voice,
                        title = "Confirm by Voice",
                        subtitle = "Reads new worktree plans aloud and accepts a plain \"yes\".",
                        checked = settings.voiceConfirms,
                        position = SettingsItemPosition.MIDDLE,
                        onCheckedChange = { on -> onUpdate { it.copy(voiceConfirms = on) } },
                    )
                }
                AgentHighlighted(AgentHighlight.VOICE_LANGUAGE) {
                    SettingsSwitchRow(
                        icon = Icons.Rounded.Translate,
                        tint = SettingsAccents.Computers,
                        title = "Use Phone Language",
                        subtitle = "Uses your Android system locale instead of English.",
                        badgeText = "Experimental",
                        badgeColor = SettingsAccents.Warning,
                        checked = settings.voicePhoneLanguage,
                        position = SettingsItemPosition.LAST,
                        onCheckedChange = { on -> onUpdate { it.copy(voicePhoneLanguage = on) } },
                    )
                }
            }
            Spacer(Modifier.height(24.dp))
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun TerminalKeysSettingsPage(
    settings: UserSettings,
    onUpdate: ((UserSettings) -> UserSettings) -> Unit,
) {
    val isDefault = settings.termKeys == TermKeysLayout()

    LazyColumn(
        modifier = Modifier.fillMaxSize(),
        contentPadding = PaddingValues(horizontal = 16.dp, vertical = 8.dp),
        verticalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        item(key = "preview") {
            SettingsSectionHeader(title = "Key Bar Preview")
            Surface(
                modifier = Modifier.fillMaxWidth(),
                shape = RoundedCornerShape(22.dp),
                color = SheprdColors.TerminalBackground,
            ) {
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(14.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    TerminalPreviewRow(
                        label = "TOP ROW",
                        keys = settings.termKeys.top,
                        emptyHint = "No keys selected",
                    )
                    TerminalPreviewRow(
                        label = "BOTTOM ROW",
                        keys = settings.termKeys.bottom,
                        emptyHint = "Empty",
                    )
                }
            }
        }

        item(key = "picker") {
            SettingsSectionHeader(
                title = "Top Row Keys",
                trailing = "${settings.termKeys.top.size} active",
            )
            SettingsCardItem(position = SettingsItemPosition.SINGLE) {
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(16.dp),
                    verticalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    Text(
                        text = "Tap keys below to add or remove them from the top terminal accessory row.",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    FlowRow(
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                        verticalArrangement = Arrangement.spacedBy(4.dp),
                    ) {
                        TermKeysLayout.allAvailable.forEach { spec ->
                            val selected = settings.termKeys.top.any { it.id == spec.id }
                            FilterChip(
                                selected = selected,
                                onClick = {
                                    onUpdate { s ->
                                        val nextTop = if (selected) {
                                            s.termKeys.top.filterNot { it.id == spec.id }
                                        } else {
                                            s.termKeys.top + spec
                                        }
                                        s.copy(termKeys = s.termKeys.copy(top = nextTop))
                                    }
                                },
                                leadingIcon = if (selected) {
                                    { Icon(Icons.Rounded.Check, contentDescription = null, modifier = Modifier.size(16.dp)) }
                                } else {
                                    null
                                },
                                label = { Text(spec.label, fontFamily = FontFamily.Monospace) },
                            )
                        }
                    }
                }
            }
        }

        item(key = "reset") {
            Spacer(Modifier.height(14.dp))
            OutlinedButton(
                enabled = !isDefault,
                onClick = { onUpdate { it.copy(termKeys = TermKeysLayout()) } },
                modifier = Modifier.fillMaxWidth(),
                shape = RoundedCornerShape(14.dp),
            ) {
                Icon(Icons.Rounded.RestartAlt, contentDescription = null, modifier = Modifier.size(18.dp))
                Spacer(Modifier.width(8.dp))
                Text("Reset to Defaults")
            }
            Spacer(Modifier.height(24.dp))
        }
    }
}

@Composable
private fun TerminalPreviewRow(
    label: String,
    keys: List<TermKeySpec>,
    emptyHint: String,
) {
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Text(
            text = label,
            style = MaterialTheme.typography.labelSmall,
            color = SheprdColors.TerminalForeground.copy(alpha = 0.55f),
            fontFamily = FontFamily.Monospace,
        )
        if (keys.isEmpty()) {
            Text(
                text = emptyHint,
                style = MaterialTheme.typography.bodySmall,
                color = SheprdColors.TerminalForeground.copy(alpha = 0.45f),
            )
        } else {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .horizontalScroll(rememberScrollState()),
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                keys.forEach { key ->
                    Box(
                        modifier = Modifier
                            .clip(RoundedCornerShape(8.dp))
                            .background(SheprdColors.TerminalSurface)
                            .padding(horizontal = 10.dp, vertical = 6.dp),
                    ) {
                        Text(
                            text = key.label,
                            style = MaterialTheme.typography.labelMedium,
                            fontFamily = FontFamily.Monospace,
                            color = if (key.stickyModifier) SheprdColors.StatusWorking else SheprdColors.TerminalForeground,
                        )
                    }
                }
            }
        }
    }
}

@Composable
internal fun SoundsSettingsPage(
    settings: UserSettings,
    onUpdate: ((UserSettings) -> UserSettings) -> Unit,
) {
    val listState = rememberLazyListState()
    AgentHighlightScroll(listState) { target ->
        when (target) {
            AgentHighlight.SOUNDS, AgentHighlight.HAPTICS -> "feedback"
            else -> null
        }
    }
    LazyColumn(
        state = listState,
        modifier = Modifier.fillMaxSize(),
        contentPadding = PaddingValues(horizontal = 16.dp, vertical = 8.dp),
        verticalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        item(key = "feedback") {
            SettingsSectionHeader(title = "Feedback")
            SettingsExpressiveGroup {
                AgentHighlighted(AgentHighlight.SOUNDS) {
                    SettingsSwitchRow(
                        icon = Icons.AutoMirrored.Rounded.VolumeUp,
                        tint = SettingsAccents.Sounds,
                        title = "Effect Sounds",
                        subtitle = "Plays sounds for agent message effects like slam and fireworks.",
                        checked = settings.effectSounds,
                        position = SettingsItemPosition.FIRST,
                        onCheckedChange = { on -> onUpdate { it.copy(effectSounds = on) } },
                    )
                }
                AgentHighlighted(AgentHighlight.HAPTICS) {
                    SettingsSwitchRow(
                        icon = Icons.Rounded.Vibration,
                        tint = SettingsAccents.Sounds,
                        title = "Haptics",
                        subtitle = "Tactile feedback on send, approvals, terminal keys, and effects.",
                        checked = settings.haptics,
                        position = SettingsItemPosition.LAST,
                        onCheckedChange = { on -> onUpdate { it.copy(haptics = on) } },
                    )
                }
            }
            SettingsFootnote("Effect sounds follow your device media and silent mode volume.")
        }
    }
}

@Composable
internal fun PrivacySettingsPage(
    fleet: FleetController,
    activity: FragmentActivity?,
    settings: UserSettings,
    onUpdate: ((UserSettings) -> UserSettings) -> Unit,
) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val cache = fleet.repository.cache
    var size by remember(cache) { mutableStateOf<MobileCache.Size?>(null) }
    var clearing by remember { mutableStateOf(false) }
    LaunchedEffect(cache) { size = withContext(Dispatchers.IO) { cache.size() } }
    val bytes = size
    fun format(value: Long) = Formatter.formatShortFileSize(context, value)
    var authError by remember { mutableStateOf<String?>(null) }
    var clearedJustNow by remember { mutableStateOf(false) }

    val listState = rememberLazyListState()
    AgentHighlightScroll(listState) { target ->
        when (target) {
            AgentHighlight.FACE_ID -> "lock"
            AgentHighlight.STORAGE -> "storage"
            else -> null
        }
    }
    LazyColumn(
        state = listState,
        modifier = Modifier.fillMaxSize(),
        contentPadding = PaddingValues(horizontal = 16.dp, vertical = 8.dp),
        verticalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        item(key = "lock") {
            SettingsSectionHeader(title = "App Security")
            AgentHighlighted(AgentHighlight.FACE_ID) {
                SettingsSwitchRow(
                    icon = Icons.Rounded.Fingerprint,
                    tint = SettingsAccents.Privacy,
                    title = "Require Biometric Lock",
                    subtitle = authError
                        ?: "Locks Sheprd with Fingerprint, Face, or PIN on open and hides screens in Android Recents (FLAG_SECURE). \"Always\" approvals verify either way.",
                    subtitleColor = if (authError != null) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurfaceVariant,
                    badgeText = if (settings.requireBiometricLock) "Protected" else null,
                    badgeColor = SheprdColors.StatusIdle,
                    checked = settings.requireBiometricLock,
                    position = SettingsItemPosition.SINGLE,
                    onCheckedChange = { on ->
                        scope.launch {
                            if (activity == null) {
                                authError = "Device authentication is unavailable right now."
                                return@launch
                            }
                            val unavailable = BiometricGuard.availabilityMessage(activity)
                            if (unavailable != null) {
                                authError = unavailable
                                return@launch
                            }
                            authError = null
                            val ok = BiometricGuard.confirm(
                                activity,
                                if (on) "Lock Sheprd" else "Disable App Lock",
                                "Confirm your identity to change app lock.",
                            )
                            if (ok) onUpdate { it.copy(requireBiometricLock = on) }
                        }
                    },
                )
            }
        }

        item(key = "storage") {
            SettingsSectionHeader(title = "Local Storage")
            SettingsExpressiveGroup {
                AgentHighlighted(AgentHighlight.STORAGE) {
                    SettingsCardItem(position = SettingsItemPosition.FIRST) {
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(horizontal = 16.dp, vertical = 14.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(14.dp),
                        ) {
                            SettingsIconTile(icon = Icons.Rounded.Storage, tint = SettingsAccents.TerminalKeys)
                            Column(modifier = Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                                Text(
                                    text = "Local Cache",
                                    style = MaterialTheme.typography.bodyLarge,
                                    fontWeight = FontWeight.Medium,
                                )
                                Text(
                                    text = when {
                                        bytes == null -> "Measuring cache…"
                                        clearedJustNow && bytes.total == 0L -> "Cache cleared"
                                        else -> "Downloads ${format(bytes.downloads)}\nPreviews ${format(bytes.previews)}\nLists ${format(bytes.lists)}"
                                    },
                                    style = MaterialTheme.typography.bodySmall,
                                    color = if (clearedJustNow && bytes?.total == 0L) SheprdColors.StatusIdle else MaterialTheme.colorScheme.onSurfaceVariant,
                                )
                            }
                            SettingsStatusPill(
                                text = bytes?.let { format(it.total) } ?: "…",
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                monospace = true,
                            )
                        }
                    }
                }
                SettingsCardItem(position = SettingsItemPosition.LAST) {
                    Box(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(horizontal = 16.dp, vertical = 12.dp),
                    ) {
                        FilledTonalButton(
                            enabled = !clearing && bytes != null && bytes.total > 0L,
                            onClick = {
                                clearing = true
                                scope.launch {
                                    try {
                                        size = withContext(Dispatchers.IO) {
                                            fleet.clearCache()
                                            cache.size()
                                        }
                                        clearedJustNow = true
                                    } finally {
                                        clearing = false
                                    }
                                }
                            },
                            colors = ButtonDefaults.filledTonalButtonColors(
                                containerColor = MaterialTheme.colorScheme.errorContainer,
                                contentColor = MaterialTheme.colorScheme.onErrorContainer,
                            ),
                            modifier = Modifier.fillMaxWidth(),
                            shape = RoundedCornerShape(14.dp),
                        ) {
                            Icon(Icons.Rounded.CleaningServices, contentDescription = null, modifier = Modifier.size(18.dp))
                            Spacer(Modifier.width(8.dp))
                            Text(when {
                                clearing -> "Clearing cache…"
                                bytes?.total == 0L -> "Cache is Empty"
                                else -> "Clear Cached Data"
                            })
                        }
                    }
                }
            }
            Spacer(Modifier.height(24.dp))
        }
    }
}
