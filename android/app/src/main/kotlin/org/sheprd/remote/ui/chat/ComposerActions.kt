package org.sheprd.remote.ui.chat

import android.net.Uri
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import kotlinx.coroutines.launch
import org.sheprd.model.ComposerChoice
import org.sheprd.model.ComposerChoice.Tab
import org.sheprd.model.OptionCategory
import org.sheprd.model.Transcript
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.data.UserSettings
import org.sheprd.remote.ui.design.ComposerPalette
import org.sheprd.remote.ui.design.SlashResults
import org.sheprd.remote.ui.settings.ChatsSettingsPage

/** The + and slash paths both insert into the draft. Next-step chips still send immediately. */
@Composable
internal fun composerActions(
    fleet: FleetController,
    settings: UserSettings,
    transcript: Transcript?,
    draft: String,
    picker: DraftPicker?,
    full: Boolean,
    hasAttachments: Boolean,
    onPhotos: () -> Unit,
    onCapture: (Uri) -> Unit,
    onPaste: () -> Unit,
    onSession: () -> Unit,
    onText: (String, Boolean) -> Unit,
): () -> Unit {
    val context = LocalContext.current
    val focus = LocalFocusManager.current
    val scope = rememberCoroutineScope()
    val capture = rememberCameraCapture(onCapture, fleet::notify)
    var open by rememberSaveable { mutableStateOf(false) }
    var manage by rememberSaveable { mutableStateOf(false) }
    var paste by remember { mutableStateOf(false) }
    val preferences = remember { context.getSharedPreferences("composer", 0) }
    var tab by remember { mutableStateOf(Tab.entries.firstOrNull { it.name == preferences.getString("tab", null) } ?: Tab.Commands) }
    fun change(page: Tab) {
        tab = page
        preferences.edit().putString("tab", page.name).apply()
    }
    fun browse(page: Tab) {
        change(page)
        paste = ClipboardPictures.available(context)
        focus.clearFocus()
        open = true
    }
    val session = transcript?.readOnly == false
    val model = transcript?.options?.any { it.category == OptionCategory.MODEL } == true
    val choices = remember(transcript?.commands, settings.shortcuts, session, model) {
        ComposerChoice.choices(transcript?.commands.orEmpty(), settings.shortcuts.usable(), session, model)
    }
    fun pick(row: ComposerChoice) {
        val text = row.applyingTo(draft, transcript?.agent.orEmpty(), hasAttachments)
        if (text == null) {
            fleet.notify("Send or clear your draft and attachments before using ${row.title}.")
            return
        }
        row.shortcut?.let { shortcut ->
            scope.launch {
                fleet.repository.updateSettings { s ->
                    s.copy(shortcuts = s.shortcuts.recordingUse(shortcut.id, System.currentTimeMillis()))
                }
            }
        }
        if (picker != null) picker.field = TextFieldValue(text, TextRange(text.length))
        onText(text, !row.opensSession)
        if (row.opensSession) onSession()
    }
    val busy = transcript?.answering == true
    if (open) {
        ComposerPalette(
            transcript?.agent.orEmpty(), choices, tab, busy, full, ::change, { open = false },
            ::pick, onPhotos, capture, onPaste.takeIf { paste },
            if (picker == null) null else { kind -> picker.page = ContextPage(kind = kind) },
            onManage = { manage = true },
        )
    } else if (!manage) {
        ComposerChoice.slashQuery(draft)?.let { SlashResults(choices, it, busy, ::browse, ::pick) }
    }
    if (manage) {
        Dialog(onDismissRequest = { manage = false }, properties = DialogProperties(usePlatformDefaultWidth = false)) {
            Surface(Modifier.fillMaxSize()) {
                Column(Modifier.safeDrawingPadding()) {
                    TextButton(onClick = { manage = false; open = true }) { Text("Done") }
                    ChatsSettingsPage(settings, shortcutsOnly = true) { update ->
                        scope.launch { fleet.repository.updateSettings(update) }
                    }
                }
            }
        }
    }
    return { browse(tab) }
}
