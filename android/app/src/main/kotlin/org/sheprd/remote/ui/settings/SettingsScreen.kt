package org.sheprd.remote.ui.settings

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.material.icons.rounded.Notifications
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.fragment.app.FragmentActivity
import kotlinx.coroutines.launch
import org.sheprd.model.AgentSettingsPage
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.data.UserSettings
import org.sheprd.remote.SheprdApp
import org.sheprd.remote.ui.navigation.PushStackHost
import org.sheprd.remote.ui.settings.vault.VaultSettingsPage

enum class SettingsPage(val title: String) {
    HUB("Settings"),
    COMPUTERS("Computers"),
    FLEET("Fleet"),
    RELAYS("Relays"),
    GITHUB("GitHub"),
    PROVIDERS("Usage"),
    NOTIFICATIONS("Notifications"),
    CHATS("Chats & Shortcuts"),
    PROMPTS("Prompts"),
    VOICE("Voice"),
    TERMINAL_KEYS("Terminal Keys"),
    SOUNDS("Sounds & Haptics"),
    FONT("Font & Text Size"),
    PRIVACY("Privacy & Storage"),
    VAULT("Vault"),
    CHANGELOG("Changelog"),
    ;

    /** The page as agents name it (`control::phone::SettingsPage`); null for the hub and pages iOS lacks. */
    val agentPage: AgentSettingsPage?
        get() = when (this) {
            // The vault is not an agent-visible page: agents must not browse it.
            HUB, FONT, VAULT, CHANGELOG -> null
            COMPUTERS -> AgentSettingsPage.COMPUTERS
            FLEET -> AgentSettingsPage.FLEET
            RELAYS -> AgentSettingsPage.RELAYS
            GITHUB -> AgentSettingsPage.GITHUB
            PROVIDERS -> AgentSettingsPage.PROVIDERS
            NOTIFICATIONS -> AgentSettingsPage.NOTIFICATIONS
            CHATS, PROMPTS -> AgentSettingsPage.CHATS
            VOICE -> AgentSettingsPage.VOICE
            TERMINAL_KEYS -> AgentSettingsPage.TERMINAL_KEYS
            SOUNDS -> AgentSettingsPage.SOUNDS
            PRIVACY -> AgentSettingsPage.PRIVACY
        }

    companion object {
        /** The page showing [page]; iOS's nested delivery and desk-hold pages are on Notifications here, its text shortcuts on Chats. */
        fun of(page: AgentSettingsPage): SettingsPage = when (page) {
            AgentSettingsPage.CHATS, AgentSettingsPage.TEXT_SHORTCUTS -> CHATS
            AgentSettingsPage.COMPUTERS -> COMPUTERS
            AgentSettingsPage.DELIVERY, AgentSettingsPage.DESK_HOLD, AgentSettingsPage.NOTIFICATIONS -> NOTIFICATIONS
            AgentSettingsPage.FLEET -> FLEET
            AgentSettingsPage.GITHUB -> GITHUB
            AgentSettingsPage.PRIVACY -> PRIVACY
            AgentSettingsPage.PROVIDERS -> PROVIDERS
            AgentSettingsPage.RELAYS -> RELAYS
            AgentSettingsPage.SOUNDS -> SOUNDS
            AgentSettingsPage.TERMINAL_KEYS -> TERMINAL_KEYS
            AgentSettingsPage.VOICE -> VOICE
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun SettingsScreen(
    fleet: FleetController,
    activity: FragmentActivity?,
    initialPage: SettingsPage = SettingsPage.HUB,
    /** The page at the bottom, which [onBack] leaves: one opened by itself has no hub beneath it. */
    rootPage: SettingsPage = SettingsPage.HUB,
    scrollToTopTrigger: Int = 0,
    onOpenPair: () -> Unit,
    onOpenDeployServer: () -> Unit = {},
    onOpenComputer: (String) -> Unit,
    onPageChange: (SettingsPage) -> Unit = {},
    onBack: (() -> Unit)? = null,
) {
    val state by fleet.state.collectAsState()
    val settings by fleet.settings.collectAsState()
    val pushUi by fleet.push.ui.collectAsState()
    val hub = rememberSettingsHubModel(fleet)
    val scope = rememberCoroutineScope()
    val context = LocalContext.current
    val vault = remember(context) { SheprdApp.from(context).vault }
    val vaultState by vault.state.collectAsState()
    var page by remember(initialPage) { mutableStateOf(initialPage) }
    val pageStates = rememberSaveableStateHolder()
    // The root view follows the page, for agents asking which is in front.
    LaunchedEffect(page) { onPageChange(page) }
    var hubScrollTrigger by remember { mutableIntStateOf(0) }
    var lastRetap by remember { mutableIntStateOf(scrollToTopTrigger) }

    LaunchedEffect(scrollToTopTrigger) {
        if (scrollToTopTrigger != lastRetap) {
            lastRetap = scrollToTopTrigger
            if (page != SettingsPage.HUB) {
                page = SettingsPage.HUB
            } else {
                hubScrollTrigger++
            }
        }
    }

    fun update(transform: (UserSettings) -> UserSettings) {
        scope.launch { fleet.repository.updateSettings(transform) }
    }

    val notifPermLauncher = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) {}

    val scrollBehavior = TopAppBarDefaults.pinnedScrollBehavior()
    // Shared by the Usage page and its top bar's Share on X action.
    val usageShare = rememberUsageShareSelection()

    Column(
        modifier = Modifier
            .fillMaxSize()
            .nestedScroll(scrollBehavior.nestedScrollConnection),
    ) {
        val leave: (() -> Unit)? = if (page != rootPage) ({ page = rootPage }) else onBack
        if (leave != null) {
            TopAppBar(
                title = {
                    Text(
                        text = page.title,
                        fontWeight = FontWeight.SemiBold,
                    )
                },
                navigationIcon = {
                    IconButton(onClick = leave) {
                        Icon(Icons.AutoMirrored.Rounded.ArrowBack, contentDescription = "Back")
                    }
                },
                actions = {
                    if (page == SettingsPage.PROVIDERS) UsageShareAction(fleet, usageShare)
                },
                scrollBehavior = scrollBehavior,
                colors = TopAppBarDefaults.topAppBarColors(
                    containerColor = Color.Transparent,
                    scrolledContainerColor = MaterialTheme.colorScheme.surfaceContainer,
                ),
            )
        }

        // A page pushes over the hub like any stacked screen, and Back (or its
        // predictive gesture) returns to the hub, or to what opened it.
        PushStackHost(
            stack = if (page == rootPage) listOf(rootPage) else listOf(rootPage, page),
            onPop = { page = rootPage },
            stateHolder = pageStates,
            stateKey = { it.name },
            label = "settings_page",
            modifier = Modifier
                .fillMaxSize()
                .then(if (leave == null) Modifier.statusBarsPadding() else Modifier),
        ) { activePage ->
            when (activePage) {
                SettingsPage.HUB -> SettingsHubPage(
                    model = hub,
                    actions = SettingsHubActions(
                        onNavigate = { page = it },
                        onUpdate = ::update,
                        onOpenPair = onOpenPair,
                        onExitDemo = { fleet.exitDemo() },
                    ),
                    scrollToTopTrigger = hubScrollTrigger,
                )

                SettingsPage.COMPUTERS -> ComputersSettingsPage(
                    machines = state.machines,
                    onOpenPair = onOpenPair,
                    onOpenDeployServer = onOpenDeployServer,
                    onOpenComputer = onOpenComputer,
                )

                SettingsPage.FLEET -> FleetSettingsPage(
                    fleetStatus = state.fleetStatus,
                    pairedCount = state.machines.size,
                    heldFingerprints = state.machines.mapTo(hashSetOf()) { it.computer.fingerprint.hex.lowercase() },
                    onJoinFleet = { fleet.joinFleet() },
                    onCancelJoin = { fleet.cancelFleetJoin() },
                    onLinkAllHosts = { fleet.linkFleetHosts() },
                    onLinkHost = { host -> fleet.linkFleetHosts(listOf(host)) },
                    onRefresh = { fleet.refreshFleet() },
                )

                SettingsPage.RELAYS -> RelaysSettingsPage(
                    settings = settings,
                    onUpdate = ::update,
                    onOpenDeployServer = onOpenDeployServer,
                )

                SettingsPage.GITHUB -> GitHubSettingsPage(
                    fleet = fleet,
                    machines = state.machines,
                    settings = settings,
                    onUpdate = ::update,
                )

                SettingsPage.PROVIDERS -> UsagePage(
                    fleet = fleet,
                    share = usageShare,
                )

                SettingsPage.NOTIFICATIONS -> NotificationsSettingsPage(
                    fleet = fleet,
                    state = state,
                    settings = settings,
                    pushUi = pushUi,
                    onRequestPermission = { notifPermLauncher.launch(it) },
                    onUpdate = ::update,
                )

                SettingsPage.CHATS -> ChatsSettingsPage(
                    settings = settings,
                    onUpdate = ::update,
                )

                SettingsPage.PROMPTS -> PromptsSettingsPage(
                    settings = settings,
                    onUpdate = ::update,
                )

                SettingsPage.VOICE -> VoiceSettingsPage(
                    settings = settings,
                    onUpdate = ::update,
                )

                SettingsPage.TERMINAL_KEYS -> TerminalKeysSettingsPage(
                    settings = settings,
                    onUpdate = ::update,
                )

                SettingsPage.SOUNDS -> SoundsSettingsPage(
                    settings = settings,
                    onUpdate = ::update,
                )

                SettingsPage.FONT -> FontSettingsPage(
                    settings = settings,
                    onUpdate = ::update,
                )

                SettingsPage.PRIVACY -> PrivacySettingsPage(
                    fleet = fleet,
                    activity = activity,
                    settings = settings,
                    onUpdate = ::update,
                )

                SettingsPage.CHANGELOG -> ChangelogPage()

                SettingsPage.VAULT -> VaultSettingsPage(
                    controller = vault,
                    activity = activity,
                    machines = state.machines,
                    appLockOn = settings.requireBiometricLock,
                )
            }
        }
    }
}
