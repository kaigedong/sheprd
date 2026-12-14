package org.sheprd.remote.net

import android.util.Log
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import okio.ByteString
import okio.utf8Size
import org.sheprd.model.LiveInflater
import java.util.zip.DataFormatException

internal abstract class LiveSocketListener : WebSocketListener() {
    abstract fun onFrame(webSocket: WebSocket, text: String, bytes: Long)
}

/**
 * Hands [listener] each binary frame of a live socket opened with
 * `?compress=deflate` as the text it inflates to, and text frames as they
 * are. A frame that cannot be inflated breaks the socket's stream, so it
 * cancels the socket, which then fails and reconnects.
 */
internal class InflatingListener(private val listener: LiveSocketListener) : WebSocketListener() {
    private val inflater = LiveInflater()

    override fun onOpen(webSocket: WebSocket, response: Response) = listener.onOpen(webSocket, response)

    override fun onMessage(webSocket: WebSocket, text: String) = listener.onFrame(webSocket, text, text.utf8Size())

    override fun onMessage(webSocket: WebSocket, bytes: ByteString) {
        val text = try {
            inflater.inflate(bytes.toByteArray())
        } catch (e: DataFormatException) {
            Log.w("SheprdLive", "Failed to inflate binary live frame (${bytes.size} bytes): ${e.message}")
            webSocket.cancel()
            return
        }
        listener.onFrame(webSocket, text, bytes.size.toLong())
    }

    override fun onClosing(webSocket: WebSocket, code: Int, reason: String) =
        listener.onClosing(webSocket, code, reason)

    override fun onClosed(webSocket: WebSocket, code: Int, reason: String) {
        inflater.close()
        listener.onClosed(webSocket, code, reason)
    }

    override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) {
        inflater.close()
        listener.onFailure(webSocket, t, response)
    }
}
