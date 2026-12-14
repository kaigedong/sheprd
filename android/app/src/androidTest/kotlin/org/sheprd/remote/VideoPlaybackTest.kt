package org.sheprd.remote

import android.os.SystemClock
import android.view.ViewGroup
import android.widget.VideoView
import androidx.core.view.descendants
import androidx.test.core.app.ActivityScenario
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.sheprd.model.Entry
import org.sheprd.model.EntryKind
import org.sheprd.remote.ui.chat.ChatListItem
import org.sheprd.remote.ui.chat.flattenChatTurns
import org.sheprd.remote.ui.components.VideoActivity
import org.sheprd.remote.ui.components.openLocalFile
import org.sheprd.remote.ui.settings.ReplayEncoder

class VideoPlaybackTest {
    @Test fun chatMoviePlaysAndSeeksBetweenKeyframes() {
        val rows = flattenChatTurns(
            listOf(
                Entry(1, EntryKind.User("Make a video")),
                Entry(2, EntryKind.Agent("[Watch](</Movies/short demo.mp4>)\n\nA short clip.")),
            ),
            promptsOnly = false,
        )
        val video = rows.filterIsInstance<ChatListItem.MarkdownRow>().mapNotNull { it.video }.single()
        assertEquals("short demo.mp4", video.name)

        val instrumentation = InstrumentationRegistry.getInstrumentation()
        val context = instrumentation.targetContext
        val cover = context.resources.openRawResource(R.raw.you_card_demo_replay).use { it.readBytes() }
        val file = File.createTempFile("clip", ".mp4", context.cacheDir)
        try {
            ReplayEncoder.encode(file, frame = { cover }, checkActive = {})
            ActivityScenario.launch(MainActivity::class.java).use { scenario ->
                val monitor = instrumentation.addMonitor(VideoActivity::class.java.name, null, false)
                scenario.onActivity { assertTrue(openLocalFile(it, file, video.name)) }
                val activity = requireNotNull(instrumentation.waitForMonitorWithTimeout(monitor, 10_000))
                try {
                    lateinit var player: VideoView
                    instrumentation.runOnMainSync {
                        player = (activity.window.decorView as ViewGroup).descendants.filterIsInstance<VideoView>().single()
                    }
                    val deadline = SystemClock.elapsedRealtime() + 10_000
                    var started = false
                    while (!started && SystemClock.elapsedRealtime() < deadline) {
                        instrumentation.runOnMainSync { started = player.isPlaying && player.currentPosition > 0 }
                        if (!started) Thread.sleep(50)
                    }
                    assertTrue("Playback did not start", started)
                    // The encoder puts a keyframe every second. Wait for actual
                    // playback, since a pending seek can echo the requested time.
                    instrumentation.runOnMainSync { player.seekTo(2750) }
                    Thread.sleep(350)
                    instrumentation.runOnMainSync {
                        assertTrue("Resumed at ${player.currentPosition} ms", player.currentPosition >= 2700)
                    }
                } finally {
                    instrumentation.runOnMainSync { activity.finish() }
                }
            }
        } finally {
            file.delete()
        }
    }
}
