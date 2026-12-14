package org.sheprd.remote.ui.workspaces

import android.app.Application
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.Surface
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.assertHasClickAction
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import org.sheprd.model.AppAppearance
import org.sheprd.model.DemoData
import org.sheprd.model.WorkspaceKey
import org.sheprd.remote.data.AppRepository
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.ui.chat.component.composeRule
import org.sheprd.remote.ui.chat.component.declared
import org.sheprd.remote.ui.chat.component.shoot
import org.sheprd.remote.ui.theme.SheprdTheme

@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(application = Application::class, sdk = [35], qualifiers = "w360dp-h890dp-xhdpi")
class WorkspaceDetailTests {
    private val compose = composeRule()
    @get:Rule val rules = compose.declared()

    @Test fun browserPullChangesAndRelatedWorktreesHaveSeparateActions() {
        val context = compose.activity.application
        val fleet = FleetController(context, AppRepository(context)).apply { startDemo() }
        val key = WorkspaceKey(DemoData.studio.device, "w1")
        var opened: WorkspaceKey? = null
        var changes: WorkspaceKey? = null
        compose.setContent {
            SheprdTheme(appearance = AppAppearance.LIGHT) {
                Surface(Modifier.fillMaxSize()) {
                    WorkspaceDetailScreen(
                        fleet = fleet, key = key, onOpenWorkspace = { opened = it }, onOpenChanges = { changes = it },
                        onBack = {}, onOpenChat = { _, _ -> }, onOpenTerm = { _, _ -> }, onOpenPull = {},
                        onNewWorkspace = { _, _ -> }, onOpenAutomations = {}, onOpenIssue = {}, onOpenFiles = {},
                        onOpenComputer = {}, onFilterLabel = {},
                    )
                }
            }
        }
        compose.onNodeWithText("Pull request #412").assertIsDisplayed().assertHasClickAction()
        compose.onNodeWithText("Changes").performClick()
        assertEquals(key, changes)
        compose.shoot("workspace-detail")
        // The sheet runs in a separate window. Advance its opening animation explicitly.
        compose.mainClock.autoAdvance = false
        compose.onNodeWithContentDescription("Worktrees").performClick()
        compose.mainClock.advanceTimeByFrame()
        compose.waitForIdle()
        repeat(10) {
            compose.mainClock.advanceTimeBy(100)
            compose.waitForIdle()
        }
        compose.onNodeWithText("New worktree").assertIsDisplayed()
        compose.onNodeWithText("chart legend").performClick()
        assertEquals(key.copy(workspace = "w4"), opened)
    }
}
