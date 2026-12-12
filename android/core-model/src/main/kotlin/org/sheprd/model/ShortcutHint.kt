package org.sheprd.model

/**
 * One of the person's text shortcuts as the agent hears of it with each prompt
 * (`origin.shortcuts`, `sheprd-chat-protocol`'s `shortcut_hint`): its id and title,
 * never its text, so the agent can suggest it as the next message with
 * `::next shortcut:ID`. The chip then shows the shortcut's label and sends its text.
 */
data class ShortcutHint(val id: String, val title: String) {
    companion object {
        /** How a `::next` suggestion names a shortcut, ahead of its id. */
        const val PREFIX = "shortcut:"

        /** The most shortcuts a prompt names. */
        const val MAX_HINTS = 10

        /** The longest id a hint keeps, in characters. */
        const val MAX_ID_CHARS = 64

        /** The longest title a hint keeps, in characters; a longer one is cut. */
        const val MAX_TITLE_CHARS = 60

        /** Whether [id] is one a suggestion can name: 1 to 64 ASCII letters, digits, `-`, `_`, or `.`. */
        fun isValidId(id: String): Boolean =
            id.length in 1..MAX_ID_CHARS &&
                id.all { it in 'a'..'z' || it in 'A'..'Z' || it in '0'..'9' || it == '-' || it == '_' || it == '.' }

        /**
         * The hint for shortcut [id] titled [title], or null when the id cannot be named.
         * The title is one line of at most [MAX_TITLE_CHARS] characters, the id when blank.
         */
        fun of(id: String, title: String): ShortcutHint? {
            if (!isValidId(id)) return null
            val words = title.split(Regex("\\s+")).filter { it.isNotEmpty() }.joinToString(" ")
            val cut = words.codePoints()
                .filter { !Character.isISOControl(it) }
                .limit(MAX_TITLE_CHARS.toLong())
                .toArray().let { String(it, 0, it.size) }
            return ShortcutHint(id, cut.ifEmpty { id })
        }

        /** The shortcut id a `::next` [step] names (`shortcut:ID`, trimmed), or null for a suggestion in words. */
        fun idIn(step: String): String? {
            val trimmed = step.trim()
            if (!trimmed.startsWith(PREFIX)) return null
            return trimmed.substring(PREFIX.length).trim().takeIf(::isValidId)
        }
    }
}

/**
 * The shortcuts a prompt tells the agent about: the visible ones (never the reserved
 * issue prompt), pinned first, then most used, ties in list order, at most
 * [ShortcutHint.MAX_HINTS], each titled by its [TextShortcut.label]. Ids a suggestion
 * cannot name, and repeated ids, are left out.
 */
fun TextShortcuts.hints(): List<ShortcutHint> {
    val kept = ArrayList<ShortcutHint>()
    val ranked = shortcuts.filterNot { it.isReserved }
        .sortedWith(compareByDescending<TextShortcut> { it.pinned }.thenByDescending { it.uses })
    for (shortcut in ranked) {
        if (kept.size == ShortcutHint.MAX_HINTS) break
        val hint = ShortcutHint.of(shortcut.id, shortcut.label) ?: continue
        if (kept.none { it.id == hint.id }) kept += hint
    }
    return kept
}

/**
 * A suggested next message as the chat offers it: [label] on the chip, [text] sent on tap
 * or put in the composer to edit. [shortcut] is the id of the text shortcut it stands for,
 * whose use a tap records; null for a suggestion in words, whose label is its text.
 */
data class NextSuggestion(val label: String, val text: String, val shortcut: String? = null) {
    companion object {
        /** A suggestion in words. */
        fun plain(text: String) = NextSuggestion(text, text)

        /**
         * [suggestions] as the chat offers them: each `shortcut:ID` one with a valid id
         * becomes that shortcut's label and text, or is dropped when [shortcuts] holds no
         * such (unreserved) shortcut; the others, words, stay as written.
         */
        fun resolve(suggestions: List<String>, shortcuts: TextShortcuts): List<NextSuggestion> =
            suggestions.mapNotNull { step ->
                val id = ShortcutHint.idIn(step) ?: return@mapNotNull plain(step)
                val shortcut = shortcuts.shortcuts.firstOrNull { it.id == id && !it.isReserved } ?: return@mapNotNull null
                NextSuggestion(shortcut.label, shortcut.expansion, shortcut.id)
            }
    }
}
