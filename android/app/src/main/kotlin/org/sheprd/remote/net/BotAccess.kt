package org.sheprd.remote.net

import java.net.URI
import java.util.UUID
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import org.sheprd.model.Fingerprint

internal enum class BotBackend(val wire: String, val label: String) {
    OLLAMA("ollama", "Ollama"),
    OPENAI("openai", "OpenAI"),
    ANTHROPIC("anthropic", "Anthropic"),
    GEMINI("gemini", "Gemini"),
    OPENROUTER("openrouter", "OpenRouter"),
    OPENAI_COMPATIBLE("openai_compatible", "OpenAI-compatible"),
    ACP("acp", "ACP agent");

    val requiresKey: Boolean
        get() = this == OPENAI || this == ANTHROPIC || this == GEMINI || this == OPENROUTER

    val acceptsKey: Boolean
        get() = this != ACP

    val usesEndpoint: Boolean
        get() = this == OLLAMA || this == OPENAI_COMPATIBLE

    val modelPlaceholder: String
        get() = when (this) {
            OLLAMA -> "Optional Ollama model (e.g. llama3.2)"
            OPENAI -> "OpenAI model (e.g. gpt-4.1-mini)"
            ANTHROPIC -> "Anthropic model (e.g. claude-sonnet-4-20250514)"
            GEMINI -> "Gemini model (e.g. gemini-2.5-flash)"
            OPENROUTER -> "OpenRouter model (e.g. anthropic/claude-sonnet-4)"
            OPENAI_COMPATIBLE -> "Model ID"
            ACP -> "Optional model override"
        }

    companion object {
        fun fromWire(value: String): BotBackend = entries.firstOrNull { it.wire == value } ?: OLLAMA
    }
}

internal fun parseCommandTokens(raw: String): List<String> {
    val tokens = mutableListOf<String>()
    val current = StringBuilder()
    var quote: Char? = null
    var i = 0
    while (i < raw.length) {
        val c = raw[i]
        when {
            quote == '"' && c == '\\' -> {
                if (i + 1 < raw.length && (raw[i + 1] == '"' || raw[i + 1] == '\\')) {
                    current.append(raw[i + 1])
                    i += 2
                    continue
                }
                current.append('\\')
            }
            quote != null && c == quote -> quote = null
            quote != null -> current.append(c)
            c == '\\' -> {
                if (i + 1 < raw.length) {
                    current.append(raw[i + 1])
                    i += 2
                    continue
                }
                current.append('\\')
            }
            c == '"' || c == '\'' -> quote = c
            c.isWhitespace() -> if (current.isNotEmpty()) {
                tokens += current.toString()
                current.setLength(0)
            }
            else -> current.append(c)
        }
        i += 1
    }
    if (current.isNotEmpty()) tokens += current.toString()
    return tokens
}

internal fun formatCommandTokens(tokens: List<String>): String =
    tokens.joinToString(" ") { token ->
        val needsQuotes = token.isEmpty() || token.any { it.isWhitespace() || it == '"' || it == '\'' || it == '\\' }
        if (!needsQuotes) token
        else "\"" + token.replace("\\", "\\\\").replace("\"", "\\\"") + "\""
    }

@Serializable internal data class BotChallenge(val nonce: String)
@Serializable internal data class BotPage(
    val bots: List<Bot>,
    val chats: List<Chat>,
    val invitations: List<Invitation>,
    val revision: Long,
    val address: String,
    val remaining: Int,
    val accepted: Boolean,
    val expires: Long,
    val busy: Boolean,
    val providers: List<ProviderStatus> = emptyList(),
    val agents: List<AgentInfo> = emptyList(),
) {
    @Serializable data class Bot(val id: String, val profile: Profile)
    @Serializable data class Profile(
        val name: String,
        val model: String = "",
        val instructions: String = "",
        val skill: String = "",
        val memory: String = "",
        val agent: String = "",
        val folder: String = "",
        val backend: String = "ollama",
        val endpoint: String = "",
        @SerialName("acp_command") val acpCommand: List<String> = emptyList(),
    ) {
        val backendKind: BotBackend get() = BotBackend.fromWire(backend)

        val hasTextBackend: Boolean
            get() = when (backendKind) {
                BotBackend.ACP -> agent.isNotBlank() || acpCommand.isNotEmpty()
                BotBackend.OPENAI_COMPATIBLE -> model.isNotBlank() && endpoint.isNotBlank()
                else -> model.isNotBlank()
            }

        val backendSummary: String
            get() = when (backendKind) {
                BotBackend.ACP -> {
                    val target = when {
                        acpCommand.isNotEmpty() -> "custom ACP"
                        agent.isNotBlank() -> agent
                        else -> "ACP"
                    }
                    if (model.isBlank()) "ACP · $target" else "ACP · $target · $model"
                }
                else -> if (model.isBlank()) backendKind.label else "${backendKind.label} · $model"
            }
    }
    @Serializable data class Chat(val id: String, val turns: List<Turn>)
    @Serializable data class Turn(val question: String, val answer: String)
    @Serializable data class Invitation(
        val id: String, val label: String, val accepted: Boolean, val brief: String, val remaining: Int, val expires: Long,
    )
    @Serializable data class ProviderStatus(
        val backend: String,
        val configured: Boolean,
        val saved: Boolean,
    )
    @Serializable data class AgentInfo(
        val id: String,
        val name: String,
        val installed: Boolean,
    )
}

internal suspend fun sharedBot(invite: String, body: String): BotPage = withContext(Dispatchers.IO) {
    val parts = invite.trim().split(Regex("\\s+"))
    require(parts.size == 3) { "Paste the complete invitation from the bot owner." }
    val origin = URI(parts[0])
    require(origin.scheme == "https" && origin.host != null && origin.path.isEmpty() &&
        origin.query == null && origin.fragment == null && origin.userInfo == null)
    val pin = parts[1].replace(":", "")
    require(pin.matches(Regex("[0-9a-fA-F]{64}")))
    val grant = UUID.fromString(parts[2]).toString()
    val client = RemoteClient(parts[0], Fingerprint(pin.uppercase()))
    val nonce = client.botChallenge().nonce
    val bytes = "sheprd-bot-v1\n$grant\n$nonce\n$body".toByteArray()
    val signature = DeviceKey.botKey().signBase64Url(bytes)
    client.bots(buildJsonObject {
        put("grant", grant)
        put("nonce", nonce)
        put("body", body)
        put("signature", signature)
    }.toString())
}
