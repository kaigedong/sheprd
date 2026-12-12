package org.sheprd.remote.ui.settings

import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.ArrowDropDown
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Text
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.material3.pulltorefresh.rememberPullToRefreshState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import org.sheprd.model.UsageCombine
import org.sheprd.model.UsageMetric
import org.sheprd.model.UsageRange
import org.sheprd.model.UsageSummary
import org.sheprd.model.YouRange
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.data.MachineLinkState

/** The Usage page's views; Limits hosts the plan limits page and You your own habits. */
enum class UsageView(val label: String, val metric: UsageMetric?) {
    COST("Cost", UsageMetric.COST),
    TOKENS("Tokens", UsageMetric.TOKENS),
    LIMITS("Limits", null),
    YOU("You", null),
}

/**
 * Cost and token activity across every paired computer or for one machine, plan limits, and your own prompting habits.
 * [share] holds what is on screen (tab, ranges, computer, machine) for the top bar's Share on X action.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun UsagePage(fleet: FleetController, share: UsageShareSelection = rememberUsageShareSelection()) {
    val state by fleet.state.collectAsState()
    val view = share.view
    val range = share.costRange
    val youRange = share.youRange

    Column(Modifier.fillMaxSize()) {
        SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth().padding(horizontal = 16.dp)) {
            UsageView.entries.forEachIndexed { index, option ->
                SegmentedButton(
                    selected = view == option,
                    onClick = { share.view = option },
                    shape = SegmentedButtonDefaults.itemShape(index, UsageView.entries.size),
                    label = { Text(option.label, maxLines = 1) },
                )
            }
        }
        Row(
            modifier = Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = 16.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            if (view == UsageView.YOU) {
                YouRange.entries.forEach { option ->
                    FilterChip(
                        selected = youRange == option,
                        onClick = { share.youRange = option },
                        label = { Text(option.label) },
                    )
                }
            } else {
                UsageRange.entries.forEach { option ->
                    FilterChip(
                        selected = range == option,
                        onClick = { share.costRange = option },
                        enabled = view != UsageView.LIMITS,
                        label = { Text(option.label) },
                    )
                }
            }
        }
        val metric = view.metric
        Box(Modifier.weight(1f)) {
            when {
                view == UsageView.LIMITS -> LimitsView(fleet)
                state.machines.isEmpty() -> Column(Modifier.padding(16.dp)) {
                    NoticeCard(
                        if (view == UsageView.YOU) {
                            "Pair a computer to see how you work with your agents."
                        } else {
                            "Pair a computer to see its token usage and estimated cost."
                        },
                    )
                }
                view == UsageView.YOU || metric == null ->
                    UsageYouContent(fleet = fleet, range = youRange, choice = share.youChoice, onChoice = { share.youChoice = it })
                else -> UsageActivityContent(fleet = fleet, metric = metric, range = range, host = share.costHost, onHost = { share.costHost = it })
            }
        }
    }
}

/** The plan limits page, refreshed from the providers when pulled. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun LimitsView(fleet: FleetController) {
    val scope = rememberCoroutineScope()
    var pulling by remember { mutableStateOf(false) }
    PullToRefreshBox(
        isRefreshing = pulling,
        state = rememberPullToRefreshState(),
        onRefresh = {
            pulling = true
            scope.launch {
                ProviderUsageStore.loadAll(fleet, forceRefresh = true)
                pulling = false
            }
        },
        modifier = Modifier.fillMaxSize(),
    ) {
        ProvidersUsagePage(fleet = fleet)
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun UsageActivityContent(fleet: FleetController, metric: UsageMetric, range: UsageRange, host: String?, onHost: (String?) -> Unit) {
    val state by fleet.state.collectAsState()
    val entries by UsageActivityStore.entries.collectAsState()
    val limitEntries by ProviderUsageStore.entries.collectAsState()
    val scope = rememberCoroutineScope()
    var nowMs by remember { mutableLongStateOf(System.currentTimeMillis()) }
    LaunchedEffect(Unit) {
        while (true) {
            delay((60_000L - System.currentTimeMillis() % 60_000L).coerceAtLeast(1_000L))
            nowMs = System.currentTimeMillis()
        }
    }

    val machines = state.machines
    fun isOnline(status: MachineLinkState) = state.demoMode || status == MachineLinkState.ONLINE
    // Cost and Tokens always cover every paired computer; only a machine is picked.
    val picked = machines.firstOrNull { isOnline(it.status) } ?: machines.first()
    val devices = machines.map { it.computer.device }
    val onlineDevices = machines.filter { isOnline(it.status) }.map { it.computer.device }
    // With several computers and no machine picked, the page shows their sum;
    // with a machine picked, it reads that machine from the computer that counts
    // it in this range, once the computers' summaries of the range name it.
    val several = machines.size > 1
    val combining = several && host == null
    val machineAcross = several && host != null
    val owner = host?.takeIf { machineAcross }
        ?.let { UsageActivityStore.owner(entries, it, range, devices) }
        ?.let { owner -> machines.firstOrNull { it.computer.device == owner } }
    val findingOwner = machineAcross && owner == null
    val machine = owner ?: picked
    val device = machine.computer.device
    val online = isOnline(machine.status)
    val key = UsageActivityKey(device, range, host)
    val entry = if (combining || findingOwner) null else entries[key]
    val combined = if (combining) UsageActivityStore.combined(entries, range, devices) else null

    // Keep the last summary for this computer on screen while another range or host loads.
    val lastShown = remember(device) { mutableStateOf<UsageSummary?>(null) }
    val fresh = entry?.summary
    if (fresh != null && lastShown.value !== fresh) SideEffect { lastShown.value = fresh }
    val stale = fresh == null && entry?.tooOld != true && entry?.error == null
    val summary = fresh ?: lastShown.value.takeIf { stale }

    val onlineKey = machines.joinToString(",") { "${it.computer.device}:${it.status}" } + ":${state.demoMode}"
    LaunchedEffect(onlineKey) {
        if (ProviderUsageStore.needsInitialLoad(machines, state.demoMode)) ProviderUsageStore.loadAll(fleet, forceRefresh = false)
    }
    LaunchedEffect(key, online, combining, findingOwner) {
        if (online && !combining && !findingOwner) UsageActivityStore.load(fleet, key)
    }
    LaunchedEffect(combining, machineAcross, range, onlineDevices) {
        if (combining || machineAcross) UsageActivityStore.loadCombined(fleet, range, devices, onlineDevices, parts = combining)
    }
    val combinedLoading = (combining || machineAcross) &&
        (!UsageActivityStore.combinedSettled(entries, range, onlineDevices) || entries.any { (k, v) -> k.range == range && v.loading })

    var pulling by remember { mutableStateOf(false) }
    PullToRefreshBox(
        isRefreshing = pulling,
        state = rememberPullToRefreshState(),
        onRefresh = {
            pulling = true
            scope.launch {
                coroutineScope {
                    launch {
                        if (combining || machineAcross) {
                            UsageActivityStore.loadCombined(fleet, range, devices, onlineDevices, parts = combining)
                        }
                        if (online && !combining && !findingOwner) UsageActivityStore.load(fleet, key)
                    }
                    launch { ProviderUsageStore.loadAll(fleet, forceRefresh = false) }
                }
                nowMs = System.currentTimeMillis()
                pulling = false
            }
        },
        modifier = Modifier.fillMaxSize(),
    ) {
        LazyColumn(
            modifier = Modifier.fillMaxSize(),
            contentPadding = PaddingValues(vertical = 8.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            item(key = "pickers") {
                Column(Modifier.padding(horizontal = 16.dp)) {
                    if ((entry?.loading == true || combinedLoading) && !pulling) {
                        LinearProgressIndicator(Modifier.fillMaxWidth().padding(bottom = 8.dp))
                    }
                    MachinePicker(
                        machines = if (several) {
                            UsageActivityStore.allMachines(entries, range, devices).map { it.id to it.label }
                        } else {
                            (summary ?: lastShown.value)?.machines.orEmpty().map { it.id to it.label }
                        },
                        host = host,
                        onHost = onHost,
                    )
                }
            }
            val providers = if (several) {
                emptyList()
            } else {
                limitEntries[device]?.usage?.takeIf { it.enabled }?.sortedProviders(nowMs).orEmpty()
            }
            if (providers.isNotEmpty()) item(key = "limits") { LimitsStrip(providers, nowMs) }
            if (findingOwner) {
                // No computer's summary of this range lists the machine yet:
                // still reading, idle in the range, or unreadable.
                fun read(device: String) = entries[UsageActivityKey(device, range, null)]?.summary != null
                val (text, warning) = when {
                    onlineDevices.isEmpty() -> "Offline — usage shows when a computer is back online." to false
                    combinedLoading -> "Finding which computer counts this machine…" to false
                    devices.all(::read) -> "No token usage on this machine in the last ${range.label}." to false
                    onlineDevices.any(::read) ->
                        "This machine's usage is unknown: no computer read lists it, and others are offline or could not be read." to true
                    else -> "No computer could be read. Pull to refresh." to true
                }
                item(key = "notice") {
                    Box(Modifier.padding(horizontal = 16.dp)) { NoticeCard(text, isWarning = warning) }
                }
            } else if (combined != null) {
                combinedItems(combined, devices.size, onlineDevices.isNotEmpty(), combinedLoading, metric, range)
            } else activityItems(
                summary = summary,
                metric = metric,
                range = range,
                computerName = machine.computer.name,
                online = online,
                tooOld = entry?.tooOld == true,
                error = entry?.error,
                loading = entry == null || entry.loading,
                dimmed = fresh == null && summary != null,
            )
            item(key = "bottom") { Spacer(Modifier.height(48.dp)) }
        }
    }
}

/** The all-computers sum, with a note when some computers are not counted. */
private fun LazyListScope.combinedItems(
    combined: UsageCombine.Combined,
    total: Int,
    anyOnline: Boolean,
    loading: Boolean,
    metric: UsageMetric,
    range: UsageRange,
) {
    val summary = combined.summary
    if (summary != null && combined.counted < total && !loading) {
        item(key = "counted") {
            Box(Modifier.padding(horizontal = 16.dp)) {
                NoticeCard(
                    "Counting ${combined.counted} of $total computers; the others are offline, out of date, or could not be read.",
                    isWarning = true,
                )
            }
        }
    }
    if (summary == null) {
        val (text, warning) = when {
            loading -> "Reading usage on $total computers…" to false
            !anyOnline -> "Offline — usage shows when a computer is back online." to false
            else -> "No computer could be read. Pull to refresh." to true
        }
        item(key = "notice") { Box(Modifier.padding(horizontal = 16.dp)) { NoticeCard(text, isWarning = warning) } }
        return
    }
    activityItems(
        summary = summary,
        metric = metric,
        range = range,
        computerName = "your computers",
        online = anyOnline,
        tooOld = false,
        error = null,
        loading = false,
        dimmed = false,
    )
    if (combined.approximate) {
        item(key = "approximate") {
            Box(Modifier.padding(horizontal = 16.dp)) {
                NoticeCard("Each computer lists only its top 24 agents, models, and projects, so those lists may miss some across computers.")
            }
        }
    }
}

private fun LazyListScope.activityItems(
    summary: UsageSummary?,
    metric: UsageMetric,
    range: UsageRange,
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
        tooOld -> padded("notice") { NoticeCard("Update Sheprd on this computer to see token usage.") }
        summary == null && !online -> padded("notice") { NoticeCard("Offline — usage shows when $computerName is back online.") }
        summary == null && error != null -> padded("notice") { NoticeCard(error, isWarning = true) }
        summary == null && loading -> padded("notice") { NoticeCard("Reading usage on $computerName…") }
        summary == null -> Unit
        summary.isEmpty -> padded("notice") { NoticeCard("No token usage on $computerName in the last ${range.label}.") }
        else -> {
            if (error != null) padded("error") { NoticeCard("Refresh failed: $error", isWarning = true) }
            padded("headline") { HeadlineCard(summary, metric, range) }
            padded("chart") { UsageCard { UsageStackedBarChart(summary, metric) } }
            padded("providers") { ProvidersList(summary.agents, metric) }
            padded("totals") { TotalsGrid(summary) }
            padded("cost-types") { CostByTypeCard(summary) }
            padded("models") { ShareListCard("Models", summary.models.take(5), metric, colorByAgent = true) }
            padded("machines") { ShareListCard("Machines", summary.hosts, metric) }
            padded("projects") { ShareListCard("Projects", summary.projects, metric) }
            padded("sessions") { SessionsCard(summary.sessions) }
            padded("footnote") { UsageFootnote() }
        }
    }
}

/** The Cost and Tokens machine filter: all machines, summed, or one; hidden while there is only one. */
@Composable
internal fun MachinePicker(machines: List<Pair<String, String>>, host: String?, onHost: (String?) -> Unit) {
    if (machines.size <= 1 && host == null) return
    PickerChip(
        label = machines.firstOrNull { it.first == host }?.second ?: if (host == null) "All machines" else "Machine",
        description = "Machine",
        options = listOf(Triple(null, "All machines", true)) + machines.map { Triple(it.first, it.second, true) },
        onPick = onHost,
    )
}

/**
 * The You tab's computer picker: All computers, added up, first, then one computer at a time;
 * hidden while there is only one. A null [device] is All computers.
 */
@Composable
internal fun ComputerPicker(computers: List<Triple<String, String, Boolean>>, device: String?, onDevice: (String) -> Unit) {
    if (computers.size <= 1) return
    PickerChip(
        label = if (device == null) "All computers" else computers.firstOrNull { it.first == device }?.second ?: "Computer",
        description = "Computer",
        options = listOf(Triple(UsageShareSelection.ALL_COMPUTERS, "All computers", true)) +
            computers.map { (id, name, online) -> Triple(id, if (online) name else "$name (offline)", online) },
        onPick = { picked -> picked?.let(onDevice) },
    )
}

@Composable
private fun PickerChip(
    label: String,
    /** What the chip picks, read by TalkBack before the current choice. */
    description: String,
    options: List<Triple<String?, String, Boolean>>,
    onPick: (String?) -> Unit,
) {
    var open by remember { mutableStateOf(false) }
    Box {
        FilterChip(
            selected = false,
            onClick = { open = true },
            modifier = Modifier.semantics { contentDescription = "$description: $label" },
            label = { Text(label, maxLines = 1) },
            trailingIcon = { Icon(Icons.Default.ArrowDropDown, contentDescription = null) },
        )
        DropdownMenu(expanded = open, onDismissRequest = { open = false }) {
            options.forEach { (id, name, enabled) ->
                DropdownMenuItem(
                    text = { Text(name) },
                    enabled = enabled,
                    onClick = {
                        open = false
                        onPick(id)
                    },
                )
            }
        }
    }
}
