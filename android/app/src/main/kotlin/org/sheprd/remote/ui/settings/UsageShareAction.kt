package org.sheprd.remote.ui.settings

import android.content.Context
import android.graphics.BitmapFactory
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Share
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalContext
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.sheprd.model.YouCardDesign
import org.sheprd.model.YouRange
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.data.MachineLinkState
import org.sheprd.remote.data.MachineState
import org.sheprd.model.YouSummary
import org.sheprd.remote.ui.design.CardDesignOption
import org.sheprd.remote.ui.design.CardDesignPickerSheet
import org.sheprd.remote.ui.design.CardPreview

private const val PREFS = "sheprd_usage_share"
private const val DESIGN_KEY = "card_design"

/** The card look last shared, or Classic the first time. */
private fun savedDesign(context: Context): YouCardDesign =
    YouCardDesign.of(context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getString(DESIGN_KEY, null)) ?: YouCardDesign.DEFAULT

private fun saveDesign(context: Context, design: YouCardDesign) {
    context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit().putString(DESIGN_KEY, design.wire).apply()
}

private fun YouCardDesign.option() = CardDesignOption(wire, label, blurb, aspectRatio)

/**
 * The Usage top bar's Share on X button, on every tab: the cost card of what
 * the Cost or Tokens tab shows, or the You card of what the You tab shows
 * (Limits shares the You card too). Disabled while no computer is online to
 * draw the card.
 */
@Composable
fun UsageShareAction(fleet: FleetController, selection: UsageShareSelection) {
    val state by fleet.state.collectAsState()
    fun isOnline(machine: MachineState) = state.demoMode || machine.status == MachineLinkState.ONLINE
    val cost = selection.view.metric != null
    val you = youScope(state.machines, selection.youChoice, ::isOnline)
    val enabled = if (cost) state.machines.any(::isOnline) else you?.online == true
    var open by rememberSaveable { mutableStateOf(false) }
    IconButton(onClick = { open = true }, enabled = enabled) {
        Icon(Icons.Rounded.Share, contentDescription = "Share on X")
    }
    if (!open) return
    when {
        cost -> UsageCostShareSheet(fleet, selection.costRange, selection.costHost, onDismiss = { open = false })
        you != null -> UsageShareSheet(fleet = fleet, shown = you, range = selection.youRange, onDismiss = { open = false })
    }
}

/** A design's card: loading, its PNG and a smaller copy to preview, or why there is none. */
internal sealed interface CardState {
    data object Loading : CardState

    class Ready(val bytes: ByteArray, val image: ImageBitmap) : CardState

    data class Failed(val failure: YouShareFailure) : CardState
}

/** Decodes a card at half size: plenty for a preview, a quarter of the memory. */
internal suspend fun previewOf(bytes: ByteArray): ImageBitmap? = withContext(Dispatchers.Default) {
    BitmapFactory.decodeByteArray(bytes, 0, bytes.size, BitmapFactory.Options().apply { inSampleSize = 2 })?.asImageBitmap()
}

/**
 * The You card's share sheet for [shown]: one computer's summary or every computer's added up,
 * read afresh on open, and drawn exactly as the You tab shows it.
 */
@Composable
private fun UsageShareSheet(fleet: FleetController, shown: YouScope, range: YouRange, onDismiss: () -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val state by fleet.state.collectAsState()
    val entries by UsageYouStore.entries.collectAsState()
    val device = shown.device
    val computerName = shown.name
    val devices = state.machines.map { it.computer.device }
    val online = state.machines.filter { state.demoMode || it.status == MachineLinkState.ONLINE }.map { it.computer.device }
    val key = device?.let { UsageYouKey(it, range) }
    val entry = key?.let { entries[it] }
    val combined = if (shown.all) UsageYouStore.combined(entries, range, devices) else null
    var design by remember { mutableStateOf(savedDesign(context)) }
    val cards = remember(key, shown.all) { mutableStateMapOf<YouCardDesign, CardState>() }
    // The summary each ready card was drawn from: its post text is built from the same one, as
    // the You tab may read newer totals while the sheet is open.
    val drawnFrom = remember(key, shown.all) { mutableMapOf<YouCardDesign, YouSummary>() }
    var sharing by remember { mutableStateOf(false) }
    var failure by remember { mutableStateOf<String?>(null) }

    /** The summary the You tab shows now, or null when it could not be read. */
    fun current(): YouSummary? {
        val now = UsageYouStore.entries.value
        if (key == null) return UsageYouStore.combined(now, range, devices).summary
        return now[key]?.takeIf { it.error == null }?.summary
    }

    suspend fun read() {
        if (key == null) {
            UsageYouStore.loadCombined(fleet, range, devices, online)
        } else {
            UsageYouStore.load(fleet, key)
            UsageYouStore.entries.first { it[key]?.loading != true }
        }
    }

    // The card and its post text need the summary: read it afresh on every open, so both match
    // what is drawn now and a summary read empty earlier does not keep Share disabled.
    val refreshed = remember(key, shown.all) { CompletableDeferred<Unit>() }
    LaunchedEffect(key, shown.all) {
        read()
        refreshed.complete(Unit)
    }

    // One fetch per design at a time, shared by its preview and the Share button; a failed one is tried again.
    val fetches = remember(key, shown.all) { mutableMapOf<YouCardDesign, Deferred<CardState>>() }
    fun cardAsync(of: YouCardDesign): Deferred<CardState> {
        fetches[of]?.takeIf { !it.isCompleted || cards[of] is CardState.Ready }?.let { return it }
        cards[of] = CardState.Loading
        return scope.async {
            refreshed.await()
            val summary = current()
            val next = if (summary == null) {
                CardState.Failed(YouShareFailure.Failed("Your usage could not be read"))
            } else {
                val targets = device?.let(::listOf) ?: online
                when (val result = fetchYouCard(context, fleet, targets, single = device != null, range, of, summary)) {
                    is YouCardResult.Image -> previewOf(result.bytes)?.let {
                        drawnFrom[of] = summary
                        CardState.Ready(result.bytes, it)
                    }
                        ?: CardState.Failed(YouShareFailure.Failed("The card could not be read"))
                    is YouCardResult.Failure -> CardState.Failed(result.failure)
                }
            }
            cards[of] = next
            next
        }.also { fetches[of] = it }
    }

    val tooOld = entry?.tooOld == true || cards.values.any { (it as? CardState.Failed)?.failure == YouShareFailure.TooOld }
    val empty = (if (shown.all) combined?.summary else entry?.summary)?.isEmpty == true
    val note = when {
        tooOld -> "Update Sheprd on $computerName to share your usage."
        failure != null -> failure
        empty -> "No prompts on $computerName in the last ${range.label} to share."
        entry?.error != null && entry.summary == null -> entry.error
        else -> null
    }

    CardDesignPickerSheet(
        title = "Share on X",
        subtitle = "Your last ${range.label} on $computerName",
        onDismiss = onDismiss,
        options = YouCardDesign.entries.map { it.option() },
        selectedId = design.wire,
        onSelect = { id -> YouCardDesign.of(id)?.let { design = it } },
        preview = { option ->
            when (val card = YouCardDesign.of(option.id)?.let { cards[it] }) {
                is CardState.Ready -> CardPreview.Ready(card.image)
                is CardState.Failed -> CardPreview.Unavailable(
                    when (val why = card.failure) {
                        YouShareFailure.TooOld -> "Update Sheprd on $computerName to draw this card."
                        YouShareFailure.ClassicOnly -> "Update Sheprd on $computerName to share the ${option.name} card."
                        is YouShareFailure.Failed -> why.message
                    },
                )
                else -> CardPreview.Loading
            }
        },
        onPreviewNeeded = { option ->
            val of = YouCardDesign.of(option.id)
            if (of != null && cards[of] == null) cardAsync(of)
        },
        onShare = {
            if (sharing) return@CardDesignPickerSheet
            sharing = true
            failure = null
            val chosen = design
            saveDesign(context, chosen)
            scope.launch {
                try {
                    refreshed.await()
                    if (current() == null) {
                        // The read on open failed: try once more rather than post older totals,
                        // and draw the card again from what is read.
                        read()
                        fetches.remove(chosen)
                    }
                    if (current() == null) {
                        failure = "Couldn't share: your usage could not be read."
                        return@launch
                    }
                    when (val card = cardAsync(chosen).await()) {
                        is CardState.Ready -> {
                            val drawn = drawnFrom[chosen]
                            if (drawn == null) {
                                failure = "Couldn't share: the card's totals were lost. Try again."
                                return@launch
                            }
                            when (val why = shareYouCard(context, card.bytes, range, chosen, drawn)) {
                                null -> onDismiss()
                                YouShareFailure.TooOld, YouShareFailure.ClassicOnly -> Unit
                                is YouShareFailure.Failed -> failure = "Couldn't share: ${why.message}"
                            }
                        }
                        is CardState.Failed -> when (val why = card.failure) {
                            is YouShareFailure.Failed -> failure = "Couldn't share: ${why.message}"
                            YouShareFailure.ClassicOnly -> failure = "Update Sheprd on $computerName to share the ${chosen.label} card."
                            YouShareFailure.TooOld -> Unit
                        }
                        CardState.Loading -> Unit
                    }
                } finally {
                    sharing = false
                }
            }
        },
        shareEnabled = !tooOld && !empty && (cards[design] as? CardState.Failed)?.failure != YouShareFailure.ClassicOnly,
        sharing = sharing,
        note = note,
        noteIsWarning = failure != null || (entry?.error != null && entry.summary == null),
    )
}
