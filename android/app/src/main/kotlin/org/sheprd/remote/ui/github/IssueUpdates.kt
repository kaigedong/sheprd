package org.sheprd.remote.ui.github

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch
import org.sheprd.github.IssueProject
import org.sheprd.github.ProjectTasks
import org.sheprd.github.StatusOption
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.ui.design.Tokens

/** Keep the draft and in-flight actions alive when the list recycles this card. */
@Composable
internal fun rememberIssueUpdates(
    fleet: FleetController,
    issue: String,
    login: String,
    refresh: suspend () -> Unit,
): @Composable () -> Unit {
    val scope = rememberCoroutineScope()
    val offline by fleet.networkUnavailable.collectAsState()
    var changed by remember { mutableStateOf(false) }
    var memberships by remember { mutableStateOf(emptyList<IssueProject>()) }
    var loading by remember { mutableStateOf(true) }
    var writing by remember { mutableStateOf(false) }
    var problem by remember { mutableStateOf<String?>(null) }
    var reload by remember { mutableIntStateOf(0) }
    var update by remember { mutableStateOf<Pair<IssueProject, StatusOption>?>(null) }
    var draft by remember { mutableStateOf("") }
    var composing by remember { mutableStateOf(false) }
    var posted by remember { mutableStateOf(false) }
    var uncertain by remember { mutableStateOf(false) }
    val api = fleet.github.projects
    LaunchedEffect(reload, offline) {
        if (offline) {
            loading = false
            return@LaunchedEffect
        }
        loading = true
        try {
            memberships = fleet.withProjectToken { api.memberships(it, issue, login) }
            problem = null
        } catch (e: CancellationException) {
            throw e
        } catch (_: Exception) {
            memberships = emptyList()
            problem = "Check your connection, account and GitHub Projects access."
        } finally {
            loading = false
        }
    }
    update?.let { (item, option) ->
        AlertDialog(
            onDismissRequest = { update = null },
            title = { Text("Update project status?") },
            text = { Text("${item.title} · ${item.status?.name ?: "Unset"} → ${option.name} as @$login. The issue stays unchanged.") },
            confirmButton = {
                TextButton(enabled = !writing && !offline, onClick = {
                    update = null
                    changed = false
                    writing = true
                    scope.launch {
                        try {
                            fleet.withProjectToken { api.setStatus(it, issue, login, item, option) }
                            reload++
                        } catch (e: CancellationException) {
                            throw e
                        } catch (e: Exception) {
                            if (e is ProjectTasks.Changed) {
                                changed = true
                                reload++
                            } else {
                                problem = "Update unconfirmed. Check GitHub before retrying."
                            }
                        } finally {
                            writing = false
                        }
                    }
                }) { Text("Update status") }
            },
            dismissButton = { TextButton(onClick = { update = null }) { Text("Cancel") } },
        )
    }
    val tooLong = remember(draft) { draft.toByteArray().size > 65536 }
    if (composing) AlertDialog(
        onDismissRequest = { if (!writing) composing = false },
        title = { Text("Comment as @$login") },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState())) {
                Text("Visible to everyone with issue access")
                OutlinedTextField(draft, { draft = it }, enabled = !writing, label = { Text("Comment") }, minLines = 3)
                if (offline) Text("Offline · Reconnect to post your comment.")
                if (tooLong) Text("Shorten the comment to 64 KiB or less.", color = MaterialTheme.colorScheme.error)
                if (writing) Text("Posting comment…")
                if (uncertain) {
                    Text("Post unconfirmed. Check GitHub for your comment before retrying.")
                    TextButton(onClick = { uncertain = false }) { Text("I checked GitHub · Allow retry") }
                }
            }
        },
        confirmButton = {
            TextButton(enabled = !offline && !writing && !uncertain && draft.isNotBlank() && !tooLong, onClick = {
                writing = true
                posted = false
                scope.launch {
                    try {
                        fleet.withProjectToken { api.comment(it, issue, login, draft) }
                        draft = ""
                        composing = false
                        posted = true
                        refresh()
                    } catch (e: CancellationException) {
                        throw e
                    } catch (_: Exception) {
                        uncertain = !posted
                    } finally {
                        writing = false
                    }
                }
            }) { Text("Post to GitHub") }
        },
        dismissButton = { TextButton(enabled = !writing, onClick = { composing = false }) { Text("Cancel") } },
    )
    return {
        Card(Modifier.fillMaxWidth()) {
            Column(Modifier.padding(Tokens.Space.xl), verticalArrangement = Arrangement.spacedBy(Tokens.Space.m)) {
                if (offline) Text("Offline · Reconnect to update GitHub.")
                if (changed) Text("Status changed elsewhere. Review the current value before choosing again.")
                memberships.forEach { item ->
                    Text(item.title, style = MaterialTheme.typography.titleMedium)
                    val label = item.status?.name ?: "No status"
                    if (item.options.isEmpty()) Text("$label · Read only")
                    else Box {
                        var expanded by remember(item.id) { mutableStateOf(false) }
                        TextButton(onClick = { expanded = true }, enabled = !offline && !loading && !writing && problem == null) {
                            Text("Status · $label ▾")
                        }
                        DropdownMenu(expanded, onDismissRequest = { expanded = false }) {
                            item.options.forEach { option ->
                                DropdownMenuItem(text = { Text(option.name) }, enabled = option != item.status, onClick = {
                                    expanded = false
                                    update = item to option
                                })
                            }
                        }
                    }
                    item.fields.forEach { Text(it, style = MaterialTheme.typography.bodyMedium) }
                    HorizontalDivider()
                }
                if (loading || writing) Text(if (writing) "Updating GitHub…" else "Reading projects…")
                problem?.let {
                    Text(it, color = MaterialTheme.colorScheme.error)
                    TextButton(onClick = { reload++ }, enabled = !offline && !loading && !writing) { Text("Reload projects") }
                }
                TextButton(onClick = { composing = true }, enabled = !writing) { Text("Add comment as @$login") }
                if (posted) Text("Comment posted")
            }
        }
    }
}

@Composable
internal fun LinkedIssue(
    fleet: FleetController,
    device: String,
    workspace: org.sheprd.model.Home.Workspace,
    onOpenIssue: (org.sheprd.github.GitHubIssueSummary) -> Unit,
) {
    if (fleet.state.value.demoMode) return
    val task = fleet.issueLinks[org.sheprd.model.WorkspaceKey(device, workspace.id)]
    val issue = org.sheprd.github.IssueWorktrees.linkedIssue(workspace, task) ?: return
    TextButton(onClick = { onOpenIssue(issue) }) { Text("Issue · ${issue.fullRepo} #${issue.number}") }
}
