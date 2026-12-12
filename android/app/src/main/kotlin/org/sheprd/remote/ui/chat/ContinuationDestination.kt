package org.sheprd.remote.ui.chat

import androidx.compose.runtime.Composable
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import kotlinx.serialization.Serializable
import kotlinx.serialization.builtins.nullable
import org.sheprd.model.ContinueRequest
import org.sheprd.model.WorkspaceKey
import org.sheprd.remote.ui.components.jsonSaver

/** Save the route and the in-flight operation together on the owning screen.
 * Restoration needs neither live workspace metadata nor a copy of the preview. */
@Serializable
internal data class ContinuationDestination(
    val workspace: WorkspaceKey,
    val pane: String? = null,
    val initial: ContinueRequest = ContinueRequest("history", workspace.workspace),
    val pending: PendingContinuation? = null,
)

@Serializable
internal data class PendingContinuation(val ticket: String, val resume: Boolean, val title: String) {
    fun status() = ContinueRequest("status", ticket = ticket)
}

internal val continuationSaver = jsonSaver(ContinuationDestination.serializer().nullable)

@Composable
internal fun rememberContinuation(owner: Any) =
    rememberSaveable(owner, stateSaver = continuationSaver) { mutableStateOf<ContinuationDestination?>(null) }
