package org.sheprd.remote.ui.github

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.lifecycle.viewModelScope
import androidx.lifecycle.ViewModel
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.collect
import org.sheprd.model.DiffLine
import org.sheprd.model.GitPullHandoff
import androidx.lifecycle.viewmodel.compose.viewModel
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.launch
import org.sheprd.github.*
import org.sheprd.github.ReviewAction.*
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.ui.components.openWebLink
import org.sheprd.remote.ui.design.*
import kotlin.coroutines.coroutineContext

internal suspend fun FleetController.reviewCredential(pr: GitHubPullSummary): String {
    check(!state.value.demoMode)
    val token = githubAuth.resolveToken(pr.host, state.value.machines)
    check(token.isNotBlank())
    return token
}

private enum class Page(val label: String) {
    CHECKS("Checks"), FILES("Files changed"), THREADS("Review threads"), REVIEW("Submit review"),
    MANAGE("Manage pull request"), MERGE("Merge pull request")
}

private data class Proposal(val snapshot: HostedReview, val action: ReviewAction, val title: String, val preview: String)

// A cached comparison never grants permission to write.
internal class ReviewTools : ViewModel() {
    var review by mutableStateOf<HostedReview?>(null)
    var busy by mutableStateOf(false)
    var loading by mutableStateOf(true)
    var notice by mutableStateOf("")
    var uncertain by mutableStateOf(false)
    var stale by mutableStateOf(false)
    var accountKey by mutableStateOf<String?>(null)
    private var merged = false
    var lastMethod by mutableStateOf<MergeMethod?>(null)
    var summary by mutableStateOf("")
    var verdict by mutableStateOf(Verdict.COMMENT)
    val notes = mutableStateListOf<InlineComment>()
    var revision by mutableStateOf<String?>(null)
    val replies = mutableStateMapOf<String, String>()
    var editing by mutableStateOf<HostedReview?>(null)
    var title by mutableStateOf("")
    var body by mutableStateOf("")
    var reviewer by mutableStateOf("")
    var focusPath by mutableStateOf<String?>(null)
    var pageName by mutableStateOf<String?>(null)
    private var generation = 0
    var blocked by mutableStateOf(false)
    var warning by mutableStateOf("")
    var patches by mutableStateOf<Map<String, List<DiffLine>>?>(null)
    private var phonePatches = false
    var savedAt by mutableStateOf<Long?>(null)
    val outdated = mutableStateListOf<Orphan>()
    var replacing by mutableStateOf<Orphan?>(null)
    private var persistence: Job? = null
    private var persistent = false
    // Knowing the viewer from a computer lease does not imply we read the phone archive.
    private var archiveLoaded = false
    private var leaseDraft: ReviewDraft? = null
    private var epoch = 0L

    fun draft(current: HostedReview) = ReviewDraft(current.viewer, current.id, current.revision,
        notes.toList(), outdated.toList(), summary, uncertain)

    fun restore(data: ReviewDraft) {
        notes.clear()
        notes.addAll(data.notes)
        outdated.clear()
        outdated.addAll(data.stale)
        summary = data.summary
        uncertain = data.uncertain
    }

    private suspend fun bind(fleet: FleetController, latest: HostedReview, login: String?, ticket: Int) {
        val previous = review
        val own = latest.login.equals(login, true)
        val samePull = previous?.samePull(latest) == true
        val firstRestore = own && (!samePull || !archiveLoaded)
        val saved = if (firstRestore) {
            try { fleet.reviewArchive.load(latest, epoch) }
            catch (e: CancellationException) { throw e }
            catch (_: Exception) {
                if (ticket == generation) {
                    if (previous != null && !samePull) clear()
                    stale = true
                    notice = "Cannot open the protected draft. Unlock the phone and refresh. The draft was left untouched."
                }
                return
            }
        } else null
        coroutineContext.ensureActive()
        if (ticket != generation) return
        if (previous != null && !samePull) clear()
        persistence?.cancel()
        if (previous?.matchesRevision(latest) != true) patches = null
        if (firstRestore || previous?.matchesRevision(latest) != true) {
            replacing = null
            verdict = Verdict.COMMENT
            val live = if (samePull) draft(previous)
                else leaseDraft?.reconcile(latest) ?: draft(latest)
            live.restoring(saved, latest)?.let(::restore)
            leaseDraft = null
        }
        if (own && !persistent) warning = ""
        persistent = own
        archiveLoaded = own || (samePull && archiveLoaded)
        revision = latest.revision
        review = latest
        if (!own) {
            patches = null
            warning = "Session only. Sign in on this phone to save drafts and patches."
            return
        }
        val stamp = epoch
        persistence = viewModelScope.launch {
            snapshotFlow { draft(latest) }.collect { data ->
                try { fleet.reviewArchive.save(latest, data, stamp) }
                catch (e: CancellationException) { throw e }
                catch (_: Exception) { warning = "Could not save draft. Keep this screen open." }
            }
        }
    }

    suspend fun rememberFiles(fleet: FleetController, current: HostedReview, lines: Map<String, List<DiffLine>>, phone: Boolean) {
        if (review?.matchesRevision(current) != true) return
        patches = lines
        phonePatches = phone
        if (!persistent || !phone) return
        val item = ReviewSnapshot(current, lines)
        try { fleet.reviewArchive.remember(item, current.login, epoch) }
        catch (e: CancellationException) { throw e }
        catch (_: Exception) { warning = "Could not save patches for offline use." }
    }

    fun clearReview() {
        notes.clear()
        outdated.clear()
        replacing = null
        revision = null
        verdict = Verdict.COMMENT
        summary = ""
    }

    fun changeAccount(fleet: FleetController, account: String) {
        val settings = fleet.settings.value
        // Signing in changes the UI account key even for the same leased viewer.
        // Keep only their draft, then verify both node IDs before displaying it.
        val pending = review?.takeIf {
            !archiveLoaded && epoch == fleet.githubAuth.signOuts.value &&
                it.login.equals(settings.githubLogin, true) &&
                it.target.host.equals(settings.githubHost.ifBlank { "github.com" }, true)
        }?.let(::draft)
        clear()
        leaseDraft = pending
        accountKey = account
    }

    fun clear() {
        generation++
        leaseDraft = null
        persistence?.cancel()
        persistent = false
        archiveLoaded = false
        patches = null
        savedAt = null
        warning = ""
        stale = true
        merged = false
        lastMethod = null
        review = null
        editing = null
        focusPath = null
        replies.clear()
        title = ""
        body = ""
        reviewer = ""
        pageName = null
        notice = ""
        uncertain = false
        clearReview()
    }

    suspend fun load(fleet: FleetController, pr: GitHubPullSummary, published: GitPullHandoff?) {
        if (fleet.state.value.demoMode) { clear(); loading = false; return }
        val ticket = ++generation
        loading = true
        try {
            epoch = fleet.githubAuth.signOuts.value
            val settings = fleet.settings.value
            val login = settings.githubLogin.takeIf { it.isNotBlank() && settings.githubToken.isNotBlank() &&
                settings.githubHost.ifBlank { "github.com" }.equals(pr.host, true) }
            if (pr in fleet.state.value.merges) {
                merged = true
                if (review?.open == true) review = null
            }
            if (review == null && login != null && !merged) {
                val cached = runCatching { fleet.reviewArchive.snapshot(pr, login, epoch) }.getOrNull()
                val offline = cached?.let { runCatching { it.restore(pr, login) }.getOrNull() }
                if (offline != null && ticket == generation) {
                    bind(fleet, offline, login, ticket)
                    if (review !== offline) return
                    stale = true
                    blocked = published?.matches(offline) == false
                    savedAt = cached.saved
                    patches = cached.files
                    phonePatches = true
                }
            }
            val token = fleet.reviewCredential(pr)
            val latest = fleet.github.reviews.read(pr, token)
            coroutineContext.ensureActive()
            if (ticket != generation) return
            if (epoch != fleet.githubAuth.signOuts.value) return
            if ((merged || pr in fleet.state.value.merges) && latest.state != "MERGED") return
            val savedMethod = if (latest.open) {
                try { fleet.repository.mergeMethod(latest.methodKey) }
                catch (_: java.io.IOException) { null }
            } else null
            if (ticket != generation || epoch != fleet.githubAuth.signOuts.value) return
            if (stale && !uncertain) notice = "Refreshed"
            bind(fleet, latest, login?.takeIf { token == fleet.settings.value.githubToken }, ticket)
            if (review !== latest) return
            lastMethod = latest.lastMethod(savedMethod)
            blocked = published?.matches(latest) == false
            stale = false
            savedAt = null
            if (patches == null || phonePatches) rememberFiles(fleet, latest, patches.orEmpty(), persistent)
            merged = latest.state == "MERGED"
        } catch (e: CancellationException) {
            throw e
        } catch (_: Exception) {
            if (ticket == generation) {
                stale = true
                if (!uncertain) notice = "Review unavailable. Check sign-in and connectivity, then refresh."
            }
        } finally {
            loading = false
        }
    }

    suspend fun write(fleet: FleetController, snapshot: HostedReview, action: ReviewAction) {
        if (busy || stale || blocked || uncertain || review !== snapshot || epoch != fleet.githubAuth.signOuts.value) return
        if (action is Merge && (snapshot.target in fleet.state.value.merges || loading ||
            notes.isNotEmpty() || outdated.isNotEmpty() || summary.isNotEmpty())) return
        val signOuts = epoch
        generation++
        busy = true
        notice = ""
        try {
            val token = fleet.reviewCredential(snapshot.target)
            val outcome = fleet.github.reviews.submit(snapshot, action, token)
            if (signOuts != fleet.githubAuth.signOuts.value) return
            if (outcome == ReviewOutcome.ACCEPTED && action is Merge) fleet.recordMerge(snapshot, action.method)
            if (review?.samePull(snapshot) != true) return
            notice = outcome.message
            uncertain = outcome == ReviewOutcome.UNCERTAIN
            if (outcome == ReviewOutcome.ACCEPTED) {
                when (action) {
                    is Publish -> clearReview()
                    is Reply -> replies.remove(action.id)
                    is Reviewer -> reviewer = ""
                    is Edit -> editing = null
                    is Merge -> {
                        pageName = null
                        merged = true
                        review = null
                        notice = when (action.method) {
                            MergeMethod.MERGE -> "Merged into ${snapshot.base} with a merge commit."
                            MergeMethod.SQUASH -> "Squashed into ${snapshot.base}."
                            MergeMethod.REBASE -> "Rebased and merged into ${snapshot.base}."
                        }
                    }
                    is Close, is Draft -> pageName = null
                    else -> Unit
                }
                fleet.refreshPullRequests()
            }
        } catch (e: CancellationException) {
            uncertain = true
            notice = ReviewOutcome.UNCERTAIN.message
            throw e
        } catch (_: Exception) {
            notice = "Cannot verify the current revision. Reconnect and refresh."
        } finally { busy = false }
    }
}

@Composable
internal fun rememberReviewTools(fleet: FleetController, pr: GitHubPullSummary, account: String, refresh: Int, published: GitPullHandoff?): ReviewTools {
    val tools: ReviewTools = viewModel(key = "pull-" + pr.id)
    LaunchedEffect(pr.id, account, refresh, published) {
        if (tools.accountKey != account) tools.changeAccount(fleet, account)
        tools.blocked = published != null && tools.review?.let { published.matches(it) } != true
        if (!tools.busy) tools.load(fleet, pr, published)
    }
    return tools
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun HostedReviewPanel(fleet: FleetController, tools: ReviewTools, refresh: () -> Unit) {
    val review = tools.review
    if (review == null) {
        if (tools.loading) LinearProgressIndicator(Modifier.fillMaxWidth())
        else if (tools.notice.isNotEmpty()) Text(tools.notice)
        return
    }
    val scope = rememberCoroutineScope()
    var proposal by remember(review.id, review.viewer) { mutableStateOf<Proposal?>(null) }
    var job by remember(review.id, review.head, review.viewer) { mutableStateOf<Long?>(null) }
    val offer: Offer = { title, action, preview -> proposal = Proposal(review, action, title, preview) }
    val page = Page.entries.firstOrNull { it.name == tools.pageName }
    val mergeBlocker = when {
        tools.notes.isNotEmpty() || tools.outdated.isNotEmpty() || tools.summary.isNotEmpty() -> "Finish or remove pending review feedback first"
        else -> review.blocker
    }
    val pages = buildList {
        add(Page.CHECKS to "${review.checks.size} checks · ${review.checks.count { it.failed }} failed")
        add(Page.FILES to "${review.files.values.count { it == "VIEWED" }}/${review.files.size} viewed")
        add(Page.THREADS to "${review.threads.count { !it.resolved }} open")
        if (review.open) add(Page.REVIEW to "${tools.notes.size + tools.outdated.size} pending on this phone")
        if (review.state != "MERGED") add(Page.MANAGE to "Details, reviewers and status")
        if (review.open) add(Page.MERGE to (mergeBlocker ?: "Choose a merge method"))
    }
    Card(Modifier.fillMaxWidth()) {
        Column(Modifier.padding(Tokens.Space.xl), verticalArrangement = Arrangement.spacedBy(Tokens.Space.xs)) {
            Text("@${review.login} · ${review.permission.lowercase()} · ${review.head.take(10)}")
            Text("${review.branch} → ${review.base} · ${if (review.draft) "Draft" else review.state}", style = MaterialTheme.typography.bodySmall)
            if (review.fork) Text("Fork · Actions use the base repository. No fork branch writes.")
            if (!review.writer) Text("Merge and reruns require base repository write access.")
            if (review.incomplete) Text("Partial results. Open GitHub for all files, checks and conversations.")
            if (tools.loading || tools.busy) LinearProgressIndicator(Modifier.fillMaxWidth())
            if (tools.notice.isNotEmpty()) Text(tools.notice)
            if (tools.stale) Text("Last known revision. Refresh before writing.")
            tools.savedAt?.let { Text("Saved " + android.text.format.DateUtils.getRelativeTimeSpanString(it) + " · " + tools.patches.orEmpty().size + " patches") }
            if (tools.blocked) Text("Account or revision changed since publication. Open the latest review from GitHub.")
            if (tools.warning.isNotEmpty()) Text(tools.warning)
            if (tools.outdated.isNotEmpty()) Text("Some comments need new lines in Submit review.")
        }
        pages.forEach { (dest, description) ->
            ListItem(
                headlineContent = { Text(dest.label) },
                supportingContent = { Text(description) },
                modifier = Modifier.clickable(enabled = !tools.busy) { tools.pageName = dest.name },
            )
        }
    }
    if (page != null) {
        val opened = remember(page) { review }
        ModalBottomSheet(onDismissRequest = { if (!tools.busy) tools.pageName = null },
            sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
            Column(Modifier.fillMaxWidth().imePadding().padding(horizontal = Tokens.Space.xl)) {
                Text(if (page == Page.MERGE) "Merge #${review.target.number} into ${review.base}" else page.label,
                    style = MaterialTheme.typography.titleLarge)
                if (page == Page.MERGE) {
                    Text("@${review.login} · ${review.target.fullRepo} · ${review.head.take(10)}", style = MaterialTheme.typography.bodySmall)
                } else Text("@${review.login} · ${review.head.take(10)} · #${review.target.number}")
                if (tools.busy) { LinearProgressIndicator(Modifier.fillMaxWidth()); Text(if (page == Page.MERGE) "Merging…" else "Verifying and updating GitHub…") }
                if (tools.notice.isNotEmpty()) Text(tools.notice)
                if (tools.loading) LinearProgressIndicator(Modifier.fillMaxWidth())
                if (tools.stale) TextButton(onClick = refresh) { Text("Refresh") }
                else if (tools.uncertain) TextButton(onClick = { tools.uncertain = false; refresh() }) { Text("I checked GitHub · Refresh") }
                if (review.pending) Text("Finish your existing pending review on GitHub before publishing or replying.")
                if (!tools.busy) when (page) {
                    Page.FILES -> HostedFiles(fleet, review, tools, offer) { tools.pageName = Page.REVIEW.name }
                    Page.THREADS -> ReviewThreads(review, tools, offer)
                    Page.CHECKS -> Checks(fleet, review, offer) { job = it }
                    else -> Column(Modifier.verticalScroll(rememberScrollState()).padding(vertical = Tokens.Space.l),
                        verticalArrangement = Arrangement.spacedBy(Tokens.Space.m)) {
                        when (page) {
                            Page.REVIEW -> Submission(review, tools, offer)
                            Page.MANAGE -> ManageReview(review, tools, offer)
                            Page.MERGE -> {
                                Text("${review.branch} → ${review.base}")
                                if (review.unstable) Text("Some optional checks did not pass.")
                                if (mergeBlocker != null) Text(mergeBlocker)
                                else if (!review.matchesRevision(opened) || review.methods != opened.methods ||
                                    review.unstable != opened.unstable || review.permission != opened.permission) {
                                    Text("The pull request changed. Close this sheet and review it again.")
                                } else {
                                    MergeMethodPicker(review.methods, tools.lastMethod, review.commitCount, review.base,
                                        enabled = !tools.loading && !tools.stale && !tools.blocked && !tools.uncertain) { method ->
                                        val action = Merge(method)
                                        if (review.permits(action, opened)) scope.launch {
                                            tools.write(fleet, review, action)
                                            refresh()
                                        }
                                    }
                                }
                            }
                            else -> Unit
                        }
                    }
                }
            }
        }
    }
    job?.let { PrivateLogSheet(fleet, it, review = review, onClose = { job = null }) }
    proposal?.let { item ->
        val valid = review.permits(item.action, item.snapshot) &&
            !tools.busy && !tools.loading && !tools.stale && !tools.blocked && !tools.uncertain
        AlertDialog(
            onDismissRequest = { proposal = null },
            title = { Text("Confirm on GitHub") },
            text = {
                Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(Tokens.Space.l)) {
                    ReviewDestination(item.snapshot.login, item.snapshot.target.id, item.snapshot.head)
                    Text(item.preview)
                    if (!valid) Text("Unavailable. Check the revision, input and permissions, then refresh.")
                }
            },
            dismissButton = { TextButton(onClick = { proposal = null }) { Text("Cancel") } },
            confirmButton = {
                TextButton(enabled = valid, onClick = {
                    proposal = null
                    scope.launch { tools.write(fleet, review, item.action); refresh() }
                }) {
                    if (item.action == Close(true)) Text(item.title, color = MaterialTheme.colorScheme.error) else Text(item.title)
                }
            },
        )
    }
}

internal typealias Offer = (String, ReviewAction, String) -> Unit

@Composable
private fun Checks(fleet: FleetController, review: HostedReview, offer: Offer, showLog: (Long) -> Unit) {
    val context = LocalContext.current
    LazyColumn {
        if (review.checks.isEmpty()) item { Text("No checks reported yet.") }
        items(review.checks) { check ->
            Column(Modifier.padding(vertical = Tokens.Space.l)) {
                Text(check.name, style = MaterialTheme.typography.titleMedium)
                Text(check.result)
                check.url?.let { url ->
                    TextButton(onClick = { openWebLink(context, url, fleet.settings.value.linkOpening) }) { Text("Open check") }
                }
                if (check.failed) {
                    check.job?.let { id -> TextButton(onClick = { showLog(id) }) { Text("View log and send privately") } }
                    check.run?.let { run ->
                        SheprdButton("Rerun failed jobs", {
                            offer("Rerun failed jobs", Rerun(run), "${check.name} · Run #$run\nRuns failed jobs and dependencies. CI minutes may be billed.")
                        }, enabled = review.writer && review.open, role = ButtonRole.SECONDARY)
                    } ?: Text("This check has no GitHub Actions rerun.")
                }
            }
        }
    }
}

@Composable
private fun ReviewThreads(review: HostedReview, tools: ReviewTools, offer: Offer) {
    LazyColumn(verticalArrangement = Arrangement.spacedBy(Tokens.Space.l)) {
        if (review.threads.isEmpty()) item { Text("No review conversations yet.") }
        items(review.threads, key = { it.id }) { thread ->
            val location = "${thread.path} · L${thread.line}"
            Card(Modifier.fillMaxWidth()) {
                Column(Modifier.padding(Tokens.Space.xl), verticalArrangement = Arrangement.spacedBy(Tokens.Space.m)) {
                    ReviewThreadLabel(location, thread.resolved, thread.outdated)
                    if (thread.path in review.files) {
                        TextButton(onClick = { tools.focusPath = thread.path; tools.pageName = Page.FILES.name }) {
                            Text("Open current patch")
                        }
                    }
                    thread.comments.forEach {
                        val status = if (it.reviewState == "PENDING") "Pending on GitHub" else "Published"
                        Text("@${it.author} · $status", style = MaterialTheme.typography.labelMedium)
                        Text(it.body)
                    }
                    if (thread.total > thread.comments.size) Text("More replies on GitHub.")
                    if (thread.canReply && !review.pending) {
                        val text = tools.replies[thread.id].orEmpty()
                        OutlinedTextField(text, { tools.replies[thread.id] = it }, label = { Text("Reply on GitHub") })
                        SheprdButton("Publish reply", { offer("Publish reply", Reply(thread.id, text), "$location\n$text") },
                            enabled = text.isNotBlank(), role = ButtonRole.SECONDARY)
                    }
                    if (thread.canToggle) {
                        val verb = if (thread.resolved) "Reopen thread" else "Resolve thread"
                        TextButton(onClick = { offer(verb, Resolve(thread.id, !thread.resolved), location) }) { Text(verb) }
                    }
                }
            }
        }
    }
}

@Composable
private fun Submission(review: HostedReview, tools: ReviewTools, offer: Offer) {
    Text("Pending on this phone", style = MaterialTheme.typography.titleMedium)
    tools.outdated.forEach { old ->
        Text(old.note.path + " · " + old.note.side + " " + old.note.line + " · " + old.head.take(10) + "\n" + old.note.body)
        TextButton(onClick = {
            tools.replacing = old
            tools.focusPath = old.note.path
            tools.pageName = Page.FILES.name
        }) { Text("Choose a new line") }
        TextButton(onClick = { tools.outdated.remove(old) }) { Text("Remove outdated comment") }
    }
    if (tools.notes.isEmpty() && tools.outdated.isEmpty()) Text("Add inline comments from Files changed.")
    tools.notes.forEach { note ->
        Text("${note.path} · ${note.side} ${note.line}\n${note.body}")
        TextButton(onClick = { tools.notes.remove(note) }) { Text("Remove pending comment") }
    }
    if (review.own) Text("You can only comment on your own pull request.")
    Verdict.entries.filter { !review.own || it == Verdict.COMMENT }.forEach { verdict ->
        Row(Modifier.fillMaxWidth().clickable { tools.verdict = verdict; tools.revision = tools.revision ?: review.revision },
            verticalAlignment = androidx.compose.ui.Alignment.CenterVertically) {
            RadioButton(tools.verdict == verdict, { tools.verdict = verdict; tools.revision = tools.revision ?: review.revision })
            Text(verdict.label)
        }
    }
    OutlinedTextField(tools.summary, { tools.summary = it; tools.revision = tools.revision ?: review.revision },
        label = { Text("Review summary") }, modifier = Modifier.fillMaxWidth())
    if (tools.outdated.isNotEmpty() || tools.revision != review.revision) {
        Text("Choose a new line for each outdated comment before publishing. Check your decision again.")
    } else {
        val action = Publish(tools.verdict, tools.summary, tools.notes.toList())
        if (tools.verdict != Verdict.APPROVE) Text("A summary is required.")
        SheprdButton("Publish · ${tools.verdict.label}", {
            val lines = tools.notes.joinToString("\n\n") { "${it.path} · ${it.side} ${it.line}\n${it.body}" }
            offer("Publish review", action, "${tools.verdict.label}\n${tools.summary}\n\n$lines")
        }, enabled = review.permits(action, review) && !tools.stale && !tools.blocked && !tools.uncertain)
    }
}

@Composable
private fun ManageReview(review: HostedReview, tools: ReviewTools, offer: Offer) {
    val original = tools.editing
    if (original == null && review.canEdit) {
        TextButton(onClick = { tools.editing = review; tools.title = review.title; tools.body = review.body }) {
            Text("Edit title and description")
        }
    } else if (original != null) {
        OutlinedTextField(tools.title, { tools.title = it }, label = { Text("Title") })
        OutlinedTextField(tools.body, { tools.body = it }, label = { Text("Description") })
        val edit = Edit(tools.title, tools.body)
        if (!review.permits(edit, original)) Text("Check the title and whether the original changed before saving.")
        SheprdButton("Save changes", { offer("Save changes", edit, "${tools.title}\n\n${tools.body}") },
            enabled = review.permits(edit, original))
        TextButton(onClick = { tools.editing = null }) { Text("Cancel edits") }
    } else Text("Your account cannot edit this PR.")
    Text("Reviewers", style = MaterialTheme.typography.titleMedium)
    review.reviewers.forEach { name ->
        TextButton(onClick = { offer("Remove request", Reviewer(name, true), name) }) { Text("Remove request · $name") }
    }
    OutlinedTextField(tools.reviewer, { tools.reviewer = it.trim().removePrefix("@") }, label = { Text("Login or /team-slug") })
    val request = Reviewer(tools.reviewer, false)
    SheprdButton("Request review", { offer("Request review", request, "Notify ${tools.reviewer}") },
        enabled = review.permits(request, review), role = ButtonRole.SECONDARY)
    if (review.open) {
        val verb = if (review.draft) "Mark ready for review" else "Convert to draft"
        TextButton(onClick = { offer(verb, Draft(!review.draft), review.title) }, enabled = review.writer || review.own) { Text(verb) }
    }
    val close = if (review.open) "Close pull request" else "Reopen pull request"
    TextButton(onClick = { offer(close, Close(review.open), review.title) }, enabled = review.permits(Close(review.open), review)) {
        Text(close, color = MaterialTheme.colorScheme.error)
    }
}
