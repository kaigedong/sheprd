package org.sheprd.remote.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Fingerprint
import androidx.compose.material.icons.filled.Home
import androidx.compose.material.icons.filled.Layers
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material.icons.rounded.Forum
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Badge
import androidx.compose.material3.BadgedBox
import androidx.compose.material3.Button
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.NavigationRail
import androidx.compose.material3.NavigationRailItem
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.VerticalDivider
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.painter.Painter
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.rememberVectorPainter
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.annotation.DrawableRes
import androidx.fragment.app.FragmentActivity
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.compose.ui.platform.LocalContext
import androidx.lifecycle.compose.LocalLifecycleOwner
import kotlinx.coroutines.launch
import org.sheprd.model.AgentScreen
import org.sheprd.model.Created
import org.sheprd.model.PaneKey
import org.sheprd.model.WorkspaceKey
import org.sheprd.remote.R
import org.sheprd.remote.data.AgentDriver
import org.sheprd.remote.data.CreationOutcome
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.data.PendingCreation
import org.sheprd.remote.system.AppLockSession
import org.sheprd.remote.system.BiometricGuard
import org.sheprd.remote.ui.account.AccountSheet
import org.sheprd.remote.ui.account.AccountSheetActions
import org.sheprd.remote.ui.account.LocalTabChrome
import org.sheprd.remote.ui.account.TabChrome
import org.sheprd.remote.ui.account.accountLink
import org.sheprd.remote.ui.account.accountPerson
import org.sheprd.remote.ui.chat.restoreFirstPrompt
import org.sheprd.remote.ui.components.AgentBannerCard
import org.sheprd.remote.ui.components.AgentGuideBar
import org.sheprd.remote.ui.components.EmptyStateView
import org.sheprd.remote.ui.components.LocalAgentHighlight
import org.sheprd.remote.ui.navigation.PushStackHost
import org.sheprd.remote.SheprdApp
import org.sheprd.remote.ui.deploy.ServerDeploySheet
import org.sheprd.remote.ui.design.FloatingTab
import org.sheprd.remote.ui.design.FloatingTabBar
import org.sheprd.remote.ui.design.FloatingTabBarInset
import org.sheprd.remote.ui.design.Tokens
import org.sheprd.remote.ui.pairing.PairSheet
import org.sheprd.remote.ui.settings.SettingsPage
import org.sheprd.remote.ui.voice.VoiceCommandSheet
import org.sheprd.remote.ui.workspaces.CreationToasts
import org.sheprd.remote.ui.workspaces.DeployingServerRow
import org.sheprd.remote.ui.workspaces.NewProjectSheet
import org.sheprd.remote.ui.workspaces.NewWorkspaceSheet

enum class RootTab(
    val label: String,
    val icon: ImageVector? = null,
    @DrawableRes val iconRes: Int? = null,
) {
    HOME("Home", icon = Icons.Default.Home),
    WORKSPACES("Workspaces", icon = Icons.Default.Layers),
    GITHUB("GitHub", iconRes = R.drawable.ic_github_mark),
    SETTINGS("Settings", icon = Icons.Default.Settings),
    ;

    companion object {
        /** The phone's tabs. Settings opens over them from the account sheet; the rail has room for it. */
        val phone: List<RootTab> = entries - SETTINGS
    }
}

/** A tab's icon; Home carries a badge with how many agents wait on the person. */
@Composable
private fun RootTabIcon(tab: RootTab, waitingCount: Int) {
    if (tab == RootTab.HOME && waitingCount > 0) {
        BadgedBox(badge = { Badge { Text("$waitingCount") } }) { RootTabGlyph(tab) }
    } else {
        RootTabGlyph(tab)
    }
}

@Composable
private fun RootTab.painter(): Painter = when {
    icon != null -> rememberVectorPainter(icon)
    iconRes != null -> painterResource(iconRes)
    else -> error("RootTab $name has no icon")
}

@Composable
private fun RootTabGlyph(tab: RootTab) {
    val vector = tab.icon
    if (vector != null) {
        Icon(vector, contentDescription = tab.label)
    } else if (tab.iconRes != null) {
        Icon(painter = painterResource(tab.iconRes), contentDescription = tab.label, modifier = Modifier.size(24.dp))
    }
}

data class PendingDeepLink(
    val openVoice: Boolean = false,
    val openNewWorkspace: Boolean = false,
    val openChat: PaneKey? = null,
)

/**
 * Adaptive root layout à la Android:
 * - Compact phones (< 600dp): [FloatingTabBar] over the tab + predictive back detail stack, Settings among it
 * - Foldables & Tablets (>= 600dp): Material 3 [NavigationRail] + split List/Detail pane layout
 * - Biometric App Lock curtain when enabled in Settings
 */
@Composable
fun RootScreen(
    fleet: FleetController,
    activity: FragmentActivity?,
    deepLink: PendingDeepLink?,
    onDeepLinkConsumed: () -> Unit,
) {
    val state by fleet.state.collectAsState()
    val settings by fleet.settings.collectAsState()
    val deployController = SheprdApp.from(LocalContext.current).serverDeploy
    val deployUi by deployController.ui.collectAsState()
    // A server being deployed is listed in Workspaces, so the tabs show for it too.
    val showsTabs = state.hasComputers || deployUi.showsInWorkspaces
    val githubLease by fleet.githubAuth.activeLease.collectAsState()
    val person = remember(settings.githubToken, settings.githubLogin, settings.githubHost, state.machines, githubLease) {
        accountPerson(settings, state.machines, githubLease)
    }
    // Kept here, so Back from a settings page finds the sheet where it was left.
    val accountList = rememberLazyListState()
    val scope = rememberCoroutineScope()
    val snackbar = remember { SnackbarHostState() }

    // Saved, so a rotation or an appearance change keeps the open screens.
    val nav = rememberRootNavigation()
    var agentLabel by rememberSaveable { mutableStateOf<String?>(null) }
    // Each tab root and pushed screen keeps its own saved state (search, filters, scroll).
    val screenStates = rememberSaveableStateHolder()
    var tabRetapTick by remember { mutableIntStateOf(0) }
    // A rotation keeps the app unlocked; a restore after process death, or turning
    // the lock on, asks again (see AppLockSession).
    val lockSession = AppLockSession.shared
    var unlocked by remember(settings.requireBiometricLock) {
        mutableStateOf(lockSession.startsUnlocked(settings.requireBiometricLock))
    }
    LaunchedEffect(settings.requireBiometricLock) {
        if (!settings.requireBiometricLock) lockSession.forget()
    }
    suspend fun authenticate(activity: FragmentActivity) {
        val passed = BiometricGuard.confirm(activity, "Unlock Sheprd", "Verify your identity to access your computers.")
        lockSession.checked(passed)
        unlocked = passed
    }
    var lockMessage by remember { mutableStateOf<String?>(null) }
    val lifecycleOwner = LocalLifecycleOwner.current

    // Re-lock whenever Sheprd leaves the foreground while app lock is enabled; a
    // rotation stops the activity too, but does not leave the foreground.
    DisposableEffect(lifecycleOwner, settings.requireBiometricLock) {
        val observer = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_STOP && settings.requireBiometricLock && activity?.isChangingConfigurations != true) {
                unlocked = false
                lockSession.forget()
                fleet.driver.unlocked = false
            }
        }
        lifecycleOwner.lifecycle.addObserver(observer)
        onDispose { lifecycleOwner.lifecycle.removeObserver(observer) }
    }

    // A screen that left the stack forgets its saved state, so the next one opened fresh.
    var shownEntries by remember { mutableStateOf(nav.entries) }
    LaunchedEffect(nav.entries) {
        val kept = nav.entries.mapTo(HashSet()) { it.id }
        shownEntries.filter { it.id !in kept }.forEach { screenStates.removeState(it.stateKey) }
        shownEntries = nav.entries
    }

    fun selectTab(target: RootTab) {
        if (nav.selectTab(target)) tabRetapTick++
    }

    // Workspaces being made in the background: one opens by itself when the
    // person is still where they asked for it, else its toast offers it.
    val creations by fleet.creations.items.collectAsState()
    // A sheet over the screen: a workspace opened now would land behind it.
    fun sheetShown(): Boolean = nav.showPair || nav.showDeployServer || nav.showVoice || nav.showAccount ||
        nav.newWorkspaceTarget != null || nav.newProjectDevice != null
    fun openCreation(item: PendingCreation, created: Created) {
        fleet.creations.dismiss(item.id)
        val pane = created.pane
        if (pane == null) {
            created.workspace?.let { nav.push(DetailRoute.Workspace(WorkspaceKey(item.device, it))) }
            return
        }
        val key = PaneKey(item.device, pane)
        nav.push(if (item.request.opens == "shell") DetailRoute.Term(key, item.name) else DetailRoute.Chat(key, item.name))
    }
    LaunchedEffect(creations) {
        creations.forEach { item ->
            val ready = item.outcome as? CreationOutcome.Ready ?: return@forEach
            if (item.offered) return@forEach
            if (item.request.terminal != null && item.request.prompt.isNotBlank() && !ready.created.prompted) {
                scope.launch { snackbar.showSnackbar("Terminal opened. Check the agent before sending your prompt again.") }
            }
            val workspace = ready.created.workspace
            val task = item.issue
            fleet.creations.restoreFirstPrompt(item, ready.created)?.let { message ->
                scope.launch { snackbar.showSnackbar(message) }
            }
            if (task != null && workspace != null) {
                val links = fleet.issueLinks
                if (links.size >= 256) links.remove(links.keys.first())
                links[WorkspaceKey(item.device, workspace)] = task
            }
            if (item.hidden) {
                fleet.creations.dismiss(item.id)
            } else if (item.shouldOpen(nav.place, sheetShown())) {
                openCreation(item, ready.created)
            } else {
                fleet.creations.offer(item.id, ready.created)
            }
        }
    }
    @Composable
    fun Creations(modifier: Modifier) = CreationToasts(
        items = creations.filterNot { it.hidden },
        onOpen = { item -> (item.outcome as? CreationOutcome.Ready)?.let { openCreation(item, it.created) } },
        onRetry = { item -> fleet.creations.retry(item.id, nav.place) },
        onDismiss = { item -> fleet.creations.closeNotice(item.id) },
        modifier = modifier,
    )

    // What agents driving this app (`sheprd phone`) may know of, and the screens they open.
    val agentBanner by fleet.driver.banner.collectAsState()
    val agentGuide by fleet.driver.guide.collectAsState()
    val agentHighlight by fleet.driver.highlight.collectAsState()

    fun showAgent(navigation: AgentDriver.Navigation) {
        nav.closeAccount()
        when (val route = navigation.route) {
            // A tab at its root: an agent asking for a tab means the tab, not
            // the page last open over it.
            null -> when (val screen = navigation.screen) {
                AgentScreen.Home -> nav.showTab(RootTab.HOME)
                AgentScreen.Workspaces -> nav.showTab(RootTab.WORKSPACES)
                AgentScreen.PullRequests -> nav.showTab(RootTab.GITHUB)
                AgentScreen.Settings -> { nav.showTab(RootTab.SETTINGS); nav.settingsPage = SettingsPage.HUB }
                is AgentScreen.SettingsPage -> { nav.showTab(RootTab.SETTINGS); nav.settingsPage = SettingsPage.of(screen.page) }
                AgentScreen.NewWorkspace -> nav.newWorkspaceTarget = navigation.device to null
                is AgentScreen.Computer ->
                    if (nav.front != DetailRoute.Computer(screen.computer)) nav.push(DetailRoute.Computer(screen.computer))
                else -> Unit
            }
            else -> nav.replace(DetailRoute.of(route))
        }
    }

    LaunchedEffect(unlocked) { fleet.driver.unlocked = unlocked }
    LaunchedEffect(nav.tab, nav.entries, nav.settingsPage, nav.newWorkspaceTarget, nav.showVoice, nav.showAccount) {
        fleet.driver.front = agentFront(nav.tab, nav.settingsPage, nav.front, nav.newWorkspaceTarget, nav.showVoice, nav.showAccount)
    }
    LaunchedEffect(fleet) { fleet.driver.navigations.collect(::showAgent) }
    fun tappedAgent(item: AgentDriver.Banner) {
        fleet.driver.tapped(item, state.machines)?.let(::showAgent)
    }

    LaunchedEffect(state.notice) {
        val msg = state.notice ?: return@LaunchedEffect
        snackbar.showSnackbar(msg)
        fleet.clearNotice()
    }

    LaunchedEffect(deepLink) {
        if (deepLink == null) return@LaunchedEffect
        if (deepLink.openVoice) nav.showVoice = true
        if (deepLink.openNewWorkspace) nav.newWorkspaceTarget = null to null
        deepLink.openChat?.let { key -> nav.push(DetailRoute.Chat(key, "Chat")) }
        onDeepLinkConsumed()
    }

    // Biometric lock screen
    if (settings.requireBiometricLock && !unlocked) {
        LaunchedEffect(settings.requireBiometricLock, unlocked) {
            if (activity != null) {
                val unavailable = BiometricGuard.availabilityMessage(activity)
                if (unavailable != null) {
                    lockMessage = unavailable
                } else {
                    lockMessage = null
                    authenticate(activity)
                }
            }
        }
        Surface(modifier = Modifier.fillMaxSize()) {
            Column(
                modifier = Modifier.fillMaxSize().padding(32.dp),
                verticalArrangement = Arrangement.Center,
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                Icon(Icons.Default.Fingerprint, contentDescription = null, modifier = Modifier.size(64.dp), tint = MaterialTheme.colorScheme.primary)
                Spacer(Modifier.height(16.dp))
                Text("Sheprd is locked", style = MaterialTheme.typography.headlineSmall, fontWeight = FontWeight.Bold)
                lockMessage?.let { msg ->
                    Spacer(Modifier.height(8.dp))
                    Text(
                        msg,
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.error,
                        textAlign = TextAlign.Center,
                    )
                }
                Spacer(Modifier.height(16.dp))
                Button(onClick = {
                    scope.launch {
                        if (activity != null) {
                            val unavailable = BiometricGuard.availabilityMessage(activity)
                            if (unavailable != null) {
                                lockMessage = unavailable
                            } else {
                                lockMessage = null
                                authenticate(activity)
                            }
                        }
                    }
                }) { Text("Unlock") }
            }
        }
        return
    }

    val unsent by fleet.creations.unsent.collectAsState()
    unsent.firstOrNull()?.let { prompt ->
        val context = LocalContext.current
        AlertDialog(
            onDismissRequest = {},
            title = { Text("First prompt not sent") },
            text = {
                Text(buildString {
                    prompt.warning?.let { appendLine(it) }
                    append("Open a chat in ${prompt.name} and check before sending.")
                    if (prompt.hasPictures) append(" Reattach your pictures.")
                    if (prompt.text.isNotEmpty()) append("\n\n${prompt.text}")
                }, Modifier.verticalScroll(rememberScrollState()))
            },
            confirmButton = {
                if (prompt.text.isNotEmpty()) TextButton(onClick = {
                    val clipboard = context.getSystemService(android.content.ClipboardManager::class.java)
                    clipboard?.setPrimaryClip(android.content.ClipData.newPlainText("First prompt", prompt.text))
                    if (clipboard != null) fleet.creations.dismissPrompt(prompt.id)
                }) { Text("Copy prompt") }
            },
            dismissButton = {
                TextButton(onClick = { fleet.creations.dismissPrompt(prompt.id) }) { Text("Dismiss") }
            },
        )
    }

    // Lowest priority: the stack and the screens' own handlers come first. A tab
    // other than Home goes to Home before Back leaves the app.
    BackHandler(enabled = nav.entries.isEmpty() && nav.tab != RootTab.HOME) { nav.back() }

    ReviewAsker(
        fleet = fleet,
        activity = activity,
        nav = nav,
        covered = agentGuide != null || agentBanner != null,
    )

    CompositionLocalProvider(LocalAgentHighlight provides agentHighlight) {
    Column(modifier = Modifier.fillMaxSize()) {
    agentGuide?.let { guide ->
        AgentGuideBar(guide, onOpen = { tappedAgent(guide) }, onDismiss = { fleet.driver.dismiss(guide) })
    }
    Box(
        modifier = Modifier
            .weight(1f)
            .fillMaxWidth()
            // The guide's bar takes the status bar's room above the app.
            .then(if (agentGuide != null) Modifier.consumeWindowInsets(WindowInsets.statusBars) else Modifier),
    ) {
        BoxWithConstraints(modifier = Modifier.fillMaxSize()) {
        val isWide = maxWidth >= 600.dp && showsTabs
        // The split layout replaces its detail pane; the phone pushes over the tab.
        val open: (DetailRoute) -> Unit = if (isWide) nav::replace else nav::push
        val actions = TabRootActions(
            onLabelChange = { agentLabel = it },
            onOpenChat = { k, t -> open(DetailRoute.Chat(k, t)) },
            onOpenTerm = { k, t -> open(DetailRoute.Term(k, t)) },
            onOpenWorkspace = { k -> open(DetailRoute.Workspace(k)) },
            onOpenAutomations = { open(DetailRoute.Automations(it)) },
            onOpenComputer = { d -> open(DetailRoute.Computer(d)) },
            onOpenPullRequest = { pr -> open(DetailRoute.PullRequest(pr)) },
            onOpenProjects = { open(DetailRoute.Projects) },
            onOpenIssue = { issue -> open(DetailRoute.Issue(issue)) },
            onOpenLibrary = { query -> open(DetailRoute.Library(query)) },
            onOpenPair = { nav.showPair = true },
            onOpenDeployServer = { nav.showDeployServer = true },
            onDismissFailedDeploy = deployController::dismissFailedDeploy,
            onOpenVoice = { nav.showVoice = true },
            onNewWorkspace = { d, f -> nav.newWorkspaceTarget = d to f },
            onSearch = { nav.homeSearch = it },
            place = { nav.place },
            onNewProject = { d -> nav.newProjectDevice = d },
            onOpenGitHubSettings = {
                if (isWide) {
                    selectTab(RootTab.SETTINGS)
                    nav.settingsPage = SettingsPage.GITHUB
                } else {
                    nav.openSettings(SettingsPage.GITHUB)
                }
            },
            onSettingsPageChange = { nav.settingsPage = it },
            onLeaveSettings = if (isWide) null else ({ nav.back() }),
        )
        val deploying = DeployingServerRow.from(deployUi)

        @Composable
        fun TabRoot(tab: RootTab) {
            TabRootContent(
                agentLabel = agentLabel,
                tab = tab,
                scrollToTopTrigger = tabRetapTick,
                settingsPage = nav.settingsPage,
                settingsRoot = if (isWide) SettingsPage.HUB else nav.settingsRoot,
                fleet = fleet,
                activity = activity,
                deploying = deploying,
                actions = actions,
            )
        }

        @Composable
        fun Detail(entry: DetailEntry, showBack: Boolean) {
            DetailContent(
                onFilterLabel = { label ->
                    agentLabel = label
                    nav.showTab(RootTab.HOME)
                },
                entry = entry,
                fleet = fleet,
                activity = activity,
                showBack = showBack,
                onGitHubSettings = actions.onOpenGitHubSettings,
                onNewWorkspace = actions.onNewWorkspace,
                place = { nav.place },
                onBack = { nav.pop() },
                onPush = nav::push,
            )
        }

        if (isWide) {
            // Foldable / Tablet Adaptive Split View: NavigationRail + List Pane + Detail Pane
            Scaffold(
                snackbarHost = { SnackbarHost(snackbar) },
                contentWindowInsets = WindowInsets.navigationBars,
            ) { padding ->
                Row(modifier = Modifier.fillMaxSize().padding(padding).consumeWindowInsets(padding)) {
                    NavigationRail {
                        RootTab.entries.forEach { t ->
                            NavigationRailItem(
                                selected = nav.tab == t,
                                onClick = { selectTab(t) },
                                label = { Text(t.label) },
                                icon = { RootTabIcon(t, state.waitingCount) },
                            )
                        }
                    }
                    VerticalDivider()
                    Box(modifier = Modifier.width(360.dp).fillMaxHeight()) {
                        screenStates.SaveableStateProvider(StackLayer.Tab(nav.tab).stateKey) { TabRoot(nav.tab) }
                        Creations(Modifier.align(Alignment.BottomCenter).padding(bottom = Tokens.Space.l))
                    }
                    VerticalDivider()
                    PushStackHost(
                        stack = listOf<StackLayer>(StackLayer.Empty) + nav.entries.map(StackLayer::Detail),
                        onPop = { nav.pop() },
                        stateHolder = screenStates,
                        stateKey = StackLayer::stateKey,
                        modifier = Modifier.weight(1f).fillMaxHeight(),
                        label = "detail_pane",
                    ) { layer ->
                        when (layer) {
                            is StackLayer.Detail -> Detail(layer.entry, showBack = nav.entries.size > 1)
                            else -> Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                                EmptyStateView(
                                    title = "Pick a chat or workspace",
                                    subtitle = "Agents waiting on your approval appear at the top of Home.",
                                    icon = Icons.Rounded.Forum,
                                    accent = MaterialTheme.colorScheme.primary,
                                )
                            }
                        }
                    }
                }
            }
        } else {
            // Compact Phone Layout: FloatingTabBar + Full-screen Detail Stack.
            // The bar belongs to the tab's layer, so it leaves and returns with the tab
            // instead of resizing the screen being pushed or popped.
            val tabBarShown = nav.entries.isEmpty() && nav.tab != RootTab.SETTINGS && showsTabs
            val systemBar = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
            val chrome = if (showsTabs) {
                TabChrome(
                    bottomInset = FloatingTabBarInset + systemBar,
                    person = person,
                    link = accountLink(state.machines),
                    onOpenAccount = {
                        accountList.requestScrollToItem(0)
                        nav.openAccount()
                    },
                )
            } else {
                TabChrome()
            }
            Scaffold(
                snackbarHost = { SnackbarHost(snackbar, Modifier.padding(bottom = if (tabBarShown) chrome.bottomInset else 0.dp)) },
                contentWindowInsets = WindowInsets(0),
            ) { padding ->
                // The tab stays at the bottom of the stack, so popping back reveals it as it was left.
                PushStackHost(
                    stack = nav.phoneTabs().map(StackLayer::Tab) + nav.entries.map(StackLayer::Detail),
                    onPop = { nav.back() },
                    stateHolder = screenStates,
                    stateKey = StackLayer::stateKey,
                    modifier = Modifier.fillMaxSize().padding(padding).consumeWindowInsets(padding),
                    label = "detail_stack",
                ) { layer ->
                    when (layer) {
                        is StackLayer.Tab -> if (showsTabs && layer.tab != RootTab.SETTINGS) {
                            Box(Modifier.fillMaxSize()) {
                                CompositionLocalProvider(LocalTabChrome provides chrome) { TabRoot(layer.tab) }
                                FloatingTabBar(
                                    tabs = RootTab.phone.map { t ->
                                        FloatingTab(
                                            label = t.label,
                                            icon = t.painter(),
                                            selected = layer.tab == t,
                                            onSelect = { selectTab(t) },
                                            count = if (t == RootTab.HOME) state.waitingCount else 0,
                                            countLabel = "${state.waitingCount} waiting on you",
                                        )
                                    },
                                    onAdd = if (state.hasComputers) ({ nav.newWorkspaceTarget = null to null }) else null,
                                    modifier = Modifier.align(Alignment.BottomCenter),
                                )
                            }
                        } else {
                            Box(Modifier.fillMaxSize().windowInsetsPadding(WindowInsets.navigationBars)) { TabRoot(layer.tab) }
                        }
                        is StackLayer.Detail -> Box(Modifier.fillMaxSize().windowInsetsPadding(WindowInsets.navigationBars)) {
                            Detail(layer.entry, showBack = true)
                        }
                        StackLayer.Empty -> Unit
                    }
                }
            }
            // Above the whole stack, so a creation stays in view on any screen:
            // over the tab bar at a tab's root, else under the top bar, clear of
            // a chat's composer.
            Creations(
                if (tabBarShown) {
                    Modifier.align(Alignment.BottomCenter).padding(bottom = chrome.bottomInset + Tokens.Space.m)
                } else {
                    Modifier.align(Alignment.TopCenter).statusBarsPadding().padding(top = CreationToastTopOffset)
                },
            )
        }
        // A passing note shows unless a guide holds the top.
        agentBanner?.takeIf { agentGuide == null }?.let { banner ->
            AgentBannerCard(
                banner,
                onOpen = { tappedAgent(banner) },
                onDismiss = { fleet.driver.dismiss(banner) },
                modifier = Modifier.align(Alignment.TopCenter),
            )
        }
    }
    }
    }

    if (nav.showPair) {
        PairSheet(
            fleet = fleet,
            onDismiss = { nav.showPair = false },
            onOpenDeployServer = { nav.showDeployServer = true },
        )
    }

    if (nav.showDeployServer) {
        ServerDeploySheet(
            controller = deployController,
            onDismiss = { nav.showDeployServer = false },
            onOpenWorkspaces = {
                nav.showDeployServer = false
                nav.showPair = false
                selectTab(RootTab.WORKSPACES)
            },
        )
    }

    if (nav.showAccount) {
        AccountSheet(
            fleet = fleet,
            person = person,
            listState = accountList,
            startsExpanded = nav.accountExpanded,
            onDismiss = { nav.closeAccount() },
            actions = AccountSheetActions(
                onPair = { nav.showPair = true },
                onOpenComputer = { nav.push(DetailRoute.Computer(it)) },
                onOpenSettings = { nav.openSettings(it, fromSheet = true) },
            ),
        )
    }

    if (nav.showVoice) {
        VoiceCommandSheet(
            fleet = fleet,
            onDismiss = { nav.showVoice = false },
            onOpenChat = { key, title -> nav.push(DetailRoute.Chat(key, title)) },
        )
    }

    nav.newWorkspaceTarget?.let { (dev, folder) ->
        NewWorkspaceSheet(
            fleet = fleet,
            initialDevice = dev,
            initialFolder = folder,
            origin = nav.place,
            onDismiss = { nav.newWorkspaceTarget = null },
        )
    }

        nav.newProjectDevice?.let { dev ->
            NewProjectSheet(fleet = fleet, device = dev, onDismiss = { nav.newProjectDevice = null })
        }
    }
}

/** Room left for a pushed screen's top bar above the creation toasts. */
private val CreationToastTopOffset = 64.dp

/** One layer of a push stack: a tab's root, a pushed screen, or the split layout's empty pane. */
private sealed class StackLayer {
    abstract val stateKey: String

    data class Tab(val tab: RootTab) : StackLayer() {
        override val stateKey: String get() = "tab:${tab.name}"
    }

    data class Detail(val entry: DetailEntry) : StackLayer() {
        override val stateKey: String get() = entry.stateKey
    }

    data object Empty : StackLayer() {
        override val stateKey: String get() = "empty"
    }
}
