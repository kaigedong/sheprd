package org.sheprd.model

import kotlinx.serialization.Serializable
import java.util.Locale

/**
 * A file explicitly published on the computer that owns this conversation
 * (`sheprd phone share FILE` -> `sheprd://file/{uuid}-{filename}`).
 * Mirrors `ios/SheprdRemoteCore/Sources/SheprdRemoteCore/Chat/SharedFileLink.swift`.
 */
data class SharedFileLink(
    val id: String,
    val filename: String,
) {
    /** An Android app package (`.apk`), installable over the air directly or via relay install link. */
    val isAndroidApp: Boolean
        get() = filename.endsWith(".apk", ignoreCase = true)

    /** An iOS app package (`.ipa`). */
    val isIosApp: Boolean
        get() = filename.endsWith(".ipa", ignoreCase = true)

    companion object {
        private const val PREFIX = "sheprd://file/"
        private val LOWERCASE_UUID = Regex("^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$")

        fun parse(url: String): SharedFileLink? {
            if (!url.startsWith(PREFIX)) return null
            val key = url.substring(PREFIX.length)
            if (key.length !in 38..217) return null
            val uuid = key.substring(0, 36)
            if (!LOWERCASE_UUID.matches(uuid) || key[36] != '-') return null
            val name = key.substring(37)
            if (name.isEmpty() || name == "." || name == "..") return null
            if (!name.all { isSafeFilenameChar(it) }) return null
            return SharedFileLink(id = key, filename = name)
        }

        private fun isSafeFilenameChar(c: Char): Boolean =
            c in 'A'..'Z' || c in 'a'..'z' || c in '0'..'9' || c == '-' || c == '.' || c == '_'
    }
}

/**
 * Response from `GET /api/v2/files/{key}/install`: a temporary 1-hour relay install link
 * for an iOS (`.ipa`) or Android (`.apk`) app, matching `sheprd_remote_control::control::InstallLink`.
 */
@Serializable
data class InstallLink(
    val page: String,
    val install: String,
    val title: String,
    val version: String,
    /** When the relay closes the link, in seconds since the Unix epoch; null from older daemons. */
    val expires: Long? = null,
)

/** Formats a byte count cleanly for download progress indicators. */
fun formatByteSize(bytes: Long): String {
    if (bytes < 0L) return "0 B"
    val kib = 1024.0
    val mib = kib * 1024.0
    val gib = mib * 1024.0
    return when {
        bytes < 1024L -> "$bytes B"
        bytes < 1024L * 1024L -> String.format(Locale.US, "%.1f KiB", bytes / kib)
        bytes < 1024L * 1024L * 1024L -> String.format(Locale.US, "%.1f MiB", bytes / mib)
        else -> String.format(Locale.US, "%.2f GiB", bytes / gib)
    }
}
