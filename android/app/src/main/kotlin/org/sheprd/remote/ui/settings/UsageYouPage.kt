package org.sheprd.remote.ui.settings

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.material3.pulltorefresh.rememberPullToRefreshState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import org.sheprd.model.UsageAgents
import org.sheprd.model.YouFormat
import org.sheprd.model.YouRange
import org.sheprd.model.YouSummary
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.data.MachineLinkState
import org.sheprd.remote.data.MachineState

/** How often the You page reads its summary again while it is on screen. */
private const val REFRESH_MS = 60_000L

/**
 * The You page: how you work with your agents, on one computer or on every
 * computer added up ([choice] as [UsageShareSelection.youChoice] holds it).
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun UsageYouContent(fleet: FleetController, range: YouRange, choice: String?, onChoice: (String) -> Unit) {
    val state by fleet.state.collectAsState()
    val entries by UsageYouStore.entries.collectAsState()
    val scope = rememberCoroutineScope()

    val machines = state.machines
    fun isOnline(machine: MachineState) = state.demoMode || machine.status == MachineLinkState.ONLINE
    val shown = youScope(machines, choice, ::isOnline) ?: return
    val devices = machines.map { it.computer.device }
    val onlineDevices = machines.filter(::isOnline).map { it.computer.device }
    val all = shown.all
    val device = shown.device
    val key = device?.let { UsageYouKey(it, range) }
    val entry = key?.let { entries[it] }
    val combined = if (all) UsageYouStore.combined(entries, range, devices) else null
    val combinedRead = all && UsageYouStore.combinedRead(entries, range, devices, onlineDevices)
    val loading = if (all) UsageYouStore.anyLoading(entries, range) else entry?.loading == true

    // Keep the last summary on screen while another range loads.
    val lastShown = remember(device) { mutableStateOf<YouSummary?>(null) }
    val fresh = if (all) combined?.summary?.takeIf { combinedRead } else entry?.summary
    if (fresh != null && lastShown.value !== fresh) SideEffect { lastShown.value = fresh }
    val stale = fresh == null && entry?.tooOld != true && entry?.error == null
    val summary = fresh ?: lastShown.value.takeIf { stale }

    suspend fun read() {
        if (all) UsageYouStore.loadCombined(fleet, range, devices, onlineDevices) else if (key != null && shown.online) UsageYouStore.load(fleet, key)
    }

    // Read now, then once a minute while this page is shown and the app is in the foreground;
    // the store keeps the current summary on screen during each read.
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    LaunchedEffect(key, all, range, shown.online, onlineDevices, lifecycle) {
        if (!shown.online) return@LaunchedEffect
        lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
            while (true) {
                read()
                delay(REFRESH_MS)
            }
        }
    }

    var pulling by remember { mutableStateOf(false) }
    Column(Modifier.fillMaxSize()) {
        Column(Modifier.padding(horizontal = 16.dp, vertical = 4.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
            ComputerPicker(
                computers = machines.map { Triple(it.computer.device, it.computer.name, isOnline(it)) },
                device = device,
                onDevice = onChoice,
            )
            // The minute-by-minute reads stay quiet; show progress only while nothing for this range is on screen yet.
            if (loading && fresh == null && !pulling) LinearProgressIndicator(Modifier.fillMaxWidth())
        }
        PullToRefreshBox(
            isRefreshing = pulling,
            state = rememberPullToRefreshState(),
            onRefresh = {
                pulling = true
                scope.launch {
                    read()
                    pulling = false
                }
            },
            modifier = Modifier.fillMaxWidth().weight(1f),
        ) {
            LazyColumn(
                modifier = Modifier.fillMaxSize(),
                contentPadding = PaddingValues(vertical = 8.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                val counted = combined?.counted ?: 0
                if (all && combinedRead && summary != null && counted < machines.size) {
                    item(key = "counted") {
                        Box(Modifier.padding(horizontal = 16.dp)) {
                            NoticeCard(
                                "Counting $counted of ${machines.size} computers; the others are offline, out of date, or could not be read.",
                                isWarning = true,
                            )
                        }
                    }
                }
                val allTooOld = all && onlineDevices.isNotEmpty() && onlineDevices.all { entries[UsageYouKey(it, range)]?.tooOld == true }
                youItems(
                    summary = summary,
                    range = YouRange.of(summary?.range.orEmpty()) ?: range,
                    computerName = shown.name,
                    online = shown.online,
                    tooOld = if (all) allTooOld else entry?.tooOld == true,
                    error = if (all) "No computer could be read. Pull to refresh.".takeIf { combinedRead && summary == null } else entry?.error,
                    loading = if (all) !combinedRead else entry == null || entry.loading,
                    dimmed = fresh == null && summary != null,
                )
                item(key = "bottom") { Spacer(Modifier.height(48.dp)) }
            }
        }
    }
}

private fun LazyListScope.youItems(
    summary: YouSummary?,
    range: YouRange,
    computerName: String,
    online: Boolean,
    tooOld: Boolean,
    error: String?,
    loading: Boolean,
    dimmed: Boolean,
) {
    fun padded(key: String, content: @Composable () -> Unit) = item(key = key) {
        Box(Modifier.padding(horizontal = 16.dp).alpha(if (dimmed) 0.6f else 1f)) { content() }
    }
    when {
        tooOld -> padded("notice") { NoticeCard("Update Sheprd on ${if (computerName == ALL_COMPUTERS_NAME) computerName else "this computer"} to see this page.") }
        summary == null && !online -> padded("notice") { NoticeCard("Offline — this page shows when $computerName is back online.") }
        summary == null && error != null -> padded("notice") { NoticeCard(error, isWarning = true) }
        summary == null && loading -> padded("notice") { NoticeCard("Reading your prompts on $computerName…") }
        summary == null -> Unit
        // The app's own counts don't come from prompts, so they show without any.
        summary.isEmpty -> {
            padded("notice") { NoticeCard("No prompts on $computerName in the last ${range.label}.") }
            if (summary.app.since != null) {
                padded("app") { YouAppCard(summary.app) }
                padded("commands") {
                    YouBarList("Commands you run most", summary.app.commands.map { YouBarRow(YouFormat.commandName(it.name), it.count) })
                }
            }
        }
        else -> {
            if (error != null) padded("error") { NoticeCard("Refresh failed: $error", isWarning = true) }
            padded("headline") { YouHeadlineTiles(summary, range) }
            padded("hours-per-day") { UsageCard("Hours per day") { YouHoursPerDayChart(summary) } }
            padded("when") { UsageCard("When you prompt") { YouHourHistogram(summary) } }
            if (range.showsHeatmap && summary.days.isNotEmpty()) {
                padded("every-day") { UsageCard("Every day") { YouHeatmap(summary) } }
            }
            padded("prompts") { YouPromptsCard(summary) }
            padded("app") { YouAppCard(summary.app) }
            padded("devices") {
                YouBarList("Where you prompted from", summary.devices.map { YouBarRow(YouFormat.deviceName(it.label), it.count, deviceKind = it.label) })
            }
            padded("agents") {
                YouBarList("Agents", summary.agents.map { YouBarRow(UsageAgents.displayName(it.label), it.count, agent = it.label) })
            }
            padded("models") { YouBarList("Models", summary.models.map { YouBarRow(it.label, it.count) }) }
            padded("projects") {
                YouBarList(
                    "Projects by agent hours",
                    summary.projects.map { YouBarRow(it.label, it.count, valueText = YouFormat.duration(it.count)) },
                    agentsColored = true,
                )
            }
            padded("commands") {
                YouBarList("Commands you run most", summary.app.commands.map { YouBarRow(YouFormat.commandName(it.name), it.count) })
            }
            padded("footnote") { YouFootnote(summary) }
        }
    }
}
