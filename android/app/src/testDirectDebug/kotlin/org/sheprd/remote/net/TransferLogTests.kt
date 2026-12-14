package org.sheprd.remote.net

import android.app.Application
import android.content.Context
import java.time.LocalDate
import kotlinx.coroutines.test.runTest
import okhttp3.OkHttpClient
import okhttp3.Request
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.sheprd.model.LiveEvent

@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class, sdk = [35])
class TransferLogTests {
    @Test fun totalsSurviveRestartSeparateNetworksAndExpireWithoutContent() = runTest {
        val app = RuntimeEnvironment.getApplication()
        val prefs = app.getSharedPreferences("payload_bytes", Context.MODE_PRIVATE)
        val day = LocalDate.now()
        prefs.edit().putLong("${day.minusDays(7)} CELL changes", 12).apply()
        val event = LiveEvent.ChatChanges("private-pane", emptyList())
        val log = TransferLog(app, this)
        log.network = TransferLog.Transport.CELL
        log.received(event, 40)
        log.received(event, 2)
        log.network = TransferLog.Transport.WIFI
        log.received(event, 5)
        val call = OkHttpClient().newCall(Request.Builder().url("https://example.org/private").build())
        log.requestBodyEnd(call, 20)
        log.responseBodyEnd(call, 50)
        testScheduler.advanceUntilIdle()
        assertEquals(42L, prefs.getLong("$day CELL changes", 0))
        val reopened = TransferLog(app, this)
        reopened.network = TransferLog.Transport.CELL
        reopened.received(event, 3)
        reopened.report()
        testScheduler.runCurrent()
        assertEquals(mapOf(
            "$day CELL changes" to 45L, "$day WIFI changes" to 5L,
            "$day WIFI http_tx" to 20L, "$day WIFI http_rx" to 50L,
        ), prefs.all)
        assertFalse(org.robolectric.shadows.ShadowLog.getLogsForTag("SheprdTraffic").any { "private" in it.msg })
    }
}
