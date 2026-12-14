package org.sheprd.remote

import android.app.Application
import android.util.Log
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.SupervisorJob
import org.sheprd.fleetlog.FleetLogNative
import org.sheprd.remote.data.AnnouncementRules
import org.sheprd.remote.data.AnnouncementsController
import org.sheprd.remote.data.AppRepository
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.data.HttpAnnouncementSource
import org.sheprd.remote.data.MorningReturn
import org.sheprd.remote.data.PrefsAnnouncementStore
import org.sheprd.remote.deploy.ServerDeployController
import org.sheprd.remote.system.SheprdNotifications
import org.sheprd.remote.vault.AndroidVaultKeys
import org.sheprd.remote.vault.VaultController
import org.sheprd.remote.vault.VaultFileStore

/**
 * Application entry point owning the singleton [AppRepository] and [FleetController]
 * so Activities, Glance widgets, Quick Settings tiles, Share targets, and notification
 * receivers share one live connection pool and cached state.
 */
class SheprdApp : Application() {
    internal val morning by lazy { MorningReturn(this) }
    lateinit var repository: AppRepository
        private set
    lateinit var fleet: FleetController
        private set
    lateinit var serverDeploy: ServerDeployController
        private set

    /** The secret vault; built on first use, since most launches never open it. */
    val vault: VaultController by lazy {
        VaultController(AndroidVaultKeys(this), VaultFileStore(this), MainScope())
    }

    /** The maintainer's message pinned at the top of Home, checked by the Rust verifier. */
    val announcements: AnnouncementsController by lazy {
        AnnouncementsController(
            scope = CoroutineScope(SupervisorJob() + Dispatchers.IO),
            store = PrefsAnnouncementStore(this),
            source = HttpAnnouncementSource(),
            call = FleetLogNative::call,
            version = AnnouncementRules.clientVersion(BuildConfig.VERSION_NAME),
            log = { Log.i("SheprdAnnouncements", it) },
        )
    }

    override fun onCreate() {
        super.onCreate()
        SheprdNotifications.createChannels(this)
        repository = AppRepository(this)
        fleet = FleetController(this, repository)
        serverDeploy = ServerDeployController(this, fleet)
    }

    companion object {
        fun from(context: android.content.Context): SheprdApp =
            context.applicationContext as SheprdApp
    }
}
