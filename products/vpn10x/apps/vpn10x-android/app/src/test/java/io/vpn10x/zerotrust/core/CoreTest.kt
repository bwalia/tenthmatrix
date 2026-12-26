package io.vpn10x.zerotrust.core

import com.sun.net.httpserver.HttpServer
import java.io.IOException
import java.net.InetSocketAddress
import kotlinx.coroutines.test.runTest
import kotlinx.serialization.json.JsonObject
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test

class CoreTest {
    private val seen = mutableListOf<String>()
    private var answer = 200 to "{}"
    private val server = HttpServer.create(InetSocketAddress("127.0.0.1", 0), 0).apply {
        createContext("/") { exchange ->
            val body = exchange.requestBody.readBytes().decodeToString()
            seen += "${exchange.requestMethod} ${exchange.requestURI} ${exchange.requestHeaders.getFirst("Authorization") ?: "-"} $body"
            if (answer.first in 300..399) exchange.responseHeaders.add("Location", "/elsewhere")
            val bytes = answer.second.toByteArray()
            exchange.sendResponseHeaders(answer.first, bytes.size.toLong().takeIf { it > 0 } ?: -1)
            exchange.responseBody.use { it.write(bytes) }
        }
        start()
    }
    private val url = "http://127.0.0.1:${server.address.port}"

    @After fun stop() = server.stop(0)

    @Test fun `pkce matches the RFC 7636 vector`() =
        assertEquals("E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM", Pkce("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk").challenge)

    @Test fun `every sign-in has its own verifier`() {
        assertTrue(Pkce().verifier != Pkce().verifier)
        assertEquals(43, Pkce().verifier.length)
    }

    @Test fun `passwords and tokens go over https, or stay on this device`() {
        for (ok in listOf("https://vpn.example.com", "http://127.0.0.1:8080", "http://localhost:1")) assertTrue(ok, Http.isAcceptable(ok))
        for (bad in listOf("http://vpn.example.com", "http://localhost.example.com", "http://127.0.0.1@evil.example", "ftp://x", "https://", "nonsense")) {
            assertFalse(bad, Http.isAcceptable(bad))
        }
    }

    @Test fun `an address can be typed the way people say it`() {
        assertEquals("https://vpn.example.com", controlPlaneUrl(" vpn.example.com/ "))
        assertEquals("https://vpn.example.com/vpn", controlPlaneUrl("https://vpn.example.com/vpn"))
        assertNull(controlPlaneUrl("http://vpn.example.com"))
        assertNull(controlPlaneUrl("  "))
    }

    @Test fun `a session is asked for and read in the control plane's words`() = runTest {
        answer = 200 to """{"session":{"id":"s","user_id":"u","device_id":"d","gateway_id":"g","network_id":"n","assigned_ip":"10.88.0.9/32",
            "status":"active","created_at":"2026-12-25T10:00:00.123456789Z","expires_at":"2026-12-25T18:00:00.123456789Z"},
            "decision":{"allow":true,"policy_name":"p","reason":"ok"},
            "wireguard":{"interface_address":"10.88.0.9/32","dns":["10.88.0.53"],"peer_public_key":"k","peer_endpoint":"g:51820","allowed_ips":["10.0.0.0/8"],"persistent_keepalive":25}}"""
        val created = ControlPlane(url, "tok").connect(CreateSession("n", "d", listOf(PostureSignal("disk_encryption", "pass"))))
        assertEquals("g:51820", created.wireguard.peerEndpoint)
        assertEquals(1798221600123, created.session.expiresAtMillis)
        assertEquals("""POST /api/v1/sessions Bearer tok {"network_id":"n","device_id":"d","posture":[{"name":"disk_encryption","result":"pass"}]}""", seen.single())
    }

    @Test fun `a refusal is final and an outage is not`() = runTest {
        val plane = ControlPlane(url, "tok")
        suspend fun fails(status: Int, body: String = "{}"): Throwable {
            answer = status to body
            return runCatching { plane.connect(CreateSession("n", "d", emptyList())) }.exceptionOrNull()!!
        }
        for (final in listOf(401, 403, 404)) assertFalse("$final", fails(final).isTemporary())
        for (passing in listOf(500, 502, 503, 429)) assertTrue("$passing", fails(passing).isTemporary())
        assertTrue(IOException().isTemporary())
        assertEquals("no gateway is online", fails(503, """{"error":"unavailable","message":"no gateway is online"}""").message)
    }

    @Test fun `a redirect is not followed with a token in hand`() = runTest {
        answer = 302 to ""
        assertTrue(runCatching { ControlPlane(url, "tok").networks() }.isFailure)
        assertEquals(1, seen.size)
    }

    @Test fun `an older control plane means browser sign-in`() = runTest {
        answer = 404 to ""
        assertEquals(SignInMethods(oidc = true, opsapi = null), ControlPlane(url).signInMethods())
    }

    @Test fun `someone who is not an administrator has no assistant`() = runTest {
        answer = 403 to """{"error":"forbidden"}"""
        assertNull(ControlPlane(url, "tok").admin())
    }

    @Test fun `a password survives being sent as a form`() = runTest {
        answer = 200 to """{"requires_2fa":true,"session_token":"c","email":"a@example.com"}"""
        assertEquals(OpsApi.CodeNeeded("c", "a@example.com"), OpsApi(url).begin(" a@example.com ", "p+&=% é"))
        assertEquals("POST /auth/login - identifier=a%40example.com&password=p%2B%26%3D%25+%C3%A9&app_name=VPN10x", seen.single())
        answer = 200 to """{"token":"t"}"""
        assertEquals("t", OpsApi(url).verify("c", "12 34 56"))
        assertTrue(seen.last().endsWith("session_token=c&code=123456"))
    }

    @Test fun `a password is never sent to an insecure address`() {
        assertThrows(ApiError::class.java) { OpsApi("http://ops.example.com") }
    }

    @Test fun `opsapi refusals are put plainly`() {
        fun said(status: Int, body: String, verifying: Boolean = false) =
            OpsApi.refusal(status, wire.parseToJsonElement(body) as JsonObject, verifying)
        assertEquals("Email or password is incorrect.", said(401, """{"error":{"code":"AUTH_INVALID_CREDENTIALS","message":"x"}}"""))
        assertTrue(said(401, "{}", true).startsWith("That code was not accepted"))
        assertEquals("Slow down", said(429, """{"error":"Slow down"}"""))
        assertEquals("The sign-in was refused (418).", said(418, "{}"))
    }

    @Test fun `a proposal names everyone it touches`() {
        val reply: AssistantReply = wire.decodeFromString(
            """{"conversation_id":"c","text":"t","proposals":[{"id":"p","summary":"s","status":"pending",
               "change":{"kind":"change_groups","emails":["a@x","b@x"],"add":["ops"],"remove":["dev"]},"result":null}]}""",
        )
        assertEquals(listOf("a@x", "b@x", "Add to: ops", "Remove from: dev"), reply.proposals.single().change.lines)
        assertTrue(reply.proposals.single().pending)
    }
}

class HealthTest {
    private val start = 1_000_000_000L
    private val hours8 = start + 8 * 3_600_000

    private fun at(seconds: Long, handshake: Long?, expires: Long = hours8) =
        Health.next(start + seconds * 1000, start, handshake?.let { start + it * 1000 } ?: 0, expires)

    @Test fun `a healthy tunnel is left alone`() {
        assertEquals(Health.Next.KEEP, at(5, null))
        assertEquals(Health.Next.KEEP, at(3600, 3500))
        assertEquals(Health.Next.KEEP, at(190, 0))
    }

    @Test fun `a gateway that never answers, or stops, is replaced`() {
        assertEquals(Health.Next.RECONNECT, at(26, null))
        assertEquals(Health.Next.RECONNECT, at(3600, 3399))
    }

    @Test fun `a session is renewed before it ends`() {
        assertEquals(Health.Next.KEEP, at(8 * 3600 - 301, 8 * 3600 - 320))
        assertEquals(Health.Next.RENEW, at(8 * 3600 - 299, 8 * 3600 - 320))
        // One minute long: used for most of it, not renewed in a loop.
        assertEquals(Health.Next.KEEP, at(50, 1, start + 60_000))
        assertEquals(Health.Next.RENEW, at(55, 1, start + 60_000))
    }

    @Test fun `retries slow down, spread out and stop growing`() {
        assertEquals(1000, Health.backoffMs(0, 0.0))
        assertEquals(2000, Health.backoffMs(0, 1.0))
        assertEquals(60_000, Health.backoffMs(500, 1.0))
    }
}

class StallTest {
    @Test
    fun `data nobody answers means the gateway is gone`() {
        val stall = Stall()
        assertFalse(stall.check(0, received = 1_000, sent = 1_000))
        assertFalse(stall.check(2_000, received = 1_000, sent = 5_000))
        assertFalse(stall.check(21_000, received = 1_000, sent = 9_000))
        assertTrue(stall.check(22_000, received = 1_000, sent = 9_000))
    }

    @Test
    fun `an idle tunnel, or one that answers, is fine`() {
        val idle = Stall()
        // Two minutes of keepalives, then the first real packets.
        for (i in 0..4) assertFalse(idle.check(i * 25_000L, 1_000, 1_000 + i * 32L))
        assertFalse(idle.check(125_000, 1_000, 3_000))
        assertFalse(idle.check(134_000, 1_032, 3_000))
        assertFalse(idle.check(200_000, 1_032, 3_100))
    }
}
