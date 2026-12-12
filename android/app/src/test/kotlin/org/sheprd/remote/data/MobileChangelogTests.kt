package org.sheprd.remote.data

import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Test

class MobileChangelogTests {
    private val beta = """{"builds":10,"changes":[{"kind":"Fixed","text":"Latest"},{"kind":"New","text":"Earlier"}]}"""
    private val stable = """{"version":"20261211.550","build":"550","date":"2026-12-11","changes":[]}"""

    @Test
    fun mergedBetasAndReleaseOrder() {
        val releases = MobileChangelog.decode("[$beta,$stable]".encodeToByteArray())
        assertEquals(listOf("beta", "20261211.550"), releases.map { it.id })
        assertEquals(10, releases.first().builds)
        assertEquals(listOf("Latest", "Earlier"), releases.first().changes.map { it.text })
        assertEquals("550", releases.last().build)
        assertEquals("20261211.550", MobileChangelog.decode("[$stable]".encodeToByteArray()).single().id)
        assertEquals("beta", MobileChangelog.decode("[$beta]".encodeToByteArray()).single().id)
    }

    @Test
    fun verifyBeforeDecodingDownloadedOrCachedNotes() {
        val bytes = ByteArray(64) + "[$beta]".encodeToByteArray()
        for (reply in listOf("""{"ok":{"verified":false}}""", """{"error":{"kind":"unavailable"}}""")) {
            assertThrows(IllegalArgumentException::class.java) { MobileChangelog.verified(bytes) { reply } }
        }
        val releases = MobileChangelog.verified(bytes) { request ->
            val json = org.sheprd.model.SheprdJson.parseToJsonElement(request).jsonObject
            assertEquals("verify_changelog", json["call"]?.jsonPrimitive?.content)
            assertEquals("android", json["platform"]?.jsonPrimitive?.content)
            assertEquals(java.util.Base64.getUrlEncoder().withoutPadding().encodeToString(bytes),
                json["file"]?.jsonPrimitive?.content)
            """{"ok":{"verified":true}}"""
        }
        assertEquals(10, releases.single().builds)
    }

    @Test
    fun invalidHistoryCannotReplaceCachedNotes() {
        for (body in listOf("[]", "[$stable,$beta]", "[$beta,$beta]", "[$stable,$stable]",
            """[{"builds":0,"changes":[]}]""", """[{"changes":[]}]""")) {
            assertThrows(IllegalArgumentException::class.java) { MobileChangelog.decode(body.encodeToByteArray()) }
        }
        assertThrows(IllegalArgumentException::class.java) { MobileChangelog.decode(ByteArray(512 * 1024 + 1)) }
    }

    @Test
    fun installedBuildStaysLabelledAfterItsBetasArePromoted() {
        val both = MobileChangelog.decode("[$beta,$stable]".encodeToByteArray())
        val promoted = MobileChangelog.decode("[$stable]".encodeToByteArray())
        assertEquals(InstalledLabel.BETA, MobileChangelog.installedLabel(both, "20261210.540"))
        assertEquals(InstalledLabel.ALONE, MobileChangelog.installedLabel(promoted, "20261210.540"))
        assertEquals(InstalledLabel.NONE, MobileChangelog.installedLabel(both, "20261211.550"))
        assertEquals(InstalledLabel.NONE, MobileChangelog.installedLabel(promoted, "20261211.550"))
        assertEquals(InstalledLabel.NONE, MobileChangelog.installedLabel(emptyList(), "20261210.540"))
    }
}
