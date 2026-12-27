//! When a tunnel that says it is up needs replacing. The phone apps follow the
//! same rule (`Health.kt`, `TunnelHealth.swift`).

use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Next {
    Keep,
    Renew,
    Reconnect,
}

/// With a 25-second keepalive WireGuard shakes hands every two minutes; past
/// three, nobody is answering.
const SILENCE: i64 = 200;
const FIRST_HANDSHAKE: i64 = 25;
const RENEW_BEFORE: i64 = 300;

/// All times are Unix seconds; a `handshake` of 0 means there has been none.
pub fn next(now: i64, connected_at: i64, handshake: i64, expires_at: i64) -> Next {
    // A short session is renewed in its last tenth, not at once and for ever.
    let margin = RENEW_BEFORE.min((expires_at - connected_at) / 10);
    if now >= expires_at - margin {
        return Next::Renew;
    }
    let silent = if handshake == 0 {
        now - connected_at > FIRST_HANDSHAKE
    } else {
        now - handshake > SILENCE
    };
    if silent {
        Next::Reconnect
    } else {
        Next::Keep
    }
}

/// 2, 4, 8 … 60 seconds, spread out so that a failed gateway's thousands don't
/// come back together. `spread` is from 0 to 1.
pub fn backoff(attempt: u32, spread: f64) -> Duration {
    let full = 2f64.powi(attempt.min(5) as i32 + 1).min(60.0);
    Duration::from_secs_f64(full * (0.5 + spread / 2.0))
}

/// Notices a gateway that has gone while the tunnel is in use, long before the
/// handshakes run out. WireGuard answers data within ten seconds, with an empty
/// packet if there is nothing to say, so data that stays unanswered was lost.
#[derive(Debug, Default)]
pub struct Stall {
    received: Option<u64>,
    sent_then: u64,
    unanswered_since: Option<i64>,
}

impl Stall {
    /// More than the keepalives sent between two handshakes, which get no
    /// answer.
    const KEEPALIVES: u64 = 500;
    const PATIENCE: i64 = 20;

    pub fn check(&mut self, now: i64, received: u64, sent: u64) -> bool {
        if self.received != Some(received) {
            *self = Self {
                received: Some(received),
                sent_then: sent,
                unanswered_since: None,
            };
        } else if self.unanswered_since.is_none() && sent > self.sent_then + Self::KEEPALIVES {
            self.unanswered_since = Some(now);
        }
        self.unanswered_since
            .is_some_and(|since| now - since >= Self::PATIENCE)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_working_tunnel_is_left_alone() {
        assert_eq!(next(5, 0, 0, 28_800), Next::Keep);
        assert_eq!(next(600, 0, 500, 28_800), Next::Keep);
    }

    #[test]
    fn a_silent_gateway_is_replaced() {
        assert_eq!(next(30, 0, 0, 28_800), Next::Reconnect);
        assert_eq!(next(600, 0, 300, 28_800), Next::Reconnect);
    }

    #[test]
    fn a_session_is_renewed_before_it_expires() {
        assert_eq!(next(28_501, 0, 28_400, 28_800), Next::Renew);
        assert_eq!(next(1, 0, 1, 120), Next::Keep);
        assert_eq!(next(109, 0, 100, 120), Next::Renew);
    }

    #[test]
    fn retries_spread_out_and_stop_growing() {
        assert_eq!(backoff(0, 1.0).as_secs(), 2);
        assert_eq!(backoff(3, 0.0).as_secs(), 8);
        assert_eq!(backoff(99, 1.0).as_secs(), 60);
    }

    #[test]
    fn data_nobody_answers_means_the_gateway_is_gone() {
        let mut stall = Stall::default();
        assert!(!stall.check(0, 1000, 1000));
        assert!(!stall.check(2, 1000, 5000));
        assert!(!stall.check(21, 1000, 9000));
        assert!(stall.check(22, 1000, 9000));
    }

    #[test]
    fn an_idle_tunnel_or_one_that_answers_is_fine() {
        let mut stall = Stall::default();
        for i in 0..5 {
            assert!(!stall.check(i * 25, 1000, 1000 + i as u64 * 32));
        }
        assert!(!stall.check(125, 1000, 3000));
        assert!(!stall.check(134, 1032, 3000));
        assert!(!stall.check(200, 1032, 3100));
    }
}
