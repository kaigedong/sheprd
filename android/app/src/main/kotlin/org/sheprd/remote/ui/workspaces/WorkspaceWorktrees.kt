package org.sheprd.remote.ui.workspaces

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import org.sheprd.model.Home
import org.sheprd.model.WorkspaceKey
import org.sheprd.remote.data.FleetController

/** Worktree keys are local paths. Only a matching remote joins checkouts across computers. */
internal fun Home.Workspace.checkouts(candidates: List<Home.Workspace>, local: Boolean): List<Home.Workspace> {
    val remote = github
    val matches = candidates.filter { other ->
        (local && other.id == id) || (remote != null && other.github?.let {
            remote.host.equals(it.host, true) && remote.fullName.equals(it.fullName, true)
        } == true)
    }
    val keys = matches.mapNotNullTo(mutableSetOf()) { it.worktree?.key }
    return candidates.filter { it.worktree?.key in keys || it in matches }
        .sortedBy { it.worktree?.linked == true }
}

internal fun Home.Workspace.worktreeBase(local: List<Home.Workspace>): Home.Workspace? {
    val key = worktree?.key ?: return null
    val bases = local.filter {
        it.worktree?.key == key && it.worktree?.linked == false && it.cwd.isNotBlank() && it.id != "core:terminals"
    }
    return bases.firstOrNull { it.id == id } ?: bases.firstOrNull { it.session == session } ?: bases.firstOrNull()
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun WorkspaceWorktrees(
    fleet: FleetController,
    key: WorkspaceKey,
    workspace: Home.Workspace,
    open: (WorkspaceKey) -> Unit,
    create: (String?, String?) -> Unit,
    dismiss: () -> Unit,
) {
    val state by fleet.state.collectAsState()
    val groups = remember(state.machines, workspace, key) {
        state.machines.sortedBy { it.computer.device != key.device }.mapNotNull { machine ->
            val rows = workspace.checkouts(machine.home?.workspaces.orEmpty(), machine.computer.device == key.device)
            if (rows.isEmpty()) null else machine.computer to rows
        }
    }
    val local = groups.firstOrNull { it.first.device == key.device }?.second.orEmpty()
    val repository = workspace.worktree?.label ?: workspace.label
    ModalBottomSheet(onDismissRequest = dismiss, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
        LazyColumn(contentPadding = PaddingValues(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            item {
                Text(repository, style = MaterialTheme.typography.titleLarge)
                workspace.github?.let { Text("${it.host}/${it.fullName}", style = MaterialTheme.typography.bodyMedium) }
                Text(workspace.cwd, fontFamily = FontFamily.Monospace, style = MaterialTheme.typography.bodySmall)
            }
            workspace.worktreeBase(local)?.let { base ->
                item {
                    TextButton(onClick = { dismiss(); create(key.device, base.cwd) }) {
                        Icon(Icons.Default.Add, contentDescription = null)
                        Text("New worktree")
                    }
                }
            }
            groups.forEach { (computer, rows) ->
                item { Text(computer.name, style = MaterialTheme.typography.titleMedium) }
                items(rows) { row ->
                    val target = WorkspaceKey(computer.device, row.id)
                    WorkspaceRowItem(row, repository, selected = target == key) {
                        dismiss()
                        if (target != key) open(target)
                    }
                }
            }
        }
    }
}
