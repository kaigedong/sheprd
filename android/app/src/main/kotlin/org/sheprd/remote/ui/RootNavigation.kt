package org.sheprd.remote.ui

import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.Saver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import org.sheprd.github.GitHubIssueSummary
import org.sheprd.github.GitHubPullSummary
import org.sheprd.model.AgentRoute
import org.sheprd.model.ChangeScope
import org.sheprd.model.LibraryQuery
import org.sheprd.model.PaneKey
import org.sheprd.model.WorkspaceKey
import org.sheprd.remote.ui.settings.SettingsPage

/** A screen pushed over the tabs. Serializable so the stack survives configuration changes. */
@Serializable
sealed class DetailRoute {
    @Serializable @SerialName("chat")
    data class Chat(val key: PaneKey, val title: String) : DetailRoute()

    @Serializable @SerialName("term")
    data class Term(val key: PaneKey, val title: String) : DetailRoute()

    @Serializable @SerialName("workspace")
    data class Workspace(val key: WorkspaceKey) : DetailRoute()

    @Serializable @SerialName("changes")
    data class Changes(val key: WorkspaceKey) : DetailRoute()

    /** One file's diff, pushed over [Changes] so Back returns to the file list. */
    @Serializable @SerialName("diff")
    data class Diff(val key: WorkspaceKey, val path: String, val scope: ChangeScope) : DetailRoute()

    @Serializable @SerialName("computer")
    data class Computer(val device: String) : DetailRoute()

    @Serializable @SerialName("pull")
    data class PullRequest(val pr: GitHubPullSummary) : DetailRoute()

    @Serializable @SerialName("projects")
    data object Projects : DetailRoute()

    @Serializable @SerialName("issue")
    data class Issue(val issue: GitHubIssueSummary) : DetailRoute()

    /** What was sent in every computer's chats, opened on [query]. */
    @Serializable @SerialName("library")
    data class Library(val query: LibraryQuery) : DetailRoute()

    companion object {
        fun of(route: AgentRoute): DetailRoute = when (route) {
            is AgentRoute.Chat -> Chat(route.key, route.title)
            is AgentRoute.Term -> Term(route.key, route.title)
            is AgentRoute.Workspace -> Workspace(route.key)
            is AgentRoute.Changes -> Changes(route.key)
        }
    }
}

/** One screen in the detail stack; [id] tells two pushes of the same route apart. */
@Serializable
data class DetailEntry(val id: Long, val route: DetailRoute) {
    // Downloaded pages belong to this stack entry. Never put them in a saved-state Bundle.
    @kotlinx.serialization.Transient
    internal val projectPages = if (route == DetailRoute.Projects) org.sheprd.remote.ui.github.ProjectPages() else null

    /** The key its saved UI state is kept under. */
    val stateKey: String get() = "detail:$id"
}

/**
 * The root screen's navigation: the selected tab, the detail stack over it, and
 * which sheets are open. It is plain snapshot state, saved through [Saver] so a
 * rotation, an appearance change, or process death brings the person back to the
 * same screen.
 */
class RootNavigation private constructor(saved: Saved) {
    var tab by mutableStateOf(saved.tab)
        private set
    /** The tab Settings was opened from, which lies beneath it on a phone and is where Back returns. */
    var beneathSettings by mutableStateOf(saved.beneathSettings)
        private set
    var settingsPage by mutableStateOf(saved.settingsPage)
    /** The settings page at the bottom: the hub, or a page opened by itself. */
    var settingsRoot by mutableStateOf(saved.settingsRoot)
        private set
    /** Whether the account sheet opened Settings, so Back reopens it. */
    private var settingsFromSheet = saved.settingsFromSheet
    var entries by mutableStateOf(saved.entries)
        private set
    private var nextId = saved.nextId

    var showPair by mutableStateOf(saved.showPair)
    var showDeployServer by mutableStateOf(saved.showDeployServer)
    var showVoice by mutableStateOf(saved.showVoice)
    var showAccount by mutableStateOf(saved.showAccount)
        private set
    /** Whether the account sheet opens at its full height, as when Back returns to it. */
    var accountExpanded by mutableStateOf(saved.accountExpanded)
        private set
    var newWorkspaceTarget by mutableStateOf(saved.newWorkspace?.let { it.device to it.folder })
    var newProjectDevice by mutableStateOf(saved.newProjectDevice)
    /** The words of Home's search, as it says. */
    var homeSearch by mutableStateOf("")

    constructor() : this(Saved())

    val front: DetailRoute? get() = entries.lastOrNull()?.route

    /** Where the person stands, a search on Home included: what is made in the background opens only where it was asked for. */
    val place: String
        get() = "$tab:${entries.lastOrNull()?.id}" + if (tab == RootTab.HOME && homeSearch.isNotEmpty()) ":$homeSearch" else ""

    fun push(route: DetailRoute) {
        entries = entries + DetailEntry(nextId++, route)
    }

    /** Replaces the whole stack with [route], as the split layout's detail pane does. */
    fun replace(route: DetailRoute) {
        entries = listOf(DetailEntry(nextId++, route))
    }

    fun pop(): Boolean {
        if (entries.isEmpty()) return false
        entries = entries.dropLast(1)
        return true
    }

    /** A tab at its root, closing what was pushed over the previous one. */
    fun showTab(target: RootTab) {
        entries = emptyList()
        move(target)
    }

    private fun move(target: RootTab) {
        if (target == RootTab.SETTINGS && tab != RootTab.SETTINGS) beneathSettings = tab
        settingsRoot = SettingsPage.HUB
        settingsFromSheet = false
        tab = target
    }

    /** Opens [page] by itself over the tab; Back leaves it for the tab, with the account sheet if that [fromSheet] opened it. */
    fun openSettings(page: SettingsPage, fromSheet: Boolean = false) {
        move(RootTab.SETTINGS)
        settingsPage = page
        settingsRoot = page
        settingsFromSheet = fromSheet
    }

    fun openAccount() {
        accountExpanded = false
        showAccount = true
    }

    fun closeAccount() {
        showAccount = false
    }

    /**
     * Selects a tab from the bar. Returns true when [target] was already selected,
     * which the tab treats as a request to scroll to its top.
     */
    fun selectTab(target: RootTab): Boolean {
        if (tab == target) return true
        move(target)
        if (target != RootTab.SETTINGS) settingsPage = SettingsPage.HUB
        return false
    }

    /** The phone's tabs from the bottom up: Settings lies over the one it was opened from. */
    fun phoneTabs(): List<RootTab> = if (tab == RootTab.SETTINGS) listOf(beneathSettings, tab) else listOf(tab)

    /** Whether Back has somewhere to go inside the app before leaving it. */
    val canGoBack: Boolean get() = entries.isNotEmpty() || tab != RootTab.HOME

    /**
     * Back: pops the detail stack, then Settings to the tab it was opened from, then
     * returns a tab other than Home to Home, as Android apps with a bottom bar do. Returns false when Back should leave the app.
     */
    fun back(): Boolean = when {
        pop() -> true
        tab == RootTab.SETTINGS -> {
            if (settingsFromSheet) {
                accountExpanded = true
                showAccount = true
            }
            selectTab(beneathSettings)
            true
        }
        tab != RootTab.HOME -> { selectTab(RootTab.HOME); true }
        else -> false
    }

    private fun saved() = Saved(
        tab = tab,
        beneathSettings = beneathSettings,
        settingsPage = settingsPage,
        settingsRoot = settingsRoot,
        settingsFromSheet = settingsFromSheet,
        entries = entries,
        nextId = nextId,
        showPair = showPair,
        showDeployServer = showDeployServer,
        showVoice = showVoice,
        showAccount = showAccount,
        accountExpanded = accountExpanded,
        newWorkspace = newWorkspaceTarget?.let { (device, folder) -> NewWorkspaceTarget(device, folder) },
        newProjectDevice = newProjectDevice,
    )

    @Serializable
    private data class NewWorkspaceTarget(val device: String?, val folder: String?)

    @Serializable
    private data class Saved(
        val tab: RootTab = RootTab.HOME,
        val beneathSettings: RootTab = RootTab.HOME,
        val settingsPage: SettingsPage = SettingsPage.HUB,
        val settingsRoot: SettingsPage = SettingsPage.HUB,
        val settingsFromSheet: Boolean = false,
        val entries: List<DetailEntry> = emptyList(),
        val nextId: Long = 0,
        val showPair: Boolean = false,
        val showDeployServer: Boolean = false,
        val showVoice: Boolean = false,
        val showAccount: Boolean = false,
        val accountExpanded: Boolean = false,
        val newWorkspace: NewWorkspaceTarget? = null,
        val newProjectDevice: String? = null,
    )

    companion object {
        private val json = Json { ignoreUnknownKeys = true }

        /** Saves as JSON; state from an older build that no longer decodes starts at Home. */
        val Saver: Saver<RootNavigation, String> = Saver(
            save = { json.encodeToString(Saved.serializer(), it.saved()) },
            restore = { raw ->
                try {
                    RootNavigation(json.decodeFromString(Saved.serializer(), raw))
                } catch (_: IllegalArgumentException) {
                    // SerializationException is an IllegalArgumentException.
                    RootNavigation()
                }
            },
        )
    }
}

@Composable
fun rememberRootNavigation(): RootNavigation =
    rememberSaveable(saver = RootNavigation.Saver) { RootNavigation() }
