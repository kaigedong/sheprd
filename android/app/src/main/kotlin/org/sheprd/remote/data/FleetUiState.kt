package org.sheprd.remote.data

import androidx.compose.runtime.Immutable
import org.sheprd.fleetlog.FleetStatus
import org.sheprd.fleetlog.HostLink
import org.sheprd.github.ComputerWorkspaces
import org.sheprd.github.ConfirmedMerges
import org.sheprd.github.IssueLists
import org.sheprd.github.PullRequestLists
import org.sheprd.model.ChatItem
import org.sheprd.model.Computer
import org.sheprd.model.Cursor
import org.sheprd.model.Home
import org.sheprd.model.PaneKey
import org.sheprd.model.PendingFavorites
import org.sheprd.model.TermScreen
import org.sheprd.model.TermSize
import org.sheprd.model.TerminalItem
import org.sheprd.model.Transcript
import org.sheprd.voice.VoiceCatalog

enum class MachineLinkState {
    ONLINE,
    CONNECTING,
    OFFLINE,
    REVOKED,
    OUTDATED,
}

@Immutable
data class MachineState(
    val computer: Computer,
    val status: MachineLinkState = MachineLinkState.CONNECTING,
    val activeOrigin: String? = null,
    val home: Home? = null,
    val diagnostic: String? = null,
) {
    val presentedStatus: MachineLinkState
        get() = if (home?.needsUpdate == true) MachineLinkState.OUTDATED else status
}

@Immutable
data class ChatViewState(
    val key: PaneKey,
    val transcript: Transcript? = null,
    val cursor: Cursor? = null,
    val connected: Boolean = false,
    val problem: String? = null,
    internal val complete: Boolean = true,
)

@Immutable
data class TermViewState(
    val key: PaneKey,
    val screen: TermScreen? = null,
    val size: TermSize? = null,
    val problem: String? = null,
)

sealed class PairingState {
    data object Idle : PairingState()
    data class Claiming(val origin: String) : PairingState()
    data class WaitingApproval(val computerName: String, val code: String) : PairingState()
    data class Paired(val computer: Computer) : PairingState()
    data class Failed(val message: String) : PairingState()
}

@Immutable
data class FleetUiState(
    val machines: List<MachineState> = emptyList(),
    val demoMode: Boolean = false,
    val syncing: Boolean = false,
    val notice: String? = null,
    val fleetStatus: FleetStatus = FleetStatus(),
    val hostLinksByDevice: Map<String, List<HostLink>> = emptyMap(),
    val postingHosts: Set<String> = emptySet(),
    val merges: ConfirmedMerges = ConfirmedMerges(),
    val pullRequests: PullRequestLists? = null,
    val pullRequestsLoading: Boolean = false,
    val pullRequestsError: String? = null,
    val issues: IssueLists? = null,
    val issuesLoading: Boolean = false,
    val issuesError: String? = null,
    val pendingFavorites: PendingFavorites<PaneKey> = PendingFavorites(),
) {
    val hasComputers: Boolean get() = machines.isNotEmpty()
    val waitingCount: Int by lazy(LazyThreadSafetyMode.NONE) {
        machines.sumOf { it.home?.waiting ?: 0 }
    }

    val chatItems: List<ChatItem> by lazy(LazyThreadSafetyMode.NONE) {
        machines.flatMap { m ->
            m.home?.workspaces.orEmpty().flatMap { ws ->
                ws.chats.map { chat ->
                    val key = PaneKey(m.computer.device, chat.pane)
                    val shown = chat.copy(favorite = pendingFavorites.favorite(key, chat.favorite == true))
                    ChatItem(m.computer, ws, shown)
                }
            }
        }
    }

    val terminalItems: List<TerminalItem> by lazy(LazyThreadSafetyMode.NONE) {
        machines.flatMap { m ->
            m.home?.workspaces.orEmpty().flatMap { ws ->
                ws.terminals.map { term ->
                    val agent = term.agent
                    val pane = agent?.pane
                    val shown = if (agent != null && pane != null) {
                        val key = PaneKey(m.computer.device, pane)
                        term.copy(agent = agent.copy(favorite = pendingFavorites.favorite(key, agent.favorite == true)))
                    } else term
                    TerminalItem(m.computer, ws, shown)
                }
            }
        }
    }

    val agentTerminals: List<TerminalItem> by lazy(LazyThreadSafetyMode.NONE) {
        terminalItems.filter { it.agent != null }
    }

    fun computerWorkspaces(): List<ComputerWorkspaces> =
        machines.map { m ->
            ComputerWorkspaces(
                device = m.computer.device,
                computer = m.computer.name,
                workspaces = m.home?.workspaces.orEmpty(),
            )
        }

    fun gitHubRepositories(host: String = "github.com"): List<String> =
        machines.flatMap { m ->
            m.home?.workspaces.orEmpty().mapNotNull { ws ->
                val gh = ws.github ?: return@mapNotNull null
                if (!gh.host.equals(host, ignoreCase = true)) return@mapNotNull null
                gh.fullName
            }
        }

    fun voiceCatalog(recentAgent: String? = null): VoiceCatalog = VoiceCatalog(
        computers = machines.map { VoiceCatalog.Host(it.computer.device, it.computer.name) },
        chats = chatItems.map { VoiceCatalog.Chat(it.key, it.chat.title, it.computer.name, it.question != null) },
        repositories = machines.flatMap { m ->
            m.home?.workspaces.orEmpty().map { ws ->
                VoiceCatalog.Repo(m.computer.device, ws.worktree?.label ?: ws.label, ws.cwd)
            }
        },
        recentAgent = recentAgent?.takeIf { it.isNotBlank() },
    )
}
