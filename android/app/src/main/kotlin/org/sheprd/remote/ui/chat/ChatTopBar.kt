package org.sheprd.remote.ui.chat

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.automirrored.rounded.KeyboardArrowRight
import androidx.compose.material.icons.rounded.Folder
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.style.TextOverflow
import org.sheprd.model.Home
import org.sheprd.remote.ui.design.Tokens
import org.sheprd.remote.ui.design.WorkingOrbit

/** The prompt panel starts immediately below the toolbar, covering the workspace link. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun ChatTopBar(
    title: String,
    promptOpen: Boolean?,
    onTogglePrompt: () -> Unit,
    answering: Boolean,
    running: Int,
    workspace: Home.Workspace?,
    onOpenWorkspace: (Home.Workspace) -> Unit,
    onBack: (() -> Unit)?,
    modifier: Modifier = Modifier,
    actions: @Composable RowScope.() -> Unit,
) {
    TopAppBar(
        modifier = modifier,
        title = {
            if (promptOpen == null) {
                Text(title, maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.titleMedium)
            } else {
                Column {
                    PromptTitle(title, open = promptOpen, onToggle = onTogglePrompt)
                    if (answering || running > 0) {
                        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Tokens.Space.s)) {
                            if (answering) WorkingOrbit(size = Tokens.Icon.badge)
                            if (running > 0) {
                                Text("$running running", style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1)
                            }
                        }
                    }
                }
            }
        },
        navigationIcon = {
            if (onBack != null) {
                IconButton(onClick = onBack) { Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = "Back") }
            }
        },
        actions = actions,
    )
    if (workspace != null) {
        Surface(
            color = MaterialTheme.colorScheme.secondaryContainer,
            shape = MaterialTheme.shapes.medium,
            modifier = Modifier.padding(horizontal = Tokens.Space.xl).padding(bottom = Tokens.Space.m),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth()
                    .clickable(role = Role.Button, onClickLabel = "Open workspace") { onOpenWorkspace(workspace) }
                    .heightIn(min = Tokens.Size.tapTargetAndroid)
                    .padding(horizontal = Tokens.Space.l),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(Tokens.Space.m),
            ) {
                Icon(Icons.Rounded.Folder, contentDescription = null, modifier = Modifier.size(Tokens.Icon.md))
                Column(Modifier.weight(1f).padding(vertical = Tokens.Space.xs)) {
                    Text("Workspace", style = MaterialTheme.typography.labelSmall)
                    Text(
                        workspace.label,
                        style = MaterialTheme.typography.bodyMedium,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                Icon(Icons.AutoMirrored.Rounded.KeyboardArrowRight, contentDescription = null, modifier = Modifier.size(Tokens.Icon.md))
            }
        }
    }
}
