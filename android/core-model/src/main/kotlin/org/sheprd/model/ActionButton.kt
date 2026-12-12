package org.sheprd.model

/**
 * An action button an agent puts in its reply, written as a line of its own:
 *
 * ```text
 * The Android build is ready.
 * ::button[Install with OTA](https://example.com/ota/abc)
 * ::button[Open the PR](https://github.com/o/r/pull/1)
 * ```
 *
 * Consecutive button lines, blank lines between them allowed, draw as one row; the first is the
 * primary one. A tap opens the link as the same link in prose would. A link that stops working names
 * when, in UTC, after the `)`: `{expires=2026-12-11T18:42:00Z}`; from then on its button draws muted
 * and opens nothing. Mirrors `crates/sheprd-chat-protocol/src/action_button.rs`.
 */
data class ActionButton(
    /** Trimmed, 1 to [MAX_LABEL_CHARS] characters, without brackets or control characters. */
    val label: String,
    /** Trimmed, 1 to [MAX_URL_BYTES] UTF-8 bytes, without whitespace, control characters, or parentheses. */
    val url: String,
    /** When the link stops working, in seconds since the Unix epoch; null without an expiry. */
    val expires: Long? = null,
) {
    /** The button as an ordinary Markdown link, for where no button is drawn. */
    val markdown: String get() = "[$label]($url)"

    /** Whether the link has stopped working at [nowSeconds], in seconds since the Unix epoch. */
    fun expired(nowSeconds: Long): Boolean = expires != null && nowSeconds >= expires

    companion object {
        /** The most characters (code points) a label may have; a longer one is not a button. */
        const val MAX_LABEL_CHARS = 40

        /** The most UTF-8 bytes a destination may have. */
        const val MAX_URL_BYTES = 2_048

        /** The most buttons a reply draws; later button lines show as links. */
        const val MAX_BUTTONS = 8

        private const val PREFIX = "::button["

        /**
         * The button [line] draws: indented by three spaces at most and no tab, then
         * `::button[label](url)` and nothing after it but spaces. Null for any other line.
         */
        fun fromLine(line: String): ActionButton? {
            val trimmed = line.trimStart(' ')
            if (line.length - trimmed.length > 3 || trimmed.startsWith('\t')) return null
            var body = trimmed.trimEnd()
            var expires: Long? = null
            if (body.endsWith('}')) {
                val suffix = body.lastIndexOf(EXPIRY)
                if (suffix < 0) return null
                expires = utc(body.substring(suffix + EXPIRY.length, body.length - 1)) ?: return null
                body = body.substring(0, suffix + 1)
            }
            if (!body.startsWith(PREFIX)) return null
            val rest = body.substring(PREFIX.length)
            val split = rest.indexOf("](")
            if (split < 0) return null
            val tail = rest.substring(split + 2)
            if (!tail.endsWith(')')) return null
            val label = rest.substring(0, split).trim()
            val url = tail.dropLast(1).trim()
            val labelChars = label.codePointCount(0, label.length)
            val labelOk = labelChars in 1..MAX_LABEL_CHARS &&
                label.codePoints().noneMatch { Character.isISOControl(it) || it == '['.code || it == ']'.code }
            val urlOk = url.toByteArray(Charsets.UTF_8).size in 1..MAX_URL_BYTES &&
                url.codePoints().noneMatch {
                    Character.isWhitespace(it) || Character.isSpaceChar(it) || Character.isISOControl(it) ||
                        it == '('.code || it == ')'.code
                }
            return if (labelOk && urlOk) ActionButton(label, url, expires) else null
        }

        private const val EXPIRY = "){expires="

        /**
         * `YYYY-MM-DDTHH:MM:SSZ` as seconds since the Unix epoch, as Rust's `parse_utc` reads it: null
         * for any other form, a day the month lacks, or a date before 1970.
         */
        internal fun utc(stamp: String): Long? {
            val shape = stamp.length == 20 && stamp[4] == '-' && stamp[7] == '-' && stamp[10] == 'T' &&
                stamp[13] == ':' && stamp[16] == ':' && stamp[19] == 'Z'
            if (!shape) return null
            fun number(from: Int, to: Int): Long? {
                val digits = stamp.substring(from, to)
                return if (digits.all { it in '0'..'9' }) digits.toLong() else null
            }
            val year = number(0, 4) ?: return null
            val month = number(5, 7) ?: return null
            val day = number(8, 10) ?: return null
            val hour = number(11, 13) ?: return null
            val minute = number(14, 16) ?: return null
            val second = number(17, 19) ?: return null
            if (year < 1970 || month !in 1..12 || hour > 23 || minute > 59 || second > 59) return null
            val leap = year % 4 == 0L && (year % 100 != 0L || year % 400 == 0L)
            val lengths = longArrayOf(31, if (leap) 29 else 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31)
            if (day !in 1..lengths[(month - 1).toInt()]) return null
            // Howard Hinnant's days_from_civil, as the Rust rule has it.
            val y = if (month <= 2) year - 1 else year
            val era = y / 400
            val yoe = y % 400
            val doy = (153 * ((month + 9) % 12) + 2) / 5 + day - 1
            val days = era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
            return days * 86_400 + hour * 3_600 + minute * 60 + second
        }

        // Android's ICU requires the literal closing brace to be escaped too.
        private val inline = Regex("""::button\[[^\[\]\n]*]\([^()\s]*\)(\{expires=[^}\s]*\})?""")

        /** [text] with each button written in it, even mid-line, replaced by its label, for one-line excerpts. */
        internal fun labelsIn(text: String): String =
            inline.replace(text) { match -> fromLine(match.value)?.label ?: match.value }
    }
}
