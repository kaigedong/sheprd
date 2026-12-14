package org.sheprd.remote.ui.chat

import androidx.compose.runtime.Immutable
import org.sheprd.model.ActionButton
import org.sheprd.model.AgentInteraction
import org.sheprd.model.AgentMessage
import org.sheprd.model.Author
import org.sheprd.model.BubbleEffect
import org.sheprd.model.ChatTurns
import org.sheprd.model.ChatVideo
import org.sheprd.model.ComponentFence
import org.sheprd.model.Entry
import org.sheprd.model.EntryKind
import org.sheprd.model.MarkdownBlock
import org.sheprd.model.ResponsePoint
import org.sheprd.model.ScreenEffect
import org.sheprd.model.Tool

@Immutable
internal sealed class ChatListItem {
    abstract val key: String
    abstract val contentType: String

    data class Prompt(val turnId: Long, val text: String) : ChatListItem() {
        override val key: String = "p:$turnId"
        override val contentType: String = "prompt"
    }

    data class Tools(val turnId: Long, val tools: List<Tool>) : ChatListItem() {
        override val key: String = "t:$turnId"
        override val contentType: String = "tools"
    }

    data class MarkdownRow(val id: String, val block: MarkdownBlock, val entry: Long, val point: ResponsePoint? = null) : ChatListItem() {
        val video = ChatVideo.from(block)
        override val key: String = id
        override val contentType: String = when (block) {
            is MarkdownBlock.Paragraph -> "md_p"
            is MarkdownBlock.Heading -> "md_h"
            is MarkdownBlock.Code -> "md_code"
            is MarkdownBlock.BulletList -> "md_list"
            is MarkdownBlock.Quote -> "md_quote"
            is MarkdownBlock.Table -> "md_table"
            MarkdownBlock.Rule -> "md_rule"
        }
    }

    data class BubbleRow(val id: String, val effect: BubbleEffect, val blocks: List<MarkdownBlock>) : ChatListItem() {
        override val key: String = id
        override val contentType: String = "bubble"
    }

    data class InteractionRow(val id: String, val interaction: AgentInteraction) : ChatListItem() {
        override val key: String = id
        override val contentType: String = "interaction"
    }

    data class ButtonRow(val id: String, val buttons: List<ActionButton>) : ChatListItem() {
        override val key: String = id
        override val contentType: String = "buttons"
    }

    data class ReplayEffectRow(val id: String, val effect: ScreenEffect) : ChatListItem() {
        override val key: String = id
        override val contentType: String = "replay"
    }

    data class NoticeRow(val id: String, val text: String) : ChatListItem() {
        override val key: String = id
        override val contentType: String = "notice"
    }

    /** A picture entry: one the agent showed, or one the person attached to a prompt. */
    data class PictureRow(val picture: ChatPicture) : ChatListItem() {
        override val key: String = "img:${picture.entryId}"
        override val contentType: String = "picture"
    }

    data class TurnFooter(val turnId: Long, val summary: EntryKind.TurnEntry, val steps: List<Tool>, val point: ResponsePoint? = null) : ChatListItem() {
        override val key: String = "f:$turnId"
        override val contentType: String = "footer"
    }
}

internal fun flattenChatTurns(entries: List<Entry>, promptsOnly: Boolean): List<ChatListItem> {
    val points = ResponsePoint.points(entries)
    val turns = ChatTurns.split(entries)
    if (turns.isEmpty()) return emptyList()
    return buildList(turns.size * 4) {
        // Steering prompts split display sections but only a response footer closes a turn.
        val steps = mutableListOf<Tool>()
        for (turn in turns) {
            turn.prompt?.let { p ->
                val userText = (p.kind as? EntryKind.User)?.text.orEmpty()
                add(ChatListItem.Prompt(turn.id, userText))
            }
            if (promptsOnly) {
                // The person's own attachments belong with their prompt.
                for (entry in turn.entries) {
                    val picture = ChatPicture.from(entry) ?: continue
                    if (picture.author == Author.USER) add(ChatListItem.PictureRow(picture))
                }
                continue
            }
            val tools = turn.tools
            if (tools.isNotEmpty()) {
                add(ChatListItem.Tools(turn.id, tools))
            }
            var toolIndex = 0
            for ((entryIdx, entry) in turn.entries.withIndex()) {
                when (val kind = entry.kind) {
                    is EntryKind.ToolEntry -> steps.add(tools[toolIndex++])
                    is EntryKind.TurnEntry -> {
                        add(ChatListItem.TurnFooter(entry.id, kind, steps.toList(), points[entry.id]))
                        steps.clear()
                    }
                    is EntryKind.Agent -> {
                        val parsed = cachedAgentMessage(kind.text)
                        for ((partIdx, part) in parsed.parts.withIndex()) {
                            when (part) {
                                is AgentMessage.Part.Markdown -> {
                                    for ((blockIdx, block) in part.blocks.withIndex()) {
                                        add(ChatListItem.MarkdownRow("b:${turn.id}:$entryIdx:$partIdx:$blockIdx", block, entry.id, points[entry.id]))
                                    }
                                }
                                is AgentMessage.Part.Bubble -> {
                                    add(ChatListItem.BubbleRow("bb:${turn.id}:$entryIdx:$partIdx", part.effect, part.blocks))
                                }
                                is AgentMessage.Part.Interaction -> {
                                    add(ChatListItem.InteractionRow("ix:${turn.id}:$entryIdx:$partIdx", part.interaction))
                                }
                                is AgentMessage.Part.Buttons -> {
                                    add(ChatListItem.ButtonRow("btn:${turn.id}:$entryIdx:$partIdx", part.buttons))
                                }
                                is AgentMessage.Part.Cue -> {}
                            }
                        }
                        parsed.screen?.let { effect ->
                            add(ChatListItem.ReplayEffectRow("fx:${turn.id}:$entryIdx", effect))
                        }
                    }
                    is EntryKind.NoticeEntry -> {
                        add(ChatListItem.NoticeRow("n:${turn.id}:$entryIdx", kind.text))
                    }
                    is EntryKind.Image -> {
                        ChatPicture.from(entry)?.let { add(ChatListItem.PictureRow(it)) }
                    }
                    else -> {}
                }
            }
        }
    }
}

internal fun formatTurnDuration(durationMs: Long): String {
    val seconds = durationMs.coerceAtLeast(0) / 1000
    return when {
        seconds >= 3600 -> "${seconds / 3600}h ${seconds / 60 % 60}m"
        seconds >= 60 -> "${seconds / 60}m ${seconds % 60}s"
        else -> "${seconds}s"
    }
}

internal fun formatCompactCount(value: Long): String = when {
    value >= 1_000_000L -> "%.1fM".format(value / 1_000_000.0)
    value >= 1_000L -> "%.1fK".format(value / 1_000.0)
    else -> value.toString()
}

/** The chat's pictures in order, which the full-screen viewer swipes through. */
internal fun chatPictures(items: List<ChatListItem>): List<ChatPicture> =
    items.mapNotNull { (it as? ChatListItem.PictureRow)?.picture }

/**
 * The rows whose components a chat of [entries] keeps, or null while that is
 * unknown: its [items] are not laid out yet, or "prompts only" hides some.
 */
internal fun heldComponents(entries: List<Entry>?, items: List<ChatListItem>, promptsOnly: Boolean): Set<String>? = when {
    entries == null -> null
    entries.isEmpty() -> emptySet()
    items.isEmpty() || promptsOnly -> null
    else -> componentRows(items)
}

/** The rows whose fence runs as a component. */
internal fun componentRows(items: List<ChatListItem>): Set<String> =
    items.mapNotNullTo(HashSet()) { item ->
        (item as? ChatListItem.MarkdownRow)?.takeIf { (it.block as? MarkdownBlock.Code)?.let(ComponentFence::runs) == true }?.id
    }
