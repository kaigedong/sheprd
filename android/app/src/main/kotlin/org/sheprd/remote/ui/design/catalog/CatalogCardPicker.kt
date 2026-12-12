package org.sheprd.remote.ui.design.catalog

import android.graphics.BitmapFactory
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalContext
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import org.sheprd.model.CostCardDesign
import org.sheprd.model.YouCardDesign
import org.sheprd.remote.ui.design.Tokens
import org.sheprd.remote.ui.settings.ComputerPicker
import org.sheprd.remote.ui.settings.NoticeCard
import org.sheprd.remote.ui.settings.UsageShareSelection
import org.sheprd.remote.ui.settings.demoCostCard
import org.sheprd.remote.ui.settings.option
import org.sheprd.remote.ui.design.CardDesignOption
import org.sheprd.remote.ui.design.CardDesignPicker
import org.sheprd.remote.ui.design.CardPreview
import org.sheprd.remote.ui.settings.demoYouCard

/**
 * The card design picker with the bundled sample cards: Grid stands for a
 * computer too old to draw it, and Share shows its progress for a moment.
 */
@Composable
internal fun CardDesignPickerSample() {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val previews = remember { mutableStateMapOf<String, CardPreview>() }
    var selected by remember { mutableStateOf(YouCardDesign.DEFAULT.wire) }
    var sharing by remember { mutableStateOf(false) }
    SheetMock("Share on X") {
        CardDesignPicker(
            options = YouCardDesign.entries.map { CardDesignOption(it.wire, it.label, it.blurb, it.aspectRatio) },
            selectedId = selected,
            onSelect = { selected = it },
            preview = { previews[it.id] ?: CardPreview.Loading },
            onPreviewNeeded = { option ->
                val design = YouCardDesign.of(option.id) ?: return@CardDesignPicker
                if (previews.containsKey(option.id)) return@CardDesignPicker
                if (design == YouCardDesign.GRID) {
                    previews[option.id] = CardPreview.Unavailable("Update Sheprd on studio to draw this card.")
                    return@CardDesignPicker
                }
                previews[option.id] = CardPreview.Loading
                scope.launch {
                    val bytes = demoYouCard(context, design)
                    val image = withContext(Dispatchers.Default) {
                        BitmapFactory.decodeByteArray(bytes, 0, bytes.size, BitmapFactory.Options().apply { inSampleSize = 2 })?.asImageBitmap()
                    }
                    previews[option.id] = image?.let { CardPreview.Ready(it) } ?: CardPreview.Unavailable("The card could not be read")
                }
            },
            onShare = {
                sharing = true
                scope.launch {
                    delay(1_500)
                    sharing = false
                }
            },
            shareEnabled = selected != YouCardDesign.GRID.wire,
            sharing = sharing,
            note = if (selected == YouCardDesign.GRID.wire) "Update Sheprd on studio to share this card." else null,
        )
    }
}

/**
 * The cost card picker with the bundled sample cost cards (Classic and Receipt), as the Cost and
 * Tokens tabs share them; Share shows its progress for a moment.
 */
@Composable
internal fun CostCardPickerSample() {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val previews = remember { mutableStateMapOf<String, CardPreview>() }
    var selected by remember { mutableStateOf(CostCardDesign.DEFAULT.wire) }
    var sharing by remember { mutableStateOf(false) }
    SheetMock("Share on X") {
        CardDesignPicker(
            options = CostCardDesign.entries.map { it.option() },
            selectedId = selected,
            onSelect = { selected = it },
            preview = { previews[it.id] ?: CardPreview.Loading },
            onPreviewNeeded = { option ->
                val design = CostCardDesign.of(option.id) ?: return@CardDesignPicker
                if (previews.containsKey(option.id)) return@CardDesignPicker
                previews[option.id] = CardPreview.Loading
                scope.launch {
                    val bytes = demoCostCard(context, design)
                    val image = withContext(Dispatchers.Default) {
                        BitmapFactory.decodeByteArray(bytes, 0, bytes.size, BitmapFactory.Options().apply { inSampleSize = 2 })?.asImageBitmap()
                    }
                    previews[option.id] = image?.let { CardPreview.Ready(it) } ?: CardPreview.Unavailable("The card could not be read")
                }
            },
            onShare = {
                sharing = true
                scope.launch {
                    delay(1_500)
                    sharing = false
                }
            },
            sharing = sharing,
        )
    }
}

/** The You tab's computer picker, All computers first and chosen, over the note when some computers are not counted. */
@Composable
internal fun AllComputersSample() {
    var device by remember { mutableStateOf<String?>(null) }
    Column(verticalArrangement = Arrangement.spacedBy(Tokens.Space.m)) {
        ComputerPicker(
            computers = listOf(Triple("studio", "studio", true), Triple("laptop", "laptop", true), Triple("mini", "mini", false)),
            device = device,
            onDevice = { device = it.takeIf { id -> id != UsageShareSelection.ALL_COMPUTERS } },
        )
        if (device == null) {
            NoticeCard("Counting 2 of 3 computers; the others are offline, out of date, or could not be read.", isWarning = true)
        }
    }
}
