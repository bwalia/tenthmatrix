package io.vpn10x.zerotrust.core

import java.io.IOException
import java.net.HttpURLConnection
import java.net.URI
import java.net.URL
import java.net.URLEncoder
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.runInterruptible

class Answer(val status: Int, val body: String) {
    val ok get() = status in 200..299
}

object Http {
    suspend fun send(
        method: String, url: String, body: String? = null, contentType: String = "application/json",
        token: String? = null, timeoutMs: Int = 20_000,
    ): Answer = runInterruptible(Dispatchers.IO) {
        val connection = URL(url).openConnection() as HttpURLConnection
        try {
            connection.requestMethod = method
            // A redirect would carry a password or token to somewhere nobody chose.
            connection.instanceFollowRedirects = false
            connection.connectTimeout = 10_000
            connection.readTimeout = timeoutMs
            connection.setRequestProperty("Accept", "application/json")
            token?.let { connection.setRequestProperty("Authorization", "Bearer $it") }
            body?.let {
                connection.doOutput = true
                connection.setRequestProperty("Content-Type", contentType)
                connection.outputStream.use { out -> out.write(it.toByteArray()) }
            }
            val status = connection.responseCode
            val stream = if (status < 400) connection.inputStream else connection.errorStream
            Answer(status, stream?.use { it.readBytes().decodeToString() }.orEmpty())
        } finally {
            connection.disconnect()
        }
    }

    fun form(vararg fields: Pair<String, String>) =
        fields.joinToString("&") { (k, v) -> "${encode(k)}=${encode(v)}" }

    fun encode(value: String): String = URLEncoder.encode(value, "UTF-8")

    fun isLocal(url: String) = host(url) in setOf("127.0.0.1", "localhost", "[::1]")

    /** HTTPS, or plain HTTP to this device only: passwords and tokens go here. */
    fun isAcceptable(url: String): Boolean = when (runCatching { URI(url).scheme?.lowercase() }.getOrNull()) {
        "https" -> !host(url).isNullOrEmpty()
        "http" -> isLocal(url)
        else -> false
    }

    fun host(url: String): String? = runCatching { URI(url).host }.getOrNull()
}

/** What a person typed for the control plane's address, made whole; null when it can't be used. */
fun controlPlaneUrl(typed: String): String? {
    val text = typed.trim().trimEnd('/')
    if (text.isEmpty()) return null
    val url = if ("://" in text) text else "https://$text"
    return url.takeIf(Http::isAcceptable)
}

/** Worth trying again: the network, or the server having a moment. */
fun Throwable.isTemporary() = this is IOException || (this is ApiError && (status >= 500 || status == 429))
