package io.vpn10x.zerotrust.core

import java.security.MessageDigest
import java.security.SecureRandom
import java.util.Base64
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.contentOrNull

class ApiError(val status: Int, message: String) : Exception(message)

/** The control plane's HTTP API: the same calls the CLI and the iPhone app make. */
class ControlPlane(val url: String, private val token: String? = null) {
    suspend fun signInMethods(): SignInMethods = try {
        call("GET", "auth/methods")
    } catch (e: ApiError) {
        // From before OpsAPI sign-in: the browser is the only way.
        if (e.status == 404) SignInMethods() else throw e
    }

    suspend fun exchange(code: String, verifier: String): TokenResponse =
        call("POST", "auth/oidc/exchange", json("code" to code, "verifier" to verifier))

    suspend fun exchangeOpsApi(opsApiToken: String): TokenResponse = try {
        call("POST", "auth/opsapi/exchange", json("token" to opsApiToken))
    } catch (e: ApiError) {
        throw when (e.status) {
            401, 403 -> ApiError(e.status, "Your account isn't allowed to use this VPN. Ask your administrator for access.")
            503 -> ApiError(e.status, "Your account could not be checked just now. Try again shortly.")
            else -> e
        }
    }

    /** Served only by a control plane on loopback: development. */
    suspend fun devLogin(email: String): TokenResponse = call("POST", "auth/dev/login", json("email" to email))

    suspend fun signOut() { raw("POST", "api/v1/sign-out", "{}") }

    suspend fun register(device: RegisterDevice): RegisteredDevice = try {
        call("POST", "api/v1/devices/register", wire.encodeToString(device))
    } catch (e: ApiError) {
        throw if (e.status == 403) ApiError(403, "This device was revoked. Your administrator can restore it.") else e
    }

    suspend fun networks(): List<Network> = call("GET", "api/v1/networks")

    suspend fun connect(request: CreateSession): CreatedSession {
        val created: CreatedSession = try {
            call("POST", "api/v1/sessions", wire.encodeToString(request))
        } catch (e: ApiError) {
            // The control plane keeps the reason for a refusal in its own log.
            throw if (e.status == 403) ApiError(403, REFUSED) else e
        }
        if (!created.decision.allow) throw ApiError(403, "Access denied: ${created.decision.reason}")
        return created
    }

    suspend fun endSession(id: String) { raw("DELETE", "api/v1/sessions/$id") }

    /** Null for anyone who is not an administrator. */
    suspend fun admin(): Admin? = try {
        call<Admin>("GET", "api/v1/admin/me")
    } catch (e: ApiError) {
        if (e.status in setOf(401, 403, 404)) null else throw e
    }

    suspend fun ask(conversation: String?, message: String): AssistantReply {
        val body = json(*listOfNotNull(conversation?.let { "conversation_id" to it }, "message" to message).toTypedArray())
        // Longer than the control plane allows itself, so its explanation arrives.
        return wire.decodeFromString(raw("POST", "api/v1/assistant/messages", body, timeoutMs = 190_000))
    }

    suspend fun confirm(proposal: String): Proposal =
        wire.decodeFromString(raw("POST", "api/v1/assistant/actions/$proposal/confirm", "{}", timeoutMs = 190_000))

    suspend fun reject(proposal: String) { raw("POST", "api/v1/assistant/actions/$proposal/reject", "{}") }

    private suspend inline fun <reified T> call(method: String, path: String, body: String? = null): T =
        wire.decodeFromString(raw(method, path, body))

    private suspend fun raw(method: String, path: String, body: String? = null, timeoutMs: Int = 20_000): String {
        val answer = Http.send(method, "$url/$path", body, token = token, timeoutMs = timeoutMs)
        if (answer.ok) return answer.body
        val said = runCatching {
            (wire.parseToJsonElement(answer.body) as JsonObject)["message"].let { (it as JsonPrimitive).contentOrNull }
        }.getOrNull()
        throw ApiError(
            answer.status,
            when {
                answer.status == 401 -> "Your sign-in has ended. Sign in again."
                !said.isNullOrBlank() -> said
                else -> "The server answered with an error (${answer.status})."
            },
        )
    }

    private fun json(vararg fields: Pair<String, String>) =
        JsonObject(fields.associate { (k, v) -> k to JsonPrimitive(v) }).toString()

    companion object {
        const val REFUSED = "Access denied. Your account or role may not allow this network, or this device " +
            "doesn't meet its requirements. Your administrator can see why."
    }
}

/** Proof that whoever redeems a browser sign-in is who started it (RFC 7636, S256). */
class Pkce(val verifier: String = random()) {
    val challenge: String = base64Url(MessageDigest.getInstance("SHA-256").digest(verifier.toByteArray()))

    companion object {
        private fun random() = base64Url(ByteArray(32).also(SecureRandom()::nextBytes))
        private fun base64Url(bytes: ByteArray) = Base64.getUrlEncoder().withoutPadding().encodeToString(bytes)
    }
}

object BrowserSignIn {
    /** Named in the control plane's `native_schemes`, and the same on every phone. */
    const val CALLBACK = "io.vpn10x.zerotrust://callback"

    fun url(controlPlane: String, challenge: String) =
        "$controlPlane/auth/oidc/authorize?${Http.form("redirect_uri" to CALLBACK, "client_challenge" to challenge)}"
}
