package org.sheprd.remote.ui.library

import android.graphics.Bitmap
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.OpenInNew
import androidx.compose.material.icons.rounded.ChatBubbleOutline
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.ContentCopy
import androidx.compose.material.icons.rounded.Download
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.ErrorOutline
import androidx.compose.material.icons.rounded.InstallMobile
import androidx.compose.material.icons.rounded.Share
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledIconButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.sheprd.model.LibraryEntry
import org.sheprd.model.LibraryItem
import org.sheprd.model.LibraryKind
import org.sheprd.model.LibraryMerge
import org.sheprd.model.LibraryText
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.data.LibraryController
import org.sheprd.remote.data.LibraryFile
import org.sheprd.remote.ui.chat.HtmlPage
import org.sheprd.remote.ui.chat.PictureDecoding
import org.sheprd.remote.ui.chat.ZoomableBitmap
import org.sheprd.remote.ui.chat.decodePicture
import org.sheprd.remote.ui.components.openWebLink
import org.sheprd.remote.ui.design.ButtonRole
import org.sheprd.remote.ui.design.LibraryPreview
import org.sheprd.remote.ui.design.LibrarySource
import org.sheprd.remote.ui.design.SheprdButton
import org.sheprd.remote.ui.design.Tokens

/**
 * Opens an item the way its kind is looked at: a picture full screen among
 * the other pictures of [entries], a live page in the sandbox, and anything
 * else in a sheet that says what it is and what can be done with it.
 */
@Composable
internal fun LibraryViewer(
    entry: LibraryEntry,
    entries: List<LibraryEntry>,
    fleet: FleetController,
    onOpenChat: (LibraryController.OpenChat) -> Unit,
    onDismiss: () -> Unit,
) {
    val openChat: (LibraryController.OpenChat) -> Unit = { chat ->
        onDismiss()
        onOpenChat(chat)
    }
    when {
        entry.item.isPicture -> Dialog(
            onDismissRequest = onDismiss,
            properties = DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false),
        ) {
            // The pictures around it stay those it was opened among, whatever the list does meanwhile.
            val pictures = remember(entry.id) { entries.filter { it.item.isPicture }.ifEmpty { listOf(entry) } }
            LibraryPictures(pictures, entry.id, fleet, openChat, onDismiss)
        }
        entry.item.kind == LibraryKind.MOCKUP && !entry.item.purged -> Dialog(
            onDismissRequest = onDismiss,
            properties = DialogProperties(usePlatformDefaultWidth = false),
        ) { LibraryPage(entry, fleet, openChat, onDismiss) }
        else -> LibrarySheet(entry, fleet, openChat, onDismiss)
    }
}

private val LibraryItem.isPicture: Boolean get() = kind == LibraryKind.MEDIA && !isVideo

@Composable
private fun LibraryPictures(
    pictures: List<LibraryEntry>,
    startId: String,
    fleet: FleetController,
    onOpenChat: (LibraryController.OpenChat) -> Unit,
    onDismiss: () -> Unit,
) {
    val pager = rememberPagerState(initialPage = pictures.indexOfFirst { it.id == startId }.coerceAtLeast(0)) { pictures.size }
    var chromeHidden by remember { mutableStateOf(false) }
    val shown = pictures[pager.currentPage.coerceIn(pictures.indices)]
    val actions = rememberLibraryActions(shown, fleet, onOpenChat)
    LibraryPicturesFrame(actions, chromeHidden, onDismiss) {
        HorizontalPager(pager, key = { pictures[it].id }, modifier = Modifier.fillMaxSize()) { page ->
            LibraryPicture(pictures[page], fleet, onTap = { chromeHidden = !chromeHidden }, onPulledDown = onDismiss)
        }
    }
}

/** The black viewer around a picture: close, share and copy above it; what it is and where it came from below. */
@Composable
internal fun LibraryPicturesFrame(actions: LibraryActions, chromeHidden: Boolean, onDismiss: () -> Unit, picture: @Composable () -> Unit) {
    val purged = actions.entry.item.purged
    Box(Modifier.fillMaxSize().background(Color.Black)) {
        // The picture stays clear of the bars, which a tap hides.
        Box(
            Modifier.fillMaxSize().then(
                if (chromeHidden) Modifier else Modifier.statusBarsPadding().navigationBarsPadding().padding(top = 64.dp, bottom = 176.dp),
            ),
        ) { picture() }
        AnimatedVisibility(visible = !chromeHidden, enter = fadeIn(), exit = fadeOut(), modifier = Modifier.align(Alignment.TopCenter)) {
            Row(
                Modifier.fillMaxWidth().statusBarsPadding().padding(horizontal = Tokens.Space.xl, vertical = Tokens.Space.m),
                horizontalArrangement = Arrangement.spacedBy(Tokens.Space.m),
            ) {
                ViewerButton(Icons.Rounded.Close, "Close", onDismiss)
                Box(Modifier.weight(1f))
                if (!purged) {
                    ViewerButton(Icons.Rounded.Share, "Share", actions::share)
                    ViewerButton(Icons.Rounded.ContentCopy, "Copy picture", actions::copyPicture)
                }
            }
        }
        AnimatedVisibility(visible = !chromeHidden, enter = fadeIn(), exit = fadeOut(), modifier = Modifier.align(Alignment.BottomCenter)) {
            Column(
                Modifier
                    .fillMaxWidth()
                    .background(Brush.verticalGradient(0f to Color.Transparent, 0.2f to Color.Black.copy(alpha = 0.85f)))
                    .navigationBarsPadding()
                    .padding(start = Tokens.Space.xxl, end = Tokens.Space.xxl, top = Tokens.Space.xxxl, bottom = Tokens.Space.l),
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                LibraryAbout(actions, Color.White, Color.White.copy(alpha = 0.75f), Modifier.widthIn(max = 640.dp)) {
                    if (!purged) LibraryButton("Save", Icons.Rounded.Download, actions, Modifier.weight(1f), onClick = actions::save)
                    ShowInChatButton(actions, Modifier.weight(1f))
                }
            }
        }
    }
}

@Composable
private fun ViewerButton(icon: ImageVector, description: String, onClick: () -> Unit) {
    FilledIconButton(
        onClick = onClick,
        colors = IconButtonDefaults.filledIconButtonColors(containerColor = Color.White.copy(alpha = 0.18f), contentColor = Color.White),
        modifier = Modifier.size(Tokens.Size.tapTargetAndroid),
    ) { Icon(icon, contentDescription = description) }
}

/** One picture: its preview at once, then the file itself, or why there is no more than the preview. */
@Composable
private fun LibraryPicture(entry: LibraryEntry, fleet: FleetController, onTap: () -> Unit, onPulledDown: () -> Unit) {
    val files = fleet.library.files
    val preview = rememberLibraryPreview(entry, files)
    var full by remember(entry.id) { mutableStateOf<Bitmap?>(null) }
    var step by remember(entry.id) { mutableStateOf<String?>(LibraryWords.progress(0, 0)) }
    var problem by remember(entry.id) { mutableStateOf<String?>(null) }
    LaunchedEffect(entry.id) {
        files.withFile(entry, onProgress = { read, total -> step = LibraryWords.progress(read, total) }) { result ->
            if (result is LibraryFile.Ready) {
                full = withContext(Dispatchers.Default) { decodePicture(result.file, PictureDecoding.VIEWER_MAX_SIDE) }
                if (full == null) problem = "This picture can't be shown. Save it to open it elsewhere."
            } else {
                problem = LibraryWords.problem(entry.item, result)
            }
        }
        step = null
    }
    val shown = full ?: preview?.asAndroidBitmap()
    Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
        if (shown != null) ZoomableBitmap(shown, entry.item.label, entry.id, onTap, onPulledDown)
        // The caption below already says a purged file is gone.
        val said = (problem ?: step.takeIf { full == null }).takeUnless { entry.item.purged }
        if (said != null) {
            Row(
                Modifier
                    .align(if (shown != null) Alignment.BottomCenter else Alignment.Center)
                    .padding(Tokens.Space.l)
                    .background(Color.Black.copy(alpha = 0.7f), RoundedCornerShape(50))
                    .padding(horizontal = Tokens.Space.xl, vertical = Tokens.Space.m)
                    .semantics { liveRegion = LiveRegionMode.Polite },
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(Tokens.Space.m),
            ) {
                if (problem == null) CircularProgressIndicator(Modifier.size(Tokens.Icon.sm), color = Color.White, strokeWidth = 2.dp)
                Text(said, style = MaterialTheme.typography.bodySmall, color = Color.White, textAlign = TextAlign.Center)
            }
        }
    }
}

/** The largest page read into memory; a longer one can be saved. */
private const val MAX_PAGE_BYTES = 1024L * 1024

@Composable
private fun LibraryPage(entry: LibraryEntry, fleet: FleetController, onOpenChat: (LibraryController.OpenChat) -> Unit, onDismiss: () -> Unit) {
    val context = LocalContext.current
    val actions = rememberLibraryActions(entry, fleet, onOpenChat)
    var code by remember(entry.id) { mutableStateOf<String?>(null) }
    var problem by remember(entry.id) { mutableStateOf<String?>(null) }
    var step by remember(entry.id) { mutableStateOf(LibraryWords.progress(0, 0)) }
    LaunchedEffect(entry.id) {
        fleet.library.files.withFile(entry, onProgress = { read, total -> step = LibraryWords.progress(read, total) }) { result ->
            when {
                result !is LibraryFile.Ready -> problem = LibraryWords.problem(entry.item, result)
                result.file.length() > MAX_PAGE_BYTES -> problem = "This page is too large to show here. Save it instead."
                else -> code = withContext(Dispatchers.IO) { runCatching { result.file.readText() }.getOrNull() }
                    .also { if (it == null) problem = "This page can't be read. Try again." }
            }
        }
    }
    HtmlPage(
        title = entry.item.label,
        code = code,
        onOpenLink = { openWebLink(context, it, fleet.settings.value.linkOpening) },
        onDismiss = onDismiss,
        waiting = {
            Column(
                Modifier.padding(Tokens.Space.xxxl),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(Tokens.Space.l),
            ) {
                if (problem == null) CircularProgressIndicator()
                Text(problem ?: step, style = MaterialTheme.typography.bodyMedium, textAlign = TextAlign.Center)
            }
        },
    ) {
        LibraryAbout(
            actions,
            MaterialTheme.colorScheme.onSurface,
            MaterialTheme.colorScheme.onSurfaceVariant,
            Modifier.padding(horizontal = Tokens.Space.xl, vertical = Tokens.Space.l),
            titled = false,
        ) {
            LibraryButton("Save", Icons.Rounded.Download, actions, Modifier.weight(1f), onClick = actions::save)
            ShowInChatButton(actions, Modifier.weight(1f))
        }
    }
}

/** A link, a file, a video, or a page that was purged: what it is and what can be done with it. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun LibrarySheet(entry: LibraryEntry, fleet: FleetController, onOpenChat: (LibraryController.OpenChat) -> Unit, onDismiss: () -> Unit) {
    val actions = rememberLibraryActions(entry, fleet, onOpenChat)
    val preview = rememberLibraryPreview(entry, fleet.library.files)
    ModalBottomSheet(onDismissRequest = onDismiss) {
        LibrarySheetBody(actions, preview)
    }
}

@Composable
internal fun LibrarySheetBody(actions: LibraryActions, preview: ImageBitmap?) {
    val item = actions.entry.item
    Column(
        Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(start = Tokens.Space.xxl, end = Tokens.Space.xxl, bottom = Tokens.Space.xl),
        verticalArrangement = Arrangement.spacedBy(Tokens.Space.l),
    ) {
        Row(horizontalArrangement = Arrangement.spacedBy(Tokens.Space.l), verticalAlignment = Alignment.CenterVertically) {
            LibraryPreview(item, preview, RoundedCornerShape(Tokens.Radius.sm), Modifier.size(56.dp))
            Column(Modifier.weight(1f)) {
                Text(item.label, style = MaterialTheme.typography.titleMedium, maxLines = 3, overflow = TextOverflow.Ellipsis)
                // The whole address shows, as it is what Open goes to.
                (if (item.kind == LibraryKind.LINK) item.url else LibraryText.summary(item))?.takeIf { it != item.label }?.let {
                    Text(it, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 4, overflow = TextOverflow.Ellipsis)
                }
            }
        }
        LibraryAbout(actions, MaterialTheme.colorScheme.onSurface, MaterialTheme.colorScheme.onSurfaceVariant, titled = false) {
            when {
                item.kind == LibraryKind.LINK -> LibraryButton("Open", Icons.AutoMirrored.Rounded.OpenInNew, actions, Modifier.weight(1f), onClick = actions::openLink)
                item.purged -> Unit
                item.isVideo -> LibraryButton("Play", Icons.Rounded.PlayArrow, actions, Modifier.weight(1f), onClick = actions::openFile)
                actions.installs -> LibraryButton("Install", Icons.Rounded.InstallMobile, actions, Modifier.weight(1f), onClick = actions::install)
                else -> LibraryButton("Open", Icons.AutoMirrored.Rounded.OpenInNew, actions, Modifier.weight(1f), onClick = actions::openFile)
            }
            ShowInChatButton(actions, Modifier.weight(1f))
        }
        if (!item.purged) {
            Row(horizontalArrangement = Arrangement.spacedBy(Tokens.Space.m)) {
                if (item.kind == LibraryKind.LINK) LibraryButton("Copy Link", Icons.Rounded.ContentCopy, actions, role = ButtonRole.QUIET, onClick = actions::copyLink)
                else LibraryButton("Save", Icons.Rounded.Download, actions, role = ButtonRole.QUIET, onClick = actions::save)
                LibraryButton("Share", Icons.Rounded.Share, actions, role = ButtonRole.QUIET, onClick = actions::share)
            }
        }
    }
}

/** An item's caption, where it came from and when, what is happening to it, and its main actions. */
@Composable
private fun LibraryAbout(
    actions: LibraryActions,
    ink: Color,
    quiet: Color,
    modifier: Modifier = Modifier,
    titled: Boolean = true,
    buttons: @Composable RowScope.() -> Unit,
) {
    val item = actions.entry.item
    val time = rememberSentTime()
    Column(modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(Tokens.Space.m)) {
        if (titled) {
            Column(Modifier.heightIn(max = 160.dp).verticalScroll(rememberScrollState())) {
                Text(item.label, style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.SemiBold, color = ink)
                LibraryText.summary(item)?.let { Text(it, style = MaterialTheme.typography.bodyMedium, color = quiet) }
            }
        }
        val sent = "${LibraryMerge.day(item.at, System.currentTimeMillis())} ${time(item.at)}"
        val place = listOfNotNull(LibraryText.source(item), sent, LibraryText.shared(item))
        LibrarySource(item, place.filter { it.isNotEmpty() }.joinToString(" · "), color = quiet, maxLines = 2)
        val note = actions.note
        val said = actions.step ?: note?.text
        if (said != null) {
            Row(
                Modifier.semantics { liveRegion = LiveRegionMode.Polite },
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(Tokens.Space.m),
            ) {
                if (actions.step != null) CircularProgressIndicator(Modifier.size(Tokens.Icon.sm), color = ink, strokeWidth = 2.dp)
                else if (note?.failed == true) Icon(Icons.Rounded.ErrorOutline, contentDescription = null, tint = ink, modifier = Modifier.size(Tokens.Icon.sm))
                Text(said, style = MaterialTheme.typography.bodySmall, color = ink)
            }
        }
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(Tokens.Space.m), content = buttons)
    }
}

@Composable
private fun LibraryButton(
    text: String,
    icon: ImageVector,
    actions: LibraryActions,
    modifier: Modifier = Modifier,
    role: ButtonRole = ButtonRole.SECONDARY,
    onClick: () -> Unit,
) = SheprdButton(text, onClick = onClick, modifier = modifier, role = role, icon = icon, enabled = actions.step == null)

@Composable
private fun ShowInChatButton(actions: LibraryActions, modifier: Modifier = Modifier) =
    SheprdButton("Show in Chat", onClick = actions::showInChat, modifier = modifier, icon = Icons.Rounded.ChatBubbleOutline)
