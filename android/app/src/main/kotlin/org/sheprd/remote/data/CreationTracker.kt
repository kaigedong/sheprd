package org.sheprd.remote.data

import android.net.Uri
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import org.sheprd.model.CreationAccepted
import org.sheprd.model.CreationStatus
import org.sheprd.model.Created
import org.sheprd.model.NewWorkspaceRequest
import org.sheprd.remote.net.RemoteStatusException

/** Local copies belong to the creation until handed to the chat draft or discarded. */
class CreationPictures(val uris: List<Uri>, val discard: () -> Unit)

/**
 * A new workspace its computer is making in the background
 * (`POST /api/v2/creations`): the form closes as soon as the computer
 * accepts it, and a toast follows each step until it is ready.
 */
data class PendingCreation(
    val id: Long,
    val device: String,
    /** The computer's id for it. */
    val remote: String,
    val request: NewWorkspaceRequest,
    /** What the toast calls it: its title, else its branch or folder. */
    val name: String,
    val startedAtMs: Long,
    /** Where it may open automatically. Null for an explicit background creation. */
    val origin: String?,
    val step: String,
    /** The computer has not answered the last few checks. */
    val waiting: Boolean = false,
    val outcome: CreationOutcome? = null,
    /** The screen chose not to open it at once, so it is offered instead. */
    val offered: Boolean = false,
    /** Hide progress without abandoning the first prompt. */
    val hidden: Boolean = false,
    /** Also kept locally for hosts that cannot accept a task in the request. */
    val issue: NewWorkspaceRequest.IssueTask? = request.task,
    val pictures: CreationPictures? = null,
) {
    val tracksPrompt: Boolean
        get() = request.opens != "shell" && request.find == null &&
            (issue != null || request.start != null || pictures != null || request.prompt.isNotBlank())

    fun settingsWarning(created: Created): String? = when {
        request.opens == "shell" || request.start == null || created.started == true -> null
        created.started == false -> "The agent didn't apply all your settings. Check the chat before continuing."
        else -> "This computer didn't confirm your agent settings. Check the chat before continuing."
    }

    fun shouldOpen(place: String, sheetShown: Boolean): Boolean =
        !hidden && !offered && origin == place && !sheetShown
}

sealed interface CreationOutcome {
    /** Made and available to open. */
    data class Ready(val created: Created) : CreationOutcome

    /**
     * Not made. [retryable] only when the computer said it failed: when it
     * lost track of the job, the workspace may exist, and asking again
     * would collide with it.
     */
    data class Failed(val message: String, val retryable: Boolean = true) : CreationOutcome
}

/** Starts background creations and follows each until it is made or fails. */
class CreationTracker(
    private val scope: CoroutineScope,
    private val begin: suspend (device: String, request: NewWorkspaceRequest) -> CreationAccepted,
    private val poll: suspend (device: String, remote: String) -> CreationStatus,
    private val pollMs: Long = 500L,
    /** Unanswered checks in a row before checking less often. */
    private val maxMisses: Int = 120,
    /** How often a job is checked once the computer stopped answering. */
    private val slowPollMs: Long = 5_000L,
    private val readyForMs: Long = 30_000L,
    private val now: () -> Long = System::currentTimeMillis,
) {
    private val _items = MutableStateFlow<List<PendingCreation>>(emptyList())
    val items: StateFlow<List<PendingCreation>> = _items.asStateFlow()
    internal data class UnsentPrompt(
        val id: Long, val device: String, val name: String, val text: String,
        val warning: String?, val hasPictures: Boolean,
    )
    private val _unsent = MutableStateFlow<List<UnsentPrompt>>(emptyList())
    internal val unsent = _unsent.asStateFlow()

    // No composer exists to hold this draft. Keep it beyond the lifetime of the toast.
    private fun recoverPrompt(item: PendingCreation, created: Created) {
        if (item.tracksPrompt && !created.prompted && created.pane == null) keepPrompt(item, created)
    }

    internal fun keepPrompt(item: PendingCreation, created: Created) {
        if (item.request.prompt.isBlank() && item.pictures == null) return
        val prompt = UnsentPrompt(item.id, item.device, item.name, item.request.prompt,
            item.settingsWarning(created), item.pictures != null)
        _unsent.update { list -> if (list.any { it.id == item.id }) list else list + prompt }
    }

    internal fun dismissPrompt(id: Long) {
        _unsent.update { list -> list.filterNot { it.id == id } }
    }

    private var nextId = 0L
    /** What each running creation does once it is made, by id. */
    private val whenMade = java.util.concurrent.ConcurrentHashMap<Long, () -> Unit>()

    /**
     * Asks [device] to make [request] in the background. False when the
     * computer is too old to, and the caller waits for it instead.
     */
    suspend fun start(
        device: String,
        request: NewWorkspaceRequest,
        origin: String?,
        issue: NewWorkspaceRequest.IssueTask? = request.task,
        pictures: CreationPictures? = null,
        onMade: () -> Unit = {},
    ): Boolean {
        var acknowledged = false
        val accepted = try {
            begin(device, request).also { acknowledged = true }
        } catch (e: RemoteStatusException) {
            if (e.statusCode == 404 && request.task == null) return false
            val task = request.task ?: throw e
            if (e.statusCode < 500) throw e
            CreationAccepted(task.creationId, "working")
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            // A lost acknowledgement can be reconciled with a GET, never replay the POST.
            val task = request.task ?: throw e
            CreationAccepted(task.creationId, "working")
        }
        val item = synchronized(this) {
            PendingCreation(
                id = nextId++,
                device = device,
                remote = accepted.id,
                request = request,
                name = nameOf(request),
                startedAtMs = now(),
                origin = origin,
                step = accepted.step,
                issue = issue,
                pictures = pictures,
            )
        }
        whenMade[item.id] = onMade
        _items.update { it + item }
        scope.launch { follow(item.id, acknowledged) }
        return true
    }

    /** Adds one its computer made while the caller waited, to open or be offered as a followed one is. */
    fun made(
        device: String,
        request: NewWorkspaceRequest,
        origin: String?,
        created: Created,
        issue: NewWorkspaceRequest.IssueTask? = request.task,
        pictures: CreationPictures? = null,
    ) {
        val item = synchronized(this) {
            PendingCreation(
                id = nextId++,
                device = device,
                remote = "",
                request = request,
                name = nameOf(request),
                startedAtMs = now(),
                origin = origin,
                step = "done",
                issue = issue,
                pictures = pictures,
                outcome = CreationOutcome.Ready(created),
            )
        }
        recoverPrompt(item, created)
        _items.update { it + item }
    }

    /** Tries a failed one again, from [origin], when the computer confirmed it failed. */
    fun retry(id: Long, origin: String) {
        val item = _items.value.firstOrNull { it.id == id } ?: return
        if ((item.outcome as? CreationOutcome.Failed)?.retryable != true) return
        val onMade = whenMade[id] ?: {}
        remove(id)
        scope.launch {
            val failure = try {
                if (start(item.device, item.request, item.origin?.let { origin }, pictures = item.pictures, onMade = onMade)) {
                    null
                } else {
                    "This computer's Sheprd is too old to create workspaces in the background. Update it, or create the workspace again."
                }
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                e.message ?: "The workspace could not be created."
            }
            if (failure != null) {
                whenMade[item.id] = onMade
                _items.update { it + item.copy(startedAtMs = now(), outcome = CreationOutcome.Failed(failure)) }
            }
        }
    }

    /** Stops following every creation on a forgotten computer. */
    fun forget(device: String) {
        _unsent.update { list -> list.filterNot { it.device == device } }
        _items.value.filter { it.device == device }.forEach { dismiss(it.id) }
    }

    fun closeNotice(id: Long) {
        val item = _items.value.firstOrNull { it.id == id } ?: return
        if (item.tracksPrompt && item.outcome == null) {
            update(id) { it.copy(hidden = true) }
        } else {
            dismiss(id)
        }
    }

    fun dismiss(id: Long) {
        _items.value.firstOrNull { it.id == id }?.pictures?.discard?.invoke()
        remove(id)
    }

    /** Once the draft owns the pictures, dismissing the toast must leave them alone. */
    internal fun takePictures(id: Long) {
        update(id) { it.copy(pictures = null) }
    }

    private fun remove(id: Long) {
        whenMade.remove(id)
        _items.update { list -> list.filterNot { it.id == id } }
    }

    /** Keeps a made one offered for a while when it did not open by itself. */
    fun offer(id: Long, created: Created) {
        update(id) { it.copy(outcome = CreationOutcome.Ready(created), offered = true) }
        scope.launch {
            delay(readyForMs)
            dismiss(id)
        }
    }

    private suspend fun follow(id: Long, acknowledged: Boolean) {
        // After a lost POST answer the host may still be checking the folder.
        // Give registration one minute of half-second polls, only until seen.
        var registrationPolls = if (acknowledged) 0 else 120
        var misses = 0
        while (true) {
            val item = _items.value.firstOrNull { it.id == id } ?: return
            if (item.outcome != null) return
            // The job keeps running on the computer while the link is down,
            // so it is followed until the computer answers again.
            delay(if (misses >= maxMisses) slowPollMs else pollMs)
            // Dismissed or forgotten while it waited.
            if (_items.value.none { it.id == id }) return
            val status = try {
                poll(item.device, item.remote).also {
                    registrationPolls = 0
                    misses = 0
                }
            } catch (e: CancellationException) {
                throw e
            } catch (e: RemoteStatusException) {
                if (e.statusCode == 404 && registrationPolls > 0) {
                    registrationPolls--
                    misses = 0
                    update(id) { it.copy(waiting = true) }
                    continue
                }
                if (e.statusCode == 404) {
                    fail(
                        id,
                        "The computer lost track of this workspace, perhaps by restarting. Look for it in Workspaces.",
                        retryable = false,
                    )
                    return
                }
                null
            } catch (_: Exception) {
                null
            }
            if (status == null) {
                misses += 1
                update(id) { it.copy(waiting = true) }
                continue
            }
            val created = status.created
            when {
                status.step == "done" && created != null -> {
                    if (_items.value.none { it.id == id }) return
                    recoverPrompt(item, created)
                    // Ready with no auto-dismiss yet: the screen decides whether it opens now.
                    whenMade.remove(id)?.invoke()
                    update(id) { it.copy(step = status.step, waiting = false, outcome = CreationOutcome.Ready(created)) }
                    return
                }
                status.step == "done" || status.step == "failed" -> {
                    fail(id, status.error ?: "The workspace could not be created.", retryable = item.issue == null)
                    return
                }
                else -> update(id) { it.copy(step = status.step, waiting = false) }
            }
        }
    }

    private fun fail(id: Long, message: String, retryable: Boolean = true) {
        if (_items.value.any { it.id == id && it.hidden }) {
            dismiss(id)
        } else {
            update(id) { it.copy(outcome = CreationOutcome.Failed(message, retryable)) }
        }
    }

    private fun update(id: Long, change: (PendingCreation) -> PendingCreation) {
        _items.update { list -> list.map { if (it.id == id) change(it) else it } }
    }

    companion object {
        fun nameOf(request: NewWorkspaceRequest): String =
            listOf(request.title, request.branch, request.cwd.trimEnd('/').substringAfterLast('/'))
                .map { it?.trim().orEmpty() }
                .firstOrNull { it.isNotEmpty() } ?: "workspace"

        /** The step, as the computer last said, in words. */
        fun describe(item: PendingCreation): String = when {
            item.waiting -> "Waiting for the computer"
            else -> when (item.step) {
                "fetching" -> "Fetching the pull request"
                "checking_out" -> "Git is checking out files"
                "opening" -> "Opening the workspace"
                "starting_chat" -> when {
                    item.request.terminal != null -> "Waiting for the agent"
                    item.request.opens == "shell" -> "Opening the terminal"
                    else -> "Starting the chat"
                }
                else -> "Creating the workspace"
            }
        }

        /** How far along it is, by step: the computer reports steps, not percentages. */
        fun fraction(item: PendingCreation): Float {
            val steps = buildList {
                if (item.request.source?.kind == "pull") add("fetching")
                add(if (item.request.branch.isBlank() && item.request.source == null) "opening" else "checking_out")
                add("starting_chat")
            }
            val at = steps.indexOf(item.step)
            if (at < 0) return 0.1f
            return (at + 0.5f) / (steps.size + 0.5f)
        }
    }
}
