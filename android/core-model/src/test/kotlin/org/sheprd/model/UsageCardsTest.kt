package org.sheprd.model

import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class UsageCardsTest {
    @Test
    fun youSummaryReadsHostAndHosts() {
        val now = SheprdJson.decodeFromString<YouSummary>(
            """{"range":"7d","host":"h1","hosts":[{"id":"h1","label":"studio","prompts":12}]}""",
        )
        assertEquals("h1", now.host)
        assertEquals(listOf(YouHost("h1", "studio", 12L)), now.hosts)
        // An older computer sends neither: no machine list at all, not an empty one.
        val older = SheprdJson.decodeFromString<YouSummary>("""{"range":"7d"}""")
        assertNull(older.host)
        assertNull(older.hosts)
    }

    @Test
    fun youCardBodyRoundTripsInSnakeCase() {
        val summary = DemoYouSummary.forDevice(DemoData.studio.device, YouRange.MONTH, nowMs = 1_800_000_000_000L)!!
            .copy(hosts = listOf(YouHost("h1", "studio", 5L)))
        val body = UsageCardJson.you(YouCardDesign.RECEIPT, summary)
        val obj = SheprdJson.parseToJsonElement(body).jsonObject
        assertEquals("receipt", obj["design"]?.jsonPrimitive?.content)
        val sent = obj["summary"]!!.jsonObject
        for (key in listOf("history_since", "median_words", "range", "offset", "daily", "streak", "hosts")) {
            assertTrue("missing $key", key in sent)
        }
        assertTrue("phone_prompts" in sent["totals"]!!.jsonObject)
        assertTrue("pointer_meters" in sent["app"]!!.jsonObject)
        // A null is left out, as the computer reads a missing field as none.
        assertFalse("host" in sent)
        assertEquals(summary, SheprdJson.decodeFromString<YouCardRequest>(body).summary)
    }

    @Test
    fun youCardBodyWritesDefaultsToo() {
        val sent = SheprdJson.parseToJsonElement(UsageCardJson.you(YouCardDesign.CLASSIC, YouSummary())).jsonObject["summary"] as JsonObject
        assertEquals(YouRange.DEFAULT.wire, sent["range"]?.jsonPrimitive?.content)
        assertTrue("totals" in sent)
    }

    @Test
    fun costCardBodyRoundTripsInSnakeCase() {
        val summary = DemoUsageSummary.forDevice(DemoData.studio.device, UsageRange.MONTH, null, nowMs = 1_800_000_000_000L)!!
        val body = UsageCardJson.cost(CostCardDesign.CLASSIC, summary)
        val obj = SheprdJson.parseToJsonElement(body).jsonObject
        assertEquals("classic", obj["design"]?.jsonPrimitive?.content)
        val totals = obj["summary"]!!.jsonObject["totals"]!!.jsonObject
        assertTrue("fast_cost" in totals)
        assertTrue("cache_write_5m" in totals["tokens"]!!.jsonObject)
        assertTrue("cache_write" in totals["cost"]!!.jsonObject)
        assertEquals(summary, SheprdJson.decodeFromString<CostCardRequest>(body).summary)
    }

    @Test
    fun costCardDesigns() {
        assertEquals(listOf("classic", "receipt"), CostCardDesign.entries.map { it.wire })
        assertEquals(1200 to 675, CostCardDesign.CLASSIC.width to CostCardDesign.CLASSIC.height)
        assertEquals(1080 to 1350, CostCardDesign.RECEIPT.width to CostCardDesign.RECEIPT.height)
        assertEquals(CostCardDesign.RECEIPT, CostCardDesign.of("receipt"))
        assertNull(CostCardDesign.of("story"))
    }

    @Test
    fun costShareText() {
        val summary = UsageSummary(
            totals = UsageTotals(processed = 182_000_000L, cost = UsageCostBreakdown(output = 1_234.4), sessions = 412L),
            models = listOf(
                UsageShare("gpt-5.5-codex", tokens = 9_000_000L, cost = 100.0),
                UsageShare("claude-opus-5-5", tokens = 5_000_000L, cost = 1_000.0),
            ),
        )
        assertEquals(
            "My last 30 days with Sheprd: \$1,234 of tokens (182M) across 412 sessions, mostly Claude Opus 5.5. https://sheprd.org",
            CostFormat.shareText(summary, UsageRange.MONTH),
        )
        val small = UsageSummary(totals = UsageTotals(processed = 950L, cost = UsageCostBreakdown(input = 3.5), sessions = 1L))
        assertEquals("My week with Sheprd: \$3.50 of tokens (950) across 1 session. https://sheprd.org", CostFormat.shareText(small, UsageRange.WEEK))
    }

    @Test
    fun modelNamesForPeople() {
        assertEquals("Claude Opus 5.5", CostFormat.modelName("claude-opus-5-5"))
        assertEquals("GPT 5.5 Codex", CostFormat.modelName("gpt-5.5-codex"))
        assertEquals("Gemini 3 Pro", CostFormat.modelName("gemini-3-pro"))
        assertEquals("", CostFormat.modelName(""))
    }
}
