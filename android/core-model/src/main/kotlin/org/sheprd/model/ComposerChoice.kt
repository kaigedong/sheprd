package org.sheprd.model

/** Both the + sheet and slash completion use the current chat's choices. */
data class ComposerChoice(
    val tab: Tab,
    val title: String,
    val detail: String,
    val insertion: String,
    val shortcut: TextShortcut? = null,
) {
    enum class Tab { Commands, Shortcuts, Skills }

    val opensSession get() = insertion.isEmpty()

    /** Codex accepts these two commands only as the whole prompt. */
    fun applyingTo(draft: String, agent: String, hasAttachments: Boolean = false): String? {
        val query = slashQuery(draft)
        if (tab == Tab.Commands && agent.equals("codex", ignoreCase = true) && (title == "/review" || title == "/compact")) {
            if (hasAttachments || !(draft.isBlank() || (query != null && matches(query, inline = true)))) return null
            return insertion
        }
        return when {
            query != null -> insertion
            shortcut != null -> shortcut.appendedTo(draft)
            else -> insertion + draft
        }
    }

    fun matches(query: String, inline: Boolean) =
        title.contains(query, ignoreCase = true) ||
            (tab == Tab.Skills && ':' in query && insertion.contains(query, ignoreCase = true)) ||
            (!inline && detail.contains(query, ignoreCase = true))

    companion object {
        fun slashQuery(draft: String): String? =
            if (draft.startsWith("/") && draft.indexOf('/', 1) < 0 && draft.none(Char::isWhitespace)) draft.drop(1) else null

        fun choices(commands: List<SlashCommand>, shortcuts: List<TextShortcut>, session: Boolean, model: Boolean) = buildList {
            val seen = mutableSetOf<String>()
            for (command in commands) {
                if (command.name.isEmpty() || !seen.add(command.name)) continue
                val skill = command.name.startsWith("skill:")
                val title = if (skill) command.name.removePrefix("skill:") else "/" + command.name
                val detail = listOfNotNull(command.hint, command.description).filter(String::isNotEmpty).joinToString(" · ")
                add(ComposerChoice(if (skill) Tab.Skills else Tab.Commands, title, detail, "/" + command.name + " "))
            }
            if (session && model && "model" !in seen) {
                add(ComposerChoice(Tab.Commands, "/model", "Change the model or reasoning effort", ""))
            }
            if (session && "status" !in seen) {
                add(ComposerChoice(Tab.Commands, "/status", "Check context and usage", ""))
            }
            shortcuts.forEach { add(ComposerChoice(Tab.Shortcuts, it.label, it.expansion, it.expansion, it)) }
        }
    }
}
