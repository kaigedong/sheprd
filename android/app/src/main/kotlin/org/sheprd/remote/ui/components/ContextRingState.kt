package org.sheprd.remote.ui.components

/** Unknown usage draws an empty track without announcing a measured zero. */
internal class ContextRingState(percent: Int?) {
    private val value = percent?.coerceIn(0, 100)
    val sweep = 360f * ((value ?: 0) / 100f)
    val warning = value != null && value > 80
    val description = value?.let { "Context $it percent full" } ?: "Session settings"
}
