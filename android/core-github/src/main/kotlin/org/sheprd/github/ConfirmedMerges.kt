package org.sheprd.github

import org.sheprd.model.Home

val HostedReview.methodKey: String
    get() = "merge-method/$viewer/" + "${target.host}/${target.fullRepo}".lowercase()

fun HostedReview.lastMethod(value: String?) = methods.firstOrNull { it.name == value }

/** A bounded history of confirmed writes, independent of refresh order. */
class ConfirmedMerges private constructor(private val keys: Set<String>) {
    constructor() : this(emptySet())

    fun recording(pr: GitHubPullSummary) = ConfirmedMerges((keys + pr.id.lowercase()).toList().takeLast(128).toSet())
    operator fun contains(pr: GitHubPullSummary) = keys.isNotEmpty() && pr.id.lowercase() in keys

    fun apply(pr: GitHubPullSummary) = if (pr in this) {
        pr.copy(state = "MERGED", tone = Home.PullRequest.Tone.MERGED, draft = false)
    } else pr

    fun apply(lists: PullRequestLists) = if (keys.isEmpty()) lists else lists.copy(
        mine = lists.mine.map(::apply), reviewRequested = lists.reviewRequested.map(::apply),
    )

    fun apply(home: Home): Home {
        if (keys.isEmpty()) return home
        var changed = false
        val workspaces = home.workspaces.map { workspace ->
            val badge = workspace.pullRequest ?: return@map workspace
            if (badge.tone == Home.PullRequest.Tone.MERGED) return@map workspace
            val target = workspace.hostedPull() ?: return@map workspace
            if (target !in this) return@map workspace
            changed = true
            workspace.copy(pullRequest = badge.copy(tone = Home.PullRequest.Tone.MERGED))
        }
        return if (changed) home.copy(workspaces = workspaces) else home
    }
}
