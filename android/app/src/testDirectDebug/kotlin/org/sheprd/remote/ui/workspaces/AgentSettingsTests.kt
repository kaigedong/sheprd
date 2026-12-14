package org.sheprd.remote.ui.workspaces

import android.app.Application
import android.net.Uri
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Surface
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertIsOff
import androidx.compose.ui.test.assertIsOn
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isPopup
import androidx.compose.ui.test.isToggleable
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import org.sheprd.model.AgentChoice
import org.sheprd.model.ChatStart
import org.sheprd.model.Created
import org.sheprd.model.NewWorkspaceRequest
import org.sheprd.model.OptionChoice
import org.sheprd.model.PaneKey
import org.sheprd.remote.data.AgentStartSetting
import org.sheprd.remote.data.AppRepository
import org.sheprd.remote.data.CreationPictures
import org.sheprd.remote.data.CreationTracker
import org.sheprd.remote.ui.chat.ChatDrafts
import org.sheprd.remote.ui.chat.component.composeRule
import org.sheprd.remote.ui.chat.component.declared
import org.sheprd.remote.ui.chat.component.shoot
import org.sheprd.remote.ui.chat.restoreFirstPrompt
import org.sheprd.remote.ui.theme.SheprdTheme

@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(application = Application::class, sdk = [35], qualifiers = "w360dp-h800dp-xhdpi")
class AgentSettingsTests {
    private val compose = composeRule()

    @get:Rule
    val rules = compose.declared()

    private val agent = AgentChoice(
        id = "copilot", name = "Copilot",
        models = listOf(OptionChoice("a", "GPT-5.4"), OptionChoice("b", "Claude Sonnet 4.6")),
        defaultModel = "a", modelOption = "llm",
        thoughtLevels = listOf(OptionChoice("high", "High")), thoughtOption = "reasoning",
        modes = listOf(OptionChoice("agent", "Agent")), modeOption = "permissions",
    )

    @Test
    fun pictureOnlyPromptTransfersToTheDraftOnlyWhenUnsent() = runTest {
        val tracker = CreationTracker(backgroundScope, { _, _ -> error("unexpected post") }, { _, _ -> error("unexpected poll") })
        val uri = Uri.parse("content://photos/1")
        val key = PaneKey("mac", "picture")
        val request = NewWorkspaceRequest(cwd = "/repo", agent = "copilot", start = ChatStart(model = "b"), attachments = listOf("1"))
        for (sent in listOf(true, false)) {
            var discarded = false
            val created = Created(pane = "picture", prompted = sent, started = sent)
            tracker.made("mac", request, null, created, pictures = CreationPictures(listOf(uri)) { discarded = true })
            val item = tracker.items.value.single()
            tracker.restoreFirstPrompt(item, created)
            tracker.dismiss(item.id)
            assertEquals(sent, discarded)
            assertEquals(if (sent) emptyList() else listOf(uri), ChatDrafts[key].images)
            ChatDrafts.clear(key)
        }
    }

    @Test
    fun removedChoicesAreOmittedAndLegacyModesNeedNoOption() {
        val saved = AgentStartSetting(mode = "agent", model = "retired", thoughtLevel = "removed")
        assertNull(saved.start(AgentChoice("copilot", "Copilot")))
        assertEquals(ChatStart(mode = "agent"), saved.start(agent.copy(modeOption = null)))
        assertEquals(ChatStart(mode = "agent", option = "policy"), saved.start(agent.copy(modeOption = "policy")))
    }

    @Test
    fun picksPersistForJustThisAgentAndComputerAndCanBeCleared() {
        val repository = AppRepository(compose.activity.application)
        val other = AgentChoice("pi", "Pi")
        val agents = listOf(
            AgentChoice("agy", "Antigravity"), AgentChoice("claude", "Claude"), AgentChoice("codex", "Codex"),
            agent, AgentChoice("gemini", "Gemini"), AgentChoice("opencode", "OpenCode"), other,
        )
        var selected by mutableStateOf(agent)
        var device by mutableStateOf("mac")
        var busy by mutableStateOf(false)
        compose.setContent {
            SheprdTheme {
                Surface {
                    Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        SectionCaption("Agent")
                        AgentChoiceGrid(agents, selected.id, !busy) { id -> selected = agents.first { it.id == id } }
                        AgentSettingsCard(selected, device, repository, enabled = !busy)
                    }
                }
            }
        }
        fun tap(text: String) = compose.onNodeWithText(text).performClick()
        fun pick(text: String) = compose.onNode(hasText(text) and hasAnyAncestor(isPopup())).performClick()
        fun start() = AppRepository(compose.activity.application).agentStart("mac", agent.id).start(agent)
        assertNull(start())
        compose.onNode(isToggleable()).assertIsOff()
        compose.onNodeWithText("Thinking").assertDoesNotExist()
        tap("Auto-accept")
        assertEquals(ChatStart(autoAccept = true), start())
        tap("GPT-5.4")
        compose.onNodeWithText("Copilot defaults").assertExists()
        tap("Model")
        pick("Claude Sonnet 4.6")
        tap("Thinking")
        pick("High")
        tap("Mode")
        pick("Agent")
        tap("Done")
        compose.onNodeWithText("High thinking  ·  Agent mode").assertExists()
        compose.onNode(isToggleable()).assertIsOn()
        assertEquals(ChatStart("agent", "permissions", true, "b", "llm", "high", "reasoning"), start())
        compose.shoot("workspace-agent-settings")

        tap("Pi")
        compose.onNode(isToggleable()).assertIsOff()
        compose.onNodeWithText("Claude Sonnet 4.6").assertDoesNotExist()
        compose.onNodeWithText("Model").assertDoesNotExist()
        compose.onNodeWithText("Thinking").assertDoesNotExist()
        compose.onNodeWithText("Mode").assertDoesNotExist()
        assertNull(repository.agentStart("mac", selected.id).start(selected))
        tap("Auto-accept")
        assertEquals(ChatStart(autoAccept = true), repository.agentStart("mac", selected.id).start(selected))

        tap("Copilot")
        compose.onNodeWithText("Claude Sonnet 4.6").assertExists()
        device = "linux"
        compose.onNodeWithText("GPT-5.4").assertExists()
        compose.onNode(isToggleable()).assertIsOff()
        assertNull(repository.agentStart(device, agent.id).start(agent))
        device = "mac"
        busy = true
        compose.onNodeWithText("Claude Sonnet 4.6").assertIsNotEnabled()
        compose.onNode(isToggleable()).assertIsNotEnabled()
        busy = false
        tap("Auto-accept")
        tap("Claude Sonnet 4.6")
        tap("Model")
        pick("Default (GPT-5.4)")
        tap("Thinking")
        pick("Agent default")
        tap("Mode")
        pick("Agent default")
        tap("Done")
        compose.onNodeWithText("GPT-5.4").assertExists()
        assertNull(start())
    }
}
