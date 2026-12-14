package org.sheprd.remote.ui.design.catalog

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.ArrowUpward
import androidx.compose.material.icons.rounded.ChatBubbleOutline
import androidx.compose.material.icons.rounded.CheckCircle
import androidx.compose.material.icons.rounded.Computer
import androidx.compose.material.icons.rounded.Home
import androidx.compose.material.icons.rounded.DoneAll
import androidx.compose.material.icons.rounded.Sync
import androidx.compose.material.icons.rounded.Hub
import androidx.compose.material.icons.rounded.Layers
import androidx.compose.material.icons.rounded.Report
import androidx.compose.material.icons.rounded.Mic
import androidx.compose.material.icons.rounded.Notifications
import androidx.compose.material.icons.rounded.Star
import androidx.compose.material.icons.rounded.Stop
import androidx.compose.material.icons.rounded.SwapVert
import androidx.compose.material.icons.rounded.SyncAlt
import androidx.compose.material.icons.rounded.Warning
import androidx.compose.material.icons.rounded.WifiOff
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.rememberVectorPainter
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay
import org.sheprd.model.CreditNeed
import org.sheprd.model.CreditSuggestion
import org.sheprd.model.DemoChatCredit
import org.sheprd.model.DemoLibrary
import kotlinx.coroutines.launch
import org.sheprd.model.AgentSort
import org.sheprd.model.ChatRowState
import org.sheprd.model.Home
import org.sheprd.model.LibraryKind
import org.sheprd.model.HomeRow
import org.sheprd.remote.ui.chat.ChatCreditLine
import org.sheprd.remote.ui.chat.ChatCreditSuggestion
import org.sheprd.remote.ui.chat.CreditFactorPill
import org.sheprd.remote.ui.chat.NextStepPill
import org.sheprd.remote.ui.chat.NextStepSuggestions
import org.sheprd.model.NextSuggestion
import org.sheprd.remote.ui.chat.PromptPanel
import org.sheprd.remote.ui.chat.PromptTitle
import org.sheprd.remote.ui.design.AccountButton
import org.sheprd.remote.ui.design.AccountLink
import org.sheprd.remote.ui.design.AccountPerson
import org.sheprd.remote.ui.design.QuickTile
import org.sheprd.remote.ui.design.AgentIcon
import org.sheprd.remote.ui.design.AgentIconSize
import org.sheprd.remote.ui.design.AnswerCard
import org.sheprd.remote.ui.design.BannerCard
import org.sheprd.remote.ui.design.ButtonRole
import org.sheprd.remote.ui.design.ChatAgentRow
import org.sheprd.remote.ui.design.ComposerBarSamples
import org.sheprd.remote.ui.design.EdgeIndexStrip
import org.sheprd.remote.ui.design.EmptyState
import org.sheprd.remote.ui.design.CompactSwitch
import org.sheprd.remote.ui.design.FloatingTab
import org.sheprd.remote.ui.design.FloatingTabBar
import org.sheprd.remote.ui.design.IconCircleButton
import org.sheprd.remote.ui.design.InlineUnreadDot
import org.sheprd.remote.ui.design.LibraryCard
import org.sheprd.remote.ui.design.LibraryRow
import org.sheprd.remote.ui.design.LibraryTile
import org.sheprd.remote.ui.design.Pill
import org.sheprd.remote.ui.design.PillStyle
import org.sheprd.remote.ui.design.PullRequestPill
import org.sheprd.remote.ui.design.RepositoryAvatar
import org.sheprd.remote.ui.design.SearchField
import org.sheprd.remote.ui.design.SearchPill
import org.sheprd.remote.ui.design.SearchPillButton
import org.sheprd.remote.ui.design.SectionHeader
import org.sheprd.remote.ui.design.SectionLead
import org.sheprd.remote.ui.design.SettingsCardItem
import org.sheprd.remote.ui.design.SettingsChoiceRow
import org.sheprd.remote.ui.design.SettingsExpressiveGroup
import org.sheprd.remote.ui.design.SettingsItemPosition
import org.sheprd.remote.ui.design.SettingsNavRow
import org.sheprd.remote.ui.design.SettingsSwitchRow
import org.sheprd.remote.ui.design.SheprdButton
import org.sheprd.remote.ui.design.StatusBadge
import org.sheprd.remote.ui.design.StatusGlyph
import org.sheprd.remote.ui.design.StatusLine
import org.sheprd.remote.ui.design.StatusRail
import org.sheprd.remote.ui.design.EditableLabelPill
import org.sheprd.remote.ui.design.TagPill
import org.sheprd.remote.ui.design.Toast
import org.sheprd.remote.ui.design.ToastLead
import org.sheprd.remote.ui.design.Tokens
import org.sheprd.remote.ui.design.UncommittedMark
import org.sheprd.remote.ui.design.UnopenedPrPill
import org.sheprd.remote.ui.design.WorkingOrbit
import org.sheprd.remote.ui.design.WorkspaceMark
import org.sheprd.remote.ui.design.current
import org.sheprd.remote.ui.design.settingsItemShape
import org.sheprd.remote.ui.design.settingsPositionFor
import org.sheprd.remote.ui.home.HomeIndex
import org.sheprd.remote.ui.home.sectionHeaderKey

@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun StatusPage() {
    val statuses = CatalogSamples.statuses
    CatalogSection("Agent icon · small 20 · medium 28 · large 40") {
        AgentIconSize.entries.forEach { size ->
            Row(horizontalArrangement = Arrangement.spacedBy(Tokens.Space.xl), verticalAlignment = Alignment.CenterVertically) {
                statuses.forEach { AgentIcon("claude", size = size, status = it) }
                AgentIcon("mystery", size = size)
            }
        }
        CatalogCaption("The badge shows for needs you, working and done, always with its glyph.")
    }
    CatalogSection("Status badge") {
        Row(horizontalArrangement = Arrangement.spacedBy(Tokens.Space.l)) { statuses.forEach { StatusBadge(it) } }
    }
    CatalogSection("Working orbit") {
        Row(horizontalArrangement = Arrangement.spacedBy(Tokens.Space.xl), verticalAlignment = Alignment.CenterVertically) {
            WorkingOrbit()
            WorkingOrbit(size = Tokens.Icon.sm)
            WorkingOrbit(size = Tokens.Icon.md)
            WorkingOrbit(color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
    CatalogSection("Status rail · color, then Color Correction") {
        Row(horizontalArrangement = Arrangement.spacedBy(Tokens.Space.xl), verticalAlignment = Alignment.CenterVertically) {
            statuses.forEach { StatusRail(it, Modifier.height(36.dp), differentiateWithoutColor = false) }
            StatusRail(Home.AgentStatus.WORKING, Modifier.height(36.dp), dashed = true, differentiateWithoutColor = false)
            statuses.forEach { StatusRail(it, differentiateWithoutColor = true) }
            StatusRail(Home.AgentStatus.WORKING, dashed = true, differentiateWithoutColor = true)
        }
        CatalogCaption("Dashed: the turn is over and only work it left behind still runs.")
    }
    CatalogSection("Status glyph · color, then Color Correction") {
        listOf(false, true).forEach { correction ->
            Row(horizontalArrangement = Arrangement.spacedBy(Tokens.Space.xl), verticalAlignment = Alignment.CenterVertically) {
                ChatRowState.entries.forEach { StatusGlyph(it, differentiateWithoutColor = correction) }
            }
        }
    }
    CatalogSection("Status line") {
        val chats = remember { CatalogSamples.statusRows() }
        chats.forEach { StatusLine(it.chat) }
    }
    CatalogSection("Workspace mark") {
        Row(horizontalArrangement = Arrangement.spacedBy(Tokens.Space.xl), verticalAlignment = Alignment.CenterVertically) {
            statuses.forEach { s ->
                Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(Tokens.Space.xs)) {
                    WorkspaceMark(CatalogSamples.workspace("w-${s.name}", s))
                    CatalogCaption(s.label)
                }
            }
        }
    }
    CatalogSection("Pills") {
        EditableLabelPill("Review", rename = {}, remove = {})
        FlowRow(horizontalArrangement = Arrangement.spacedBy(Tokens.Space.s), verticalArrangement = Arrangement.spacedBy(Tokens.Space.s)) {
            TagPill("ios")
            TagPill("urgent")
            TagPill("relay", selected = true)
            UnopenedPrPill(3)
            Pill("2 need you", tone = Tokens.Status.blocked.current)
            Pill("Demo", style = PillStyle.FILLED)
            Pill("neutral", style = PillStyle.NEUTRAL)
            Home.PullRequest.Tone.entries.forEach { PullRequestPill(Home.PullRequest(400L + it.ordinal, "", it)) }
        }
    }
    CatalogSection("Marks") {
        Row(horizontalArrangement = Arrangement.spacedBy(Tokens.Space.xl), verticalAlignment = Alignment.CenterVertically) {
            UncommittedMark()
            RepositoryAvatar("sheprd")
            RepositoryAvatar("moonframe", size = Tokens.Size.agentIconLarge)
            InlineUnreadDot()
        }
    }
}

@Composable
internal fun ListsPage() {
    val rows = remember { CatalogSamples.stateRows() }
    CatalogSection("Agent rows · needs you, working, done, summary, read") {
        Column(verticalArrangement = Arrangement.spacedBy(Tokens.Space.xxs)) {
            rows.forEachIndexed { i, item ->
                ChatAgentRow(
                    item = item,
                    titleLines = 1,
                    detailLines = 2,
                    onClick = {},
                    onToggleFavorite = {},
                    onToggleRead = {},
                    shape = settingsItemShape(settingsPositionFor(i, rows.size)),
                )
            }
        }
        CatalogCaption("Long press opens the action menu. Swiping right toggles read, left closes (phase 2).")
    }
    CatalogSection("Agent rows · every status line") {
        val chats = remember { CatalogSamples.statusRows() }
        Column(verticalArrangement = Arrangement.spacedBy(Tokens.Space.xxs)) {
            chats.forEachIndexed { i, item ->
                ChatAgentRow(
                    item = item,
                    titleLines = 1,
                    detailLines = 1,
                    onClick = {},
                    onRestart = {
                        delay(2_000L)
                        null
                    },
                    shape = settingsItemShape(settingsPositionFor(i, chats.size)),
                )
            }
        }
    }
    CatalogSection("Section headers") {
        var folded by remember { mutableStateOf(false) }
        SectionHeader("Needs you", count = 2, lead = SectionLead.Status(Home.AgentStatus.BLOCKED), folded = folded, onToggle = { folded = !folded })
        SectionHeader("Working", count = 5, lead = SectionLead.Status(Home.AgentStatus.WORKING), folded = false, onToggle = {})
        SectionHeader("Favorites", count = 3, lead = SectionLead.Glyph(Icons.Rounded.Star, Tokens.Tone.waiting.current), folded = true, onToggle = {})
        SectionHeader("Connection")
    }
    CatalogSection("Edge index · one for the whole list") {
        EdgeIndexExample()
        CatalogCaption("One strip spans every group. Drag along it to jump; the bubble names where the list lands. Shown from 12 agents.")
    }
    CatalogSection("Grouped rows") {
        var notify by remember { mutableStateOf(true) }
        var choice by remember { mutableIntStateOf(0) }
        SettingsExpressiveGroup {
            SettingsNavRow(Icons.Rounded.Computer, Color(0xFF4C8DF6), "Computers", "2 paired · 1 online", SettingsItemPosition.FIRST, onClick = {}, dotColor = Tokens.Status.idle.current)
            SettingsNavRow(Icons.Rounded.SyncAlt, Color(0xFF1CB5A3), "Relays", "1 enabled", SettingsItemPosition.MIDDLE, onClick = {}, badgeText = "New")
            SettingsSwitchRow(Icons.Rounded.Notifications, Color(0xFFEF626C), "Notifications", "When an agent needs you", notify, SettingsItemPosition.LAST, onCheckedChange = { notify = it })
        }
        SettingsExpressiveGroup {
            listOf("System", "Light", "Dark").forEachIndexed { i, label ->
                SettingsChoiceRow(label, selected = choice == i, position = settingsPositionFor(i, 3), onClick = { choice = i })
            }
        }
    }
    LibrarySection()
}

@Composable
private fun LibrarySection() {
    val items = remember { DemoLibrary.items() }
    CatalogSection("Library · tiles, rows, cards") {
        Row(horizontalArrangement = Arrangement.spacedBy(Tokens.Space.m)) {
            LibraryTile(LibraryKind.MEDIA, "612", onClick = {}, modifier = Modifier.weight(1f))
            LibraryTile(LibraryKind.LINK, null, onClick = {}, modifier = Modifier.weight(1f))
        }
        val rows = listOf(LibraryKind.LINK, LibraryKind.FILE, LibraryKind.MOCKUP).map { kind -> items.first { it.kind == kind } } + items.first { it.purged }
        SettingsExpressiveGroup {
            rows.forEachIndexed { i, item -> LibraryRow(item, null, "21:58", settingsPositionFor(i, rows.size), onClick = {}) }
        }
        Row(horizontalArrangement = Arrangement.spacedBy(Tokens.Space.l)) {
            LibraryCard(items.first { it.kind == LibraryKind.MEDIA }, null, "22:04", onClick = {}, modifier = Modifier.weight(1f))
            LibraryCard(items.first { it.kind == LibraryKind.MOCKUP }, null, "21:31", onClick = {}, modifier = Modifier.weight(1f))
        }
        LibraryCard(items.first(), null, "22:04", onClick = {}, strip = true)
        CatalogCaption("Without a preview, a tile shows the file's type or the kind's glyph.")
    }
}

/** Home's groups in one scrolling list under one strip, shown touched until it is used. */
@Composable
private fun EdgeIndexExample() {
    val sections = remember { AgentSort.organize(AgentSort.PRIORITY, CatalogSamples.demoChats() + CatalogSamples.stateRows(), emptyList()) }
    val index = remember(sections) { HomeIndex(sections, isFolded = { false }, leading = 0) }
    var held by remember { mutableStateOf(sections.firstOrNull { it.id == "working" }?.items?.firstOrNull()?.id) }
    val list = rememberLazyListState()
    val scope = rememberCoroutineScope()
    Box(Modifier.fillMaxWidth().height(480.dp)) {
        LazyColumn(state = list, contentPadding = PaddingValues(end = Tokens.Space.xl)) {
            sections.forEach { section ->
                item(key = sectionHeaderKey(section)) { SectionHeader(section.title, count = section.items.size) }
                itemsIndexed(section.items, key = { _, row -> row.id }) { i, row ->
                    if (row is HomeRow.Chat) {
                        ChatAgentRow(
                            item = row.item,
                            titleLines = 1,
                            detailLines = 1,
                            onClick = {},
                            modifier = Modifier.padding(bottom = Tokens.Space.xxs),
                            shape = settingsItemShape(settingsPositionFor(i, section.items.size)),
                        )
                    }
                }
            }
        }
        EdgeIndexStrip(
            parts = index.parts,
            label = index::labelOf,
            onJump = { target ->
                held = null
                index.itemOf(target)?.let { item -> scope.launch { list.scrollToItem(item) } }
            },
            modifier = Modifier.align(Alignment.CenterEnd),
            held = held,
        )
    }
}

@OptIn(ExperimentalLayoutApi::class, ExperimentalMaterial3Api::class)
@Composable
internal fun ControlsPage() {
    CatalogSection("Turn completion") {
        val step = org.sheprd.model.EntryKind.ToolEntry("read", status = org.sheprd.model.ToolStatus.COMPLETED,
            title = "Read retry.ts").toTool()
        val ended = remember { System.currentTimeMillis() }
        for (end in listOf(org.sheprd.model.TurnEnd.DONE, org.sheprd.model.TurnEnd.CANCELLED, org.sheprd.model.TurnEnd.FAILED)) {
            org.sheprd.remote.ui.chat.TurnCompletion(
                org.sheprd.model.EntryKind.TurnEntry(453_000, end, endedMs = ended), listOf(step),
            )
        }
    }
    CatalogSection("Review changes") {
        org.sheprd.remote.ui.chat.ReviewChangesCard(3, 26, 5) {}
        org.sheprd.remote.ui.chat.ReviewChangesCard(0, 0, 0) {}
        var hidden by remember { mutableStateOf(false) }
        org.sheprd.remote.ui.chat.ReviewFilter(hidden, 1, 1,
            listOf(org.sheprd.model.ChangedFile("retry.ts", added = 10, removed = 3)), 2) { hidden = it }
    }
    CatalogSection("Context tray") {
        org.sheprd.remote.ui.chat.ContextTray(listOf(org.sheprd.model.DraftContext(
            "sample", "demo", "example", org.sheprd.model.DraftContext.Kind.FILE,
            "tides.ts", "Studio", first = 7, last = 10,
        ))) {}
    }
    CatalogSection("Files · navigation, selection and editing") {
        org.sheprd.remote.ui.workspaces.FileBreadcrumb("src/stations") {}
        org.sheprd.remote.ui.workspaces.SourceSelection(20, 7..10) {}
        org.sheprd.remote.ui.workspaces.EditorKeys {}
    }
    CatalogSection("InboxSelectionBar") {
        org.sheprd.remote.ui.design.InboxSelectionBar(3, 2, 2, 0, false) {}
        org.sheprd.remote.ui.design.InboxSelectionBar(0, 0, 0, 2, true) {}
    }
    CatalogSection("Browser control") {
        org.sheprd.remote.ui.workspaces.BrowserControlBar(false, false) {}
        org.sheprd.remote.ui.workspaces.BrowserControlBar(true, false) {}
        org.sheprd.remote.ui.workspaces.BrowserControlBar(false, true) {}
    }
    CatalogSection("Device control") {
        org.sheprd.remote.ui.chat.DeviceCount(2)
        org.sheprd.remote.ui.workspaces.BrowserControlBar(false, false, device = true) {}
        org.sheprd.remote.ui.workspaces.BrowserControlBar(true, false, device = true) {}
        org.sheprd.remote.ui.workspaces.BrowserControlBar(false, true, device = true) {}
    }
    CatalogSection("MorningBulb") {
        org.sheprd.remote.ui.design.MorningBulb("1 needs attention · 1 ready to merge", false, true, {}, {})
        org.sheprd.remote.ui.design.MorningBulb("1 ready to merge", true, false, {}, {})
    }
    CatalogSection("Buttons") {
        FlowRow(horizontalArrangement = Arrangement.spacedBy(Tokens.Space.m), verticalArrangement = Arrangement.spacedBy(Tokens.Space.m)) {
            SheprdButton("Pair", onClick = {})
            SheprdButton("Explore the demo", onClick = {}, role = ButtonRole.SECONDARY)
            SheprdButton("Not now", onClick = {}, role = ButtonRole.QUIET)
            SheprdButton("Allow once", onClick = {}, role = ButtonRole.DESTRUCTIVE)
            SheprdButton("Join", onClick = {}, icon = Icons.Rounded.Hub)
            SheprdButton("Disabled", onClick = {}, enabled = false)
        }
        Row(horizontalArrangement = Arrangement.spacedBy(Tokens.Space.xs)) {
            IconCircleButton(Icons.Rounded.ArrowUpward, "Send", onClick = {}, role = ButtonRole.PROMINENT)
            IconCircleButton(Icons.Rounded.Add, "Attach", onClick = {}, role = ButtonRole.SECONDARY)
            IconCircleButton(Icons.Rounded.Mic, "Dictate", onClick = {})
            IconCircleButton(Icons.Rounded.Stop, "Stop", onClick = {}, role = ButtonRole.DESTRUCTIVE)
        }
    }
    CatalogSection("MergeMethodPicker") {
        org.sheprd.remote.ui.design.MergeMethodPicker(
            org.sheprd.github.MergeMethod.entries, org.sheprd.github.MergeMethod.SQUASH,
            count = 4, base = "main", enabled = true,
        ) {}
    }
    CatalogSection("GitHub Projects") {
        org.sheprd.remote.ui.github.ProjectItemLabel("Remember the offline map", "luma/atlas #42 · Open · @sky · mobile")
        org.sheprd.remote.ui.github.ProjectItemLabel("Explore route sharing", "Draft · No repository")
    }
    CatalogSection("Search, filters and segments") {
        var query by remember { mutableStateOf("") }
        SearchField(query, { query = it }, "Workspaces, chats, terminals")
        SearchPill(query, { query = it }, placeholder = "Search workspaces") {
            SearchPillButton(onClick = {}) { Icon(Icons.Rounded.SwapVert, contentDescription = "Sort") }
        }
        var unread by remember { mutableStateOf(true) }
        var studio by remember { mutableStateOf(false) }
        Row(horizontalArrangement = Arrangement.spacedBy(Tokens.Space.s)) {
            FilterChip(selected = unread, onClick = { unread = !unread }, label = { Text("Unread") })
            FilterChip(selected = studio, onClick = { studio = !studio }, label = { Text("studio") })
            FilterChip(selected = false, onClick = {}, label = { Text("air") })
        }
        var tab by remember { mutableIntStateOf(0) }
        SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth()) {
            listOf("Pull requests", "Issues").forEachIndexed { i, label ->
                SegmentedButton(selected = tab == i, onClick = { tab = i }, shape = SegmentedButtonDefaults.itemShape(i, 2), label = { Text(label) })
            }
        }
    }
    CatalogSection("On this phone") {
        org.sheprd.remote.ui.chat.OutboxRow(1, "Label both trailheads.", 1, false, {}, {})
        org.sheprd.remote.ui.chat.OutboxRow(2, "Shorten the labels.", 0, true, {}, {})
    }
    CatalogSection("Queue edits and question files") {
        var editing by remember { mutableStateOf<org.sheprd.remote.ui.chat.MessageEdit?>(null) }
        val row = org.sheprd.model.Queued("sample", "Label both trailheads.", editToken = "revision")
        org.sheprd.remote.ui.chat.QueuedPromptRow(row, {}, {}, {
            editing = org.sheprd.remote.ui.chat.MessageEdit(row.text, emptyList(), row)
        })
        editing?.let { org.sheprd.remote.ui.chat.MessageEditor(it, { editing = null }) { null } }
        org.sheprd.remote.ui.design.QuestionFileRow("survey.csv", false, true, true) {}
        org.sheprd.remote.ui.design.QuestionFileRow("map.csv", true, false, false) {}
        org.sheprd.remote.ui.design.QuestionFileRow("notes.txt", false, false, true) {}
    }
    CatalogSection("Composer and next step") {
        NextStepPill("Run the full test suite", onSend = {}, onEdit = {}, onDismiss = {})
        NextStepSuggestions(
            listOf("Commit and open a PR", "Run it 50 times to confirm", "Apply the fix to iOS too").map(NextSuggestion::plain),
            onSend = {},
            onEdit = {},
            onDismiss = {},
        )
        ComposerBarSamples()
        org.sheprd.remote.ui.design.ComposerPaletteSample()
    }
    CatalogSection("Plan credit") {
        val credit = DemoChatCredit.sample
        credit.suggestion?.let { ChatCreditSuggestion(it, onUse = {}) }
        ChatCreditSuggestion(CreditSuggestion(CreditNeed.DEEP, "model", "opus", "Opus", "~2.1×"), onUse = {})
        ChatCreditLine(credit)
        Row(horizontalArrangement = Arrangement.spacedBy(Tokens.Space.s)) {
            listOf("~0.03×", "0.4×", "~1.7×", "1×").forEach { CreditFactorPill(it) }
        }
    }
}

@Composable
internal fun SurfacesPage() {
    CatalogSection("Pull request review") {
        org.sheprd.remote.ui.design.ReviewDestination("nia", "lumen/hourglass #84", "b713e8a")
        org.sheprd.remote.ui.design.ReviewThreadLabel("clock.ts · L42", resolved = false, outdated = false)
        org.sheprd.remote.ui.design.ReviewThreadLabel("clock.ts · L19", resolved = true, outdated = true)
    }
    CatalogSection("Needs-you card") {
        val asking = remember { CatalogSamples.askingChat() }
        val question = asking?.question
        if (asking != null && question != null) {
            AnswerCard(item = asking, question = question, activity = null, onOpenChat = {}, onAnswer = { null })
        } else {
            CatalogCaption("The demo has no question to show.")
        }
    }
    CatalogSection("Banner cards · accent, warning, success, critical with no body") {
        BannerCard(Icons.Rounded.Hub, Color(0xFF7B74F7), "Join the studio fleet", "studio offers 2 more computers to this phone.", actionLabel = "Join", onAction = {}, secondaryActionLabel = "Later", onSecondaryAction = {}, onDismiss = {})
        BannerCard(Icons.Rounded.Warning, Tokens.Tone.held.current, "studio needs an update", "Update Sheprd on studio to use new workspaces.", actionLabel = "How to update", onAction = {})
        BannerCard(Icons.Rounded.CheckCircle, Tokens.Status.idle.current, "Paired with studio", "Chats and terminals on studio now show here.")
        BannerCard(
            Icons.Rounded.Report,
            MaterialTheme.colorScheme.error,
            "Update Sheprd before Friday",
            "",
            actionLabel = "Read more",
            onAction = {},
            onDismiss = {},
            dismissLabel = "Close",
            iconLabel = "Critical",
        )
    }
    CatalogSection("Prompt title · a chat named after its latest prompt") {
        var open by remember { mutableStateOf(true) }
        var favorite by remember { mutableStateOf(false) }
        PromptTitle("Fix the widget refresh and open a pull request once…", open, onToggle = { open = !open })
        if (open) {
            PromptPanel(
                prompt = "Fix the widget refresh and open a pull request once the tests pass. Keep the timeline when the app is in the background.",
                session = "Claude · Opus 5.5 · Default",
                favorite = favorite,
                onReveal = { open = false },
                onSession = {},
                onFavorite = { favorite = !favorite },
            )
        }
    }
    CatalogSection("Toasts") {
        Toast("studio is offline", ToastLead.Glyph(Icons.Rounded.WifiOff, Tokens.Tone.held.current), detail = "Last seen 4 min ago")
        Toast("Creating relay-fix", ToastLead.Progress, detail = "Git is checking out files · 3 s", progress = 0.4f)
        Toast("relay-fix is ready", ToastLead.Glyph(Icons.Rounded.CheckCircle, Tokens.Status.idle.current), actionLabel = "Open", onAction = {})
        Toast("Could not create relay-fix", ToastLead.Glyph(Icons.Rounded.Warning, Tokens.Status.blocked.current), detail = "The branch already exists", actionLabel = "Retry", onAction = {})
    }
    CatalogSection("Account button · connected, connecting, needs a look, loading, no GitHub") {
        Row(horizontalArrangement = Arrangement.spacedBy(Tokens.Space.l)) {
            AccountLink.entries.forEach { AccountButton(AccountPerson("octocat"), it, onClick = {}) }
            AccountButton(AccountPerson(login = null), AccountLink.CONNECTED, onClick = {})
            AccountButton(null, AccountLink.CONNECTED, onClick = {})
        }
    }
    CatalogSection("Quick tiles · toggle on, toggle off, action, unavailable") {
        Row(horizontalArrangement = Arrangement.spacedBy(Tokens.Space.m)) {
            var alerts by remember { mutableStateOf(true) }
            QuickTile(Icons.Rounded.Notifications, "Push alerts", if (alerts) "On" else "Off", { alerts = !alerts }, Modifier.weight(1f), checked = alerts)
            QuickTile(Icons.Rounded.Sync, "Live sync", "Off", {}, Modifier.weight(1f), checked = false)
        }
        Row(horizontalArrangement = Arrangement.spacedBy(Tokens.Space.m)) {
            QuickTile(Icons.Rounded.DoneAll, "Mark all read", "36 unread", {}, Modifier.weight(1f))
            QuickTile(Icons.Rounded.DoneAll, "Mark all read", "Nothing unread", {}, Modifier.weight(1f), enabled = false)
        }
    }
    CatalogSection("Compact switch") {
        var list by remember { mutableIntStateOf(0) }
        CompactSwitch(listOf("PRs", "Issues"), selected = list, onSelect = { list = it })
    }
    CatalogSection("Floating tab bar") {
        var selected by remember { mutableIntStateOf(0) }
        val icons = listOf("Home" to Icons.Rounded.Home, "Workspaces" to Icons.Rounded.Layers)
        FloatingTabBar(
            tabs = icons.mapIndexed { index, (label, icon) ->
                FloatingTab(label, rememberVectorPainter(icon), selected == index, { selected = index }, count = if (index == 0) 3 else 0)
            },
            onAdd = {},
        )
    }
    CatalogSection("Empty state") {
        EmptyState(Icons.Rounded.ChatBubbleOutline, "No chats yet", "Start an agent on a paired computer and it shows up here.", actionLabel = "New chat", onAction = {})
    }
    CatalogSection("Sheet") {
        SheetMock("New workspace") { CreateSheetBody() }
    }
    CatalogSection("Card design picker · tap a thumbnail, Grid unavailable") {
        CardDesignPickerSample()
    }
    CatalogSection("Cost card picker · Classic, Receipt, Story and Grid") {
        CostCardPickerSample()
    }
    CatalogSection("Computer picker · All computers, counting note") {
        AllComputersSample()
    }
}

/** A drawn bottom sheet (drag handle, title, content) so screenshots show one without opening it. */
@Composable
internal fun SheetMock(title: String, content: @Composable () -> Unit) {
    Surface(
        shape = RoundedCornerShape(topStart = Tokens.Radius.xl, topEnd = Tokens.Radius.xl),
        color = MaterialTheme.colorScheme.surfaceContainerLow,
        tonalElevation = 1.dp,
        modifier = Modifier.fillMaxWidth(),
    ) {
        Column(Modifier.fillMaxWidth(), horizontalAlignment = Alignment.CenterHorizontally) {
            Box(
                Modifier
                    .padding(top = Tokens.Space.l, bottom = Tokens.Space.m)
                    .size(width = 32.dp, height = 4.dp)
                    .background(MaterialTheme.colorScheme.outline, RoundedCornerShape(50)),
            )
            Column(Modifier.fillMaxWidth().padding(start = Tokens.Space.xl, end = Tokens.Space.xl, bottom = Tokens.Space.xl), verticalArrangement = Arrangement.spacedBy(Tokens.Space.l)) {
                Text(title, style = MaterialTheme.typography.titleLarge)
                content()
            }
        }
    }
}

@Composable
internal fun CreateSheetBody() {
    var agent by remember { mutableIntStateOf(0) }
    SettingsExpressiveGroup {
        RepositoryRow()
        SettingsNavRow(Icons.Rounded.SyncAlt, Color(0xFF9E6CE6), "Branch", "relay-fix from main", SettingsItemPosition.LAST, onClick = {})
    }
    SectionHeader("Agent")
    SettingsExpressiveGroup {
        listOf("claude" to "Claude", "codex" to "Codex", "gemini" to "Gemini").forEachIndexed { i, (id, name) ->
            AgentChoiceRow(id, name, selected = agent == i, position = settingsPositionFor(i, 3), onClick = { agent = i })
        }
    }
    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(Tokens.Space.m, Alignment.End)) {
        SheprdButton("Cancel", onClick = {}, role = ButtonRole.QUIET)
        SheprdButton("Create", onClick = {})
    }
}

@Composable
private fun RepositoryRow() {
    SettingsCardItem(position = SettingsItemPosition.FIRST, onClick = {}) {
        Row(
            Modifier.fillMaxWidth().padding(start = Tokens.Space.xl, end = Tokens.Space.xl, top = Tokens.Space.l, bottom = Tokens.Space.l),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(Tokens.Space.l),
        ) {
            RepositoryAvatar("sheprd", size = Tokens.Size.agentIconLarge)
            Column(Modifier.weight(1f)) {
                Text("sheprd", style = MaterialTheme.typography.bodyLarge)
                CatalogCaption("~/code/sheprd")
            }
        }
    }
}

@Composable
private fun AgentChoiceRow(id: String, name: String, selected: Boolean, position: SettingsItemPosition, onClick: () -> Unit) {
    SettingsCardItem(
        position = position,
        onClick = onClick,
        containerColor = if (selected) MaterialTheme.colorScheme.primaryContainer.copy(alpha = 0.42f) else MaterialTheme.colorScheme.surfaceContainer,
    ) {
        Row(
            Modifier.fillMaxWidth().padding(start = Tokens.Space.xl, end = Tokens.Space.xl, top = Tokens.Space.l, bottom = Tokens.Space.l),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(Tokens.Space.l),
        ) {
            AgentIcon(id)
            Text(name, style = MaterialTheme.typography.bodyLarge, modifier = Modifier.weight(1f))
            if (selected) Icon(Icons.Rounded.CheckCircle, contentDescription = "Selected", tint = MaterialTheme.colorScheme.primary, modifier = Modifier.size(Tokens.Icon.md))
        }
    }
}
