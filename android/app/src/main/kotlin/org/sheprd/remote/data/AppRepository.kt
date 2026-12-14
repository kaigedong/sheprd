package org.sheprd.remote.data

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import androidx.datastore.preferences.core.booleanPreferencesKey
import androidx.datastore.preferences.core.edit
import androidx.datastore.preferences.core.intPreferencesKey
import androidx.datastore.preferences.core.longPreferencesKey
import androidx.datastore.preferences.core.stringPreferencesKey
import androidx.datastore.preferences.core.stringSetPreferencesKey
import androidx.datastore.preferences.preferencesDataStore
import java.io.File
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.map
import kotlinx.serialization.Serializable
import kotlinx.serialization.builtins.ListSerializer
import kotlinx.serialization.builtins.MapSerializer
import kotlinx.serialization.builtins.serializer
import org.sheprd.model.ActivityGrouping
import org.sheprd.model.AgentChoice
import org.sheprd.model.AgentSort
import org.sheprd.model.AppAppearance
import org.sheprd.model.AppFont
import org.sheprd.model.AppTextSize
import org.sheprd.model.ChatStart
import org.sheprd.model.Computer
import org.sheprd.model.Home
import org.sheprd.model.LinkOpening
import org.sheprd.model.LiveActivityStyle
import org.sheprd.model.RecentWorkspace
import org.sheprd.model.ReviewPrompt
import org.sheprd.model.RowLines
import org.sheprd.model.SheprdJson
import org.sheprd.model.TextShortcuts
import org.sheprd.relay.SavedRelay
import org.sheprd.terminal.TermKeysLayout
import org.sheprd.voice.SpeechAccount

private val Context.dataStore by preferencesDataStore(name = "sheprd_prefs")

data class UserSettings(
    val appearance: AppAppearance = AppAppearance.SYSTEM,
    val appFont: AppFont = AppFont.SYSTEM,
    val textSize: AppTextSize = AppTextSize.STANDARD,
    // Off by default: the brand palette shows unless the user opts into wallpaper colors.
    val dynamicColor: Boolean = false,
    val linkOpening: LinkOpening = LinkOpening.IN_APP,
    val liveStyle: LiveActivityStyle = LiveActivityStyle.STANDARD,
    val activityGrouping: ActivityGrouping = ActivityGrouping.ONE_PER_HOST,
    val pushRelayEnabled: Boolean = true,
    val backgroundSync: Boolean = false,
    val titleLines: Int = RowLines.TITLE_DEFAULT,
    val detailLines: Int = RowLines.DETAIL_DEFAULT,
    val agentSort: AgentSort = AgentSort.PRIORITY,
    val unreadOnly: Boolean = false,
    val effectSounds: Boolean = true,
    val haptics: Boolean = true,
    val voiceSpeaks: Boolean = true,
    val voiceConfirms: Boolean = false,
    val voicePhoneLanguage: Boolean = false,
    val requireBiometricLock: Boolean = false,
    val speechAccount: SpeechAccount = SpeechAccount(),
    val termKeys: TermKeysLayout = TermKeysLayout(),
    val shortcuts: TextShortcuts = TextShortcuts(),
    val relays: List<SavedRelay> = defaultRelays,
    val githubToken: String = "",
    val githubRefreshToken: String = "",
    val githubTokenExpiresAtMs: Long = 0L,
    val githubHost: String = "github.com",
    val githubLogin: String = "",
    val githubSection: String = "pullRequests",
    val recentAgent: String = "",
    /** Computer device ids folded in the Workspaces list. */
    val collapsedComputers: Set<String> = emptySet(),
) {
    companion object {
        val defaultRelays = listOf(
            SavedRelay("https://sfo3.relay.sheprd.org", name = "San Francisco", region = "sfo3"),
            SavedRelay("https://ams3.relay.sheprd.org", name = "Amsterdam", region = "ams3"),
        )
    }
}

@Serializable
internal data class AgentStartSetting(
    val autoAccept: Boolean = false,
    val mode: String? = null,
    val model: String? = null,
    val thoughtLevel: String? = null,
) {
    // Only send choices still offered, using the current computer's option IDs.
    fun start(agent: AgentChoice): ChatStart? {
        val mode = agent.modes.firstOrNull { it.id == this.mode }?.id
        val model = agent.models.firstOrNull { it.id == this.model }?.id
        val thought = agent.thoughtLevels.firstOrNull { it.id == thoughtLevel }?.id
        if (mode == null && model == null && thought == null && !autoAccept) return null
        return ChatStart(
            mode = mode,
            option = agent.modeOption.takeIf { mode != null },
            model = model,
            modelOption = agent.modelOption.takeIf { model != null },
            thoughtLevel = thought,
            thoughtOption = agent.thoughtOption.takeIf { thought != null },
            autoAccept = autoAccept,
        )
    }
}

/**
 * Persists user settings, paired computers, and instant-launch cached homes/transcripts.
 */
class AppRepository(private val context: Context) {
    internal val cache = MobileCache(context.cacheDir, CoroutineScope(Dispatchers.IO))
    private val computersFile = File(context.filesDir, "computers.json")
    private val homesCacheFile = File(cache.lists, "homes.json")

    /** The Library's first pages, previews, and opened files; cleared with the rest of the cache. */
    internal val libraryCacheDir: File get() = cache.library

    internal suspend fun mergeMethod(key: String) = context.dataStore.data.first()[stringPreferencesKey(key)]

    internal suspend fun saveMergeMethod(key: String, method: String) {
        context.dataStore.edit { it[stringPreferencesKey(key)] = method }
    }

    val settingsFlow: Flow<UserSettings> = context.dataStore.data.map { p ->
        UserSettings(
            appearance = p[KEY_APPEARANCE]?.let { runCatching { AppAppearance.valueOf(it) }.getOrNull() } ?: AppAppearance.SYSTEM,
            appFont = p[KEY_APP_FONT]?.let { runCatching { AppFont.valueOf(it) }.getOrNull() } ?: AppFont.SYSTEM,
            textSize = p[KEY_TEXT_SIZE]?.let { runCatching { AppTextSize.valueOf(it) }.getOrNull() } ?: AppTextSize.STANDARD,
            dynamicColor = p[KEY_DYNAMIC_COLOR] ?: false,
            linkOpening = p[KEY_LINK_OPENING]?.let { runCatching { LinkOpening.valueOf(it) }.getOrNull() } ?: LinkOpening.IN_APP,
            liveStyle = p[KEY_LIVE_STYLE]?.let { runCatching { LiveActivityStyle.valueOf(it) }.getOrNull() } ?: LiveActivityStyle.STANDARD,
            activityGrouping = p[KEY_GROUPING]?.let { runCatching { ActivityGrouping.valueOf(it) }.getOrNull() } ?: ActivityGrouping.ONE_PER_HOST,
            pushRelayEnabled = p[KEY_PUSH_RELAY] ?: true,
            backgroundSync = p[KEY_BG_SYNC] ?: false,
            titleLines = p[KEY_TITLE_LINES] ?: RowLines.TITLE_DEFAULT,
            detailLines = p[KEY_DETAIL_LINES] ?: RowLines.DETAIL_DEFAULT,
            agentSort = p[KEY_SORT]?.let { runCatching { AgentSort.valueOf(it) }.getOrNull() } ?: AgentSort.PRIORITY,
            unreadOnly = p[KEY_UNREAD_ONLY] ?: false,
            effectSounds = p[KEY_SOUNDS] ?: true,
            haptics = p[KEY_HAPTICS] ?: true,
            voiceSpeaks = p[KEY_VOICE_SPEAKS] ?: true,
            voiceConfirms = p[KEY_VOICE_CONFIRMS] ?: false,
            voicePhoneLanguage = p[KEY_VOICE_LANG] ?: false,
            requireBiometricLock = p[KEY_BIOMETRIC_LOCK] ?: false,
            speechAccount = p[KEY_SPEECH]?.let { runCatching { SheprdJson.decodeFromString<SpeechAccount>(it) }.getOrNull() } ?: SpeechAccount(),
            termKeys = p[KEY_TERM_KEYS]?.let { runCatching { SheprdJson.decodeFromString<TermKeysLayout>(it) }.getOrNull() } ?: TermKeysLayout(),
            shortcuts = p[KEY_SHORTCUTS]?.let { runCatching { SheprdJson.decodeFromString<TextShortcuts>(it) }.getOrNull() } ?: TextShortcuts(),
            relays = p[KEY_RELAYS]?.let { runCatching { SheprdJson.decodeFromString(ListSerializer(SavedRelay.serializer()), it) }.getOrNull() }
                ?: UserSettings.defaultRelays,
            githubToken = decryptSecret(p[KEY_GH_TOKEN]),
            githubRefreshToken = decryptSecret(p[KEY_GH_REFRESH_TOKEN]),
            githubTokenExpiresAtMs = p[KEY_GH_TOKEN_EXPIRES_MS] ?: 0L,
            githubHost = p[KEY_GH_HOST] ?: "github.com",
            githubLogin = p[KEY_GH_LOGIN] ?: "",
            githubSection = p[KEY_GH_SECTION] ?: "pullRequests",
            recentAgent = p[KEY_RECENT_AGENT] ?: "",
            collapsedComputers = p[KEY_COLLAPSED_COMPUTERS] ?: emptySet(),
        )
    }

    suspend fun updateSettings(transform: (UserSettings) -> UserSettings) {
        context.dataStore.edit { p ->
            val current = UserSettings(
                appearance = p[KEY_APPEARANCE]?.let { runCatching { AppAppearance.valueOf(it) }.getOrNull() } ?: AppAppearance.SYSTEM,
                appFont = p[KEY_APP_FONT]?.let { runCatching { AppFont.valueOf(it) }.getOrNull() } ?: AppFont.SYSTEM,
                textSize = p[KEY_TEXT_SIZE]?.let { runCatching { AppTextSize.valueOf(it) }.getOrNull() } ?: AppTextSize.STANDARD,
                dynamicColor = p[KEY_DYNAMIC_COLOR] ?: false,
                linkOpening = p[KEY_LINK_OPENING]?.let { runCatching { LinkOpening.valueOf(it) }.getOrNull() } ?: LinkOpening.IN_APP,
                liveStyle = p[KEY_LIVE_STYLE]?.let { runCatching { LiveActivityStyle.valueOf(it) }.getOrNull() } ?: LiveActivityStyle.STANDARD,
                activityGrouping = p[KEY_GROUPING]?.let { runCatching { ActivityGrouping.valueOf(it) }.getOrNull() } ?: ActivityGrouping.ONE_PER_HOST,
                pushRelayEnabled = p[KEY_PUSH_RELAY] ?: true,
                backgroundSync = p[KEY_BG_SYNC] ?: false,
                titleLines = p[KEY_TITLE_LINES] ?: RowLines.TITLE_DEFAULT,
                detailLines = p[KEY_DETAIL_LINES] ?: RowLines.DETAIL_DEFAULT,
                agentSort = p[KEY_SORT]?.let { runCatching { AgentSort.valueOf(it) }.getOrNull() } ?: AgentSort.PRIORITY,
                unreadOnly = p[KEY_UNREAD_ONLY] ?: false,
                effectSounds = p[KEY_SOUNDS] ?: true,
                haptics = p[KEY_HAPTICS] ?: true,
                voiceSpeaks = p[KEY_VOICE_SPEAKS] ?: true,
                voiceConfirms = p[KEY_VOICE_CONFIRMS] ?: false,
                voicePhoneLanguage = p[KEY_VOICE_LANG] ?: false,
                requireBiometricLock = p[KEY_BIOMETRIC_LOCK] ?: false,
                speechAccount = p[KEY_SPEECH]?.let { runCatching { SheprdJson.decodeFromString<SpeechAccount>(it) }.getOrNull() } ?: SpeechAccount(),
                termKeys = p[KEY_TERM_KEYS]?.let { runCatching { SheprdJson.decodeFromString<TermKeysLayout>(it) }.getOrNull() } ?: TermKeysLayout(),
                shortcuts = p[KEY_SHORTCUTS]?.let { runCatching { SheprdJson.decodeFromString<TextShortcuts>(it) }.getOrNull() } ?: TextShortcuts(),
                relays = p[KEY_RELAYS]?.let { runCatching { SheprdJson.decodeFromString(ListSerializer(SavedRelay.serializer()), it) }.getOrNull() }
                    ?: UserSettings.defaultRelays,
                githubToken = decryptSecret(p[KEY_GH_TOKEN]),
                githubRefreshToken = decryptSecret(p[KEY_GH_REFRESH_TOKEN]),
                githubTokenExpiresAtMs = p[KEY_GH_TOKEN_EXPIRES_MS] ?: 0L,
                githubHost = p[KEY_GH_HOST] ?: "github.com",
                githubLogin = p[KEY_GH_LOGIN] ?: "",
                githubSection = p[KEY_GH_SECTION] ?: "pullRequests",
                recentAgent = p[KEY_RECENT_AGENT] ?: "",
                collapsedComputers = p[KEY_COLLAPSED_COMPUTERS] ?: emptySet(),
            )
            val next = transform(current)
            p[KEY_APPEARANCE] = next.appearance.name
            p[KEY_APP_FONT] = next.appFont.name
            p[KEY_TEXT_SIZE] = next.textSize.name
            p[KEY_DYNAMIC_COLOR] = next.dynamicColor
            p[KEY_LINK_OPENING] = next.linkOpening.name
            p[KEY_LIVE_STYLE] = next.liveStyle.name
            p[KEY_GROUPING] = next.activityGrouping.name
            p[KEY_PUSH_RELAY] = next.pushRelayEnabled
            p[KEY_BG_SYNC] = next.backgroundSync
            p[KEY_TITLE_LINES] = next.titleLines
            p[KEY_DETAIL_LINES] = next.detailLines
            p[KEY_SORT] = next.agentSort.name
            p[KEY_UNREAD_ONLY] = next.unreadOnly
            p[KEY_SOUNDS] = next.effectSounds
            p[KEY_HAPTICS] = next.haptics
            p[KEY_VOICE_SPEAKS] = next.voiceSpeaks
            p[KEY_VOICE_CONFIRMS] = next.voiceConfirms
            p[KEY_VOICE_LANG] = next.voicePhoneLanguage
            p[KEY_BIOMETRIC_LOCK] = next.requireBiometricLock
            p[KEY_SPEECH] = SheprdJson.encodeToString(SpeechAccount.serializer(), next.speechAccount)
            p[KEY_TERM_KEYS] = SheprdJson.encodeToString(TermKeysLayout.serializer(), next.termKeys)
            p[KEY_SHORTCUTS] = SheprdJson.encodeToString(TextShortcuts.serializer(), next.shortcuts)
            p[KEY_RELAYS] = SheprdJson.encodeToString(ListSerializer(SavedRelay.serializer()), next.relays)
            p[KEY_GH_TOKEN] = encryptSecret(next.githubToken)
            p[KEY_GH_REFRESH_TOKEN] = encryptSecret(next.githubRefreshToken)
            p[KEY_GH_TOKEN_EXPIRES_MS] = next.githubTokenExpiresAtMs
            p[KEY_GH_HOST] = next.githubHost
            p[KEY_GH_LOGIN] = next.githubLogin
            p[KEY_GH_SECTION] = next.githubSection
            p[KEY_RECENT_AGENT] = next.recentAgent
            p[KEY_COLLAPSED_COMPUTERS] = next.collapsedComputers
        }
    }

    private val creationPrefs = context.getSharedPreferences("sheprd_new_workspace", Context.MODE_PRIVATE)

    // Keep permission choices local to the paired computer and agent that showed them.
    internal fun agentStart(device: String, agent: String): AgentStartSetting =
        creationPrefs.getString("agent.$device.$agent", null)
            ?.let { runCatching { SheprdJson.decodeFromString<AgentStartSetting>(it) }.getOrNull() }
            ?: AgentStartSetting()

    internal fun saveAgentStart(device: String, agent: String, settings: AgentStartSetting) {
        val value = SheprdJson.encodeToString(AgentStartSetting.serializer(), settings)
        creationPrefs.edit().putString("agent.$device.$agent", value).apply()
    }

    /** Whether this phone stays on its current screen after New Workspace. */
    var createWorkspaceInBackground: Boolean
        get() = creationPrefs.getBoolean("background", false)
        set(value) { creationPrefs.edit().putBoolean("background", value).apply() }

    /**
     * What the New Workspace form was last created with on this phone, for computers too old to keep
     * it ([FleetController.recentWorkspace]). Read at once, unlike [settingsFlow], so the form is right
     * even when it is the first thing a launch shows.
     */
    var recentWorkspace: RecentWorkspace.Made?
        get() = creationPrefs.getString("recent", null)
            ?.let { runCatching { SheprdJson.decodeFromString(RecentWorkspace.Made.serializer(), it) }.getOrNull() }
        set(value) {
            creationPrefs.edit()
                .putString("recent", value?.let { SheprdJson.encodeToString(RecentWorkspace.Made.serializer(), it) })
                .apply()
        }

    /** Updates what decides when to ask for a rating, and returns it. */
    suspend fun updateReviewPrompt(transform: (ReviewPrompt) -> ReviewPrompt): ReviewPrompt {
        var next = ReviewPrompt()
        context.dataStore.edit { p ->
            val saved = p[KEY_REVIEW_PROMPT]?.let { runCatching { SheprdJson.decodeFromString<ReviewPrompt>(it) }.getOrNull() }
            next = transform(saved ?: ReviewPrompt())
            p[KEY_REVIEW_PROMPT] = SheprdJson.encodeToString(ReviewPrompt.serializer(), next)
        }
        return next
    }

    fun loadComputers(): List<Computer> = runCatching {
        if (!computersFile.exists()) emptyList()
        else SheprdJson.decodeFromString(ListSerializer(Computer.serializer()), computersFile.readText())
    }.getOrDefault(emptyList())

    fun saveComputers(list: List<Computer>) {
        runCatching {
            computersFile.writeText(SheprdJson.encodeToString(ListSerializer(Computer.serializer()), list))
        }
    }

    fun loadCachedHomes(): Map<String, Home> = runCatching {
        if (!homesCacheFile.exists()) emptyMap()
        else SheprdJson.decodeFromString(MapSerializer(String.serializer(), Home.serializer()), homesCacheFile.readText())
    }.getOrDefault(emptyMap())

    fun saveCachedHomes(homes: Map<String, Home>) {
        runCatching {
            cache.lists.mkdirs()
            homesCacheFile.writeText(SheprdJson.encodeToString(MapSerializer(String.serializer(), Home.serializer()), homes))
        }
    }

    fun clearCache() = cache.clear()

    @Synchronized
    private fun secretWrappingKey(): SecretKey {
        val ks = KeyStore.getInstance(KEYSTORE_PROVIDER).apply { load(null) }
        return (ks.getKey(GITHUB_WRAP_KEY_ALIAS, null) as? SecretKey) ?: run {
            val kg = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, KEYSTORE_PROVIDER)
            kg.init(
                KeyGenParameterSpec.Builder(
                    GITHUB_WRAP_KEY_ALIAS,
                    KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT,
                )
                    .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                    .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                    .setKeySize(256)
                    .build(),
            )
            kg.generateKey()
        }
    }

    private fun encryptSecret(plain: String): String {
        if (plain.isEmpty()) return ""
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.ENCRYPT_MODE, secretWrappingKey())
        val iv = cipher.iv
        val ciphertext = cipher.doFinal(plain.toByteArray(Charsets.UTF_8))
        val blob = byteArrayOf(SECRET_FORMAT_AES_GCM, iv.size.toByte()) + iv + ciphertext
        return SECRET_PREFIX + Base64.encodeToString(blob, Base64.NO_WRAP)
    }

    private fun decryptSecret(stored: String?): String {
        if (stored.isNullOrEmpty()) return ""
        if (!stored.startsWith(SECRET_PREFIX)) {
            // Legacy plaintext token from prior builds; re-encrypted on next settings write.
            return stored
        }
        return runCatching {
            val blob = Base64.decode(stored.removePrefix(SECRET_PREFIX), Base64.NO_WRAP)
            require(blob.size >= 3 && blob[0] == SECRET_FORMAT_AES_GCM) { "Invalid secret format" }
            val ivLen = blob[1].toInt() and 0xFF
            require(blob.size > 2 + ivLen) { "Truncated secret blob" }
            val iv = blob.copyOfRange(2, 2 + ivLen)
            val ct = blob.copyOfRange(2 + ivLen, blob.size)
            val cipher = Cipher.getInstance("AES/GCM/NoPadding")
            cipher.init(Cipher.DECRYPT_MODE, secretWrappingKey(), GCMParameterSpec(128, iv))
            String(cipher.doFinal(ct), Charsets.UTF_8)
        }.getOrDefault("")
    }

    companion object {
        private const val KEYSTORE_PROVIDER = "AndroidKeyStore"
        private const val GITHUB_WRAP_KEY_ALIAS = "sheprd_github_wrap_v1"
        private const val SECRET_FORMAT_AES_GCM: Byte = 1
        private const val SECRET_PREFIX = "enc:v1:"
        private val KEY_APPEARANCE = stringPreferencesKey("appearance")
        private val KEY_APP_FONT = stringPreferencesKey("app_font")
        private val KEY_TEXT_SIZE = stringPreferencesKey("text_size")
        private val KEY_DYNAMIC_COLOR = booleanPreferencesKey("dynamic_color")
        private val KEY_LINK_OPENING = stringPreferencesKey("link_opening")
        private val KEY_LIVE_STYLE = stringPreferencesKey("live_style")
        private val KEY_GROUPING = stringPreferencesKey("activity_grouping")
        private val KEY_PUSH_RELAY = booleanPreferencesKey("push_relay_enabled")
        private val KEY_BG_SYNC = booleanPreferencesKey("background_sync")
        private val KEY_TITLE_LINES = intPreferencesKey("title_lines")
        private val KEY_DETAIL_LINES = intPreferencesKey("detail_lines")
        private val KEY_SORT = stringPreferencesKey("agent_sort")
        private val KEY_UNREAD_ONLY = booleanPreferencesKey("unread_only")
        private val KEY_SOUNDS = booleanPreferencesKey("effect_sounds")
        private val KEY_HAPTICS = booleanPreferencesKey("haptics")
        private val KEY_VOICE_SPEAKS = booleanPreferencesKey("voice_speaks")
        private val KEY_VOICE_CONFIRMS = booleanPreferencesKey("voice_confirms")
        private val KEY_VOICE_LANG = booleanPreferencesKey("voice_lang")
        private val KEY_BIOMETRIC_LOCK = booleanPreferencesKey("biometric_lock")
        private val KEY_SPEECH = stringPreferencesKey("speech_account")
        private val KEY_TERM_KEYS = stringPreferencesKey("term_keys")
        private val KEY_SHORTCUTS = stringPreferencesKey("text_shortcuts")
        private val KEY_RELAYS = stringPreferencesKey("saved_relays")
        private val KEY_GH_TOKEN = stringPreferencesKey("github_token")
        private val KEY_GH_REFRESH_TOKEN = stringPreferencesKey("github_refresh_token")
        private val KEY_GH_TOKEN_EXPIRES_MS = longPreferencesKey("github_token_expires_ms")
        private val KEY_GH_HOST = stringPreferencesKey("github_host")
        private val KEY_GH_LOGIN = stringPreferencesKey("github_login")
        private val KEY_GH_SECTION = stringPreferencesKey("github_section")
        private val KEY_RECENT_AGENT = stringPreferencesKey("recent_agent")
        private val KEY_REVIEW_PROMPT = stringPreferencesKey("review_prompt")
        private val KEY_COLLAPSED_COMPUTERS = stringSetPreferencesKey("collapsed_computers")
    }
}
