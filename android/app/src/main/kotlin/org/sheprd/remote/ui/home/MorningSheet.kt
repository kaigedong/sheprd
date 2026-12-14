package org.sheprd.remote.ui.home

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import kotlinx.coroutines.delay
import org.sheprd.github.GitHubPullSummary
import org.sheprd.model.Home
import org.sheprd.model.MorningRecap
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.data.FleetUiState
import org.sheprd.remote.data.MorningReturn
import org.sheprd.remote.data.recapItems
import org.sheprd.remote.ui.design.ButtonRole
import org.sheprd.remote.ui.design.SheprdButton
import org.sheprd.remote.ui.design.Tokens
import org.sheprd.remote.ui.design.current
import org.sheprd.remote.ui.design.icon
import org.sheprd.remote.ui.design.token
import org.sheprd.remote.ui.workspaces.NewWorkspaceSheet
import java.text.DateFormat
import java.util.Date

internal data class RecapRow(
    val since: Long,
    val summary: String,
    val seen: Boolean,
    val animate: Boolean,
    val markAnimated: () -> Unit,
    val open: () -> Unit,
)

@Composable
internal fun rememberRecapRow(
    morning: MorningReturn,
    state: FleetUiState,
    fleet: FleetController,
    onOpenPullRequest: (GitHubPullSummary) -> Unit,
    place: () -> String,
): RecapRow? {
    val recap = morning.state
    val until = recap.snoozedUntil
    if (until != null) {
        LaunchedEffect(until) {
            delay((until * 1000 - System.currentTimeMillis()).coerceAtLeast(0))
            morning.resume()
        }
    }
    var draft by rememberSaveable { mutableStateOf<String?>(null) }
    draft?.let { prompt ->
        NewWorkspaceSheet(fleet, initialPrompt = prompt, origin = place(), onDismiss = { draft = null })
    }
    val since = recap.since ?: return null
    if (state.demoMode || until != null) return null
    val badges = remember(state.machines) { state.recapItems(onlineOnly = true) }
    val items = remember(recap, badges) { recap.changes(badges, System.currentTimeMillis() / 1000) }
    var shown by rememberSaveable(since) { mutableStateOf(false) }
    if (shown) {
        MorningSheet(since, items, onOpenPullRequest, ask = { draft = it }, later = morning::later, dismiss = { shown = false })
    }
    if (items.isEmpty()) return null
    val ready = items.count { it.tone == Home.PullRequest.Tone.READY }
    val attention = items.size - ready
    val summary = listOfNotNull(
        if (attention > 0) "$attention ${if (attention == 1) "needs" else "need"} attention" else null,
        if (ready > 0) "$ready ready to merge" else null,
    ).joinToString(" · ")
    return RecapRow(since, summary, recap.seen, !recap.animated, { morning.present() }) {
        morning.present(opened = true)
        shown = true
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun MorningSheet(
    since: Long,
    items: List<MorningRecap.Item>,
    onOpenPullRequest: (GitHubPullSummary) -> Unit,
    ask: (String) -> Unit,
    later: () -> Unit,
    dismiss: () -> Unit,
) {
    ModalBottomSheet(onDismissRequest = dismiss) {
        Column(Modifier.verticalScroll(rememberScrollState()).padding(horizontal = Tokens.Space.xl)) {
            Text("While you were away", style = MaterialTheme.typography.headlineSmall)
            val time = DateFormat.getDateTimeInstance(DateFormat.MEDIUM, DateFormat.SHORT).format(Date(since * 1000))
            Text(
                "Since $time", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.padding(top = Tokens.Space.xs, bottom = Tokens.Space.m),
            )
            if (items.isEmpty()) Text("Nothing needs your attention now.", Modifier.padding(vertical = Tokens.Space.xl))
            for (item in items) {
                val pull = item.pull
                val name = "${pull.owner}/${pull.repo} #${pull.number}"
                ListItem(
                    colors = ListItemDefaults.colors(containerColor = Color.Transparent),
                    headlineContent = { Text(item.tone.label.replaceFirstChar { it.uppercase() }) },
                    supportingContent = { Text(name) },
                    leadingContent = { Icon(item.tone.icon(), null, tint = item.tone.token().current) },
                    modifier = Modifier.clickable {
                        dismiss()
                        onOpenPullRequest(GitHubPullSummary(
                            owner = pull.owner, repo = pull.repo, number = pull.number.toLong(),
                            title = name, url = pull.url, tone = item.tone,
                        ))
                    },
                )
            }
            if (items.isNotEmpty()) {
                SheprdButton("Ask an agent what to tackle first", {
                    dismiss()
                    ask("Review these pull requests. What’s blocked and what should I tackle first?\n" +
                        items.take(20).joinToString("\n") { it.pull.url })
                }, Modifier.fillMaxWidth().padding(top = Tokens.Space.m))
                SheprdButton("Remind me in 4 hours", {
                    dismiss()
                    later()
                }, Modifier.fillMaxWidth(), role = ButtonRole.QUIET)
            }
        }
    }
}
