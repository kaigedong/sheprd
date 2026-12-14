package org.sheprd.remote.ui

import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.platform.LocalContext
import androidx.fragment.app.FragmentActivity
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import org.sheprd.github.GitHubIssueSummary
import org.sheprd.github.GitHubPullSummary
import org.sheprd.model.AgentScreen
import org.sheprd.model.LibraryQuery
import org.sheprd.model.PaneKey
import org.sheprd.model.WorkspaceKey
import org.sheprd.remote.data.AgentDriver
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.ui.chat.ChatScreen
import org.sheprd.remote.ui.components.openWebLink
import org.sheprd.remote.ui.github.GitHubScreen
import org.sheprd.remote.ui.github.IssueDetailView
import org.sheprd.remote.ui.github.ProjectsScreen
import org.sheprd.remote.ui.github.PullRequestDetailView
import org.sheprd.remote.ui.home.HomeScreen
import org.sheprd.remote.ui.library.LibraryScreen
import org.sheprd.remote.ui.settings.SettingsPage
import org.sheprd.remote.ui.settings.SettingsScreen
import org.sheprd.remote.ui.terminal.TerminalScreen
import org.sheprd.remote.ui.workspaces.ChangesScreen
import org.sheprd.remote.ui.workspaces.ComputerDetailScreen
import org.sheprd.remote.ui.workspaces.DeployingServerRow
import org.sheprd.remote.ui.workspaces.FileDiffScreen
import org.sheprd.remote.ui.workspaces.WorkspaceDetailScreen
import org.sheprd.remote.ui.workspaces.WorkspacesScreen

/**
 * The screen in front, as an agent driving this app reads it: null for one
 * no `control::phone::Screen` names, such as the voice sheet. The account
 * sheet holds Settings, so it reads as Settings.
 */
internal fun agentFront(
    tab: RootTab,
    settingsPage: SettingsPage,
    detail: DetailRoute?,
    newWorkspace: Pair<String?, String?>?,
    voice: Boolean,
    accountSheet: Boolean,
): AgentDriver.Front? = when {
    newWorkspace != null -> AgentDriver.Front(AgentScreen.NewWorkspace.toJson(), newWorkspace.first)
    voice -> null
    accountSheet -> AgentDriver.Front(AgentScreen.Settings.toJson())
    else -> when (detail) {
        null -> when (tab) {
            RootTab.HOME -> AgentDriver.Front(AgentScreen.Home.toJson())
            RootTab.WORKSPACES -> AgentDriver.Front(AgentScreen.Workspaces.toJson())
            RootTab.GITHUB -> AgentDriver.Front(AgentScreen.PullRequests.toJson())
            RootTab.SETTINGS -> when {
                settingsPage == SettingsPage.HUB -> AgentDriver.Front(AgentScreen.Settings.toJson())
                else -> settingsPage.agentPage?.let { AgentDriver.Front(AgentScreen.SettingsPage(it).toJson()) }
            }
        }
        // Another computer hears nothing of which computer's page is open.
        is DetailRoute.Computer -> AgentDriver.Front(AgentDriver.computerScreen(detail.device), detail.device)
        is DetailRoute.Chat -> AgentDriver.paneScreen("chat", "pane", detail.key.pane, detail.key.device)
        is DetailRoute.Term -> AgentDriver.paneScreen("term", "pane", detail.key.pane, detail.key.device)
        is DetailRoute.Workspace -> AgentDriver.paneScreen("workspace", "workspace", detail.key.workspace, detail.key.device)
        is DetailRoute.Changes -> AgentDriver.paneScreen("changes", "workspace", detail.key.workspace, detail.key.device)
        // A diff is part of Changes, and a pull request or issue part of the GitHub tab, as before they were pushed.
        is DetailRoute.Diff -> AgentDriver.paneScreen("changes", "workspace", detail.key.workspace, detail.key.device)
        DetailRoute.Projects, is DetailRoute.PullRequest, is DetailRoute.Issue -> AgentDriver.Front(AgentScreen.PullRequests.toJson())
        // No `control::phone::Screen` names the Library.
        is DetailRoute.Library, is DetailRoute.Files, is DetailRoute.Automations -> null
    }
}

/** What a tab root may open, shared by the phone and split layouts. */
internal class TabRootActions(
    val onLabelChange: (String?) -> Unit,
    val onOpenChat: (PaneKey, String) -> Unit,
    val onOpenTerm: (PaneKey, String) -> Unit,
    val onOpenWorkspace: (WorkspaceKey) -> Unit,
    val onOpenAutomations: (String) -> Unit,
    val onOpenComputer: (String) -> Unit,
    val onOpenPullRequest: (GitHubPullSummary) -> Unit,
    val onOpenProjects: () -> Unit,
    val onOpenIssue: (GitHubIssueSummary) -> Unit,
    val onOpenLibrary: (LibraryQuery) -> Unit,
    val onOpenPair: () -> Unit,
    val onOpenDeployServer: () -> Unit,
    val onDismissFailedDeploy: () -> Unit,
    val onOpenVoice: () -> Unit,
    val onNewWorkspace: (String?, String?) -> Unit,
    /** Home's search changed: its words, empty while it is closed. */
    val onSearch: (String) -> Unit,
    /** Where the person stands, so what is made in the background opens by itself only if they stay. */
    val place: () -> String,
    val onNewProject: (String) -> Unit,
    val onOpenGitHubSettings: () -> Unit,
    val onSettingsPageChange: (SettingsPage) -> Unit,
    /** Leaves Settings where it lies over a tab; null where it is a tab itself. */
    val onLeaveSettings: (() -> Unit)?,
)

@Composable
internal fun TabRootContent(
    agentLabel: String?,
    tab: RootTab,
    scrollToTopTrigger: Int,
    settingsPage: SettingsPage,
    settingsRoot: SettingsPage,
    fleet: FleetController,
    activity: FragmentActivity?,
    deploying: DeployingServerRow?,
    actions: TabRootActions,
) {
    when (tab) {
        RootTab.HOME -> HomeScreen(
            agentLabel = agentLabel,
            onLabelChange = actions.onLabelChange,
            fleet = fleet,
            activity = activity,
            scrollToTopTrigger = scrollToTopTrigger,
            onOpenChat = actions.onOpenChat,
            onOpenTerm = actions.onOpenTerm,
            onOpenWorkspace = actions.onOpenWorkspace,
            onOpenLibrary = actions.onOpenLibrary,
            onOpenPair = actions.onOpenPair,
            onOpenDeployServer = actions.onOpenDeployServer,
            onOpenVoice = actions.onOpenVoice,
            onNewWorkspace = { actions.onNewWorkspace(null, null) },
            onOpenPullRequest = actions.onOpenPullRequest,
            onSearch = actions.onSearch,
            place = actions.place,
        )

        RootTab.WORKSPACES -> WorkspacesScreen(
            fleet = fleet,
            scrollToTopTrigger = scrollToTopTrigger,
            deploying = deploying,
            onOpenDeployServer = actions.onOpenDeployServer,
            onDismissFailedDeploy = actions.onDismissFailedDeploy,
            onOpenWorkspace = actions.onOpenWorkspace,
            onOpenComputer = actions.onOpenComputer,
            onOpenAutomations = actions.onOpenAutomations,
            onNewProject = actions.onNewProject,
            onNewWorkspace = actions.onNewWorkspace,
        )

        RootTab.GITHUB -> GitHubScreen(
            fleet = fleet,
            scrollToTopTrigger = scrollToTopTrigger,
            onOpenWorkspace = actions.onOpenWorkspace,
            place = actions.place,
            onOpenPullRequest = actions.onOpenPullRequest,
            onOpenIssue = actions.onOpenIssue,
            onOpenProjects = actions.onOpenProjects,
            onOpenGitHubSettings = actions.onOpenGitHubSettings,
        )

        RootTab.SETTINGS -> SettingsScreen(
            fleet = fleet,
            activity = activity,
            initialPage = settingsPage,
            rootPage = settingsRoot,
            onPageChange = actions.onSettingsPageChange,
            onBack = actions.onLeaveSettings,
            scrollToTopTrigger = scrollToTopTrigger,
            onOpenPair = actions.onOpenPair,
            onOpenDeployServer = actions.onOpenDeployServer,
            onOpenComputer = actions.onOpenComputer,
        )
    }
}

@Composable
internal fun DetailContent(
    onFilterLabel: (String) -> Unit,
    entry: DetailEntry,
    fleet: FleetController,
    activity: FragmentActivity?,
    showBack: Boolean,
    onGitHubSettings: () -> Unit,
    onNewWorkspace: (String?, String?) -> Unit,
    place: () -> String,
    onBack: () -> Unit,
    onPush: (DetailRoute) -> Unit,
) {
    when (val route = entry.route) {
        is DetailRoute.Chat -> ChatScreen(
            fleet = fleet,
            key = route.key,
            fallbackTitle = route.title,
            activity = activity,
            showBack = showBack,
            onBack = onBack,
            onOpenWorkspace = { onPush(DetailRoute.Workspace(it)) },
            onOpenTerm = { k, t -> onPush(DetailRoute.Term(k, t)) },
            onOpenPullRequest = { onPush(DetailRoute.PullRequest(it)) },
            onOpenIssue = { onPush(DetailRoute.Issue(it)) },
            onWatch = { pr -> onPush(DetailRoute.Automations(route.key.device, watchPane = route.key.pane,
                watch = org.sheprd.model.AutomationWatch(pr.repo, pr.number, checks = true, reviews = true, conflicts = true, merged = true))) },
            onOpenRoute = { onPush(DetailRoute.of(it)) },
        )

        is DetailRoute.Term -> TerminalScreen(
            fleet = fleet,
            key = route.key,
            title = route.title,
            showBack = showBack,
            onBack = onBack,
            onSwitchPane = { k, t -> onPush(DetailRoute.Term(k, t)) },
            onOpenConvertedChat = { k, t -> onPush(DetailRoute.Chat(k, t)) },
        )

        is DetailRoute.Workspace -> WorkspaceDetailScreen(
            onFilterLabel = onFilterLabel,
            fleet = fleet,
            key = route.key,
            onBack = onBack,
            onOpenChat = { k, t -> onPush(DetailRoute.Chat(k, t)) },
            onOpenTerm = { k, t -> onPush(DetailRoute.Term(k, t)) },
            onOpenFiles = { onPush(it) },
            onOpenWorkspace = { onPush(DetailRoute.Workspace(it)) },
            onNewWorkspace = onNewWorkspace,
            onOpenAutomations = { onPush(DetailRoute.Automations(it.device, it.workspace)) },
            onOpenChanges = { onPush(DetailRoute.Changes(it)) },
            onOpenIssue = { onPush(DetailRoute.Issue(it)) },
            onOpenPull = { onPush(DetailRoute.PullRequest(it)) },
            onOpenComputer = { onPush(DetailRoute.Computer(it)) },
        )

        is DetailRoute.Files -> org.sheprd.remote.ui.workspaces.FilesScreen(fleet, route, onBack) { onPush(it) }

        is DetailRoute.Automations -> org.sheprd.remote.ui.automations.AutomationScreen(
            fleet, route, onBack, onPush,
        )

        is DetailRoute.Changes -> ChangesScreen(
            fleet = fleet,
            key = route.key,
            onBack = onBack,
            onOpenPull = { onPush(DetailRoute.PullRequest(it)) },
            onOpenFile = { path, scope -> onPush(DetailRoute.Diff(route.key, path, scope)) },
        )

        is DetailRoute.Diff -> FileDiffScreen(
            fleet = fleet,
            key = route.key,
            path = route.path,
            scope = route.scope,
            onOpenFiles = { onPush(it) },
            onBack = onBack,
        )

        is DetailRoute.Computer -> ComputerDetailScreen(
            onOpenChat = { k, t -> onPush(DetailRoute.Chat(k, t)) },
            fleet = fleet,
            device = route.device,
            onBack = onBack,
        )

        is DetailRoute.PullRequest -> {
            val settings by fleet.settings.collectAsState()
            val context = LocalContext.current
            PullRequestDetailView(
                fleet = fleet,
                pr = route.pr,
                onOpenWorkspace = { onPush(DetailRoute.Workspace(it)) },
                onOpenTerm = { onPush(DetailRoute.Term(it, "Terminal")) },
                onBack = onBack,
                onOpenBrowser = { openWebLink(context, route.pr.url, settings.linkOpening) },
            )
        }

        DetailRoute.Projects -> ProjectsScreen(
            pages = checkNotNull(entry.projectPages),
            fleet = fleet,
            onSettings = onGitHubSettings,
            onBack = onBack,
            onIssue = { onPush(DetailRoute.Issue(it)) },
            onPull = { onPush(DetailRoute.PullRequest(it)) },
        )

        is DetailRoute.Issue -> {
            val settings by fleet.settings.collectAsState()
            val context = LocalContext.current
            val computers by remember(fleet) {
                fleet.state.map { it.computerWorkspaces() }.distinctUntilChanged()
            }.collectAsState(initial = emptyList())
            IssueDetailView(
                fleet = fleet,
                issue = route.issue,
                computers = computers,
                onBack = onBack,
                onOpenWorkspace = { onPush(DetailRoute.Workspace(it)) },
                place = place,
                onOpenBrowser = { url -> openWebLink(context, url, settings.linkOpening) },
            )
        }

        is DetailRoute.Library -> LibraryScreen(
            fleet = fleet,
            initial = route.query,
            onBack = onBack,
            onOpenChat = { k, t -> onPush(DetailRoute.Chat(k, t)) },
            onOpenTerm = { k, t -> onPush(DetailRoute.Term(k, t)) },
        )
    }
}
