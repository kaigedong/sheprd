package org.sheprd.remote.ui.design.catalog

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.Computer
import androidx.compose.material.icons.rounded.Hub
import androidx.compose.material.icons.rounded.Info
import androidx.compose.material.icons.rounded.Notifications
import androidx.compose.material.icons.rounded.Star
import androidx.compose.material.icons.rounded.SyncAlt
import androidx.compose.material.icons.rounded.WifiOff
import androidx.compose.material3.FilterChip
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import org.sheprd.model.MorningRecap
import org.sheprd.remote.ui.home.MorningSheet
import org.sheprd.remote.ui.design.MorningBulb
import org.sheprd.model.AgentSort
import org.sheprd.model.Home
import org.sheprd.model.HomeRow
import org.sheprd.remote.ui.chat.NextStepPill
import org.sheprd.remote.ui.design.AgentIcon
import org.sheprd.remote.ui.design.AgentIconSize
import org.sheprd.remote.ui.design.AnswerCard
import org.sheprd.remote.ui.design.BannerCard
import org.sheprd.remote.ui.design.ChatAgentRow
import org.sheprd.remote.ui.design.ComposerAction
import org.sheprd.remote.ui.design.ComposerBar
import org.sheprd.remote.ui.design.ComposerButton
import org.sheprd.remote.ui.design.Pill
import org.sheprd.remote.ui.design.PillStyle
import org.sheprd.remote.ui.design.PullRequestPill
import org.sheprd.remote.ui.design.SearchField
import org.sheprd.remote.ui.design.SectionHeader
import org.sheprd.remote.ui.design.SectionLead
import org.sheprd.remote.ui.design.SettingsChoiceRow
import org.sheprd.remote.ui.design.SettingsExpressiveGroup
import org.sheprd.remote.ui.design.SettingsItemPosition
import org.sheprd.remote.ui.design.SettingsNavRow
import org.sheprd.remote.ui.design.SettingsSwitchRow
import org.sheprd.remote.ui.design.Toast
import org.sheprd.remote.ui.design.ToastLead
import org.sheprd.remote.ui.design.Tokens
import org.sheprd.remote.ui.design.current
import org.sheprd.remote.ui.design.settingsItemShape
import org.sheprd.remote.ui.design.settingsPositionFor

@Composable
private fun sectionLead(id: String): SectionLead = when (id) {
    "needs_you" -> SectionLead.Status(Home.AgentStatus.BLOCKED)
    "working" -> SectionLead.Status(Home.AgentStatus.WORKING)
    "idle" -> SectionLead.Status(Home.AgentStatus.DONE)
    "starred" -> SectionLead.Glyph(Icons.Rounded.Star, Tokens.Tone.waiting.current)
    else -> SectionLead.None
}

/** Home from catalog parts: search, filters, the needs-you card, and the demo's chats by priority. */
@Composable
internal fun SpecimenHome() {
    var query by remember { mutableStateOf("") }
    var unread by remember { mutableStateOf(false) }
    val chats = remember { CatalogSamples.demoChats() + CatalogSamples.stateRows().drop(1) }
    val asking = remember(chats) { chats.firstOrNull { it.question != null } }
    SearchField(query, { query = it }, "Chats, workspaces, computers")
    Row(horizontalArrangement = Arrangement.spacedBy(Tokens.Space.s), verticalAlignment = Alignment.CenterVertically) {
        FilterChip(selected = unread, onClick = { unread = !unread }, label = { Text("Unread") })
        Pill("Demo", style = PillStyle.FILLED)
    }
    val question = asking?.question
    if (asking != null && question != null) {
        AnswerCard(item = asking, question = question, activity = null, onOpenChat = {}, onAnswer = { null })
    }
    var seen by remember { mutableStateOf(false) }
    var recap by remember { mutableStateOf(false) }
    MorningBulb("1 needs attention · 1 ready to merge", seen, !seen, {}, {
        seen = true
        recap = true
    })
    if (recap) {
        val pulls = listOf(
            Home.PullRequest(412, "https://github.com/sheprd-demo/forecast/pull/412", Home.PullRequest.Tone.ATTENTION),
            Home.PullRequest(408, "https://github.com/sheprd-demo/studio/pull/408", Home.PullRequest.Tone.READY),
        )
        MorningSheet(System.currentTimeMillis() / 1000 - 8 * 3600, pulls.mapNotNull { MorningRecap.item(it, null) },
            onOpenPullRequest = {}, ask = {}, later = {}, dismiss = { recap = false })
    }
    AgentSort.organize(AgentSort.PRIORITY, chats.filter { it.question == null }, emptyList()).forEach { section ->
        SectionHeader(section.title, count = section.items.size, lead = sectionLead(section.id), folded = false, onToggle = {})
        Column(verticalArrangement = Arrangement.spacedBy(Tokens.Space.xxs)) {
            section.items.forEachIndexed { i, row ->
                if (row is HomeRow.Chat) {
                    ChatAgentRow(
                        item = row.item,
                        titleLines = 1,
                        detailLines = 2,
                        onClick = {},
                        shape = settingsItemShape(settingsPositionFor(i, section.items.size)),
                    )
                }
            }
        }
    }
    Toast("MacBook Air is offline", ToastLead.Glyph(Icons.Rounded.WifiOff, Tokens.Tone.held.current), detail = "Last seen 4 min ago")
}

/** Settings from catalog parts: a banner, grouped navigation, toggle and choice rows. */
@Composable
internal fun SpecimenSettings() {
    var notify by remember { mutableStateOf(true) }
    var wallpaper by remember { mutableStateOf(false) }
    var appearance by remember { mutableIntStateOf(0) }
    BannerCard(Icons.Rounded.Hub, Color(0xFF7B74F7), "Join the studio fleet", "studio offers 2 more computers to this phone.", actionLabel = "Join", onAction = {}, secondaryActionLabel = "Later", onSecondaryAction = {}, onDismiss = {})
    org.sheprd.remote.ui.chat.MoveNotice {}
    SectionHeader("Connection")
    SettingsExpressiveGroup {
        SettingsNavRow(Icons.Rounded.Computer, Color(0xFF4C8DF6), "Computers", "2 paired · 1 online", SettingsItemPosition.FIRST, onClick = {}, dotColor = Tokens.Status.idle.current)
        SettingsNavRow(Icons.Rounded.SyncAlt, Color(0xFF1CB5A3), "Relays", "1 enabled", SettingsItemPosition.MIDDLE, onClick = {})
        SettingsNavRow(Icons.Rounded.Hub, Color(0xFF7B74F7), "Fleet", "Not joined", SettingsItemPosition.LAST, onClick = {})
    }
    SectionHeader("Notifications")
    SettingsExpressiveGroup {
        SettingsSwitchRow(Icons.Rounded.Notifications, Color(0xFFEF626C), "Notify when an agent needs you", null, notify, SettingsItemPosition.SINGLE, onCheckedChange = { notify = it })
    }
    SectionHeader("Appearance")
    SettingsExpressiveGroup {
        listOf("System", "Light", "Dark").forEachIndexed { i, label ->
            SettingsChoiceRow(label, selected = appearance == i, position = settingsPositionFor(i, 4), onClick = { appearance = i })
        }
        SettingsSwitchRow(Icons.Rounded.Star, MaterialTheme.colorScheme.tertiary, "Use Wallpaper Colors", "Replaces Sheprd's colors with ones from your wallpaper.", wallpaper, SettingsItemPosition.LAST, onCheckedChange = { wallpaper = it })
    }
    SectionHeader("About")
    SettingsExpressiveGroup {
        SettingsNavRow(Icons.Rounded.Info, MaterialTheme.colorScheme.onSurfaceVariant, "Sheprd for Android", "Design Catalog specimen", SettingsItemPosition.SINGLE, onClick = {})
    }
}

/** A chat waiting on a question: header, the agent's last words, the needs-you card, next step and composer. */
@Composable
internal fun SpecimenChat() {
    val asking = remember { CatalogSamples.askingChat() }
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Tokens.Space.l)) {
        AgentIcon(asking?.chat?.agent ?: "claude", size = AgentIconSize.LARGE, status = Home.AgentStatus.BLOCKED)
        Column(Modifier.weight(1f)) {
            Text(asking?.chat?.title ?: "Fix widget refresh", style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.SemiBold)
            CatalogCaption("${asking?.computer?.name ?: "studio"} · ${asking?.workspace?.label ?: "widget"}")
        }
        PullRequestPill(Home.PullRequest(405, "", Home.PullRequest.Tone.WAITING))
    }
    Text(
        asking?.chat?.summary?.lastText ?: "The widget now reads the waiting count from the fleet state. Tests pass.",
        style = MaterialTheme.typography.bodyLarge,
        modifier = Modifier.fillMaxWidth().padding(vertical = Tokens.Space.s),
    )
    val question = asking?.question
    if (asking != null && question != null) {
        AnswerCard(item = asking, question = question, activity = null, onOpenChat = {}, onAnswer = { null })
    }
    NextStepPill("Run the full test suite", onSend = {}, onEdit = {}, onDismiss = {})
    var draft by remember { mutableStateOf("") }
    ComposerBar(draft, { draft = it }, "Message ${asking?.chat?.agent?.replaceFirstChar { it.uppercase() } ?: "Claude"}", action = if (draft.isBlank()) ComposerAction.DICTATE else ComposerAction.SEND, onAction = { draft = "" }) {
        ComposerButton(Icons.Rounded.Add, "Attach", onClick = {})
    }
}

/** The new-workspace sheet from catalog parts. */
@Composable
internal fun SpecimenCreate() {
    SheetMock("New workspace") { CreateSheetBody() }
}
