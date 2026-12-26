package io.vpn10x.zerotrust.core

import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.contentOrNull

/**
 * Signing in with an OpsAPI account (ADR-0004). The password goes to OpsAPI and
 * never to the control plane, which only sees the token that comes back.
 * OpsAPI reads these as forms; a JSON body is silently ignored.
 */
class OpsApi(private val url: String) {
    sealed interface Step
    data class Token(val token: String) : Step
    data class CodeNeeded(val challenge: String, val email: String) : Step

    init {
        if (!Http.isAcceptable(url)) throw ApiError(0, "The server offered a sign-in address that is not secure: $url")
    }

    suspend fun begin(email: String, password: String): Step {
        val body = post("auth/login", false, "identifier" to email.trim(), "password" to password, "app_name" to "VPN10x")
        val challenge = body.text("session_token")
        if ((body["requires_2fa"] as? JsonPrimitive)?.booleanOrNull == true && challenge != null) {
            return CodeNeeded(challenge, body.text("email") ?: email.trim())
        }
        return Token(body.text("token") ?: throw ApiError(0, "The sign-in answer made no sense. Try again."))
    }

    suspend fun verify(challenge: String, code: String): String =
        post("auth/2fa/verify", true, "session_token" to challenge, "code" to code.filterNot(Char::isWhitespace))
            .text("token") ?: throw ApiError(0, "The code was accepted, but the sign-in did not finish. Try again.")

    private suspend fun post(path: String, verifying: Boolean, vararg form: Pair<String, String>): JsonObject {
        val answer = Http.send("POST", "${url.trimEnd('/')}/$path", Http.form(*form), "application/x-www-form-urlencoded")
        val body = runCatching { wire.parseToJsonElement(answer.body) as JsonObject }.getOrDefault(JsonObject(emptyMap()))
        if (answer.ok) return body
        throw ApiError(answer.status, refusal(answer.status, body, verifying))
    }

    companion object {
        /** `{error: {code, message}}` or `{error: "text"}`, in words for the person signing in. */
        fun refusal(status: Int, body: JsonObject, verifying: Boolean): String {
            val error: JsonElement? = body["error"]
            val message = (error as? JsonObject)?.text("message") ?: body.text("error") ?: body.text("message") ?: ""
            return when {
                (error as? JsonObject)?.text("code") == "AUTH_INVALID_CREDENTIALS" -> "Email or password is incorrect."
                status == 429 || status == 423 -> message.ifEmpty { "Too many attempts. Wait a while and try again." }
                status == 403 && "deactivated" in message -> "This account has been deactivated."
                status == 401 && verifying -> "That code was not accepted. Check it, or start again for a new one."
                message.isNotEmpty() -> message
                else -> "The sign-in was refused ($status)."
            }
        }

        private fun JsonObject.text(key: String) = (this[key] as? JsonPrimitive)?.takeIf { it.isString }?.contentOrNull
    }
}
