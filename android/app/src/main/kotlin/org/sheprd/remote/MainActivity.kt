package org.sheprd.remote

import android.content.Intent
import android.graphics.Color
import android.os.Bundle
import android.view.WindowManager
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.Modifier
import androidx.fragment.app.FragmentActivity
import androidx.lifecycle.lifecycleScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import org.sheprd.model.AppAppearance
import org.sheprd.model.ChatLink
import org.sheprd.model.PaneKey
import org.sheprd.remote.system.LiveSyncService
import org.sheprd.remote.ui.PendingDeepLink
import org.sheprd.remote.ui.RootScreen
import org.sheprd.remote.ui.design.LocalIsDarkTheme
import org.sheprd.remote.ui.design.catalog.AgentViewSamples
import org.sheprd.remote.ui.design.catalog.CatalogPage
import org.sheprd.remote.ui.design.catalog.CatalogScreen
import org.sheprd.remote.ui.theme.SheprdTheme

class MainActivity : FragmentActivity() {
    private val pendingLink = mutableStateOf<PendingDeepLink?>(null)

    /** The Design Catalog request, debug builds only; each request gets a fresh screen. */
    private data class CatalogOpen(val page: CatalogPage?, val appearance: AppAppearance?, val serial: Int)
    private val catalog = mutableStateOf<CatalogOpen?>(null)
    private var catalogSerial = 0

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        // A recreated activity (rotation, appearance) already handled its launch intent.
        if (savedInstanceState == null) handleIntent(intent)

        val app = SheprdApp.from(this)
        setContent {
            val settings by app.fleet.settings.collectAsState()

            // Hide app contents in Android Recents when Biometric App Lock is active.
            LaunchedEffect(settings.requireBiometricLock) {
                if (settings.requireBiometricLock) {
                    window.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
                } else {
                    window.clearFlags(WindowManager.LayoutParams.FLAG_SECURE)
                }
            }

            SheprdTheme(
                appearance = settings.appearance,
                dynamicColor = settings.dynamicColor,
                appFont = settings.appFont,
                textSize = settings.textSize,
            ) {
                // The clock and icons follow the app's appearance, which may differ from the system's.
                val dark = LocalIsDarkTheme.current
                LaunchedEffect(dark) {
                    val bars = SystemBarStyle.auto(Color.TRANSPARENT, Color.TRANSPARENT) { dark }
                    enableEdgeToEdge(statusBarStyle = bars)
                }
                Box(Modifier.fillMaxSize()) {
                    RootScreen(
                        fleet = app.fleet,
                        activity = this@MainActivity,
                        deepLink = pendingLink.value,
                        onDeepLinkConsumed = { pendingLink.value = null },
                    )
                    val open = catalog.value
                    if (open != null) {
                        // A requested appearance overrides the saved one for the
                        // catalog only, so screenshots show what they are named for.
                        SheprdTheme(
                            appearance = open.appearance ?: settings.appearance,
                            dynamicColor = settings.dynamicColor,
                            appFont = settings.appFont,
                            textSize = settings.textSize,
                        ) {
                            key(open) { CatalogScreen(initialPage = open.page, onClose = { catalog.value = null }) }
                        }
                    }
                }
            }
        }
    }

    private var recapUpdates: Job? = null

    override fun onStart() {
        super.onStart()
        val app = SheprdApp.from(this)
        app.morning.resume()
        recapUpdates = lifecycleScope.launch {
            app.morning.collect(app.fleet.state)
        }
    }

    override fun onStop() {
        val app = SheprdApp.from(this)
        recapUpdates?.cancel()
        if (!isChangingConfigurations) app.morning.leave(app.fleet.state.value)
        super.onStop()
    }

    override fun onResume() {
        super.onResume()
        val app = SheprdApp.from(this)
        app.fleet.onForeground()
        // On start and each return to the foreground; the controller keeps it to once an hour.
        app.announcements.refresh()
        if (app.fleet.settings.value.backgroundSync && !LiveSyncService.isRunning) {
            LiveSyncService.setRunning(this, true)
        }
        app.serverDeploy.onActivityResumed()
    }
    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        handleIntent(intent)
    }

    private fun handleIntent(intent: Intent?) {
        if (BuildConfig.DEBUG && intent?.getBooleanExtra(EXTRA_CATALOG, false) == true) {
            catalogSerial += 1
            catalog.value = CatalogOpen(
                page = CatalogPage.fromId(intent.getStringExtra(EXTRA_CATALOG_PAGE)),
                appearance = catalogAppearance(intent.getStringExtra(EXTRA_CATALOG_APPEARANCE)),
                serial = catalogSerial,
            )
            return
        }
        if (BuildConfig.DEBUG && intent?.getStringExtra(EXTRA_SAMPLE_CHAT) == "components") {
            pendingLink.value = PendingDeepLink(openChat = SheprdApp.from(this).fleet.showSampleChat(AgentViewSamples.chat))
            return
        }
        val data = intent?.data?.toString() ?: return
        val app = SheprdApp.from(this)
        when {
            data.startsWith("herdr-remote://oauth/digitalocean") || data.startsWith("sheprd://oauth/digitalocean") -> {
                app.serverDeploy.handleOAuthCallback(data)
            }
            data.startsWith("herdr-remote://voice") || data.startsWith("sheprd://voice") -> {
                pendingLink.value = PendingDeepLink(openVoice = true)
            }
            data.startsWith("herdr-remote://new-workspace") || data.startsWith("sheprd://new-workspace") -> {
                pendingLink.value = PendingDeepLink(openNewWorkspace = true)
            }
            else -> {
                val chat = ChatLink.parse(data) ?: return
                val fpPrefix = chat.fingerprintPrefix
                val pcName = chat.computer
                val machines = app.fleet.state.value.machines
                val matched = machines.firstOrNull { m ->
                    (fpPrefix != null && m.computer.fingerprint.hex.startsWith(fpPrefix, ignoreCase = true)) ||
                        (pcName != null && m.computer.name.equals(pcName, ignoreCase = true))
                } ?: machines.firstOrNull()
                if (matched != null) {
                    pendingLink.value = PendingDeepLink(openChat = PaneKey(matched.computer.device, chat.pane))
                }
            }
        }
    }

    companion object {
        /** Debug builds: `--ez catalog true` opens the Design Catalog. */
        const val EXTRA_CATALOG = "catalog"

        /** Debug builds: `--es catalogPage ID` opens one catalog page (`CatalogPage.id`). */
        const val EXTRA_CATALOG_PAGE = "catalogPage"

        /**
         * Debug builds: `--es catalogAppearance dark|light` draws the catalog in
         * that appearance without changing the saved setting.
         */
        const val EXTRA_CATALOG_APPEARANCE = "catalogAppearance"

        /** Debug builds: `--es sampleChat components` opens a chat with a running component, as iOS's `-sampleChat`. */
        const val EXTRA_SAMPLE_CHAT = "sampleChat"

        /** The appearance a `catalogAppearance` extra names, or null to keep the saved one. */
        internal fun catalogAppearance(value: String?): AppAppearance? = when (value?.lowercase()) {
            "dark" -> AppAppearance.DARK
            "light" -> AppAppearance.LIGHT
            else -> null
        }
    }
}
