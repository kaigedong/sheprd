package org.sheprd.remote.ui.chat

import android.app.Application
import androidx.compose.foundation.layout.Column
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.FilterList
import androidx.compose.material.icons.filled.Layers
import androidx.compose.material.icons.filled.Tune
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.Surface
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.assertHasNoClickAction
import androidx.compose.ui.test.assertHeightIsAtLeast
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import org.sheprd.model.AppAppearance
import org.sheprd.model.Home
import org.sheprd.remote.ui.chat.component.composeRule
import org.sheprd.remote.ui.chat.component.declared
import org.sheprd.remote.ui.chat.component.shoot
import org.sheprd.remote.ui.design.Tokens
import org.sheprd.remote.ui.theme.SheprdTheme

@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(application = Application::class, sdk = [35], qualifiers = "w360dp-h720dp-xhdpi")
class ChatTopBarTests {
    private val compose = composeRule()
    @get:Rule val rules = compose.declared()

    @Test fun promptAndWorkspaceAreSeparateTargets() {
        val title = "Ensure your changes and screenshots appear in the PR description"
        val workspace = Home.Workspace("w1", "This is totally not what I expect when opening the chat", cwd = "/project")
        var opened: Home.Workspace? = null
        var expanded by mutableStateOf(false)
        var appearance by mutableStateOf(AppAppearance.LIGHT)
        compose.setContent {
            SheprdTheme(appearance = appearance) {
                Surface {
                    Column {
                        ChatTopBar(
                            title = title, promptOpen = expanded, onTogglePrompt = { expanded = !expanded },
                            answering = false, running = 0, workspace = workspace,
                            onOpenWorkspace = { opened = it }, onBack = {},
                        ) {
                            for (icon in listOf(Icons.Default.FilterList, Icons.Default.Layers, Icons.Default.Tune)) {
                                IconButton(onClick = {}) { Icon(icon, contentDescription = null) }
                            }
                        }
                    }
                }
            }
        }
        val prompt = compose.onNodeWithText(title)
        val link = compose.onNodeWithText(workspace.label)
        compose.onNodeWithText("Workspace").assertIsDisplayed()
        prompt.assertHeightIsAtLeast(Tokens.Size.tapTargetAndroid)
        link.assertHeightIsAtLeast(Tokens.Size.tapTargetAndroid)
        compose.shoot("chat-workspace")
        appearance = AppAppearance.DARK
        compose.shoot("chat-workspace-dark")
        prompt.performClick()
        assertEquals(true, expanded)
        assertNull(opened)
        prompt.performClick()
        link.performClick()
        assertEquals(workspace, opened)
        assertEquals(false, expanded)
    }

    @Test fun namedChatWithoutWorkspaceHasNoNavigationLink() {
        compose.setContent {
            SheprdTheme(appearance = AppAppearance.DARK) {
                Column {
                    ChatTopBar(
                        title = "Review", promptOpen = null, onTogglePrompt = {},
                        answering = false, running = 0, workspace = null, onOpenWorkspace = {}, onBack = null,
                    ) {}
                }
            }
        }
        compose.onNodeWithText("Review").assertHasNoClickAction()
        compose.onNodeWithText("Workspace").assertDoesNotExist()
    }
}
