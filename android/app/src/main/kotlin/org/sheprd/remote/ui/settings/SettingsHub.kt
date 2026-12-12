package org.sheprd.remote.ui.settings

import android.content.Intent
import android.os.Build
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.VolumeUp
import androidx.compose.material.icons.rounded.AutoAwesome
import androidx.compose.material.icons.rounded.BrightnessAuto
import androidx.compose.material.icons.rounded.BugReport
import androidx.compose.material.icons.rounded.ChatBubbleOutline
import androidx.compose.material.icons.rounded.Code
import androidx.compose.material.icons.rounded.Computer
import androidx.compose.material.icons.rounded.EditNote
import androidx.compose.material.icons.rounded.DarkMode
import androidx.compose.material.icons.rounded.DataUsage
import androidx.compose.material.icons.rounded.GraphicEq
import androidx.compose.material.icons.rounded.Hub
import androidx.compose.material.icons.rounded.Info
import androidx.compose.material.icons.rounded.Key
import androidx.compose.material.icons.rounded.Keyboard
import androidx.compose.material.icons.rounded.LightMode
import androidx.compose.material.icons.rounded.Lock
import androidx.compose.material.icons.rounded.Notifications
import androidx.compose.material.icons.rounded.OpenInBrowser
import androidx.compose.material.icons.rounded.Palette
import androidx.compose.material.icons.rounded.Router
import androidx.compose.material.icons.rounded.Science
import androidx.compose.material.icons.rounded.Star
import androidx.compose.material.icons.rounded.TextFields
import androidx.compose.material.icons.rounded.WarningAmber
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay
import org.sheprd.model.AppAppearance
import org.sheprd.model.AppFeedback
import org.sheprd.model.LinkOpening
import org.sheprd.model.ProviderUsageSummary
import org.sheprd.remote.BuildConfig
import org.sheprd.remote.MainActivity
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.data.FleetUiState
import org.sheprd.remote.data.MachineLinkState
import org.sheprd.remote.data.UserSettings
import org.sheprd.remote.SheprdApp
import org.sheprd.remote.system.StoreReview
import org.sheprd.remote.ui.components.ScrollToTopEffect
import org.sheprd.remote.ui.components.openStorePage
import org.sheprd.remote.ui.components.openWebLink
import org.sheprd.remote.ui.design.SettingsBannerCard
import org.sheprd.remote.ui.design.SettingsCardItem
import org.sheprd.remote.ui.design.SettingsExpressiveGroup
import org.sheprd.remote.ui.design.SettingsIconTile
import org.sheprd.remote.ui.design.SettingsItemPosition
import org.sheprd.remote.ui.design.SettingsNavRow
import org.sheprd.remote.ui.design.SettingsSectionHeader
import org.sheprd.remote.ui.design.SettingsSwitchRow
import org.sheprd.remote.ui.design.catalog.CatalogIcon
import org.sheprd.remote.vault.VaultPhase
import org.sheprd.remote.ui.theme.SheprdColors

/** What the Settings list shows, for the hub screen and the account sheet alike. */
internal class SettingsHubModel(
    val state: FleetUiState,
    val settings: UserSettings,
    val pushError: String?,
    val providersSummary: ProviderUsageSummary,
    val vaultSummary: String,
)

/** What its rows do. */
internal class SettingsHubActions(
    val onNavigate: (SettingsPage) -> Unit,
    val onUpdate: ((UserSettings) -> UserSettings) -> Unit,
    val onOpenPair: () -> Unit,
    val onExitDemo: () -> Unit,
)

/** Collects the list's values, loading plan usage once for its Usage row. */
@Composable
internal fun rememberSettingsHubModel(fleet: FleetController): SettingsHubModel {
    val state by fleet.state.collectAsState()
    val settings by fleet.settings.collectAsState()
    val pushUi by fleet.push.ui.collectAsState()
    val context = LocalContext.current
    val vault = remember(context) { SheprdApp.from(context).vault }
    val vaultState by vault.state.collectAsState()
    LaunchedEffect(vault) { vault.load() }
    val providerEntries by ProviderUsageStore.entries.collectAsState()
    var hubNowMs by remember { mutableLongStateOf(System.currentTimeMillis()) }
    LaunchedEffect(Unit) {
        while (true) {
            val waitMs = 60_000L - (System.currentTimeMillis() % 60_000L)
            delay(waitMs.coerceAtLeast(1_000L))
            hubNowMs = System.currentTimeMillis()
        }
    }
    val providerOnlineKey = state.machines.joinToString(",") { "${it.computer.device}:${it.status}" } + ":${state.demoMode}"
    LaunchedEffect(providerOnlineKey) {
        if (ProviderUsageStore.needsInitialLoad(state.machines, state.demoMode)) {
            ProviderUsageStore.loadAll(fleet, forceRefresh = false)
            hubNowMs = System.currentTimeMillis()
        }
    }
    val providersSummary = remember(providerEntries, state.machines, hubNowMs) {
        ProviderUsageStore.summary(state.machines, hubNowMs)
    }
    return SettingsHubModel(
        state = state,
        settings = settings,
        pushError = if (settings.pushRelayEnabled) pushUi.lastError else null,
        providersSummary = providersSummary,
        vaultSummary = when (vaultState.phase) {
            VaultPhase.Loading -> ""
            VaultPhase.Absent -> "Not set up"
            VaultPhase.Ready -> vaultState.file.entries.size.let { if (it == 1) "1 secret" else "$it secrets" }
            is VaultPhase.Invalidated -> "Needs reset"
            is VaultPhase.Broken -> "Can't be read"
        },
    )
}

/** Settings as a screen of its own, where it has a tab. */
@Composable
internal fun SettingsHubPage(model: SettingsHubModel, actions: SettingsHubActions, scrollToTopTrigger: Int) {
    val listState = rememberLazyListState()
    ScrollToTopEffect(trigger = scrollToTopTrigger, listState = listState)
    LazyColumn(
        state = listState,
        modifier = Modifier.fillMaxSize(),
        contentPadding = PaddingValues(start = 16.dp, end = 16.dp, top = 4.dp, bottom = 36.dp),
        verticalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        settingsPushAlert(model, actions)
        settingsDemoBanner(model, actions)
        settingsSections(model, actions)
    }
}

/** The push relay's problem, while it has one. */
internal fun LazyListScope.settingsPushAlert(model: SettingsHubModel, actions: SettingsHubActions) {
    val pushError = model.pushError
    if (pushError != null) {
        item(key = "push_alert") {
            SettingsBannerCard(
                icon = Icons.Rounded.WarningAmber,
                tint = SettingsAccents.Warning,
                title = "Push relay attention needed",
                body = pushError,
                actionLabel = "Review Notifications",
                onAction = { actions.onNavigate(SettingsPage.NOTIFICATIONS) },
            )
            Spacer(Modifier.height(8.dp))
        }
    }
}

internal fun LazyListScope.settingsDemoBanner(model: SettingsHubModel, actions: SettingsHubActions) {
    if (model.state.demoMode) {
        item(key = "demo_banner") {
            SettingsBannerCard(
                icon = Icons.Rounded.Science,
                tint = MaterialTheme.colorScheme.tertiary,
                title = "Demo Mode Active",
                body = "Showing sample Studio and MacBook Air computers. Pair your own computer anytime.",
                actionLabel = "Pair Computer",
                onAction = actions.onOpenPair,
                secondaryActionLabel = "Exit Demo",
                onSecondaryAction = actions.onExitDemo,
            )
            Spacer(Modifier.height(8.dp))
        }
    }
}

/** Every group of settings, from Connection to Security & About. */
internal fun LazyListScope.settingsSections(model: SettingsHubModel, actions: SettingsHubActions) {
    val state = model.state
    val settings = model.settings
    val pushError = model.pushError
    val providersSummary = model.providersSummary
    val onlineCount = state.machines.count { it.presentedStatus == MachineLinkState.ONLINE }
    item(key = "sec_connection") {
        SettingsSectionHeader(title = "Connection")
        SettingsExpressiveGroup {
            SettingsNavRow(
                icon = Icons.Rounded.Computer,
                tint = SettingsAccents.Computers,
                title = "Computers",
                subtitle = SettingsFormatting.computersSummary(state.machines),
                dotColor = when {
                    onlineCount > 0 -> SheprdColors.StatusIdle
                    state.machines.isNotEmpty() -> MaterialTheme.colorScheme.onSurfaceVariant
                    else -> null
                },
                position = SettingsItemPosition.FIRST,
                onClick = { actions.onNavigate(SettingsPage.COMPUTERS) },
            )
            SettingsNavRow(
                icon = Icons.Rounded.Hub,
                tint = SettingsAccents.Fleet,
                title = "Fleet",
                subtitle = state.fleetStatus.summary,
                badgeText = when {
                    state.fleetStatus.offers.isNotEmpty() -> "+${state.fleetStatus.offers.size}"
                    !state.fleetStatus.admitted && !state.fleetStatus.pending && state.fleetStatus.joinableDevice != null -> "Join"
                    else -> null
                },
                badgeColor = SettingsAccents.Fleet,
                position = SettingsItemPosition.MIDDLE,
                onClick = { actions.onNavigate(SettingsPage.FLEET) },
            )
            SettingsNavRow(
                icon = Icons.Rounded.Router,
                tint = SettingsAccents.Relays,
                title = "Relays",
                subtitle = SettingsFormatting.relaysSummary(settings),
                position = SettingsItemPosition.MIDDLE,
                onClick = { actions.onNavigate(SettingsPage.RELAYS) },
            )
            val lentHost = remember(state.machines, settings.githubHost) {
                val target = settings.githubHost.ifBlank { "github.com" }
                state.machines.firstNotNullOfOrNull { m ->
                    val acct = m.home?.githubHosts.orEmpty().firstOrNull { it.host.equals(target, ignoreCase = true) }
                    if (acct != null) m.computer.name to acct.login else null
                }
            }
            val ghSubtitle = when {
                settings.githubToken.isNotBlank() -> SettingsFormatting.githubSummary(settings)
                lentHost != null && !lentHost.second.isNullOrBlank() -> "Using @${lentHost.second} from ${lentHost.first}"
                lentHost != null -> "Leased from ${lentHost.first}"
                else -> "Not connected"
            }
            SettingsNavRow(
                icon = Icons.Rounded.Code,
                tint = SettingsAccents.GitHub,
                title = "GitHub",
                subtitle = ghSubtitle,
                position = SettingsItemPosition.MIDDLE,
                onClick = { actions.onNavigate(SettingsPage.GITHUB) },
            )
            val providersSubtitle = when {
                providersSummary.connected == 1 -> "1 connected"
                providersSummary.connected > 1 -> "${providersSummary.connected} connected"
                else -> "Cost, tokens, and plan limits"
            }
            SettingsNavRow(
                icon = Icons.Rounded.DataUsage,
                tint = SettingsAccents.GitHub,
                title = "Usage",
                subtitle = providersSubtitle,
                badgeText = if (providersSummary.overusing > 0) "${providersSummary.overusing} overusing" else null,
                badgeColor = SettingsAccents.Warning,
                position = SettingsItemPosition.LAST,
                onClick = { actions.onNavigate(SettingsPage.PROVIDERS) },
            )
        }
    }

    item(key = "sec_experience") {
        SettingsSectionHeader(title = "Experience")
        SettingsExpressiveGroup {
            SettingsNavRow(
                icon = Icons.Rounded.Notifications,
                tint = SettingsAccents.Notifications,
                title = "Notifications",
                subtitle = SettingsFormatting.notificationsSummary(settings),
                badgeText = if (pushError != null) "Issue" else null,
                badgeColor = SettingsAccents.Warning,
                position = SettingsItemPosition.FIRST,
                onClick = { actions.onNavigate(SettingsPage.NOTIFICATIONS) },
            )
            SettingsNavRow(
                icon = Icons.Rounded.ChatBubbleOutline,
                tint = SettingsAccents.Chats,
                title = "Chats & Shortcuts",
                subtitle = SettingsFormatting.chatsSummary(settings),
                position = SettingsItemPosition.MIDDLE,
                onClick = { actions.onNavigate(SettingsPage.CHATS) },
            )
            SettingsNavRow(
                icon = Icons.Rounded.EditNote,
                tint = SettingsAccents.Chats,
                title = "Prompts",
                subtitle = if (settings.shortcuts.hasCustomIssuePrompt) "Custom issue prompt" else "Default issue prompt",
                position = SettingsItemPosition.MIDDLE,
                onClick = { actions.onNavigate(SettingsPage.PROMPTS) },
            )
            SettingsNavRow(
                icon = Icons.Rounded.GraphicEq,
                tint = SettingsAccents.Voice,
                title = "Voice",
                subtitle = settings.speechAccount.provider.title,
                position = SettingsItemPosition.MIDDLE,
                onClick = { actions.onNavigate(SettingsPage.VOICE) },
            )
            SettingsNavRow(
                icon = Icons.Rounded.Keyboard,
                tint = SettingsAccents.TerminalKeys,
                title = "Terminal Keys",
                subtitle = "${settings.termKeys.top.size} top · ${settings.termKeys.bottom.size} bottom",
                position = SettingsItemPosition.MIDDLE,
                onClick = { actions.onNavigate(SettingsPage.TERMINAL_KEYS) },
            )
            SettingsNavRow(
                icon = Icons.AutoMirrored.Rounded.VolumeUp,
                tint = SettingsAccents.Sounds,
                title = "Sounds & Haptics",
                subtitle = SettingsFormatting.soundsSummary(settings),
                position = SettingsItemPosition.LAST,
                onClick = { actions.onNavigate(SettingsPage.SOUNDS) },
            )
        }
    }

    item(key = "sec_appearance") {
        SettingsSectionHeader(title = "Appearance")
        SettingsExpressiveGroup {
            SettingsCardItem(position = SettingsItemPosition.FIRST) {
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(horizontal = 16.dp, vertical = 14.dp),
                    verticalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(14.dp),
                    ) {
                        SettingsIconTile(
                            icon = Icons.Rounded.Palette,
                            tint = MaterialTheme.colorScheme.primary,
                        )
                        Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                            Text(
                                text = "Theme",
                                style = MaterialTheme.typography.bodyLarge,
                                fontWeight = FontWeight.Medium,
                            )
                            Text(
                                text = "Terminals always stay dark",
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                    }
                    SingleChoiceSegmentedButtonRow(modifier = Modifier.fillMaxWidth()) {
                        val entries = AppAppearance.entries
                        entries.forEachIndexed { idx, app ->
                            val modeIcon = when (app) {
                                AppAppearance.SYSTEM -> Icons.Rounded.BrightnessAuto
                                AppAppearance.LIGHT -> Icons.Rounded.LightMode
                                AppAppearance.DARK -> Icons.Rounded.DarkMode
                            }
                            SegmentedButton(
                                selected = settings.appearance == app,
                                onClick = { actions.onUpdate { it.copy(appearance = app) } },
                                shape = SegmentedButtonDefaults.itemShape(idx, entries.size),
                                icon = {
                                    Icon(
                                        imageVector = modeIcon,
                                        contentDescription = null,
                                        modifier = Modifier.size(16.dp),
                                    )
                                },
                                label = {
                                    Text(
                                        text = app.title,
                                        maxLines = 1,
                                        softWrap = false,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                },
                            )
                        }
                    }
                }
            }

            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                SettingsSwitchRow(
                    icon = Icons.Rounded.AutoAwesome,
                    tint = MaterialTheme.colorScheme.tertiary,
                    title = "Use Wallpaper Colors",
                    subtitle = "Replaces Sheprd's colors with ones from your wallpaper.",
                    checked = settings.dynamicColor,
                    position = SettingsItemPosition.MIDDLE,
                    onCheckedChange = { on -> actions.onUpdate { it.copy(dynamicColor = on) } },
                )
            }

            SettingsNavRow(
                icon = Icons.Rounded.TextFields,
                tint = SettingsAccents.Font,
                title = "Font & Text Size",
                subtitle = SettingsFormatting.fontSummary(settings),
                badgeText = if (settings.appFont.isMonospace) "Mono" else null,
                badgeColor = SettingsAccents.Font,
                position = SettingsItemPosition.MIDDLE,
                onClick = { actions.onNavigate(SettingsPage.FONT) },
            )

            SettingsCardItem(position = SettingsItemPosition.LAST) {
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(horizontal = 16.dp, vertical = 14.dp),
                    verticalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(14.dp),
                    ) {
                        SettingsIconTile(
                            icon = Icons.Rounded.OpenInBrowser,
                            tint = SettingsAccents.Links,
                        )
                        Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                            Text(
                                text = "Open Links In",
                                style = MaterialTheme.typography.bodyLarge,
                                fontWeight = FontWeight.Medium,
                            )
                            Text(
                                text = settings.linkOpening.title,
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                    }
                    SingleChoiceSegmentedButtonRow(modifier = Modifier.fillMaxWidth()) {
                        val choices = LinkOpening.entries
                        choices.forEachIndexed { idx, lo ->
                            val shortLabel = when (lo) {
                                LinkOpening.IN_APP -> "In-App"
                                LinkOpening.SYSTEM -> "Browser"
                            }
                            SegmentedButton(
                                selected = settings.linkOpening == lo,
                                onClick = { actions.onUpdate { it.copy(linkOpening = lo) } },
                                shape = SegmentedButtonDefaults.itemShape(idx, choices.size),
                                label = { Text(shortLabel, maxLines = 1) },
                            )
                        }
                    }
                }
            }
        }
    }

    if (BuildConfig.DEBUG) {
        item(key = "sec_debug_catalog") {
            val context = LocalContext.current
            SettingsSectionHeader(title = "Debug")
            SettingsExpressiveGroup {
                SettingsNavRow(
                    icon = CatalogIcon,
                    tint = MaterialTheme.colorScheme.primary,
                    title = "Design Catalog",
                    subtitle = "Every design component and specimen screen",
                    position = SettingsItemPosition.SINGLE,
                    onClick = {
                        context.startActivity(
                            Intent(context, MainActivity::class.java)
                                .putExtra(MainActivity.EXTRA_CATALOG, true)
                                .addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP),
                        )
                    },
                )
            }
        }
    }

    item(key = "sec_feedback") {
        val context = LocalContext.current
        SettingsSectionHeader(title = "Feedback")
        SettingsExpressiveGroup {
            // Google Play only takes ratings for an app it installed.
            if (StoreReview.AVAILABLE) {
                SettingsNavRow(
                    icon = Icons.Rounded.Star,
                    tint = SettingsAccents.Warning,
                    title = "Rate Sheprd",
                    subtitle = "Google Play",
                    position = SettingsItemPosition.FIRST,
                    onClick = { openStorePage(context) },
                )
            }
            SettingsNavRow(
                icon = Icons.Rounded.BugReport,
                tint = SettingsAccents.Chats,
                title = "Report a Problem",
                subtitle = "Opens a public GitHub issue",
                position = if (StoreReview.AVAILABLE) SettingsItemPosition.LAST else SettingsItemPosition.SINGLE,
                onClick = {
                    val url = AppFeedback.issueUrl(BuildConfig.VERSION_NAME, "Android ${Build.VERSION.RELEASE}")
                    openWebLink(context, url, settings.linkOpening)
                },
            )
        }
    }

    item(key = "sec_privacy_about") {
        SettingsSectionHeader(title = "Security & About")
        SettingsExpressiveGroup {
            SettingsNavRow(
                icon = Icons.Rounded.Lock,
                tint = SettingsAccents.Privacy,
                title = "Privacy & Storage",
                subtitle = SettingsFormatting.privacySummary(settings),
                badgeText = if (settings.requireBiometricLock) "Locked" else null,
                badgeColor = SheprdColors.StatusIdle,
                position = SettingsItemPosition.FIRST,
                onClick = { actions.onNavigate(SettingsPage.PRIVACY) },
            )
            SettingsNavRow(
                icon = Icons.Rounded.Key,
                tint = SettingsAccents.Privacy,
                title = "Vault",
                subtitle = model.vaultSummary,
                position = SettingsItemPosition.MIDDLE,
                onClick = { actions.onNavigate(SettingsPage.VAULT) },
            )
            SettingsNavRow(
                icon = Icons.Rounded.Info,
                tint = MaterialTheme.colorScheme.onSurfaceVariant,
                title = "Version ${BuildConfig.VERSION_NAME}",
                subtitle = "Changelog",
                position = SettingsItemPosition.LAST,
                onClick = { actions.onNavigate(SettingsPage.CHANGELOG) },
            )
        }
    }
}
