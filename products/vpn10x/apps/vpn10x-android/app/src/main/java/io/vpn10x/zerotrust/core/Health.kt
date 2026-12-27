package io.vpn10x.zerotrust.core

import kotlin.math.min

/** Decides when a tunnel that says it is up needs replacing. */
object Health {
    enum class Next { KEEP, RENEW, RECONNECT }

    /** With a 25-second keepalive WireGuard shakes hands every two minutes; past three, nobody is answering. */
    private const val SILENT_MS = 200_000L
    private const val FIRST_HANDSHAKE_MS = 25_000L
    private const val RENEW_BEFORE_MS = 5 * 60_000L

    /** [lastHandshake] is 0 when there has been none. All times in epoch milliseconds. */
    fun next(now: Long, connectedAt: Long, lastHandshake: Long, expiresAt: Long): Next = when {
        // A short session is renewed in its last tenth, not immediately and for ever.
        now >= expiresAt - min(RENEW_BEFORE_MS, (expiresAt - connectedAt) / 10) -> Next.RENEW
        lastHandshake == 0L -> if (now - connectedAt > FIRST_HANDSHAKE_MS) Next.RECONNECT else Next.KEEP
        now - lastHandshake > SILENT_MS -> Next.RECONNECT
        else -> Next.KEEP
    }

    /** 2, 4, 8 … 60 seconds, spread out so that a failed gateway's thousands don't return together. */
    fun backoffMs(attempt: Int, spread: Double): Long =
        (min(60_000L, 2_000L shl min(attempt, 5)) * (0.5 + spread / 2)).toLong()
}

/**
 * Notices a gateway that has gone while the tunnel is in use, long before the
 * handshakes run out. WireGuard answers data within ten seconds, with an empty
 * packet if there is nothing to say, so data that stays unanswered was lost.
 */
class Stall {
    private var received = -1L
    private var sentThen = 0L
    private var unansweredSince: Long? = null

    fun check(nowMs: Long, received: Long, sent: Long): Boolean {
        if (received != this.received) {
            this.received = received
            sentThen = sent
            unansweredSince = null
        } else if (unansweredSince == null && sent - sentThen > KEEPALIVES) {
            unansweredSince = nowMs
        }
        return unansweredSince?.let { nowMs - it >= PATIENCE_MS } ?: false
    }

    private companion object {
        /** More than the keepalives sent between two handshakes, which get no answer. */
        const val KEEPALIVES = 500L
        const val PATIENCE_MS = 20_000L
    }
}
