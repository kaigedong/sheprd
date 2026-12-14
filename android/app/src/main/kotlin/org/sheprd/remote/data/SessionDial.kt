package org.sheprd.remote.data

import org.sheprd.model.AddressAttempts
import org.sheprd.model.Computer
import org.sheprd.model.LinkAttempts
import org.sheprd.model.dialInOrder
import org.sheprd.remote.net.DeviceKey
import org.sheprd.remote.net.RelayManager
import org.sheprd.remote.net.RemoteClient
import org.sheprd.remote.net.UnauthorizedDeviceException

/**
 * Opens a session on [computer], trying the address that last worked, then
 * its saved addresses, then its relay proxies, and reporting each attempt to
 * [attempts] for the computer's page. A revoked device stops the dial.
 */
internal suspend fun dialSession(
    computer: Computer,
    activeOrigin: String?,
    relays: RelayManager,
    attempts: LinkAttempts,
    traffic: org.sheprd.remote.net.TransferLog,
): Pair<RemoteClient, String> {
    val key = DeviceKey.load(computer)
    val direct = computer.sessionOrigins(activeOrigin).map { it to it }
    val relayed = relays.proxyOrigins(computer).map { AddressAttempts.RELAY to it }
    return dialInOrder(
        candidates = (direct + relayed).distinctBy { (_, origin) -> origin },
        update = { attempts.update(computer.device, it) },
        isFinal = { it is UnauthorizedDeviceException },
    ) { origin ->
        val client = RemoteClient(origin, computer.fingerprint, traffic)
        client to client.startSession(computer.device, key).token
    }
}
