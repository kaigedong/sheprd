package org.sheprd.remote.data

import android.util.Log
import androidx.compose.runtime.Immutable
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import org.sheprd.github.DeviceFlowPollResult
import org.sheprd.github.GitHubAuthClient
import org.sheprd.github.GitHubDeviceFlow
import org.sheprd.remote.net.RemoteClient
import org.sheprd.remote.net.RemoteStatusException
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.atomic.AtomicLong

private const val TAG = "SheprdGitHub"
private const val RENEWAL_MARGIN_MS = 5 * 60 * 1000L

@Immutable
sealed class GitHubDeviceSignInState {
    data object Idle : GitHubDeviceSignInState()
    data object Requesting : GitHubDeviceSignInState()
    data class Waiting(
        val userCode: String,
        val verificationUri: String,
        val expiresAtMs: Long,
        val openedBrowser: Boolean = false,
    ) : GitHubDeviceSignInState()

    data class SignedIn(val login: String) : GitHubDeviceSignInState()
    data class Expired(val lastCode: String? = null) : GitHubDeviceSignInState()
    data object Denied : GitHubDeviceSignInState()
    data class Failed(val message: String, val lastCode: String? = null) : GitHubDeviceSignInState()
}

@Immutable
data class GitHubLeaseInfo(
    val host: String,
    val login: String,
    val computerName: String,
    val source: String? = null,
    val expiresAtMs: Long? = null,
)

private data class CachedLease(
    val token: String,
    val info: GitHubLeaseInfo,
) {
    fun isFresh(nowMs: Long = System.currentTimeMillis()): Boolean {
        val exp = info.expiresAtMs ?: return true
        return exp - nowMs > RENEWAL_MARGIN_MS
    }
}

/**
 * Coordinates seamless GitHub authentication across:
 * 1. Phone's own GitHub Device Flow sign-in (with automatic OAuth refresh token renewal) or PAT.
 * 2. Automatic cached token leasing from paired computers (`GET /api/v2/github/token?host=...`),
 *    coalescing concurrent refreshes and retrying stale sessions once on HTTP 401.
 */
class GitHubCoordinator(
    private val scope: CoroutineScope,
    private val repository: AppRepository,
    private val settings: StateFlow<UserSettings>,
    private val authClient: GitHubAuthClient = GitHubAuthClient(),
    private val sessionFor: suspend (String) -> Pair<RemoteClient, String>,
    private val invalidateSession: (String) -> Unit,
    private val onCredentialsChanged: () -> Unit,
) {
    private val _deviceSignIn = MutableStateFlow<GitHubDeviceSignInState>(GitHubDeviceSignInState.Idle)
    val deviceSignIn: StateFlow<GitHubDeviceSignInState> = _deviceSignIn.asStateFlow()

    private val _activeLease = MutableStateFlow<GitHubLeaseInfo?>(null)
    val activeLease: StateFlow<GitHubLeaseInfo?> = _activeLease.asStateFlow()

    private val _lastLeaseIssue = MutableStateFlow<String?>(null)
    val lastLeaseIssue: StateFlow<String?> = _lastLeaseIssue.asStateFlow()

    private val leases = ConcurrentHashMap<String, CachedLease>()
    private val leaseLock = Any()
    private val leaseMutexes = ConcurrentHashMap<String, Mutex>()
    private val refreshMutex = Mutex()
    private val credentialEpoch = AtomicLong(0L)
    private var deviceFlowJob: Job? = null

    private fun mutexForHost(host: String): Mutex =
        leaseMutexes.computeIfAbsent(host.lowercase()) { Mutex() }

    /**
     * Resolves a usable GitHub token for [host]:
     * 1. Own phone token (auto-renewing via refresh token if near expiry).
     * 2. Fresh cached computer lease.
     * 3. New lease from an online paired computer (preferring those advertising [host]).
     */
    suspend fun resolveToken(host: String, machines: List<MachineState>): String {
        val normalizedHost = host.trim().lowercase().ifEmpty { "github.com" }
        val epoch = credentialEpoch.get()
        val own = resolveOwnToken(normalizedHost)
        if (own.isNotBlank()) {
            _lastLeaseIssue.value = null
            return own
        }
        if (credentialEpoch.get() != epoch) return ""

        synchronized(leaseLock) {
            if (credentialEpoch.get() != epoch) return ""
            leases[normalizedHost]?.takeIf { it.isFresh() }?.let { cached ->
                _activeLease.value = cached.info
                _lastLeaseIssue.value = null
                return cached.token
            }
        }

        return mutexForHost(normalizedHost).withLock {
            // Re-check inside lock so parallel PRs + Issues calls coalesce into one lease request.
            synchronized(leaseLock) {
                if (credentialEpoch.get() != epoch) return@withLock ""
                leases[normalizedHost]?.takeIf { it.isFresh() }?.let { cached ->
                    _activeLease.value = cached.info
                    _lastLeaseIssue.value = null
                    return@withLock cached.token
                }
            }
            leaseFromMachines(normalizedHost, machines, epoch)
        }
    }

    /** Drops a cached lease (e.g., if GitHub rejected it with HTTP 401). */
    fun evictLease(host: String, rejectedToken: String? = null) {
        val key = host.trim().lowercase().ifEmpty { "github.com" }
        synchronized(leaseLock) {
            if (rejectedToken != null && leases[key]?.token != rejectedToken) return
            leases.remove(key)
            if (_activeLease.value?.host.equals(key, ignoreCase = true)) {
                _activeLease.value = null
            }
        }
    }

    /** Clears own saved GitHub credentials and cached leases. */
    fun signOut() {
        // Bump epoch and clear leases atomically so any in-flight token refresh or computer lease
        // cannot repopulate credentials after sign-out is requested.
        synchronized(leaseLock) {
            credentialEpoch.incrementAndGet()
            leases.clear()
            _activeLease.value = null
            _lastLeaseIssue.value = null
        }
        cancelDeviceSignIn()
        scope.launch {
            refreshMutex.withLock {
                repository.updateSettings {
                    it.copy(
                        githubToken = "",
                        githubRefreshToken = "",
                        githubTokenExpiresAtMs = 0L,
                        githubLogin = "",
                    )
                }
            }
            onCredentialsChanged()
        }
    }

    /** Starts (or restarts) GitHub Device Flow authorization with Sheprd's GitHub App. */
    fun startDeviceSignIn(host: String = "github.com") {
        deviceFlowJob?.cancel()
        val targetHost = host.trim().lowercase().ifEmpty { "github.com" }
        _deviceSignIn.value = GitHubDeviceSignInState.Requesting
        deviceFlowJob = scope.launch {
            val start = runCatching {
                authClient.startDeviceFlow(clientId = GitHubDeviceFlow.CLIENT_ID, host = targetHost)
            }.getOrElse { err ->
                if (err is CancellationException) throw err
                Log.w(TAG, "Device flow start failed: ${err.message}")
                _deviceSignIn.value = GitHubDeviceSignInState.Failed(
                    message = "Could not reach GitHub. Check your internet connection and try again.",
                )
                return@launch
            }

            val expiresAtMs = System.currentTimeMillis() + start.expiresIn.coerceIn(60, 1800) * 1000L
            val uri = start.verificationUri.ifBlank { GitHubDeviceFlow.VERIFICATION_URI }
            _deviceSignIn.value = GitHubDeviceSignInState.Waiting(
                userCode = start.userCode,
                verificationUri = uri,
                expiresAtMs = expiresAtMs,
                openedBrowser = false,
            )

            var intervalSec = start.interval.coerceAtLeast(5)
            while (isActive) {
                delay(intervalSec * 1000L)
                if (System.currentTimeMillis() >= expiresAtMs) {
                    _deviceSignIn.value = GitHubDeviceSignInState.Expired(lastCode = start.userCode)
                    return@launch
                }

                val poll = runCatching {
                    authClient.pollDeviceFlowOnce(
                        deviceCode = start.deviceCode,
                        clientId = GitHubDeviceFlow.CLIENT_ID,
                        host = targetHost,
                    )
                }.getOrElse { err ->
                    if (err is CancellationException) throw err
                    Log.w(TAG, "Device flow poll transient error: ${err.message}")
                    DeviceFlowPollResult.Pending
                }

                when (poll) {
                    DeviceFlowPollResult.Pending -> continue
                    is DeviceFlowPollResult.SlowDown -> {
                        intervalSec = poll.intervalSec?.coerceAtLeast(intervalSec + 5) ?: (intervalSec + 5)
                    }
                    DeviceFlowPollResult.Expired -> {
                        _deviceSignIn.value = GitHubDeviceSignInState.Expired(lastCode = start.userCode)
                        return@launch
                    }
                    DeviceFlowPollResult.Denied -> {
                        _deviceSignIn.value = GitHubDeviceSignInState.Denied
                        return@launch
                    }
                    is DeviceFlowPollResult.RefreshRejected -> {
                        _deviceSignIn.value = GitHubDeviceSignInState.Failed(poll.message, start.userCode)
                        return@launch
                    }
                    is DeviceFlowPollResult.Failed -> {
                        _deviceSignIn.value = GitHubDeviceSignInState.Failed(poll.message, start.userCode)
                        return@launch
                    }
                    is DeviceFlowPollResult.Authorized -> {
                        val login = runCatching {
                            authClient.fetchViewerLogin(poll.accessToken, targetHost)
                        }.getOrDefault("")
                        val tokenExpiresAtMs = poll.expiresInSec?.let {
                            System.currentTimeMillis() + it * 1000L
                        } ?: 0L
                        credentialEpoch.incrementAndGet()
                        refreshMutex.withLock {
                            repository.updateSettings {
                                it.copy(
                                    githubHost = targetHost,
                                    githubToken = poll.accessToken,
                                    githubRefreshToken = poll.refreshToken.orEmpty(),
                                    githubTokenExpiresAtMs = tokenExpiresAtMs,
                                    githubLogin = login,
                                )
                            }
                        }
                        _lastLeaseIssue.value = null
                        _deviceSignIn.value = GitHubDeviceSignInState.SignedIn(login = login.ifBlank { "GitHub" })
                        onCredentialsChanged()
                        return@launch
                    }
                }
            }
        }
    }

    fun markBrowserOpened() {
        _deviceSignIn.update { current ->
            if (current is GitHubDeviceSignInState.Waiting) current.copy(openedBrowser = true) else current
        }
    }

    fun cancelDeviceSignIn() {
        deviceFlowJob?.cancel()
        deviceFlowJob = null
        _deviceSignIn.value = GitHubDeviceSignInState.Idle
    }

    private suspend fun resolveOwnToken(host: String): String {
        val cfg = settings.value
        if (cfg.githubToken.isBlank()) return ""
        val cfgHost = cfg.githubHost.trim().lowercase().ifEmpty { "github.com" }
        if (cfgHost != host) return ""

        val expiresAt = cfg.githubTokenExpiresAtMs
        val needsRefresh = expiresAt > 0L && System.currentTimeMillis() + RENEWAL_MARGIN_MS >= expiresAt
        if (!needsRefresh) return cfg.githubToken

        if (cfg.githubRefreshToken.isBlank()) {
            return if (System.currentTimeMillis() < expiresAt) cfg.githubToken else ""
        }

        return refreshMutex.withLock {
            val epoch = credentialEpoch.get()
            val latest = settings.value
            val latestHost = latest.githubHost.trim().lowercase().ifEmpty { "github.com" }
            if (latestHost != host) return@withLock ""
            val latestExp = latest.githubTokenExpiresAtMs
            if (latest.githubToken.isNotBlank() && (latestExp == 0L || System.currentTimeMillis() + RENEWAL_MARGIN_MS < latestExp)) {
                return@withLock latest.githubToken
            }
            val refresh = latest.githubRefreshToken
            if (refresh.isBlank()) return@withLock ""

            val result = runCatching {
                authClient.refreshAccessToken(refresh, GitHubDeviceFlow.CLIENT_ID, host)
            }.getOrElse { err ->
                Log.w(TAG, "GitHub token refresh network error: ${err.message}")
                if (credentialEpoch.get() != epoch) return@withLock ""
                return@withLock if (latestExp > System.currentTimeMillis()) latest.githubToken else ""
            }

            if (credentialEpoch.get() != epoch) return@withLock ""

            when (result) {
                is DeviceFlowPollResult.Authorized -> {
                    val nextExp = result.expiresInSec?.let { System.currentTimeMillis() + it * 1000L } ?: 0L
                    var persistedForSession = false
                    repository.updateSettings {
                        val curHost = it.githubHost.trim().lowercase().ifEmpty { "github.com" }
                        if (credentialEpoch.get() != epoch || curHost != host || it.githubRefreshToken != refresh) {
                            return@updateSettings it
                        }
                        persistedForSession = true
                        it.copy(
                            githubToken = result.accessToken,
                            githubRefreshToken = result.refreshToken ?: it.githubRefreshToken,
                            githubTokenExpiresAtMs = nextExp,
                        )
                    }
                    if (persistedForSession) result.accessToken else ""
                }
                is DeviceFlowPollResult.RefreshRejected -> {
                    Log.w(TAG, "GitHub refresh token rejected; clearing expired own sign-in")
                    repository.updateSettings {
                        val curHost = it.githubHost.trim().lowercase().ifEmpty { "github.com" }
                        if (credentialEpoch.get() != epoch || curHost != host || it.githubRefreshToken != refresh) {
                            return@updateSettings it
                        }
                        it.copy(
                            githubToken = "",
                            githubRefreshToken = "",
                            githubTokenExpiresAtMs = 0L,
                            githubLogin = "",
                        )
                    }
                    ""
                }
                else -> {
                    if (credentialEpoch.get() != epoch) ""
                    else if (latestExp > System.currentTimeMillis()) latest.githubToken else ""
                }
            }
        }
    }

    private suspend fun leaseFromMachines(host: String, machines: List<MachineState>, epoch: Long): String {
        val online = machines.filter { it.status == MachineLinkState.ONLINE }
        if (online.isEmpty()) {
            Log.d(TAG, "No online computers available to lease GitHub token for $host")
            return ""
        }

        // Prefer computers whose latest Home explicitly advertises lending `host`, matching iOS GitHubLender.order.
        val ordered = online.sortedByDescending { m ->
            m.home?.githubHosts.orEmpty().any { it.host.equals(host, ignoreCase = true) }
        }

        var lastReason: String? = null
        for (m in ordered) {
            if (credentialEpoch.get() != epoch) return ""
            val device = m.computer.device
            val attempt = requestLeaseWithRetry(device, host)
            attempt.onSuccess { lease ->
                if (lease.token.isNotBlank()) {
                    val info = GitHubLeaseInfo(
                        host = lease.host?.ifBlank { host } ?: host,
                        login = lease.login.orEmpty(),
                        computerName = m.computer.name,
                        source = lease.source,
                        expiresAtMs = lease.expiresAtMs,
                    )
                    val accepted = synchronized(leaseLock) {
                        if (credentialEpoch.get() != epoch) {
                            false
                        } else {
                            leases[host] = CachedLease(lease.token, info)
                            _activeLease.value = info
                            _lastLeaseIssue.value = null
                            true
                        }
                    }
                    if (!accepted) return ""
                    Log.d(TAG, "Leased GitHub token for $host from ${m.computer.name} (source=${lease.source ?: "unknown"})")
                    return lease.token
                }
            }.onFailure { err ->
                val status = (err as? RemoteStatusException)?.statusCode
                Log.w(TAG, "GitHub lease from ${m.computer.name} failed (status=$status): ${err.message}")
                lastReason = when (status) {
                    403 -> "${m.computer.name} has GitHub sharing turned off for this phone."
                    404 -> "${m.computer.name} has no GitHub sign-in to share."
                    429 -> "${m.computer.name} temporarily rate-limited GitHub token requests."
                    504 -> "${m.computer.name} timed out waiting for Sheprd's GitHub sign-in."
                    else -> err.message
                }
            }
        }
        synchronized(leaseLock) {
            if (credentialEpoch.get() == epoch) {
                _lastLeaseIssue.value = lastReason
            }
        }
        return ""
    }

    private suspend fun requestLeaseWithRetry(device: String, host: String) = runCatching {
        try {
            val (client, bearer) = sessionFor(device)
            client.githubTokenLease(host, bearer)
        } catch (e: RemoteStatusException) {
            if (e.statusCode == 401) {
                invalidateSession(device)
                val (client, bearer) = sessionFor(device)
                client.githubTokenLease(host, bearer)
            } else {
                throw e
            }
        }
    }
}
