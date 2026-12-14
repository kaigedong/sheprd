package org.sheprd.remote.ui.chat

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.ArrowDownward
import androidx.compose.material.icons.rounded.ArrowUpward
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.text.style.TextOverflow
import org.sheprd.model.ChatCredit
import org.sheprd.model.CreditFactor
import org.sheprd.model.CreditSuggestion
import org.sheprd.remote.ui.design.ButtonRole
import org.sheprd.remote.ui.design.Pill
import org.sheprd.remote.ui.design.PillStyle
import org.sheprd.remote.ui.design.SheprdButton
import org.sheprd.remote.ui.design.Tokens
import org.sheprd.remote.ui.design.current

/**
 * The plan credit line under the composer, in the "Time and counts" role:
 * `1.1%/prompt · 11% this chat · 4.5% last hour`, with the plan's budget pace
 * on a second line when known. TalkBack reads its longer hint, which says how
 * the amounts were learned.
 */
@Composable
internal fun ChatCreditLine(credit: ChatCredit, modifier: Modifier = Modifier) {
    val line = credit.line
    val pace = credit.pace
    if (line.isEmpty() && pace == null) return
    val style = MaterialTheme.typography.labelMedium.copy(fontFeatureSettings = "tnum")
    Column(
        verticalArrangement = Arrangement.spacedBy(Tokens.Space.xxs),
        modifier = modifier
            .fillMaxWidth()
            .padding(horizontal = Tokens.Space.l, vertical = Tokens.Space.xs)
            .clearAndSetSemantics { contentDescription = credit.hint },
    ) {
        if (line.isNotEmpty()) {
            Text(
                line,
                style = style,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        if (pace != null) {
            val paceColor = when {
                pace.exhausted -> Tokens.ToneInk.attention.current
                pace.runsOut != null -> Tokens.ToneInk.waiting.current
                else -> MaterialTheme.colorScheme.onSurfaceVariant
            }
            Text(
                pace.line,
                style = style,
                color = paceColor,
            )
        }
    }
}

/**
 * A lighter or stronger model for the draft, above the composer, with a quiet
 * button that switches to it. Nothing switches unless the person taps it.
 */
@Composable
internal fun ChatCreditSuggestion(suggestion: CreditSuggestion, onUse: () -> Unit, modifier: Modifier = Modifier) {
    Row(
        modifier = modifier.fillMaxWidth().padding(start = Tokens.Space.l),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Tokens.Space.s),
    ) {
        Text(
            suggestion.text,
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.weight(1f),
        )
        SheprdButton(suggestion.action, onClick = onUse, role = ButtonRole.QUIET)
    }
}

/**
 * A factor as tinted text beside a choice's name, for places where a pill
 * would crowd, such as a segmented row: the ready ink when cheaper, the
 * waiting ink when dearer. Spoken as words, so the color is never the only
 * cue.
 */
@Composable
internal fun CreditFactorText(factor: String, modifier: Modifier = Modifier) {
    val ink = when (CreditFactor.tone(factor)) {
        CreditFactor.Tone.CHEAPER -> Tokens.ToneInk.ready.current
        CreditFactor.Tone.DEARER -> Tokens.ToneInk.waiting.current
        else -> MaterialTheme.colorScheme.onSurfaceVariant
    }
    Text(
        factor.trim(),
        modifier.clearAndSetSemantics { contentDescription = CreditFactor.spoken(factor) },
        color = ink,
        maxLines = 1,
        style = MaterialTheme.typography.labelSmall.copy(fontFeatureSettings = "tnum"),
    )
}

/**
 * A choice's credit against the current one, such as `~0.4×`: the ready tone
 * with a down arrow when cheaper, the waiting tone with an up arrow when dearer.
 */
@Composable
internal fun CreditFactorPill(factor: String, modifier: Modifier = Modifier) {
    val spoken = Modifier.clearAndSetSemantics { contentDescription = CreditFactor.spoken(factor) }
    when (CreditFactor.tone(factor)) {
        CreditFactor.Tone.CHEAPER -> Pill(
            factor,
            modifier.then(spoken),
            tone = Tokens.Tone.ready.current,
            icon = Icons.Rounded.ArrowDownward,
            toneInk = Tokens.ToneInk.ready.current,
        )
        CreditFactor.Tone.DEARER -> Pill(
            factor,
            modifier.then(spoken),
            tone = Tokens.Tone.waiting.current,
            icon = Icons.Rounded.ArrowUpward,
            toneInk = Tokens.ToneInk.waiting.current,
        )
        else -> Pill(factor, modifier.then(spoken), style = PillStyle.NEUTRAL)
    }
}
