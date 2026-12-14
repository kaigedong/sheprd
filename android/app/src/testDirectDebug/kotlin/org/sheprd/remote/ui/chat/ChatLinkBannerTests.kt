package org.sheprd.remote.ui.chat

import android.app.Application
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.test.onNodeWithText
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.sheprd.remote.data.MachineLinkState
import org.sheprd.remote.ui.chat.component.composeRule
import org.sheprd.remote.ui.chat.component.declared

@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class, sdk = [35])
class ChatLinkBannerTests {
    private val compose = composeRule()
    @get:Rule val rules = compose.declared()

    @Test
    fun offlineContinuesTheDelayAndRecoveryResetsIt() {
        val link = mutableStateOf(MachineLinkState.CONNECTING)
        val clock = compose.mainClock
        clock.autoAdvance = false
        compose.setContent { ChatLinkBanner(link.value, "Studio") {} }
        fun banner() = compose.onNodeWithText("Reconnecting to Studio…")

        clock.advanceTimeBy(800)
        banner().assertDoesNotExist()
        link.value = MachineLinkState.OFFLINE
        clock.advanceTimeBy(672)
        banner().assertDoesNotExist()
        clock.advanceTimeBy(128)
        banner().assertExists()

        link.value = MachineLinkState.ONLINE
        clock.advanceTimeBy(600)
        banner().assertDoesNotExist()
        link.value = MachineLinkState.OFFLINE
        clock.advanceTimeByFrame()
        compose.waitForIdle()
        clock.advanceTimeBy(1472)
        banner().assertDoesNotExist()
        clock.advanceTimeBy(128)
        banner().assertExists()
    }
}
