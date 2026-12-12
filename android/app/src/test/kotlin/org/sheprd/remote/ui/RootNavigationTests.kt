package org.sheprd.remote.ui

import androidx.compose.runtime.saveable.SaverScope
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.sheprd.github.GitHubPullSummary
import org.sheprd.model.ChangeScope
import org.sheprd.model.PaneKey
import org.sheprd.model.WorkspaceKey
import org.sheprd.remote.ui.settings.SettingsPage

class RootNavigationTests {
    private val chat = DetailRoute.Chat(PaneKey("mac", "p1"), "Weather widget")
    private val workspace = WorkspaceKey("mac", "w1")

    private fun RootNavigation.roundTrip(): RootNavigation {
        val saved = with(RootNavigation.Saver) { SaverScope { true }.save(this@roundTrip) }!!
        return RootNavigation.Saver.restore(saved)!!
    }

    @Test fun projectResultsSurviveBackButStayOutOfSavedStateAndOtherAccounts() {
        val nav = RootNavigation()
        nav.push(DetailRoute.Projects)
        val results = nav.entries.single().projectPages!!.forAccount("me")
        val row = org.sheprd.github.ProjectTask("id", "Ready", "Map", "luma/atlas")
        results.rows.value = listOf(row)
        results.next.value = "page3"
        results.after.value = "page2"
        results.pending.value = false
        results.lastRead.value = "10:30"
        nav.push(chat)
        assertTrue(nav.back())
        val pages = nav.entries.single().projectPages!!
        val restored = pages.forAccount("me")
        assertEquals(listOf(row), restored.rows.value)
        assertEquals("page2", restored.after.value)
        assertEquals("page3", restored.next.value)
        assertEquals("10:30", restored.lastRead.value)
        assertFalse(restored.pending.value)
        assertTrue(nav.roundTrip().entries.single().projectPages!!.forAccount("me").rows.value.isEmpty())
        val rejected = pages.forAccount("")
        assertTrue(rejected.rows.value.isEmpty())
        assertFalse(rejected.pending.value)
        assertTrue(pages.forAccount("different").pending.value)
    }

    @Test
    fun `back pops pushed screens one at a time, then leaves the app from Home`() {
        val nav = RootNavigation()
        nav.push(DetailRoute.Workspace(workspace))
        nav.push(DetailRoute.Changes(workspace))
        nav.push(DetailRoute.Diff(workspace, "app/Widget.kt", ChangeScope.UNCOMMITTED))

        assertTrue(nav.back())
        assertEquals(DetailRoute.Changes(workspace), nav.front)
        assertTrue(nav.back())
        assertEquals(DetailRoute.Workspace(workspace), nav.front)
        assertTrue(nav.back())
        assertNull(nav.front)
        assertFalse(nav.canGoBack)
        assertFalse(nav.back())
    }

    @Test
    fun `back on another tab's root returns to Home before leaving`() {
        for (tab in listOf(RootTab.WORKSPACES, RootTab.GITHUB, RootTab.SETTINGS)) {
            val nav = RootNavigation()
            nav.selectTab(tab)
            assertTrue(nav.canGoBack)
            assertTrue(nav.back())
            assertEquals(RootTab.HOME, nav.tab)
            assertFalse(nav.back())
        }
    }

    @Test
    fun `back closes the pushed screen before switching tabs`() {
        val nav = RootNavigation()
        nav.selectTab(RootTab.GITHUB)
        nav.push(chat)
        assertTrue(nav.back())
        assertEquals(RootTab.GITHUB, nav.tab)
        assertNull(nav.front)
    }

    @Test
    fun `selecting the tab already shown asks it to scroll to its top`() {
        val nav = RootNavigation()
        assertTrue(nav.selectTab(RootTab.HOME))
        assertFalse(nav.selectTab(RootTab.SETTINGS))
        nav.settingsPage = SettingsPage.GITHUB
        assertTrue(nav.selectTab(RootTab.SETTINGS))
        assertEquals(SettingsPage.GITHUB, nav.settingsPage)
        nav.selectTab(RootTab.HOME)
        assertEquals(SettingsPage.HUB, nav.settingsPage)
    }

    @Test
    fun `settings lies over the tab it was opened from, and back returns there`() {
        val nav = RootNavigation()
        nav.selectTab(RootTab.GITHUB)
        nav.selectTab(RootTab.SETTINGS)
        nav.settingsPage = SettingsPage.GITHUB
        // Asked for again, such as by an agent: it must not end up beneath itself.
        nav.showTab(RootTab.SETTINGS)
        assertEquals(listOf(RootTab.GITHUB, RootTab.SETTINGS), nav.phoneTabs())
        assertEquals(listOf(RootTab.GITHUB, RootTab.SETTINGS), nav.roundTrip().phoneTabs())

        nav.push(DetailRoute.Computer("mac"))
        assertTrue(nav.back())
        assertEquals(RootTab.SETTINGS, nav.tab)
        assertTrue(nav.back())
        assertEquals(listOf(RootTab.GITHUB), nav.phoneTabs())
        assertEquals(SettingsPage.HUB, nav.settingsPage)
    }

    @Test
    fun `back from a page the account sheet opened reopens the sheet at full height`() {
        val nav = RootNavigation()
        nav.selectTab(RootTab.GITHUB)
        nav.openAccount()
        assertFalse(nav.accountExpanded)
        nav.closeAccount()
        nav.openSettings(SettingsPage.VOICE, fromSheet = true)
        assertEquals(SettingsPage.VOICE, nav.settingsRoot)

        val restored = nav.roundTrip()
        assertTrue(restored.back())
        assertEquals(RootTab.GITHUB, restored.tab)
        assertEquals(SettingsPage.HUB, restored.settingsRoot)
        assertTrue(restored.showAccount)
        assertTrue(restored.accountExpanded)
    }

    @Test
    fun `back from a page a tab opened returns to the tab alone`() {
        val nav = RootNavigation()
        nav.selectTab(RootTab.GITHUB)
        nav.openSettings(SettingsPage.GITHUB)
        assertTrue(nav.back())
        assertEquals(RootTab.GITHUB, nav.tab)
        assertFalse(nav.showAccount)
    }

    @Test
    fun `the phone's bar has every tab but Settings`() {
        assertEquals(listOf(RootTab.HOME, RootTab.WORKSPACES, RootTab.GITHUB), RootTab.phone)
    }

    @Test
    fun `the same route pushed twice gets distinct entries`() {
        val nav = RootNavigation()
        nav.push(chat)
        nav.push(DetailRoute.Workspace(workspace))
        nav.push(chat)
        assertEquals(3, nav.entries.map { it.stateKey }.distinct().size)
    }

    @Test
    fun `a saved stack restores every screen, tab, page and sheet`() {
        val nav = RootNavigation()
        nav.selectTab(RootTab.SETTINGS)
        nav.settingsPage = SettingsPage.RELAYS
        nav.push(chat)
        nav.push(DetailRoute.Diff(workspace, "a.kt", ChangeScope.BRANCH))
        nav.push(DetailRoute.PullRequest(GitHubPullSummary(owner = "o", repo = "r", number = 7, title = "Fix", url = "u")))
        nav.newWorkspaceTarget = "mac" to null
        nav.showVoice = true
        nav.openAccount()

        val restored = nav.roundTrip()

        assertEquals(RootTab.SETTINGS, restored.tab)
        assertEquals(SettingsPage.RELAYS, restored.settingsPage)
        assertEquals(nav.entries, restored.entries)
        assertEquals("mac" to null, restored.newWorkspaceTarget)
        assertTrue(restored.showVoice)
        assertTrue(restored.showAccount)
        assertFalse(restored.showPair)
    }

    @Test
    fun `a restored stack keeps numbering new entries after the saved ones`() {
        val nav = RootNavigation()
        nav.push(chat)
        val restored = nav.roundTrip()
        restored.push(chat)
        assertNotEquals(restored.entries[0].id, restored.entries[1].id)
    }

    @Test
    fun `state that no longer decodes starts at Home`() {
        val restored = RootNavigation.Saver.restore("{\"entries\":[{\"id\":1,\"route\":{\"type\":\"gone\"}}]}")!!
        assertEquals(RootTab.HOME, restored.tab)
        assertTrue(restored.entries.isEmpty())
    }

    @Test
    fun `a changed home search is another place`() {
        val nav = RootNavigation()
        nav.homeSearch = "relay"
        val asked = nav.place
        nav.homeSearch = ""
        assertNotEquals(asked, nav.place)
        nav.homeSearch = "relay"
        assertEquals(asked, nav.place)
        nav.selectTab(RootTab.WORKSPACES)
        val elsewhere = nav.place
        nav.homeSearch = ""
        assertEquals(elsewhere, nav.place)
    }
}
