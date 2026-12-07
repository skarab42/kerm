//! Exponential reconnection backoff with bounded maximum delay.

use std::time::Duration;

/// Bounded exponential backoff state for WebSocket reconnections.
#[derive(Debug, Clone)]
pub struct ReconnectBackoff {
    base_secs: u64,
    max_secs: u64,
    attempt: u32,
}

impl ReconnectBackoff {
    /// Creates a new backoff schedule with `base_secs` initial delay and `max_secs` ceiling.
    #[must_use]
    pub const fn new(base_secs: u64, max_secs: u64) -> Self {
        Self {
            base_secs,
            max_secs,
            attempt: 0,
        }
    }

    /// Resets the attempt counter after a healthy connection is established.
    pub const fn reset(&mut self) {
        self.attempt = 0;
    }

    /// Advances the attempt counter and returns `(attempt, delay)` with bounded exponential backoff.
    pub const fn next_delay(&mut self) -> (u32, Duration) {
        let shift = if self.attempt > 10 { 10 } else { self.attempt };
        let exp = self.base_secs.saturating_mul(1_u64 << shift);
        let capped = if exp > self.max_secs {
            self.max_secs
        } else {
            exp
        };
        self.attempt = self.attempt.saturating_add(1);
        (self.attempt, Duration::from_secs(capped))
    }
}

impl Default for ReconnectBackoff {
    fn default() -> Self {
        Self::new(1, 30)
    }
}
