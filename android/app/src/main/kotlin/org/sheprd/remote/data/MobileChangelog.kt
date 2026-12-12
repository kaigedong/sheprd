package org.sheprd.remote.data

import android.util.AtomicFile
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.put
import okhttp3.OkHttpClient
import org.sheprd.fleetlog.FleetLogNative
import org.sheprd.model.SheprdJson
import java.io.File
import java.io.IOException
import java.util.Base64
import java.util.concurrent.TimeUnit

@Serializable
internal data class MobileChange(val kind: String, val text: String)

@Serializable
internal data class MobileRelease(
    val version: String? = null,
    val build: String? = null,
    val builds: Int? = null,
    val date: String? = null,
    val changes: List<MobileChange>,
) {
    val id: String get() = version ?: "beta"
}

/** Where to name the installed build when no release row can carry the Installed badge. */
internal enum class InstalledLabel { NONE, BETA, ALONE }

internal object MobileChangelog {
    private const val FILE = "android-changelog.json.signed"
    private const val LIMIT = 512 * 1024
    private const val SIGNED_LIMIT = LIMIT + 64
    private val http by lazy {
        OkHttpClient.Builder().followRedirects(false).callTimeout(10, TimeUnit.SECONDS).build()
    }

    /** In the beta header, or on its own once the betas around it are promoted. */
    fun installedLabel(releases: List<MobileRelease>, version: String): InstalledLabel {
        val first = releases.firstOrNull() ?: return InstalledLabel.NONE
        if (releases.any { it.version == version }) return InstalledLabel.NONE
        return if (first.builds == null) InstalledLabel.ALONE else InstalledLabel.BETA
    }

    fun decode(data: ByteArray): List<MobileRelease> {
        require(data.size <= LIMIT)
        val releases = SheprdJson.decodeFromString<List<MobileRelease>>(data.decodeToString())
        require(releases.size in 1..21 && releases.distinctBy { it.id }.size == releases.size)
        releases.forEachIndexed { index, release ->
            if (release.builds != null) {
                require(index == 0 && release.builds > 0 && release.version == null && release.build == null)
            } else {
                require(!release.version.isNullOrBlank() && !release.build.isNullOrBlank())
            }
        }
        return releases
    }

    fun verified(data: ByteArray, call: (String) -> String = FleetLogNative::call): List<MobileRelease> {
        require(data.size in 65..SIGNED_LIMIT)
        val request = buildJsonObject {
            put("call", "verify_changelog")
            put("platform", "android")
            put("file", Base64.getUrlEncoder().withoutPadding().encodeToString(data))
        }
        val answer = SheprdJson.parseToJsonElement(call(request.toString())).jsonObject
        require(answer["ok"]?.jsonObject?.get("verified") == JsonPrimitive(true))
        return decode(data.copyOfRange(64, data.size))
    }

    suspend fun load(directory: File, cached: Boolean): List<MobileRelease> = withContext(Dispatchers.IO) {
        val file = AtomicFile(File(directory, FILE))
        if (cached) {
            return@withContext file.openRead().use {
                require(it.channel.size() <= SIGNED_LIMIT)
                verified(it.readBytes())
            }
        }
        val data = http.boundedGet("https://sheprd.org/$FILE", SIGNED_LIMIT) ?: throw IOException("No changelog")
        val releases = verified(data)
        try {
            val out = file.startWrite()
            try {
                out.write(data)
                file.finishWrite(out)
            } catch (e: IOException) {
                file.failWrite(out)
            }
        } catch (_: IOException) {
            // The new notes are still usable if the cache is full.
        }
        releases
    }
}
