package org.sheprd.remote.ui.chat

import android.content.Intent
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Android
import androidx.compose.material.icons.filled.Download
import androidx.compose.material.icons.automirrored.filled.InsertDriveFile
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.OpenInBrowser
import androidx.compose.material.icons.filled.Security
import androidx.compose.material.icons.filled.Share
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import kotlinx.coroutines.launch
import org.sheprd.model.InstallLink
import org.sheprd.model.LinkOpening
import org.sheprd.model.SharedFileLink
import org.sheprd.model.VideoSource
import org.sheprd.model.formatByteSize
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.system.ApkInstallOutcome
import org.sheprd.remote.system.ApkInstaller
import org.sheprd.remote.ui.components.openLocalFile
import org.sheprd.remote.ui.components.openWebLink
import org.sheprd.remote.ui.components.shareLocalFile
import java.io.File

private enum class FileSheetPhase {
    IDLE,
    DOWNLOADING,
    INSTALLING,
    AWAITING_CONFIRM,
    READY,
    DONE,
}

/**
 * Sheet for a shared file (`sheprd://file/{uuid}-{name}`) tapped in chat.
 *
 * For `.apk` files on the `direct` flavor, downloads the APK over the authenticated,
 * end-to-end encrypted connection and launches Android's package installer directly.
 * On the `play` flavor (which omits `REQUEST_INSTALL_PACKAGES`), opens the temporary
 * relay install page in the browser or lets the user download and share the file.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun SharedFileSheet(
    fleet: FleetController,
    deviceId: String,
    file: SharedFileLink,
    onDismiss: () -> Unit,
) {
    val context = LocalContext.current
    val lifecycleOwner = LocalLifecycleOwner.current
    val scope = rememberCoroutineScope()

    var phase by remember(file.id) { mutableStateOf(FileSheetPhase.IDLE) }
    var downloadedBytes by remember(file.id) { mutableLongStateOf(0L) }
    var totalBytes by remember(file.id) { mutableLongStateOf(-1L) }
    var localFile by remember(file.id) { mutableStateOf<File?>(null) }
    var error by remember(file.id) { mutableStateOf<String?>(null) }
    var statusNote by remember(file.id) { mutableStateOf<String?>(null) }
    var activeSessionId by remember(file.id) { mutableStateOf<Int?>(null) }
    var canInstall by remember(file.id) { mutableStateOf(ApkInstaller.canRequestInstalls(context)) }
    var relayLink by remember(file.id) { mutableStateOf<InstallLink?>(null) }
    var openingRelayLink by remember(file.id) { mutableStateOf(false) }

    val video = VideoSource.isFile(file.filename)
    val cache = fleet.repository.cache
    val dest = File(cache.shared, file.id)
    DisposableEffect(cache, dest) {
        val hold = cache.hold(dest, handoff = true)
        onDispose { hold.close() }
    }

    // Re-check unknown-app-sources permission when returning from Android Settings.
    DisposableEffect(lifecycleOwner) {
        val observer = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_RESUME && ApkInstaller.canInstallInApp) {
                canInstall = ApkInstaller.canRequestInstalls(context)
            }
        }
        lifecycleOwner.lifecycle.addObserver(observer)
        onDispose { lifecycleOwner.lifecycle.removeObserver(observer) }
    }

    // Listen for Android PackageInstaller session callbacks.
    LaunchedEffect(file.id) {
        if (!ApkInstaller.canInstallInApp) return@LaunchedEffect
        ApkInstaller.outcomes.collect { outcome ->
            val expected = activeSessionId ?: return@collect
            if (outcome.sessionId != expected) return@collect
            when (outcome) {
                is ApkInstallOutcome.PendingConfirmation -> {
                    phase = FileSheetPhase.AWAITING_CONFIRM
                    statusNote = "Confirm Install in Android’s prompt."
                }
                is ApkInstallOutcome.Succeeded -> {
                    phase = FileSheetPhase.DONE
                    statusNote = "Installed ${file.filename}."
                    error = null
                }
                is ApkInstallOutcome.Cancelled -> {
                    phase = FileSheetPhase.READY
                    statusNote = "Installation cancelled."
                }
                is ApkInstallOutcome.Failed -> {
                    phase = FileSheetPhase.READY
                    error = outcome.message
                    statusNote = null
                }
            }
        }
    }

    // Play flavor pre-loads the relay install link for `.apk` so Open in Browser is one tap.
    LaunchedEffect(file.id) {
        if (file.isAndroidApp && !ApkInstaller.canInstallInApp) {
            openingRelayLink = true
            runCatching {
                val (client, bearer) = fleet.sessionFor(deviceId)
                client.installLink(file.id, bearer)
            }.onSuccess { link ->
                relayLink = link
            }.onFailure { err ->
                error = err.message ?: "Could not open relay install link."
            }
            openingRelayLink = false
        }
    }

    fun startDownload(installAfter: Boolean) {
        phase = FileSheetPhase.DOWNLOADING
        downloadedBytes = 0L
        totalBytes = -1L
        error = null
        statusNote = null
        scope.launch {
            runCatching {
                val (client, bearer) = fleet.sessionFor(deviceId)
                client.downloadSharedFile(file.id, dest, bearer) { got, total ->
                    downloadedBytes = got
                    totalBytes = total
                }
            }.onSuccess { downloaded ->
                cache.changed()
                localFile = downloaded
                if (installAfter && file.isAndroidApp && ApkInstaller.canInstallInApp) {
                    phase = FileSheetPhase.INSTALLING
                    runCatching {
                        ApkInstaller.installApk(context, downloaded)
                    }.onSuccess { sessionId ->
                        activeSessionId = sessionId
                        statusNote = "Preparing Android installer…"
                    }.onFailure { err ->
                        phase = FileSheetPhase.READY
                        error = err.message ?: "Could not start Android installer."
                    }
                } else {
                    phase = FileSheetPhase.READY
                    if (video) openLocalFile(context, downloaded, file.filename)
                    statusNote = "Downloaded (${formatByteSize(downloaded.length())})."
                }
            }.onFailure { err ->
                phase = FileSheetPhase.IDLE
                error = err.message ?: "Download failed."
            }
        }
    }

    LaunchedEffect(file.id) {
        if (video && phase == FileSheetPhase.IDLE) startDownload(installAfter = false)
    }

    fun shareRelayInstallPage() {
        openingRelayLink = true
        error = null
        scope.launch {
            val resolved = relayLink ?: runCatching {
                val (client, bearer) = fleet.sessionFor(deviceId)
                client.installLink(file.id, bearer)
            }.onSuccess { relayLink = it }.onFailure { err ->
                error = err.message ?: "Could not open relay install link."
            }.getOrNull()
            openingRelayLink = false
            if (resolved != null) {
                val share = Intent(Intent.ACTION_SEND).apply {
                    type = "text/plain"
                    putExtra(Intent.EXTRA_SUBJECT, "Install ${resolved.title} ${resolved.version}")
                    putExtra(Intent.EXTRA_TEXT, resolved.page)
                }
                context.startActivity(Intent.createChooser(share, "Share Install Page"))
            }
        }
    }

    ModalBottomSheet(onDismissRequest = onDismiss) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 20.dp)
                .padding(bottom = 28.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Icon(
                    imageVector = when {
                        video -> Icons.Default.PlayArrow
                        file.isAndroidApp -> Icons.Default.Android
                        else -> Icons.AutoMirrored.Filled.InsertDriveFile
                    },
                    contentDescription = null,
                    tint = MaterialTheme.colorScheme.primary,
                    modifier = Modifier.size(32.dp),
                )
                Column(modifier = Modifier.weight(1f)) {
                    Text(
                        text = relayLink?.title ?: file.filename,
                        style = MaterialTheme.typography.titleMedium,
                        fontWeight = FontWeight.SemiBold,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                    val subtitle = when {
                        relayLink != null -> "Version ${relayLink!!.version} · ${file.filename}"
                        file.isAndroidApp && ApkInstaller.canInstallInApp ->
                            "Android app · downloads over your encrypted Sheprd connection"
                        file.isAndroidApp ->
                            "Android app · open the relay install page in your browser"
                        file.isIosApp ->
                            "iOS app (.ipa) · cannot be installed on Android"
                        else -> "Shared from your paired computer"
                    }
                    Text(
                        text = subtitle,
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }

            if (phase == FileSheetPhase.DOWNLOADING) {
                val fraction = if (totalBytes > 0L) {
                    (downloadedBytes.toFloat() / totalBytes.toFloat()).coerceIn(0f, 1f)
                } else null
                if (fraction != null) {
                    LinearProgressIndicator(progress = { fraction }, modifier = Modifier.fillMaxWidth())
                    Text(
                        text = "Downloading ${formatByteSize(downloadedBytes)} of ${formatByteSize(totalBytes)}…",
                        style = MaterialTheme.typography.labelMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                } else {
                    LinearProgressIndicator(modifier = Modifier.fillMaxWidth())
                    Text(
                        text = if (downloadedBytes > 0L) "Downloading ${formatByteSize(downloadedBytes)}…" else "Connecting…",
                        style = MaterialTheme.typography.labelMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            } else if (phase == FileSheetPhase.INSTALLING || phase == FileSheetPhase.AWAITING_CONFIRM) {
                LinearProgressIndicator(modifier = Modifier.fillMaxWidth())
            }

            statusNote?.let { note ->
                Text(note, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.primary)
            }
            error?.let { err ->
                Text(err, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.error)
            }

            val busy = phase == FileSheetPhase.DOWNLOADING || phase == FileSheetPhase.INSTALLING

            when {
                file.isAndroidApp && ApkInstaller.canInstallInApp -> {
                    if (!canInstall) {
                        Text(
                            text = "Allow Sheprd to install apps once in Android Settings so over-the-air builds can install directly.",
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                        Button(
                            onClick = { ApkInstaller.openUnknownSourcesSettings(context) },
                            modifier = Modifier.fillMaxWidth(),
                        ) {
                            Icon(Icons.Default.Security, contentDescription = null, modifier = Modifier.size(18.dp))
                            Spacer(Modifier.width(8.dp))
                            Text("Allow App Installs")
                        }
                    } else {
                        val existing = localFile
                        Button(
                            enabled = !busy,
                            onClick = {
                                if (existing != null && existing.exists()) {
                                    phase = FileSheetPhase.INSTALLING
                                    error = null
                                    scope.launch {
                                        runCatching { ApkInstaller.installApk(context, existing) }
                                            .onSuccess { activeSessionId = it }
                                            .onFailure { err ->
                                                phase = FileSheetPhase.READY
                                                error = err.message ?: "Could not start Android installer."
                                            }
                                    }
                                } else {
                                    startDownload(installAfter = true)
                                }
                            },
                            modifier = Modifier.fillMaxWidth(),
                        ) {
                            Icon(Icons.Default.Download, contentDescription = null, modifier = Modifier.size(18.dp))
                            Spacer(Modifier.width(8.dp))
                            Text(if (existing != null) "Install Again" else "Download & Install")
                        }
                    }

                    OutlinedButton(
                        enabled = !openingRelayLink,
                        onClick = { shareRelayInstallPage() },
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        if (openingRelayLink) {
                            CircularProgressIndicator(modifier = Modifier.size(16.dp), strokeWidth = 2.dp)
                        } else {
                            Icon(Icons.Default.Share, contentDescription = null, modifier = Modifier.size(18.dp))
                        }
                        Spacer(Modifier.width(8.dp))
                        Text("Share Browser Install Link")
                    }
                }

                file.isAndroidApp -> {
                    // Play Store flavor: no REQUEST_INSTALL_PACKAGES; open relay page in browser or download/share.
                    Button(
                        enabled = !openingRelayLink && relayLink != null,
                        onClick = {
                            relayLink?.let { openWebLink(context, it.page, LinkOpening.SYSTEM) }
                        },
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        if (openingRelayLink) {
                            CircularProgressIndicator(modifier = Modifier.size(16.dp), strokeWidth = 2.dp)
                        } else {
                            Icon(Icons.Default.OpenInBrowser, contentDescription = null, modifier = Modifier.size(18.dp))
                        }
                        Spacer(Modifier.width(8.dp))
                        Text("Open Install Page in Browser")
                    }
                    OutlinedButton(
                        enabled = !openingRelayLink,
                        onClick = { shareRelayInstallPage() },
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        Icon(Icons.Default.Share, contentDescription = null, modifier = Modifier.size(18.dp))
                        Spacer(Modifier.width(8.dp))
                        Text("Share Install Page")
                    }
                    TextButton(
                        enabled = !busy,
                        onClick = {
                            val existing = localFile
                            if (existing != null && existing.exists()) {
                                shareLocalFile(context, existing, file.filename)
                            } else {
                                startDownload(installAfter = false)
                            }
                        },
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        Text(if (localFile != null) "Share Downloaded APK" else "Download APK Over Tunnel")
                    }
                }

                else -> {
                    val existing = localFile
                    if (existing != null && existing.exists()) {
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
                            Button(
                                onClick = { openLocalFile(context, existing, file.filename) },
                                modifier = Modifier.weight(1f),
                            ) {
                                Text(if (video) "Play" else "Open")
                            }
                            OutlinedButton(
                                onClick = { shareLocalFile(context, existing, file.filename) },
                                modifier = Modifier.weight(1f),
                            ) {
                                Text("Share")
                            }
                        }
                    } else {
                        Button(
                            enabled = !busy,
                            onClick = { startDownload(installAfter = false) },
                            modifier = Modifier.fillMaxWidth(),
                        ) {
                            Icon(Icons.Default.Download, contentDescription = null, modifier = Modifier.size(18.dp))
                            Spacer(Modifier.width(8.dp))
                            Text("Download")
                        }
                    }
                }
            }

            Spacer(Modifier.height(4.dp))
        }
    }
}
