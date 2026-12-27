package io.vpn10x.zerotrust.core

import java.time.OffsetDateTime
import kotlinx.serialization.ExperimentalSerializationApi
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonNamingStrategy

// Mirrors of the control plane's wire types (`vpn10x-types`): snake_case JSON.

@Serializable data class TokenResponse(val accessToken: String, val userId: String, val email: String)

@Serializable data class SignInMethods(val oidc: Boolean = true, val opsapi: OpsApiMethod? = null)

@Serializable data class OpsApiMethod(val url: String, val namespace: String, val rolesRequired: Boolean? = null)

@Serializable data class PostureSignal(val name: String, val result: String, val detail: String? = null)

@Serializable data class RegisterDevice(
    val name: String, val platform: String, val osVersion: String, val agentVersion: String,
    val wireguardPublicKey: String, val posture: List<PostureSignal>,
)

@Serializable data class Device(val id: String, val revoked: Boolean = false)

@Serializable data class RegisteredDevice(val device: Device)

@Serializable data class Network(val id: String, val name: String, val cidr: String)

@Serializable data class CreateSession(
    val networkId: String,
    val deviceId: String,
    val posture: List<PostureSignal>,
    /** Public key of a gateway that stopped answering, to be given another. */
    val avoidGateway: String? = null,
)

@Serializable data class Session(val id: String, val assignedIp: String, val expiresAt: String) {
    val expiresAtMillis: Long get() = OffsetDateTime.parse(expiresAt).toInstant().toEpochMilli()
}

@Serializable data class Decision(val allow: Boolean, val reason: String = "")

@Serializable data class WireGuardConfig(
    val interfaceAddress: String, val dns: List<String> = emptyList(), val peerPublicKey: String,
    val peerEndpoint: String, val allowedIps: List<String>, val persistentKeepalive: Int = 25,
)

@Serializable data class CreatedSession(val session: Session, val decision: Decision, val wireguard: WireGuardConfig)

@Serializable data class Admin(val email: String, val assistant: Boolean = false)

@Serializable data class AssistantReply(val conversationId: String, val text: String, val proposals: List<Proposal> = emptyList())

@Serializable data class Proposal(
    val id: String, val summary: String, val status: String,
    val change: Change = Change(), val result: List<Outcome>? = null,
) {
    val pending get() = status == "pending"
}

@Serializable data class Change(
    val kind: String = "", val emails: List<String> = emptyList(), val groups: List<String> = emptyList(),
    val add: List<String> = emptyList(), val remove: List<String> = emptyList(),
) {
    /** Everyone and everything the change names, so that nobody confirms a number. */
    val lines: List<String> get() = buildList {
        addAll(emails)
        if (groups.isNotEmpty()) add("Groups: ${groups.joinToString()}")
        if (add.isNotEmpty()) add("Add to: ${add.joinToString()}")
        if (remove.isNotEmpty()) add("Remove from: ${remove.joinToString()}")
    }
}

@Serializable data class Outcome(val subject: String, val ok: Boolean, val message: String)

@OptIn(ExperimentalSerializationApi::class)
val wire = Json {
    namingStrategy = JsonNamingStrategy.SnakeCase
    ignoreUnknownKeys = true
    explicitNulls = false
    encodeDefaults = true
}
