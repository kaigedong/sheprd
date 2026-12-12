package org.sheprd.remote.ui.settings

import android.content.Context
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.sheprd.remote.BuildConfig
import org.sheprd.remote.R
import org.sheprd.remote.data.InstalledLabel
import org.sheprd.remote.data.MobileChange
import org.sheprd.remote.data.MobileChangelog
import org.sheprd.remote.data.MobileRelease
import org.sheprd.remote.ui.design.SettingsCardItem
import org.sheprd.remote.ui.design.SettingsItemPosition
import org.sheprd.remote.ui.design.SettingsSectionHeader
import org.sheprd.remote.ui.design.SettingsStatusPill
import org.sheprd.remote.ui.design.Tokens
import org.sheprd.remote.ui.design.current
import java.io.IOException

@Composable
internal fun ChangelogPage() {
    val context = LocalContext.current
    var releases by remember { mutableStateOf(emptyList<MobileRelease>()) }
    var expanded by remember { mutableStateOf(emptySet<String>()) }
    var previous by remember { mutableStateOf<String?>(null) }
    var failed by remember { mutableStateOf(false) }
    var attempt by remember { mutableIntStateOf(0) }

    LaunchedEffect(attempt) {
        val (prefs, directory) = withContext(Dispatchers.IO) {
            context.getSharedPreferences("changelog", Context.MODE_PRIVATE) to context.cacheDir
        }
        previous = withContext(Dispatchers.IO) { prefs.getString("lastVersion", null) }
        suspend fun read(cached: Boolean) = try {
            MobileChangelog.load(directory, cached)
        } catch (_: IOException) {
            null
        } catch (_: IllegalArgumentException) {
            null
        }
        if (releases.isEmpty()) releases = read(true).orEmpty()
        val fresh = read(false)
        if (fresh == null) {
            failed = true
        } else {
            releases = fresh
            prefs.edit().putString("lastVersion", BuildConfig.VERSION_NAME).apply()
        }
    }

    LazyColumn(
        modifier = Modifier.fillMaxSize(),
        contentPadding = PaddingValues(horizontal = Tokens.Space.xl, vertical = Tokens.Space.m),
        verticalArrangement = Arrangement.spacedBy(Tokens.Space.xxs),
    ) {
        if (failed) {
            item {
                Text(if (releases.isEmpty()) "Couldn’t load the changelog." else "Couldn’t refresh. Showing saved changes.")
                TextButton(onClick = { failed = false; attempt++ }) { Text("Try Again") }
            }
        } else if (releases.isEmpty()) {
            item { Text("Loading release notes…") }
        }
        val latest = releases.firstOrNull { it.version != null }
        val installed = MobileChangelog.installedLabel(releases, BuildConfig.VERSION_NAME)
        if (installed == InstalledLabel.ALONE) {
            item {
                SettingsCardItem(SettingsItemPosition.SINGLE) {
                    InstalledText(Modifier.padding(Tokens.Space.xl))
                }
            }
        }
        releases.forEachIndexed { index, release ->
            val open = release.id in expanded
            val changes = release.changes
            val total = changes.size
            item(key = release.id) {
                if (release === latest) SettingsSectionHeader("Releases")
                SettingsCardItem(
                    position = SettingsItemPosition.FIRST,
                    modifier = if (index > 0 && release !== latest) Modifier.padding(top = Tokens.Space.xl) else Modifier,
                ) {
                    ReleaseHeader(release, latest?.version, previous, installed == InstalledLabel.BETA)
                }
            }
            if (total == 0) {
                item {
                    SettingsCardItem(SettingsItemPosition.LAST) {
                        Text("No changes for Android.", Modifier.padding(Tokens.Space.xl))
                    }
                }
            }
            items(minOf(total, 3)) { row ->
                val last = total <= 3 && row == total - 1
                SettingsCardItem(if (last) SettingsItemPosition.LAST else SettingsItemPosition.MIDDLE) {
                    ChangeRow(changes[row])
                }
            }
            if (total > 3) {
                item {
                    SettingsCardItem(if (open) SettingsItemPosition.MIDDLE else SettingsItemPosition.LAST, onClick = {
                        expanded = if (open) expanded - release.id else expanded + release.id
                    }) {
                        Text(
                            if (open) "Show less" else "View all $total changes",
                            Modifier.padding(Tokens.Space.xl),
                            style = MaterialTheme.typography.titleSmall,
                            color = MaterialTheme.colorScheme.primary,
                        )
                    }
                }
                if (open) {
                    items(total - 3) { row ->
                        val position = if (row + 4 == total) SettingsItemPosition.LAST else SettingsItemPosition.MIDDLE
                        SettingsCardItem(position) { ChangeRow(changes[row + 3]) }
                    }
                }
            }
        }
    }
}

@Composable
private fun ReleaseHeader(release: MobileRelease, latest: String?, previous: String?, showInstalled: Boolean) {
    val type = MaterialTheme.typography
    val colors = MaterialTheme.colorScheme
    Row(
        Modifier.padding(horizontal = Tokens.Space.xl, vertical = Tokens.Space.l),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Tokens.Space.m),
    ) {
        if (release.builds != null) {
            Box(Modifier.size(Tokens.Size.tapTargetAndroid).clip(CircleShape)) {
                Image(painterResource(R.drawable.ic_launcher_background), null, Modifier.fillMaxSize())
                Image(painterResource(R.drawable.ic_launcher_foreground), null, Modifier.fillMaxSize())
            }
            Column {
                Text("Recent betas", style = type.titleLarge)
                val count = if (release.builds == 1) "1 build" else "${release.builds} builds"
                Text(if (latest == null) count else "$count since $latest", style = type.bodySmall, color = colors.onSurfaceVariant)
                if (showInstalled) InstalledText()
            }
        } else {
            Column(Modifier.weight(1f)) {
                Text(release.id, style = type.titleLarge)
                release.date?.let { Text(it, style = type.bodySmall, color = colors.onSurfaceVariant) }
            }
            when (release.version) {
                BuildConfig.VERSION_NAME -> SettingsStatusPill("Installed", colors.secondary)
                previous -> SettingsStatusPill("You had this", colors.onSurfaceVariant)
            }
        }
    }
}

@Composable
private fun InstalledText(modifier: Modifier = Modifier) {
    Text(
        "Installed · ${BuildConfig.VERSION_NAME}",
        modifier,
        style = MaterialTheme.typography.labelMedium,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
    )
}

@Composable
private fun ChangeRow(change: MobileChange) {
    val color = when (change.kind) {
        "New" -> Tokens.StatusInk.idle.current
        "Fixed" -> Tokens.StatusInk.working.current
        "Security" -> Tokens.ToneInk.attention.current
        else -> MaterialTheme.colorScheme.primary
    }
    Row(
        Modifier.padding(horizontal = Tokens.Space.xl, vertical = Tokens.Space.l),
        horizontalArrangement = Arrangement.spacedBy(Tokens.Space.l),
    ) {
        Text(change.kind, Modifier.widthIn(min = 68.dp).alignByBaseline(), color, style = MaterialTheme.typography.labelLarge)
        Text(change.text, Modifier.alignByBaseline(), style = MaterialTheme.typography.bodyMedium)
    }
}
