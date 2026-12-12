package org.sheprd.remote.ui.settings

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.Bolt
import androidx.compose.material.icons.rounded.ChevronRight
import androidx.compose.material.icons.rounded.Computer
import androidx.compose.material.icons.rounded.DeleteOutline
import androidx.compose.material.icons.rounded.Devices
import androidx.compose.material.icons.rounded.ErrorOutline
import androidx.compose.material.icons.rounded.Hub
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material.icons.rounded.Router
import androidx.compose.material.icons.rounded.Smartphone
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import org.sheprd.fleetlog.FleetApiHost
import org.sheprd.fleetlog.FleetStatus
import org.sheprd.relay.SavedRelay
import org.sheprd.remote.data.MachineLinkState
import org.sheprd.remote.data.MachineState
import org.sheprd.remote.data.UserSettings
import org.sheprd.remote.ui.components.EmptyStateView
import org.sheprd.remote.ui.components.MachineStatusBadge
import org.sheprd.remote.ui.design.SettingsBannerCard
import org.sheprd.remote.ui.design.SettingsCardItem
import org.sheprd.remote.ui.design.SettingsIconTile
import org.sheprd.remote.ui.design.SettingsItemPosition
import org.sheprd.remote.ui.design.SettingsSectionHeader
import org.sheprd.remote.ui.design.SettingsStatusPill
import org.sheprd.remote.ui.design.settingsPositionFor
import org.sheprd.remote.ui.theme.SheprdColors

@Composable
internal fun ComputersSettingsPage(
    machines: List<MachineState>,
    onOpenPair: () -> Unit,
    onOpenDeployServer: () -> Unit = {},
    onOpenComputer: (String) -> Unit,
) {
    val onlineCount = machines.count { it.presentedStatus == MachineLinkState.ONLINE }
    LazyColumn(
        modifier = Modifier.fillMaxSize(),
        contentPadding = PaddingValues(horizontal = 16.dp, vertical = 8.dp),
        verticalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        item(key = "shared-bots") { org.sheprd.remote.ui.workspaces.BotsEntry() }
        if (machines.isEmpty()) {
            item(key = "empty") {
                EmptyStateView(
                    title = "No paired computers",
                    subtitle = "Scan a pairing QR code from Sheprd on your Mac, Linux, or Windows computer to connect over LAN or encrypted relay.",
                    icon = Icons.Rounded.Computer,
                    accent = SettingsAccents.Computers,
                    compact = true,
                )
            }
        } else {
            item(key = "hdr") {
                SettingsSectionHeader(
                    title = "Paired Computers",
                    trailing = "$onlineCount of ${machines.size} online",
                )
            }
            itemsIndexed(machines, key = { _, m -> m.computer.device }) { index, machine ->
                val status = machine.presentedStatus
                val tint = when (status) {
                    MachineLinkState.ONLINE -> SheprdColors.StatusIdle
                    MachineLinkState.CONNECTING -> SheprdColors.StatusWorking
                    MachineLinkState.REVOKED -> SheprdColors.StatusBlocked
                    MachineLinkState.OUTDATED -> SheprdColors.PrHeld
                    MachineLinkState.OFFLINE -> MaterialTheme.colorScheme.onSurfaceVariant
                }
                SettingsCardItem(
                    position = settingsPositionFor(index, machines.size),
                    onClick = { onOpenComputer(machine.computer.device) },
                ) {
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(horizontal = 16.dp, vertical = 14.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(14.dp),
                    ) {
                        SettingsIconTile(icon = Icons.Rounded.Computer, tint = tint)
                        Column(
                            modifier = Modifier.weight(1f),
                            verticalArrangement = Arrangement.spacedBy(4.dp),
                        ) {
                            Text(
                                text = machine.computer.name,
                                style = MaterialTheme.typography.bodyLarge,
                                fontWeight = FontWeight.Medium,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                            Row(
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(8.dp),
                            ) {
                                Text(
                                    text = SettingsFormatting.machineStatusLabel(status),
                                    style = MaterialTheme.typography.bodySmall,
                                    color = if (status == MachineLinkState.ONLINE) tint else MaterialTheme.colorScheme.onSurfaceVariant,
                                )
                                SettingsStatusPill(
                                    text = "FP ${machine.computer.fingerprint.short}",
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    monospace = true,
                                )
                            }
                        }
                        MachineStatusBadge(status = status, waiting = machine.home?.waiting ?: 0)
                        Icon(
                            imageVector = Icons.Rounded.ChevronRight,
                            contentDescription = null,
                            tint = MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.65f),
                            modifier = Modifier.size(20.dp),
                        )
                    }
                }
            }
        }

        item(key = "pair_cta") {
            Spacer(Modifier.height(16.dp))
            Button(
                onClick = onOpenPair,
                modifier = Modifier.fillMaxWidth(),
                shape = RoundedCornerShape(16.dp),
                contentPadding = PaddingValues(vertical = 14.dp),
            ) {
                Icon(Icons.Rounded.Add, contentDescription = null, modifier = Modifier.size(20.dp))
                Spacer(Modifier.width(8.dp))
                Text("Pair Another Computer")
            }
            Spacer(Modifier.height(10.dp))
            FilledTonalButton(
                onClick = onOpenDeployServer,
                modifier = Modifier.fillMaxWidth(),
                shape = RoundedCornerShape(16.dp),
                contentPadding = PaddingValues(vertical = 14.dp),
            ) {
                Icon(Icons.Rounded.Bolt, contentDescription = null, modifier = Modifier.size(20.dp))
                Spacer(Modifier.width(8.dp))
                Text("Deploy a Sheprd Server (DigitalOcean)")
            }
            Spacer(Modifier.height(24.dp))
        }
    }
}

@Composable
internal fun FleetSettingsPage(
    fleetStatus: FleetStatus,
    pairedCount: Int,
    heldFingerprints: Set<String>,
    onJoinFleet: () -> Unit,
    onCancelJoin: () -> Unit,
    onLinkAllHosts: () -> Unit,
    onLinkHost: (FleetApiHost) -> Unit,
    onRefresh: () -> Unit,
) {
    val badgeColor = when {
        fleetStatus.admitted -> SheprdColors.StatusIdle
        fleetStatus.pending -> SheprdColors.StatusWorking
        fleetStatus.joinableDevice != null -> SettingsAccents.Fleet
        else -> MaterialTheme.colorScheme.onSurfaceVariant
    }
    val members = fleetStatus.view?.members.orEmpty()
    val hosts = fleetStatus.view?.hosts.orEmpty()

    LazyColumn(
        modifier = Modifier.fillMaxSize(),
        contentPadding = PaddingValues(horizontal = 16.dp, vertical = 8.dp),
        verticalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        item(key = "hero") {
            SettingsSectionHeader(title = "Membership")
            SettingsCardItem(position = SettingsItemPosition.SINGLE) {
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(16.dp),
                    verticalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(14.dp),
                    ) {
                        SettingsIconTile(icon = Icons.Rounded.Hub, tint = SettingsAccents.Fleet, size = 44.dp)
                        Column(modifier = Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                            Text(
                                text = when {
                                    fleetStatus.admitted -> "Fleet Member"
                                    fleetStatus.pending -> "Waiting for Approval"
                                    fleetStatus.joinableDevice != null -> "${fleetStatus.joinableName ?: "Computer"} is in a Fleet"
                                    else -> "Sheprd Fleet"
                                },
                                style = MaterialTheme.typography.titleMedium,
                                fontWeight = FontWeight.SemiBold,
                            )
                            Text(
                                text = if (pairedCount == 1) "1 computer on this phone" else "$pairedCount computers on this phone",
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                        SettingsStatusPill(text = fleetStatus.summary, color = badgeColor)
                    }
                    Text(
                        text = when {
                            fleetStatus.pending -> "Approve this phone in Sheprd → Settings → Fleet on ${fleetStatus.throughName ?: "your computer"}."
                            fleetStatus.admitted -> "This phone can link directly to every Sheprd computer in your fleet and verify their signed relay routes."
                            fleetStatus.joinableDevice != null -> "Join your fleet once to add and control all your Sheprd computers without scanning each QR code."
                            else -> "Join a fleet from any paired desktop computer running Sheprd to see and control all your computers from one phone."
                        },
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    val fleetId = fleetStatus.view?.fleetId?.takeIf { it.isNotBlank() } ?: fleetStatus.joinableFleetId
                    fleetId?.let { id ->
                        Row(
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            Text(
                                text = "Fleet ID",
                                style = MaterialTheme.typography.labelMedium,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                            SettingsStatusPill(
                                text = id.take(16),
                                color = SettingsAccents.Fleet,
                                monospace = true,
                            )
                        }
                    }
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(10.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        when {
                            fleetStatus.pending -> {
                                OutlinedButton(
                                    onClick = onCancelJoin,
                                    shape = RoundedCornerShape(14.dp),
                                ) {
                                    Text("Cancel Join")
                                }
                                FilledTonalButton(
                                    onClick = onRefresh,
                                    shape = RoundedCornerShape(14.dp),
                                    modifier = Modifier.weight(1f),
                                ) {
                                    Icon(Icons.Rounded.Refresh, contentDescription = null, modifier = Modifier.size(16.dp))
                                    Spacer(Modifier.width(6.dp))
                                    Text("Check Status")
                                }
                            }

                            !fleetStatus.admitted && fleetStatus.joinableDevice != null -> {
                                Button(
                                    onClick = onJoinFleet,
                                    enabled = !fleetStatus.busy,
                                    shape = RoundedCornerShape(14.dp),
                                    modifier = Modifier.weight(1f),
                                ) {
                                    if (fleetStatus.busy) {
                                        CircularProgressIndicator(
                                            modifier = Modifier.size(16.dp),
                                            strokeWidth = 2.dp,
                                            color = MaterialTheme.colorScheme.onPrimary,
                                        )
                                        Spacer(Modifier.width(8.dp))
                                    }
                                    Text(if (fleetStatus.busy) "Joining…" else "Join Fleet")
                                }
                            }

                            fleetStatus.admitted && fleetStatus.offers.isNotEmpty() -> {
                                Button(
                                    onClick = onLinkAllHosts,
                                    enabled = !fleetStatus.busy,
                                    shape = RoundedCornerShape(14.dp),
                                    modifier = Modifier.weight(1f),
                                ) {
                                    if (fleetStatus.busy) {
                                        CircularProgressIndicator(
                                            modifier = Modifier.size(16.dp),
                                            strokeWidth = 2.dp,
                                            color = MaterialTheme.colorScheme.onPrimary,
                                        )
                                        Spacer(Modifier.width(8.dp))
                                    }
                                    Text(
                                        if (fleetStatus.busy) "Adding…"
                                        else if (fleetStatus.offers.size == 1) "Add ${fleetStatus.offers.first().name}"
                                        else "Add ${fleetStatus.offers.size} More Computers",
                                    )
                                }
                                IconButton(onClick = onRefresh) {
                                    Icon(Icons.Rounded.Refresh, contentDescription = "Refresh fleet")
                                }
                            }

                            else -> {
                                OutlinedButton(
                                    onClick = onRefresh,
                                    shape = RoundedCornerShape(14.dp),
                                ) {
                                    Icon(Icons.Rounded.Refresh, contentDescription = null, modifier = Modifier.size(16.dp))
                                    Spacer(Modifier.width(6.dp))
                                    Text("Refresh Fleet")
                                }
                            }
                        }
                    }
                }
            }
        }

        fleetStatus.error?.let { err ->
            item(key = "err") {
                Spacer(Modifier.height(10.dp))
                SettingsBannerCard(
                    icon = Icons.Rounded.ErrorOutline,
                    tint = MaterialTheme.colorScheme.error,
                    title = "Fleet notice",
                    body = err,
                )
            }
        }

        if (hosts.isNotEmpty()) {
            item(key = "hosts_hdr") {
                SettingsSectionHeader(title = "Fleet Computers", trailing = "${hosts.size}")
            }
            itemsIndexed(hosts, key = { _, h -> "host:${h.id}" }) { index, host ->
                val lowerId = host.id.lowercase()
                val isPaired = host.held || lowerId in heldFingerprints
                val isLinked = lowerId in fleetStatus.linkedHostIds
                val canAdd = fleetStatus.admitted && host.runsSheprd && !isPaired && !isLinked
                SettingsCardItem(position = settingsPositionFor(index, hosts.size)) {
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(horizontal = 16.dp, vertical = 13.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(14.dp),
                    ) {
                        SettingsIconTile(
                            icon = Icons.Rounded.Computer,
                            tint = if (isPaired || isLinked) SheprdColors.StatusIdle else SettingsAccents.Computers,
                        )
                        Column(modifier = Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                            Text(
                                text = host.name.ifBlank { host.id.take(12) },
                                style = MaterialTheme.typography.bodyLarge,
                                fontWeight = FontWeight.Medium,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                            Text(
                                text = when {
                                    !host.runsSheprd -> "SSH agent only"
                                    isPaired -> "On this phone"
                                    isLinked -> "Linked via fleet"
                                    else -> "Available in fleet"
                                },
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                        when {
                            isPaired -> SettingsStatusPill(text = "Paired", color = SheprdColors.StatusIdle)
                            isLinked -> SettingsStatusPill(text = "Linked", color = SettingsAccents.Fleet)
                            canAdd -> FilledTonalButton(
                                onClick = { onLinkHost(host) },
                                enabled = !fleetStatus.busy,
                                contentPadding = PaddingValues(horizontal = 12.dp, vertical = 4.dp),
                                shape = RoundedCornerShape(10.dp),
                            ) {
                                Text("Add", style = MaterialTheme.typography.labelMedium)
                            }
                            !host.runsSheprd -> SettingsStatusPill(
                                text = "SSH",
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                    }
                }
            }
        }

        if (members.isNotEmpty()) {
            item(key = "members_hdr") {
                SettingsSectionHeader(title = "Fleet Members", trailing = "${members.size}")
            }
            itemsIndexed(members, key = { _, m -> "member:${m.id}" }) { index, member ->
                val isPhone = member.kind.equals("phone", ignoreCase = true) ||
                    member.kind.equals("mobile", ignoreCase = true)
                val isSelf = fleetStatus.myMemberId != null && member.id.equals(fleetStatus.myMemberId, ignoreCase = true)
                SettingsCardItem(position = settingsPositionFor(index, members.size)) {
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(horizontal = 16.dp, vertical = 13.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(14.dp),
                    ) {
                        SettingsIconTile(
                            icon = if (isPhone) Icons.Rounded.Smartphone else Icons.Rounded.Devices,
                            tint = if (member.active) SettingsAccents.Fleet else MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                        Column(modifier = Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                            Text(
                                text = if (isSelf) "${member.name.ifBlank { member.id }} (This phone)" else member.name.ifBlank { member.id },
                                style = MaterialTheme.typography.bodyLarge,
                                fontWeight = FontWeight.Medium,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                            Text(
                                text = member.kind.replaceFirstChar { it.uppercaseChar() },
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                        SettingsStatusPill(
                            text = if (member.active) "Active" else "Inactive",
                            color = if (member.active) SheprdColors.StatusIdle else MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }
            }
        }

        item(key = "bottom_pad") { Spacer(Modifier.height(24.dp)) }
    }
}

@Composable
internal fun RelaysSettingsPage(
    settings: UserSettings,
    onUpdate: ((UserSettings) -> UserSettings) -> Unit,
    onOpenDeployServer: () -> Unit = {},
) {
    var newRelayUrl by remember { mutableStateOf("") }
    val trimmed = newRelayUrl.trim()
    val isDuplicate = settings.relays.any { it.endpoint.equals(trimmed, ignoreCase = true) }
    val canAdd = SettingsFormatting.isValidRelayUrl(trimmed) && !isDuplicate
    val defaultEndpoints = remember { UserSettings.defaultRelays.mapTo(hashSetOf()) { it.endpoint } }

    LazyColumn(
        modifier = Modifier
            .fillMaxSize()
            .imePadding(),
        contentPadding = PaddingValues(horizontal = 16.dp, vertical = 8.dp),
        verticalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        item(key = "hdr") {
            SettingsSectionHeader(
                title = "Relay Servers",
                trailing = SettingsFormatting.relaysSummary(settings),
            )
        }
        itemsIndexed(settings.relays, key = { _, r -> r.endpoint }) { index, relay ->
            val isDefault = relay.endpoint in defaultEndpoints
            val regionLabel = relay.region.ifBlank { if (isDefault) "built-in" else "custom" }
            SettingsCardItem(position = settingsPositionFor(index, settings.relays.size)) {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(horizontal = 16.dp, vertical = 13.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(14.dp),
                ) {
                    SettingsIconTile(
                        icon = Icons.Rounded.Router,
                        tint = if (relay.enabled) SettingsAccents.Relays else MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    Column(
                        modifier = Modifier.weight(1f),
                        verticalArrangement = Arrangement.spacedBy(3.dp),
                    ) {
                        Row(
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            Text(
                                text = relay.name.ifBlank { relay.endpoint },
                                style = MaterialTheme.typography.bodyLarge,
                                fontWeight = FontWeight.Medium,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                                modifier = Modifier.weight(1f, fill = false),
                            )
                            SettingsStatusPill(
                                text = regionLabel,
                                color = if (relay.enabled) SettingsAccents.Relays else MaterialTheme.colorScheme.onSurfaceVariant,
                                monospace = true,
                            )
                        }
                        Text(
                            text = relay.endpoint.removePrefix("https://"),
                            style = MaterialTheme.typography.bodySmall,
                            fontFamily = FontFamily.Monospace,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                    if (!isDefault) {
                        IconButton(
                            onClick = {
                                onUpdate { s -> s.copy(relays = s.relays.filterNot { it.endpoint == relay.endpoint }) }
                            },
                        ) {
                            Icon(
                                imageVector = Icons.Rounded.DeleteOutline,
                                contentDescription = "Remove relay",
                                tint = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                    }
                    Switch(
                        checked = relay.enabled,
                        onCheckedChange = { on ->
                            onUpdate { s ->
                                s.copy(relays = s.relays.map { if (it.endpoint == relay.endpoint) it.copy(enabled = on) else it })
                            }
                        },
                    )
                }
            }
        }

        item(key = "add_custom") {
            SettingsSectionHeader(title = "Add Custom Relay")
            SettingsCardItem(position = SettingsItemPosition.SINGLE) {
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(16.dp),
                    verticalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    OutlinedTextField(
                        value = newRelayUrl,
                        onValueChange = { newRelayUrl = it },
                        label = { Text("Relay URL") },
                        placeholder = { Text("https://relay.example.com") },
                        singleLine = true,
                        isError = trimmed.isNotEmpty() && !canAdd,
                        supportingText = {
                            when {
                                isDuplicate -> Text("This relay is already in your list.")
                                trimmed.isNotEmpty() && !SettingsFormatting.isValidRelayUrl(trimmed) ->
                                    Text("Enter a valid https:// host URL.")
                                else -> Text("Traffic is end-to-end encrypted before reaching the relay.")
                            }
                        },
                        modifier = Modifier.fillMaxWidth(),
                    )
                    FilledTonalButton(
                        enabled = canAdd,
                        onClick = {
                            onUpdate { s -> s.copy(relays = s.relays + SavedRelay(trimmed, name = "Custom Relay")) }
                            newRelayUrl = ""
                        },
                        modifier = Modifier.align(Alignment.End),
                    ) {
                        Icon(Icons.Rounded.Add, contentDescription = null, modifier = Modifier.size(18.dp))
                        Spacer(Modifier.width(6.dp))
                        Text("Add Relay")
                    }
                }
            }
            Spacer(Modifier.height(14.dp))
            FilledTonalButton(
                onClick = onOpenDeployServer,
                modifier = Modifier.fillMaxWidth(),
                shape = RoundedCornerShape(16.dp),
                contentPadding = PaddingValues(vertical = 14.dp),
            ) {
                Icon(Icons.Rounded.Bolt, contentDescription = null, modifier = Modifier.size(20.dp))
                Spacer(Modifier.width(8.dp))
                Text("Deploy a Sheprd Server + Private Relay")
            }
            Spacer(Modifier.height(24.dp))
        }
    }
}
