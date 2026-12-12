package org.sheprd.model

import kotlinx.serialization.Serializable

data class ResponsePoint(val through: Long, val ended: Long) {
    companion object {
        /** A steer can insert prompts before the same response ends. */
        fun points(entries: List<Entry>): Map<Long, ResponsePoint> = buildMap {
            var point: ResponsePoint? = null
            for (entry in entries.asReversed()) {
                when (val kind = entry.kind) {
                    is EntryKind.TurnEntry -> {
                        point = kind.endedMs?.takeIf { kind.end == TurnEnd.DONE }?.let { ResponsePoint(entry.id, it) }
                        point?.let { put(entry.id, it) }
                    }
                    is EntryKind.Agent -> point?.let { put(entry.id, it) }
                    else -> Unit
                }
            }
        }
    }
}

@Serializable
data class ContinueRequest(
    val action: String,
    val workspace: String? = null,
    val pane: String? = null,
    val session: String? = null,
    val through: Long? = null,
    val ended: Long? = null,
    val id: String? = null,
    val ticket: String? = null,
    val mode: String? = null,
    val agent: String? = null,
)

@Serializable
data class ContinueReply(
    val sessions: List<Previous> = emptyList(),
    val links: List<Relation> = emptyList(),
    val agents: List<String> = emptyList(),
    val agent: String? = null,
    val ticket: String? = null,
    val text: String = "",
    val latest: String = "",
    @kotlinx.serialization.SerialName("latest_truncated") val latestTruncated: Boolean = false,
    val omitted: Int = 0,
    val native: Boolean = false,
    @kotlinx.serialization.SerialName("has_parent") val hasParent: Boolean = false,
    val folder: String = "",
    val state: String? = null,
    val pane: String? = null,
    val error: String? = null,
) {
    @Serializable
    data class Previous(
        val id: String,
        val title: String,
        val agent: String,
        val branch: String? = null,
        val folder: String,
        val updated: Long? = null,
        val messages: Long,
        val open: String? = null,
        val missing: Boolean,
    )

    @Serializable
    data class Relation(val pane: String, val title: String, val through: Long, val parent: Boolean)
}
