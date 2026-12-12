package org.sheprd.remote.ui.github

import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import org.sheprd.github.ProjectChoice
import org.sheprd.github.ProjectTask

/** One in-memory result set, discarded on account change or when the entry is popped. */
internal class ProjectPages {
    private var current: ProjectResults? = null

    fun forAccount(account: String): ProjectResults {
        current?.takeIf { it.account == account }?.let { return it }
        // Evicting a rejected lease clears its login. Wait for Retry instead of
        // repeatedly borrowing and rejecting the same computer credential.
        return ProjectResults(account, signedOut = current != null && account.isBlank()).also { current = it }
    }
}

internal class ProjectResults(val account: String, signedOut: Boolean) {
    val choices = mutableStateOf(emptyList<ProjectChoice>())
    val rows = mutableStateOf(emptyList<ProjectTask>())
    val after = mutableStateOf<String?>(null)
    val next = mutableStateOf<String?>(null)
    val error = mutableStateOf(if (signedOut) "Check your GitHub sign-in and retry." else null)
    val lastRead = mutableStateOf<String?>(null)
    val pending = mutableStateOf(!signedOut)
    val generation = mutableIntStateOf(0)
}
