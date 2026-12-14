package org.sheprd.remote.data

/**
 * Counts the screens watching each live view. During a push or pop two screens of
 * the same pane can be composed at once, so the view is closed only when the last
 * of them leaves, not when the first one does.
 */
internal class ViewOwners<K : Any> {
    private val counts = HashMap<K, Int>()

    /** True for the first screen, which starts the subscription. */
    @Synchronized
    fun acquire(key: K): Boolean {
        val previous = counts[key] ?: 0
        counts[key] = previous + 1
        return previous == 0
    }

    /** Removes an owner of [key]; true when none is left, so the view can close. */
    @Synchronized
    fun release(key: K): Boolean {
        val left = (counts[key] ?: 0) - 1
        if (left > 0) {
            counts[key] = left
            return false
        }
        counts.remove(key)
        return true
    }
}
