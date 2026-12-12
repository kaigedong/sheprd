package org.sheprd.remote.ui.settings

import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import androidx.annotation.RawRes
import androidx.core.content.FileProvider
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.sheprd.model.YouCardDesign
import org.sheprd.model.YouFormat
import org.sheprd.model.YouRange
import org.sheprd.model.YouSummary
import org.sheprd.remote.R
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.data.loadUsageYouCard
import org.sheprd.remote.data.postUsageYouCard
import org.sheprd.remote.net.CardDesignNotDrawnException
import org.sheprd.remote.net.RemoteStatusException
import java.io.File

private const val X_PACKAGE = "com.twitter.android"

/** Why sharing a usage card (You or cost) did not open a share target. */
internal sealed interface YouShareFailure {
    /** The computer predates the card's endpoint (HTTP 404, or 405 for a post). */
    data object TooOld : YouShareFailure

    /** The computer's Sheprd draws only the Classic card, so other designs need an update there. */
    data object ClassicOnly : YouShareFailure

    data class Failed(val message: String) : YouShareFailure
}

/** A card's PNG, or why it could not be had. */
internal sealed interface YouCardResult {
    class Image(val bytes: ByteArray) : YouCardResult

    data class Failure(val failure: YouShareFailure) : YouCardResult
}

/** The bundled sample card shown and shared for [design] in demo mode. */
@RawRes
private fun demoCard(design: YouCardDesign): Int = when (design) {
    YouCardDesign.CLASSIC -> R.raw.you_card_demo_classic
    YouCardDesign.RECEIPT -> R.raw.you_card_demo_receipt
    YouCardDesign.STORY -> R.raw.you_card_demo_story
    YouCardDesign.GRID -> R.raw.you_card_demo_grid
}

/** Reads the bundled sample card for [design]. */
internal suspend fun demoYouCard(context: Context, design: YouCardDesign): ByteArray =
    withContext(Dispatchers.IO) { context.resources.openRawResource(demoCard(design)).use { it.readBytes() } }

/** What asking the computers to draw a posted card came to. */
internal sealed interface PostedCard {
    class Image(val bytes: ByteArray) : PostedCard

    /** Every computer asked predates the posted card (HTTP 404 or 405). */
    data object NotThere : PostedCard

    data class Failure(val failure: YouShareFailure) : PostedCard
}

/**
 * Asks [targets] in order to draw a posted card with [post] until one does: a computer from
 * before the posted card (404, 405) or one that can't be reached hands over to the next.
 */
internal suspend fun postToFirst(targets: List<String>, post: suspend (device: String) -> Result<ByteArray>): PostedCard {
    var failure: YouShareFailure? = null
    for (device in targets) {
        val result = post(device)
        val error = result.exceptionOrNull() ?: return PostedCard.Image(result.getOrThrow())
        when {
            error is CancellationException -> throw error
            error is CardDesignNotDrawnException -> return PostedCard.Failure(YouShareFailure.ClassicOnly)
            error is RemoteStatusException && error.statusCode in NOT_THERE -> Unit
            else -> failure = YouShareFailure.Failed(error.message ?: "Could not get the card")
        }
    }
    return failure?.let(PostedCard::Failure) ?: PostedCard.NotThere
}

/** The answers of a computer from before an endpoint: not found, or not allowed (only GET there). */
private val NOT_THERE = setOf(404, 405)

/**
 * The You card of [summary], exactly as the phone shows it, in [design]: posted to the first of
 * [targets] that draws it, or the bundled sample in demo mode. A [single] computer from before
 * the post draws its own summary for [range] instead, as it always did.
 */
internal suspend fun fetchYouCard(
    context: Context,
    fleet: FleetController,
    targets: List<String>,
    single: Boolean,
    range: YouRange,
    design: YouCardDesign,
    summary: YouSummary,
): YouCardResult {
    if (fleet.state.value.demoMode) return YouCardResult.Image(demoYouCard(context, design))
    return when (val posted = postToFirst(targets) { fleet.postUsageYouCard(it, design, summary) }) {
        is PostedCard.Image -> YouCardResult.Image(posted.bytes)
        is PostedCard.Failure -> YouCardResult.Failure(posted.failure)
        PostedCard.NotThere -> targets.singleOrNull()?.takeIf { single }?.let { fetchDrawnYouCard(fleet, it, range, design) }
            ?: YouCardResult.Failure(YouShareFailure.TooOld)
    }
}

/** The card [device] draws of its own summary for [range] (`GET`), for computers from before the post. */
private suspend fun fetchDrawnYouCard(fleet: FleetController, device: String, range: YouRange, design: YouCardDesign): YouCardResult = try {
    YouCardResult.Image(fleet.loadUsageYouCard(device, range, phoneUtcOffsetMinutes(), design).getOrThrow())
} catch (e: CancellationException) {
    throw e
} catch (_: CardDesignNotDrawnException) {
    YouCardResult.Failure(YouShareFailure.ClassicOnly)
} catch (e: RemoteStatusException) {
    YouCardResult.Failure(if (e.statusCode == 404) YouShareFailure.TooOld else YouShareFailure.Failed(e.message ?: "Could not get the card"))
} catch (e: Exception) {
    YouCardResult.Failure(YouShareFailure.Failed(e.message ?: "Could not get the card"))
}

/** Shares the You card [bytes] with the post text for [summary]; null once a target opened. */
internal suspend fun shareYouCard(
    context: Context,
    bytes: ByteArray,
    range: YouRange,
    design: YouCardDesign,
    summary: YouSummary,
): YouShareFailure? = shareCardImage(context, bytes, "sheprd-you-${range.wire}-${design.wire}.png", YouFormat.shareText(summary, range))

/**
 * Writes the card [bytes] to the shared cache folder as [fileName] and hands them, with the post
 * [text], to X when installed, otherwise to the system share sheet. Returns null once a target opened.
 */
internal suspend fun shareCardImage(context: Context, bytes: ByteArray, fileName: String, text: String): YouShareFailure? {
    val file = try {
        withContext(Dispatchers.IO) {
            val dir = File(context.cacheDir, "shared").apply { mkdirs() }
            File(dir, fileName).apply { writeBytes(bytes) }
        }
    } catch (e: CancellationException) {
        throw e
    } catch (e: Exception) {
        return YouShareFailure.Failed("Could not save the card: ${e.message ?: "storage error"}")
    }
    val uri = FileProvider.getUriForFile(context, "${context.packageName}.files", file)
    val send = Intent(Intent.ACTION_SEND).apply {
        type = "image/png"
        putExtra(Intent.EXTRA_STREAM, uri)
        putExtra(Intent.EXTRA_TEXT, text)
        clipData = ClipData.newRawUri("", uri)
        addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
    }
    if (isInstalled(context, X_PACKAGE)) {
        try {
            context.startActivity(Intent(send).setPackage(X_PACKAGE))
            return null
        } catch (_: ActivityNotFoundException) {
            // X is installed but does not take images this way; fall back to the share sheet.
        }
    }
    return try {
        context.startActivity(Intent.createChooser(send, "Share on X"))
        null
    } catch (e: ActivityNotFoundException) {
        YouShareFailure.Failed("No app can share the card")
    }
}

private fun isInstalled(context: Context, packageName: String): Boolean = try {
    context.packageManager.getPackageInfo(packageName, 0)
    true
} catch (_: PackageManager.NameNotFoundException) {
    false
}
