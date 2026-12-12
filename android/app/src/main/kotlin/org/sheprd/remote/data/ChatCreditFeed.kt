package org.sheprd.remote.data

import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.flow.update
import org.sheprd.model.ChatCredit
import org.sheprd.model.ChatCreditTrigger
import org.sheprd.model.DemoChatCredit
import org.sheprd.model.DemoData
import org.sheprd.model.PaneKey

/**
 * One open chat's plan credit, kept up to date while [run] runs: asked at
 * once when the chat opens and whenever its model, thinking level, or turn
 * changes; [DRAFT_PAUSE] after the draft changes, the draft sent only while
 * the agent is idle; and every [REFRESH] otherwise. A failed read keeps the
 * last good value, so an older computer answering 404 shows nothing.
 */
class ChatCreditFeed(private val load: suspend (draft: String) -> Result<ChatCredit?>) {
    private data class Ask(val trigger: ChatCreditTrigger, val draft: String)

    private val asks = MutableStateFlow<Ask?>(null)
    private val _credit = MutableStateFlow<ChatCredit?>(null)
    val credit: StateFlow<ChatCredit?> = _credit.asStateFlow()

    /** Hands over the chat's state and the composer's words; equal values ask nothing. */
    fun offer(trigger: ChatCreditTrigger, draft: String) {
        asks.value = Ask(trigger, if (trigger.answering) "" else draft)
    }

    /** Hides the suggestion at once after the person took it; the next read brings the new state. */
    fun took() {
        _credit.update { it?.copy(suggestion = null) }
    }

    /** Runs until cancelled, which also cancels a read in flight. */
    @OptIn(ExperimentalCoroutinesApi::class)
    suspend fun run() {
        var last: Ask? = null
        asks.filterNotNull().collectLatest { ask ->
            val previous = last
            last = ask
            if (previous != null && previous.trigger == ask.trigger) delay(DRAFT_PAUSE)
            while (true) {
                load(ask.draft).onSuccess { _credit.value = it }
                delay(REFRESH)
            }
        }
    }

    companion object {
        const val DRAFT_PAUSE = 600L
        const val REFRESH = 30_000L
    }
}

/** [key]'s plan credit for [draft], or the demo sample in demo mode. */
suspend fun FleetController.loadChatCredit(key: PaneKey, draft: String): Result<ChatCredit?> = runCatching {
    if (DemoData.owns(key.device)) return@runCatching DemoChatCredit.forDraft(draft)
    val (client, bearer) = sessionFor(key.device)
    client.chatCredit(bearer, key.pane, draft)
}
