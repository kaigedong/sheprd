package org.sheprd.remote.ui.workspaces

import org.sheprd.github.GitHubPullSummary
import org.sheprd.github.PullRequestLists
import org.sheprd.github.hostedPull
import org.sheprd.model.Home
import java.net.URI

internal data class WorkspacePull(
    val badge: Home.PullRequest,
    val native: GitHubPullSummary?,
    val caption: String,
)

internal fun Home.Workspace.workspacePull(lists: PullRequestLists?): WorkspacePull? {
    val badge = pullRequest ?: return null
    val target = hostedPull()
    if (target == null) {
        val url = runCatching { URI(badge.url) }.getOrNull() ?: return null
        if (!url.scheme.equals("https", true) || url.host == null || url.userInfo != null) return null
    }
    // Use the phone's GitHub cache for display only. Never let it change the destination.
    val listed = if (target == null || lists == null) null else {
        (lists.mine.asSequence() + lists.reviewRequested.asSequence()).firstOrNull { it.id.equals(target.id, true) }
    }
    val title = badge.title.ifBlank { listed?.title.orEmpty() }
    val caption = buildString {
        if (title.isNotBlank()) appendLine(title)
        append(badge.tone.label.replaceFirstChar { it.uppercase() })
        if (listed != null && (listed.additions > 0 || listed.deletions > 0)) {
            append(" · +${listed.additions} −${listed.deletions}")
        }
    }
    return WorkspacePull(badge, target?.copy(title = title), caption)
}

internal fun changesCaption(count: Int?, uncommitted: Boolean?): String = when {
    count == 1 -> "1 uncommitted file"
    count != null && count > 1 -> "$count uncommitted files"
    uncommitted == true -> "Uncommitted changes"
    count == 0 -> "No uncommitted files"
    else -> "Uncommitted files and branch diff"
}
