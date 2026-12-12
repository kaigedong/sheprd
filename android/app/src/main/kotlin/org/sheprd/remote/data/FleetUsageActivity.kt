package org.sheprd.remote.data

import org.sheprd.model.CostCardDesign
import org.sheprd.model.DemoUsageSummary
import org.sheprd.model.DemoYouSummary
import org.sheprd.model.UsageCardJson
import org.sheprd.model.UsageRange
import org.sheprd.model.UsageSummary
import org.sheprd.model.YouCardDesign
import org.sheprd.model.YouRange
import org.sheprd.model.YouSummary

/** Reads [device]'s token and cost activity over [range], or the demo data in demo mode. */
suspend fun FleetController.loadUsageActivity(
    device: String,
    range: UsageRange,
    tzMinutes: Int,
    host: String?,
): Result<UsageSummary> = runCatching {
    if (state.value.demoMode) {
        return@runCatching DemoUsageSummary.forDevice(device, range, host) ?: UsageSummary(range = range.wire)
    }
    val (client, bearer) = sessionFor(device)
    client.usageActivity(bearer, range.wire, tzMinutes, host)
}

/** Reads your prompting habits on [device] over [range], optionally on one fleet [host], or the demo data in demo mode. */
suspend fun FleetController.loadUsageYou(device: String, range: YouRange, tzMinutes: Int, host: String? = null): Result<YouSummary> = runCatching {
    if (state.value.demoMode) {
        return@runCatching DemoYouSummary.forDevice(device, range, host = host) ?: YouSummary(range = range.wire, host = host)
    }
    val (client, bearer) = sessionFor(device)
    client.usageYou(bearer, range.wire, tzMinutes, host)
}

/** Asks [device] to draw [summary], as the phone shows it, on the You card in [design]; demo mode has no computer to ask. */
suspend fun FleetController.postUsageYouCard(device: String, design: YouCardDesign, summary: YouSummary): Result<ByteArray> =
    runCatching {
        val (client, bearer) = sessionFor(device)
        client.postUsageYouCard(bearer, design.wire, UsageCardJson.you(design, summary))
    }

/** Asks [device] to draw [summary], as the phone shows it, on the cost card in [design]; demo mode has no computer to ask. */
suspend fun FleetController.postUsageCostCard(device: String, design: CostCardDesign, summary: UsageSummary): Result<ByteArray> =
    runCatching {
        val (client, bearer) = sessionFor(device)
        client.postUsageCostCard(bearer, design.wire, UsageCardJson.cost(design, summary))
    }

/** Fetches the computer-drawn You card for [range] in [design] as PNG bytes; demo mode has no computer to ask. */
suspend fun FleetController.loadUsageYouCard(device: String, range: YouRange, tzMinutes: Int, design: YouCardDesign): Result<ByteArray> =
    runCatching {
        val (client, bearer) = sessionFor(device)
        client.usageYouCard(bearer, range.wire, tzMinutes, design.wire)
    }
