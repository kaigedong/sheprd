package org.sheprd.model

import java.net.URI
import kotlinx.serialization.Serializable

object VideoSource {
    private val extensions = setOf("mp4", "mov", "m4v", "webm")

    fun isFile(path: String): Boolean = path.substringAfterLast('.', "").lowercase() in extensions

    fun isStream(url: String): Boolean {
        val uri = runCatching { URI(url) }.getOrNull() ?: return false
        if (!uri.scheme.equals("https", ignoreCase = true) || uri.host.isNullOrEmpty() || uri.userInfo != null) return false
        return isFile(uri.path) || uri.path.endsWith(".m3u8", ignoreCase = true)
    }
}

/** A desktop file card. Its path is only matched against Library metadata, never opened. */
class ChatVideo private constructor(private val path: String, val name: String) {
    fun request(pane: String, epoch: String, entry: Long) = ChatVideoRequest(pane, epoch, entry, path)

    companion object {
        fun from(block: MarkdownBlock): ChatVideo? {
            if (block !is MarkdownBlock.Paragraph) return null
            val text = block.text
            if (!text.startsWith('[') || !text.endsWith(')') || text.length > 8192 || '\n' in text) return null
            val split = text.indexOf(']')
            if (split < 0 || !text.startsWith("](", split)) return null
            val target = text.substring(split + 2, text.lastIndex)
            val path = when {
                target.startsWith('<') && target.endsWith('>') -> target.drop(1).dropLast(1)
                target.any(Char::isWhitespace) || "](" in target -> return null
                else -> target
            }
            if (!path.startsWith('/') || path.startsWith("//") || '<' in path || '>' in path) return null
            val name = path.substringAfterLast('/')
            if (!VideoSource.isFile(name)) return null
            return ChatVideo(path, name)
        }
    }
}

@Serializable
data class ChatVideoRequest(val pane: String, val epoch: String, val entry: Long, val path: String)
