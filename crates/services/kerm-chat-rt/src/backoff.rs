//! Exponential reconnection backoff with bounded maximum delay and equal jitter.

use std::{collections::hash_map::RandomState, hash::BuildHasher, time::Duration};

/// Bounded exponential backoff state with equal jitter for WebSocket reconnections.
///
/// For each attempt `n` (1-indexed), the unjittered ceiling is
/// `min(base_secs * 2^(n - 1), max_secs)`. Equal jitter selects a delay uniformly in
/// `[ceiling / 2, ceiling]` (at millisecond granularity) so reconnecting clients spread load
/// while keeping delays strictly positive and bounded.
#[derive(Debug, Clone)]
pub struct ReconnectBackoff {
    base_secs: u64,
    max_secs: u64,
    attempt: u32,
    rng_state: u64,
}

impl ReconnectBackoff {
    /// Creates a new backoff schedule with `base_secs` initial delay, `max_secs` ceiling,
    /// and a process-randomized jitter seed.
    #[must_use]
    pub fn new(base_secs: u64, max_secs: u64) -> Self {
        let seed = RandomState::new().hash_one((base_secs, max_secs));
        Self::with_seed(base_secs, max_secs, seed)
    }

    /// Creates a new backoff schedule with an explicit jitter seed for deterministic tests.
    #[must_use]
    pub const fn with_seed(base_secs: u64, max_secs: u64, seed: u64) -> Self {
        Self {
            base_secs,
            max_secs,
            attempt: 0,
            rng_state: seed,
        }
    }

    /// Resets the attempt counter after a healthy connection is established.
    pub const fn reset(&mut self) {
        self.attempt = 0;
    }

    /// Advances the attempt counter and returns `(attempt, delay)` with bounded exponential
    /// backoff and equal jitter in `[ceiling / 2, ceiling]`.
    pub const fn next_delay(&mut self) -> (u32, Duration) {
        let shift = if self.attempt > 10 { 10 } else { self.attempt };
        let exp = self.base_secs.saturating_mul(1_u64 << shift);
        let capped_secs = if exp > self.max_secs {
            self.max_secs
        } else {
            exp
        };
        self.attempt = self.attempt.saturating_add(1);
        let capped_ms = capped_secs.saturating_mul(1_000);
        let jittered_ms = apply_equal_jitter_ms(capped_ms, self.next_u64());
        (self.attempt, Duration::from_millis(jittered_ms))
    }

    /// `SplitMix64` step producing a well-distributed pseudo-random `u64`.
    const fn next_u64(&mut self) -> u64 {
        self.rng_state = self.rng_state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.rng_state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
}

const fn apply_equal_jitter_ms(capped_ms: u64, sample: u64) -> u64 {
    if capped_ms <= 1 {
        return capped_ms;
    }
    let half = capped_ms / 2;
    let span = capped_ms - half;
    let offset = match span.checked_add(1) {
        Some(modulus) => sample % modulus,
        None => sample,
    };
    half.saturating_add(offset)
}

impl Default for ReconnectBackoff {
    fn default() -> Self {
        Self::new(1, 30)
    }
}

#[cfg(test)]
mod tests {
    use std::{collections::HashSet, time::Duration};

    use super::{ReconnectBackoff, apply_equal_jitter_ms};

    #[test]
    fn equal_jitter_bounds_and_exponential_progression() {
        let expected_caps_ms = [1_000_u64, 2_000, 4_000, 8_000, 10_000, 10_000];
        for seed in [0_u64, 1, 42, 9_999, u64::MAX] {
            let mut backoff = ReconnectBackoff::with_seed(1, 10, seed);
            for (idx, cap_ms) in expected_caps_ms.iter().enumerate() {
                let (attempt, delay) = backoff.next_delay();
                assert_eq!(attempt, u32::try_from(idx + 1).unwrap_or(u32::MAX));
                assert!(delay > Duration::ZERO);
                assert!(delay >= Duration::from_millis(cap_ms / 2));
                assert!(delay <= Duration::from_millis(*cap_ms));
            }
        }
    }

    #[test]
    fn jitter_produces_distinct_delays_across_seeds() {
        let samples: HashSet<Duration> = (0_u64..32)
            .map(|seed| ReconnectBackoff::with_seed(2, 30, seed).next_delay().1)
            .collect();
        assert!(
            samples.len() > 1,
            "expected jitter to vary delays across seeds, got {samples:?}"
        );
    }

    #[test]
    fn reset_restarts_attempt_and_delay_window() {
        let mut backoff = ReconnectBackoff::with_seed(1, 30, 7);
        for _ in 0..5 {
            let _ = backoff.next_delay();
        }
        backoff.reset();
        let (attempt, delay) = backoff.next_delay();
        assert_eq!(attempt, 1);
        assert!(delay >= Duration::from_millis(500));
        assert!(delay <= Duration::from_secs(1));
    }

    #[test]
    fn edge_cases_respect_caps_and_zero_without_overflow() {
        let mut zero = ReconnectBackoff::with_seed(0, 10, 1);
        assert_eq!(zero.next_delay(), (1, Duration::ZERO));

        let mut base_gt_max = ReconnectBackoff::with_seed(20, 5, 3);
        let (attempt, delay) = base_gt_max.next_delay();
        assert_eq!(attempt, 1);
        assert!(delay >= Duration::from_millis(2_500));
        assert!(delay <= Duration::from_secs(5));

        assert_eq!(apply_equal_jitter_ms(0, 123), 0);
        assert_eq!(apply_equal_jitter_ms(1, 123), 1);
        let max_jittered = apply_equal_jitter_ms(u64::MAX, u64::MAX);
        assert!(max_jittered >= u64::MAX / 2);
    }
}
