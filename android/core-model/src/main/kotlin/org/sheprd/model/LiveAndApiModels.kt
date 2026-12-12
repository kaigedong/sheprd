package org.sheprd.model

import kotlinx.serialization.KSerializer
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.descriptors.PrimitiveKind
import kotlinx.serialization.descriptors.PrimitiveSerialDescriptor
import kotlinx.serialization.encoding.Decoder
import kotlinx.serialization.encoding.Encoder
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonContentPolymorphicSerializer
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.put

/** Live WebSocket subscription targets on `/api/v2/live`. */
sealed class LiveView {
    data object Home : LiveView()
    data class Chat(val pane: String) : LiveView()
    data class Term(val pane: String) : LiveView()
}

@Serializable
data class TermSize(val cols: Int, val rows: Int)

/** Outbound messages sent to `/api/v2/live`. */
sealed class LiveRequest {
    data class Subscribe(
        val view: LiveView,
        val since: Cursor? = null,
        val size: TermSize? = null,
        val background: Boolean = false,
    ) : LiveRequest()

    data class Unsubscribe(val view: LiveView) : LiveRequest()

    data class TermScroll(val pane: String, val lines: Int) : LiveRequest()

    data class AgentControl(val allowed: Boolean) : LiveRequest()

    /**
     * The answer to the [LiveEvent.Drive] of [id]: [outcome] is
     * `control::phone::Outcome` there, its fields beside `type` and `id`.
     */
    data class Driven(val id: Long, val outcome: JsonObject) : LiveRequest()

    fun toJsonObject(): JsonObject = buildJsonObject {
        when (this@LiveRequest) {
            is Driven -> {
                put("type", "driven")
                put("id", id)
                for ((key, value) in outcome) put(key, value)
            }

            is Subscribe -> {
                put("type", "subscribe")
                putView(view)
                if (since != null) {
                    put("since", buildJsonObject {
                        put("epoch", since.epoch)
                        put("seq", since.seq)
                    })
                }
                if (size != null) {
                    put("size", buildJsonObject {
                        put("cols", size.cols)
                        put("rows", size.rows)
                    })
                }
                if (background) put("background", true)
                if (view is LiveView.Chat) put("auth", true)
                // After the first `home`, only what changed; [LiveHome]
                // reads each back as a whole home.
                if (view is LiveView.Home) put("changes", true)
            }

            is Unsubscribe -> {
                put("type", "unsubscribe")
                putView(view)
            }

            is TermScroll -> {
                put("type", "term_scroll")
                put("pane", pane)
                put("lines", lines)
            }

            is AgentControl -> {
                put("type", "agent_control")
                put("allowed", allowed)
            }
        }
    }

    private fun kotlinx.serialization.json.JsonObjectBuilder.putView(view: LiveView) {
        when (view) {
            is LiveView.Home -> put("view", "home")
            is LiveView.Chat -> {
                put("view", "chat")
                put("pane", view.pane)
            }

            is LiveView.Term -> {
                put("view", "term")
                put("pane", view.pane)
            }
        }
    }
}

@Serializable
data class CursorChange(val cursor: Cursor, val change: Change)

@Serializable
data class ChatSnapshot(
    val pane: String,
    val cursor: Cursor? = null,
    val connected: Boolean,
    val transcript: Transcript,
)

@Serializable
data class TermScreen(
    val pane: String,
    val columns: Int,
    val rows: List<List<Run>>,
) {
    @Serializable
    data class Run(
        val text: String,
        val fg: String? = null,
        val bg: String? = null,
        val bold: Boolean = false,
        val dim: Boolean = false,
        val italic: Boolean = false,
        val underline: Boolean = false,
        val strike: Boolean = false,
        val inverse: Boolean = false,
        val hidden: Boolean = false,
    )
}

/** Inbound messages from `/api/v2/live`. */
@Serializable(with = LiveEvent.Serializer::class)
sealed class LiveEvent {
    @Serializable data class HomeEvent(val home: Home) : LiveEvent()

    @Serializable
    data class ChatSnapshotEvent(
        val pane: String,
        val cursor: Cursor? = null,
        val connected: Boolean,
        val transcript: Transcript,
    ) : LiveEvent() {
        fun toSnapshot() = ChatSnapshot(pane, cursor, connected, transcript)
    }

    @Serializable
    data class ChatResumed(
        val pane: String,
        val cursor: Cursor,
        val connected: Boolean,
    ) : LiveEvent()

    @Serializable
    data class ChatChanges(
        val pane: String,
        val changes: List<CursorChange>,
    ) : LiveEvent()

    @Serializable
    data class ChatConnection(
        val pane: String,
        val connected: Boolean,
    ) : LiveEvent()

    @Serializable
    data class TermScreenEvent(
        val pane: String,
        val columns: Int,
        val rows: List<List<TermScreen.Run>>,
    ) : LiveEvent() {
        fun toScreen() = TermScreen(pane, columns, rows)
    }

    @Serializable
    data class Reload(val view: String, val pane: String? = null) : LiveEvent() {
        fun liveView(): LiveView = parseLiveView(view, pane)
    }

    @Serializable
    data class ErrorEvent(
        val message: String,
        val view: String? = null,
        val pane: String? = null,
    ) : LiveEvent() {
        fun refusedView(): LiveView? = view?.let { parseLiveView(it, pane) }
    }

    @Serializable
    data class Bye(val reason: String) : LiveEvent()

    /**
     * An agent on the computer drives this app (`sheprd phone`); answered
     * with `driven` and the same [id]. Only the fields the app acts on.
     */
    @Serializable
    data class Drive(
        val id: Long,
        val command: String,
        val computer: String? = null,
        val to: JsonObject? = null,
        /** A note's or guide's words. */
        val text: String? = null,
        /** A guide's settings row, as [AgentHighlight] names it. */
        val highlight: String? = null,
        /** The row a `highlight` points at. */
        val target: String? = null,
        /** The asking agent's chat or terminal, as an [AgentScreen]. */
        val from: JsonObject? = null,
    ) : LiveEvent()

    object Serializer : JsonContentPolymorphicSerializer<LiveEvent>(LiveEvent::class) {
        override fun selectDeserializer(element: JsonElement) =
            when (val t = element.jsonObject["type"]?.jsonPrimitive?.content) {
                "home" -> HomeEvent.serializer()
                "chat_snapshot" -> ChatSnapshotEvent.serializer()
                "chat_resumed" -> ChatResumed.serializer()
                "chat_changes" -> ChatChanges.serializer()
                "chat_connection" -> ChatConnection.serializer()
                "term_screen" -> TermScreenEvent.serializer()
                "reload" -> Reload.serializer()
                "error" -> ErrorEvent.serializer()
                "bye" -> Bye.serializer()
                "drive" -> Drive.serializer()
                else -> throw IllegalArgumentException("Unknown live event type: $t")
            }
    }

    companion object {
        fun parseLiveView(view: String, pane: String?): LiveView = when {
            view == "chat" && pane != null -> LiveView.Chat(pane)
            view == "term" && pane != null -> LiveView.Term(pane)
            else -> LiveView.Home
        }
    }
}

/** Commands sent via `POST /api/chat/{pane}/command`. */
sealed class ChatCommand {
    /** [shortcuts]: the person's text shortcuts an agent may suggest by id ([TextShortcuts.hints]). */
    data class Prompt(
        val text: String,
        val attachments: List<String> = emptyList(),
        val shortcuts: List<ShortcutHint> = emptyList(),
    ) : ChatCommand()
    data object Cancel : ChatCommand()
    data class Answer(val permission: Long, val option: String) : ChatCommand()
    data class AnswerQuestion(val permission: Long, val answers: List<String>) : ChatCommand()
    data class SetMode(val id: String) : ChatCommand()
    data class SetOptionChoice(val id: String, val choiceId: String) : ChatCommand()
    data class SetOptionToggle(val id: String, val value: Boolean) : ChatCommand()
    data class Unqueue(val id: String) : ChatCommand()
    data class SendNow(val id: String) : ChatCommand()
    data class SetAutoAccept(val on: Boolean) : ChatCommand()
    data class StopActivity(val callId: String) : ChatCommand()
    data class SetAgent(val agent: String) : ChatCommand()
    /** Hands the chat to [agent] once the running turn ends, for the next prompt. */
    data class SwitchAgentWhenIdle(val agent: String) : ChatCommand()
    data class StartAuth(val methodId: String) : ChatCommand()
    data class SubmitAuthCode(val value: String) : ChatCommand()
    data object CancelAuth : ChatCommand()

    /** Starts a failed agent again; only for a chat whose status says it restarts. */
    data object Restart : ChatCommand()

    fun toJsonObject(): JsonObject = buildJsonObject {
        when (this@ChatCommand) {
            is Prompt -> {
                put("command", "prompt")
                put("text", text)
                put("attachments", buildJsonArray {
                    for (id in attachments) add(buildJsonObject { put("path", id) })
                })
                // The daemon sets the device and connection itself; `suggests` says this app
                // shows an agent's `::next` suggestion as a button, and `shortcuts` which of the
                // person's text shortcuts it may suggest as `::next shortcut:ID`.
                put("origin", buildJsonObject {
                    put("device", "phone_app")
                    put("via", "other")
                    put("suggests", true)
                    if (shortcuts.isNotEmpty()) {
                        put("shortcuts", buildJsonArray {
                            for (hint in shortcuts.take(ShortcutHint.MAX_HINTS)) {
                                add(buildJsonObject {
                                    put("id", hint.id)
                                    put("title", hint.title)
                                })
                            }
                        })
                    }
                })
            }

            is Cancel -> put("command", "cancel")
            is Answer -> {
                put("command", "answer")
                put("permission", permission)
                put("option", option)
            }

            is AnswerQuestion -> {
                put("command", "answer_question")
                put("permission", permission)
                put("answers", JsonArray(answers.map { JsonPrimitive(it) }))
            }

            is SetMode -> {
                put("command", "set_mode")
                put("id", id)
            }

            is SetOptionChoice -> {
                put("command", "set_option")
                put("id", id)
                put("value", buildJsonObject {
                    put("type", "choice")
                    put("id", choiceId)
                })
            }

            is SetOptionToggle -> {
                put("command", "set_option")
                put("id", id)
                put("value", buildJsonObject {
                    put("type", "toggle")
                    put("value", value)
                })
            }

            is Unqueue -> {
                put("command", "unqueue")
                put("id", id)
            }

            is SendNow -> {
                put("command", "send_now")
                put("id", id)
            }

            is SetAutoAccept -> {
                put("command", "set_auto_accept")
                put("on", on)
            }

            is StopActivity -> {
                put("command", "stop_activity")
                put("call_id", callId)
            }

            is SetAgent -> {
                put("command", "set_agent")
                put("agent", agent)
            }

            is SwitchAgentWhenIdle -> {
                put("command", "switch_agent")
                put("agent", agent)
                put("when_idle", true)
            }

            is StartAuth -> {
                put("command", "start_auth")
                put("method_id", methodId)
            }

            is SubmitAuthCode -> {
                put("command", "submit_auth_code")
                put("value", value)
            }

            is CancelAuth -> put("command", "cancel_auth")
            is Restart -> put("command", "restart")
        }
    }
}

/** Terminal actions via `POST /api/term/{pane}/action`. */
enum class TermAction(val wire: String) {
    SPLIT_RIGHT("split_right"),
    SPLIT_DOWN("split_down"),
    ZOOM("zoom"),
    NEW_TAB("new_tab"),
    CLOSE_PANE("close_pane"),
    CLOSE_TAB("close_tab"),
}

/** Terminal agent numbered prompt (`GET/POST /api/term/{pane}/prompt`). */
@Serializable
data class TermPrompt(
    val question: List<String>,
    val choices: List<Choice>,
    val selected: Int = 0,
) {
    @Serializable
    data class Choice(
        val number: Int,
        val label: String,
        val detail: String? = null,
        val text: Boolean = false,
    )

    @Serializable
    data class Answer(val prompt: TermPrompt? = null)
}

/** Pairing, Session, Relay, and Web Push REST API envelopes. */
object ApiModels {
    @Serializable
    data class RelayKeys(
        val dial: String,
        val tunnel: String,
    )

    @Serializable
    data class RelayInfo(
        val route: String,
        val identity: String,
        val relays: List<String> = emptyList(),
    )

    @Serializable
    data class ClaimRequest(
        val token: String,
        val name: String,
        @SerialName("public_key") val publicKey: String,
        val relay: RelayKeys? = null,
    )

    @Serializable
    data class ClaimResponse(
        val claim: String,
        val code: String,
    )

    @Serializable
    data class ClaimStatusResponse(
        val state: String,
        val device: String? = null,
        val origins: List<String>? = null,
        val fingerprint: Fingerprint? = null,
        val computer: String? = null,
        @SerialName("voice_exchange") val voiceExchange: Boolean? = null,
    )

    @Serializable
    data class ChallengeRequest(val device: String)

    @Serializable
    data class ChallengeResponse(val challenge: String, val nonce: String)

    @Serializable
    data class SessionRequest(val challenge: String, val signature: String)

    @Serializable
    data class SessionResponse(
        val token: String,
        @SerialName("expires_ms") val expiresMs: Long,
    )

    @Serializable
    data class WebPushSubscription(
        val endpoint: String,
        val keys: Keys,
    ) {
        @Serializable
        data class Keys(val p256dh: String, val auth: String)
    }

    @Serializable
    data class PushMessage(
        val badge: Int = 0,
        val body: String = "",
        val clear: Boolean = false,
        val kind: String = "turn",
        val tag: String = "",
        val title: String = "",
        val url: String = "",
    )
}
