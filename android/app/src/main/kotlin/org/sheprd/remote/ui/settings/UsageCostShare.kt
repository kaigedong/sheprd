package org.sheprd.remote.ui.settings

import android.content.Context
import androidx.annotation.RawRes
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.sheprd.model.CostCardDesign
import org.sheprd.model.CostFormat
import org.sheprd.model.UsageRange
import org.sheprd.model.UsageSummary
import org.sheprd.remote.R
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.data.MachineLinkState
import org.sheprd.remote.data.MachineState
import org.sheprd.remote.data.postUsageCostCard
import org.sheprd.remote.ui.design.CardDesignOption
import org.sheprd.remote.ui.design.CardDesignPickerSheet
import org.sheprd.remote.ui.design.CardPreview

private const val PREFS = "sheprd_usage_share"
private const val COST_DESIGN_KEY = "cost_card_design"

/** The cost card look last shared, or Classic the first time. */
private fun savedCostDesign(context: Context): CostCardDesign =
    CostCardDesign.of(context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getString(COST_DESIGN_KEY, null)) ?: CostCardDesign.DEFAULT

private fun saveCostDesign(context: Context, design: CostCardDesign) {
    context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit().putString(COST_DESIGN_KEY, design.wire).apply()
}

internal fun CostCardDesign.option() = CardDesignOption(wire, label, blurb, aspectRatio)

/** The bundled sample cost card shown and shared for [design] in demo mode. */
@RawRes
private fun demoCostCardRes(design: CostCardDesign): Int = when (design) {
    CostCardDesign.CLASSIC -> R.raw.cost_card_demo_classic
    CostCardDesign.RECEIPT -> R.raw.cost_card_demo_receipt
}

/** Reads the bundled sample cost card for [design]. */
internal suspend fun demoCostCard(context: Context, design: CostCardDesign): ByteArray =
    withContext(Dispatchers.IO) { context.resources.openRawResource(demoCostCardRes(design)).use { it.readBytes() } }

/**
 * The cost card of [summary], exactly as the phone shows it, in [design]: posted to the first
 * of [targets] that draws it, or the bundled sample in demo mode.
 */
internal suspend fun fetchCostCard(
    context: Context,
    fleet: FleetController,
    targets: List<String>,
    design: CostCardDesign,
    summary: UsageSummary,
): YouCardResult {
    if (fleet.state.value.demoMode) return YouCardResult.Image(demoCostCard(context, design))
    return when (val posted = postToFirst(targets) { fleet.postUsageCostCard(it, design, summary) }) {
        is PostedCard.Image -> YouCardResult.Image(posted.bytes)
        is PostedCard.Failure -> YouCardResult.Failure(posted.failure)
        PostedCard.NotThere -> YouCardResult.Failure(YouShareFailure.TooOld)
    }
}

/**
 * The cost card's share sheet: what the Cost or Tokens tab shows for [range] and [host], on one
 * computer or every computer added up, drawn by the computer that read it or the first that can.
 */
@Composable
internal fun UsageCostShareSheet(fleet: FleetController, range: UsageRange, host: String?, onDismiss: () -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val state by fleet.state.collectAsState()
    val entries by UsageActivityStore.entries.collectAsState()
    fun isOnline(machine: MachineState) = state.demoMode || machine.status == MachineLinkState.ONLINE
    val shown = costShown(entries, state.machines, range, host, ::isOnline)
    val name = shown?.name ?: "this computer"
    var design by remember { mutableStateOf(savedCostDesign(context)) }
    val cards = remember(range, host) { mutableStateMapOf<CostCardDesign, CardState>() }
    var sharing by remember { mutableStateOf(false) }
    var failure by remember { mutableStateOf<String?>(null) }

    /** What the tab shows once every read it needs settled. */
    suspend fun settled(): CostShown? {
        fun of(now: Map<UsageActivityKey, UsageActivityEntry>): CostShown? {
            val fleetNow = fleet.state.value
            return costShown(now, fleetNow.machines, range, host) { fleetNow.demoMode || it.status == MachineLinkState.ONLINE }
        }
        return of(UsageActivityStore.entries.first { of(it)?.settled != false })
    }

    // One fetch per design at a time, shared by its preview and the Share button; a failed one is tried again.
    val fetches = remember(range, host) { mutableMapOf<CostCardDesign, Deferred<Pair<CardState, UsageSummary?>>>() }
    fun cardAsync(of: CostCardDesign): Deferred<Pair<CardState, UsageSummary?>> {
        fetches[of]?.takeIf { !it.isCompleted || cards[of] is CardState.Ready }?.let { return it }
        cards[of] = CardState.Loading
        return scope.async {
            val now = settled()
            val summary = now?.summary
            val next = if (summary == null) {
                CardState.Failed(YouShareFailure.Failed("Your usage could not be read"))
            } else {
                when (val result = fetchCostCard(context, fleet, now.targets, of, summary)) {
                    is YouCardResult.Image -> previewOf(result.bytes)?.let { CardState.Ready(result.bytes, it) }
                        ?: CardState.Failed(YouShareFailure.Failed("The card could not be read"))
                    is YouCardResult.Failure -> CardState.Failed(result.failure)
                }
            }
            cards[of] = next
            next to summary
        }.also { fetches[of] = it }
    }

    val tooOld = cards.values.any { (it as? CardState.Failed)?.failure == YouShareFailure.TooOld }
    val summary = shown?.summary
    val unread = shown?.settled == true && summary == null
    val empty = summary?.isEmpty == true
    val note = when {
        tooOld -> "Update Sheprd on $name to share this card."
        failure != null -> failure
        unread -> "Your usage could not be read. Pull to refresh the Cost tab and try again."
        empty -> "No token usage on $name in the last ${range.label} to share."
        else -> null
    }

    CardDesignPickerSheet(
        title = "Share on X",
        subtitle = "Your last ${range.label} of tokens on $name",
        onDismiss = onDismiss,
        options = CostCardDesign.entries.map { it.option() },
        selectedId = design.wire,
        onSelect = { id -> CostCardDesign.of(id)?.let { design = it } },
        preview = { option ->
            when (val card = CostCardDesign.of(option.id)?.let { cards[it] }) {
                is CardState.Ready -> CardPreview.Ready(card.image)
                is CardState.Failed -> CardPreview.Unavailable(
                    when (val why = card.failure) {
                        YouShareFailure.TooOld, YouShareFailure.ClassicOnly -> "Update Sheprd on $name to draw this card."
                        is YouShareFailure.Failed -> why.message
                    },
                )
                else -> CardPreview.Loading
            }
        },
        onPreviewNeeded = { option ->
            val of = CostCardDesign.of(option.id)
            if (of != null && cards[of] == null) cardAsync(of)
        },
        onShare = {
            if (sharing) return@CardDesignPickerSheet
            sharing = true
            failure = null
            val chosen = design
            saveCostDesign(context, chosen)
            scope.launch {
                try {
                    val (card, drawn) = cardAsync(chosen).await()
                    when (card) {
                        is CardState.Ready -> {
                            val text = CostFormat.shareText(drawn ?: return@launch, range)
                            when (val why = shareCardImage(context, card.bytes, "sheprd-cost-${range.wire}-${chosen.wire}.png", text)) {
                                null -> onDismiss()
                                is YouShareFailure.Failed -> failure = "Couldn't share: ${why.message}"
                                else -> Unit
                            }
                        }
                        is CardState.Failed -> when (val why = card.failure) {
                            is YouShareFailure.Failed -> failure = "Couldn't share: ${why.message}"
                            else -> Unit
                        }
                        CardState.Loading -> Unit
                    }
                } finally {
                    sharing = false
                }
            }
        },
        shareEnabled = shown != null && !tooOld && !empty && !unread,
        sharing = sharing,
        note = note,
        noteIsWarning = failure != null || unread,
    )
}
