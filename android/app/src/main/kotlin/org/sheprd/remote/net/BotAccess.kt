package org.sheprd.remote.net

import java.net.URI
import java.util.UUID
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import org.sheprd.model.Fingerprint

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
) {
    @Serializable data class Bot(val id: String, val profile: Profile)
    @Serializable data class Profile(
        val name: String, val model: String, val instructions: String, val skill: String, val memory: String,
        val agent: String = "", val folder: String = "",
    )
    @Serializable data class Chat(val id: String, val turns: List<Turn>)
    @Serializable data class Turn(val question: String, val answer: String)
    @Serializable data class Invitation(
        val id: String, val label: String, val accepted: Boolean, val brief: String, val remaining: Int, val expires: Long,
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
