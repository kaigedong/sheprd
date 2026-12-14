package org.sheprd.remote.ui.components

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.media.MediaPlayer
import android.net.Uri
import android.os.Bundle
import android.view.Gravity
import android.view.View
import android.view.WindowManager
import android.widget.FrameLayout
import android.widget.MediaController
import android.widget.ProgressBar
import android.widget.VideoView
import java.io.Closeable
import java.io.File
import org.sheprd.model.VideoSource
import org.sheprd.remote.SheprdApp

/** Android's native player and transport controls, shared by downloads and direct web links. */
class VideoActivity : Activity() {
    private lateinit var player: VideoView
    private var prepared: MediaPlayer? = null
    private var hold: Closeable? = null
    private var position = 0
    private var playing = true

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val app = SheprdApp.from(this)
        val file = intent.getStringExtra(FILE)?.let(::File)
        val url = intent.data
        if (file == null && (url == null || !VideoSource.isStream(url.toString()))) {
            finish()
            return
        }
        if (app.fleet.settings.value.requireBiometricLock) {
            window.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
        }
        position = savedInstanceState?.getInt("position") ?: 0
        playing = savedInstanceState?.getBoolean("playing") ?: true
        player = object : VideoView(this) {
            override fun seekTo(msec: Int) {
                // VideoView seeks to the preceding keyframe, often the start
                // of a short recording. Keep its deferred seek until prepared.
                val media = prepared
                if (media != null && duration > 0) {
                    media.seekTo(msec.toLong(), MediaPlayer.SEEK_CLOSEST)
                } else {
                    super.seekTo(msec)
                }
            }
        }
        val spinner = ProgressBar(this)
        val frame = FrameLayout(this)
        frame.addView(player, FrameLayout.LayoutParams(-1, -1, Gravity.CENTER))
        frame.addView(spinner, FrameLayout.LayoutParams(-2, -2, Gravity.CENTER))
        setContentView(frame)
        val controls = MediaController(this)
        player.setMediaController(controls)
        player.setOnPreparedListener {
            prepared = it
            spinner.visibility = View.GONE
            if (position > 0) player.seekTo(position)
        }
        player.setOnInfoListener { _, info, _ ->
            if (info == MediaPlayer.MEDIA_INFO_VIDEO_RENDERING_START) controls.show()
            false
        }
        player.setOnCompletionListener { controls.show(0) }
        player.setOnErrorListener { _, _, _ ->
            spinner.visibility = View.GONE
            // Let Android present the playback error.
            false
        }
        if (file != null) {
            hold = app.repository.cache.hold(file, handoff = false)
            player.setVideoPath(file.path)
        } else {
            player.setVideoURI(url)
        }
    }

    override fun onResume() {
        super.onResume()
        if (!::player.isInitialized) return
        if (position > 0 && player.duration > 0) player.seekTo(position)
        if (playing) player.start()
    }

    override fun onPause() {
        if (::player.isInitialized) {
            position = player.currentPosition
            playing = player.isPlaying
            player.pause()
        }
        super.onPause()
    }

    override fun onStop() {
        super.onStop()
        if (!isChangingConfigurations && SheprdApp.from(this).fleet.settings.value.requireBiometricLock) finish()
    }

    override fun onSaveInstanceState(outState: Bundle) {
        outState.putInt("position", position)
        outState.putBoolean("playing", playing)
        super.onSaveInstanceState(outState)
    }

    override fun onDestroy() {
        if (::player.isInitialized) player.stopPlayback()
        hold?.close()
        super.onDestroy()
    }

    companion object {
        private const val FILE = "download"
        fun open(context: Context, file: File) {
            context.startActivity(Intent(context, VideoActivity::class.java).putExtra(FILE, file.path))
        }

        fun open(context: Context, url: Uri) {
            context.startActivity(Intent(context, VideoActivity::class.java).setData(url))
        }
    }
}
