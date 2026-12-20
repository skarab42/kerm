//! Bounded exponential-backoff retry policy and execution for idempotent HTTP requests.

use std::{future::Future, time::Duration};

use backon::{ExponentialBuilder, Retryable, TokioSleeper};
use reqwest::RequestBuilder;
use tracing::warn;

use crate::ApiError;

/// Default maximum number of retry attempts after the initial request fails.
const DEFAULT_MAX_RETRIES: usize = 3;

/// Default initial backoff delay before the first retry.
const DEFAULT_MIN_DELAY: Duration = Duration::from_millis(250);

/// Default upper bound on exponential backoff delay.
const DEFAULT_MAX_DELAY: Duration = Duration::from_secs(8);

/// Default maximum `Retry-After` duration the client will wait before failing fast.
const DEFAULT_MAX_RETRY_AFTER: Duration = Duration::from_secs(30);

/// Bounded retry and backoff policy for idempotent [`super::ChatClient`] HTTP requests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetryPolicy {
    /// Maximum number of retries after the initial attempt (`0` disables retries; `3` allows up
    /// to 4 total attempts).
    pub max_retries: usize,
    /// Initial exponential backoff delay.
    pub min_delay: Duration,
    /// Maximum exponential backoff delay.
    pub max_delay: Duration,
    /// Upper bound on server-supplied `Retry-After` delays; larger values fail fast without retry.
    pub max_retry_after: Duration,
    /// Whether to apply randomized jitter to exponential backoff delays.
    pub jitter: bool,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self::DEFAULT
    }
}

impl RetryPolicy {
    /// Default bounded retry policy (3 retries, 250ms..8s backoff, 30s `Retry-After` cap, jitter enabled).
    const DEFAULT: Self = Self {
        max_retries: DEFAULT_MAX_RETRIES,
        min_delay: DEFAULT_MIN_DELAY,
        max_delay: DEFAULT_MAX_DELAY,
        max_retry_after: DEFAULT_MAX_RETRY_AFTER,
        jitter: true,
    };

    /// Returns a policy that never retries failed requests.
    #[must_use]
    pub const fn disabled() -> Self {
        Self {
            max_retries: 0,
            jitter: false,
            ..Self::DEFAULT
        }
    }

    /// Sets the maximum number of retries after the initial attempt.
    #[must_use]
    pub const fn with_max_retries(mut self, max_retries: usize) -> Self {
        self.max_retries = max_retries;
        self
    }

    /// Sets the initial exponential backoff delay.
    #[must_use]
    pub const fn with_min_delay(mut self, min_delay: Duration) -> Self {
        self.min_delay = min_delay;
        self
    }

    /// Sets the maximum exponential backoff delay.
    #[must_use]
    pub const fn with_max_delay(mut self, max_delay: Duration) -> Self {
        self.max_delay = max_delay;
        self
    }

    /// Sets the maximum `Retry-After` delay honoured before failing fast.
    #[must_use]
    pub const fn with_max_retry_after(mut self, max_retry_after: Duration) -> Self {
        self.max_retry_after = max_retry_after;
        self
    }

    /// Enables or disables randomized jitter on exponential backoff delays.
    #[must_use]
    pub const fn with_jitter(mut self, jitter: bool) -> Self {
        self.jitter = jitter;
        self
    }

    fn backoff_builder(self) -> ExponentialBuilder {
        let builder = ExponentialBuilder::default()
            .with_min_delay(self.min_delay)
            .with_max_delay(self.max_delay)
            .with_max_times(self.max_retries);
        if self.jitter {
            builder.with_jitter()
        } else {
            builder
        }
    }
}

/// Controls whether a given HTTP request may be retried on transient failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum RetryMode {
    /// Safe to retry on transient `429`, `408`, `5xx`, or transport errors.
    Idempotent,
    /// Never retry (state-changing mutations and `/broadcasting/auth`).
    None,
}

/// Returns `true` when `err` is transient and eligible for retry under `policy`.
pub(super) fn is_retryable(err: &ApiError, policy: RetryPolicy) -> bool {
    match err {
        ApiError::RateLimited {
            retry_after_secs: Some(secs),
        } => Duration::from_secs(*secs) <= policy.max_retry_after,
        ApiError::RateLimited {
            retry_after_secs: None,
        } => true,
        ApiError::HttpStatus { status, .. } => *status == 408 || (500..=599).contains(status),
        ApiError::Transport(transport) => {
            transport.is_timeout() || transport.is_connect() || transport.is_request()
        }
        ApiError::InvalidInput { .. }
        | ApiError::InvalidUrl(_)
        | ApiError::Unauthorized { .. }
        | ApiError::Forbidden { .. }
        | ApiError::Decode(_)
        | ApiError::Core(_) => false,
    }
}

/// Adjusts the next retry delay to honour a bounded `Retry-After` header while respecting
/// `backon`'s exhausted-budget (`None`) signal.
pub(super) fn adjust_delay(
    err: &ApiError,
    default_delay: Option<Duration>,
    policy: RetryPolicy,
) -> Option<Duration> {
    let delay = default_delay?;
    match err {
        ApiError::RateLimited {
            retry_after_secs: Some(secs),
        } => {
            let server_delay = Duration::from_secs(*secs);
            (server_delay <= policy.max_retry_after).then_some(server_delay)
        }
        _ => Some(delay),
    }
}

/// Executes an idempotent request with bounded backoff retry, falling back to a single attempt
/// when retries are disabled or the request body cannot be cloned (e.g., streaming uploads).
pub(super) async fn execute_with_retry<F, Fut>(
    policy: RetryPolicy,
    request: RequestBuilder,
    op: F,
) -> Result<Vec<u8>, ApiError>
where
    F: Fn(RequestBuilder) -> Fut,
    Fut: Future<Output = Result<Vec<u8>, ApiError>>,
{
    if policy.max_retries == 0 || request.try_clone().is_none() {
        return op(request).await;
    }

    let mut attempt = 0_usize;
    let backoff = policy.backoff_builder();

    (|| async {
        let Some(attempt_req) = request.try_clone() else {
            return Err(ApiError::invalid_input(
                "request",
                "request body could not be cloned for retry",
            ));
        };
        op(attempt_req).await
    })
    .retry(backoff)
    .sleep(TokioSleeper)
    .when(|err| is_retryable(err, policy))
    .adjust(|err, dur| adjust_delay(err, dur, policy))
    .notify(|err, delay| {
        attempt += 1;
        warn!(
            attempt,
            max_retries = policy.max_retries,
            delay_ms = delay.as_millis(),
            error_kind = %error_kind(err),
            "retrying idempotent kChat HTTP request after transient failure"
        );
    })
    .await
}

fn error_kind(err: &ApiError) -> String {
    match err {
        ApiError::RateLimited { .. } => "http_429".to_owned(),
        ApiError::HttpStatus { status, .. } => format!("http_{status}"),
        ApiError::Transport(transport) if transport.is_timeout() => "transport_timeout".to_owned(),
        ApiError::Transport(transport) if transport.is_connect() => "transport_connect".to_owned(),
        ApiError::Transport(_) => "transport_request".to_owned(),
        _ => "other".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{RetryPolicy, adjust_delay, is_retryable};
    use crate::ApiError;

    #[test]
    fn default_and_disabled_policies_have_expected_values() {
        let default = RetryPolicy::default();
        assert_eq!(default.max_retries, 3);
        assert_eq!(default.min_delay, Duration::from_millis(250));
        assert_eq!(default.max_delay, Duration::from_secs(8));
        assert_eq!(default.max_retry_after, Duration::from_secs(30));
        assert!(default.jitter);

        let disabled = RetryPolicy::disabled();
        assert_eq!(disabled.max_retries, 0);
        assert!(!disabled.jitter);

        let custom = RetryPolicy::default()
            .with_max_retries(5)
            .with_min_delay(Duration::from_millis(10))
            .with_max_delay(Duration::from_millis(50))
            .with_max_retry_after(Duration::from_secs(2))
            .with_jitter(false);
        assert_eq!(custom.max_retries, 5);
        assert_eq!(custom.min_delay, Duration::from_millis(10));
        assert_eq!(custom.max_delay, Duration::from_millis(50));
        assert_eq!(custom.max_retry_after, Duration::from_secs(2));
        assert!(!custom.jitter);
    }

    #[test]
    fn classifies_retryable_errors() {
        let policy = RetryPolicy::default();

        for retry_after_secs in [None, Some(0), Some(30)] {
            assert!(is_retryable(
                &ApiError::RateLimited { retry_after_secs },
                policy
            ));
        }

        for status in [408, 500, 502, 503, 504, 599] {
            let err = ApiError::HttpStatus {
                status,
                message: String::new(),
            };
            assert!(is_retryable(&err, policy), "expected {status} retryable");
        }
    }

    #[test]
    fn classifies_non_retryable_errors() {
        let policy = RetryPolicy::default();

        assert!(!is_retryable(
            &ApiError::RateLimited {
                retry_after_secs: Some(31)
            },
            policy
        ));

        for status in [307, 400, 404, 405, 409, 422] {
            let err = ApiError::HttpStatus {
                status,
                message: String::new(),
            };
            assert!(
                !is_retryable(&err, policy),
                "expected {status} non-retryable"
            );
        }

        let fixed_errors = [
            ApiError::Unauthorized {
                code: None,
                reason: None,
            },
            ApiError::Forbidden {
                code: None,
                reason: None,
            },
            ApiError::invalid_input("field", "bad"),
        ];
        for err in &fixed_errors {
            assert!(!is_retryable(err, policy));
        }

        let decode_err = serde_json::from_slice::<serde_json::Value>(b"{").err();
        assert!(decode_err.is_some());
        if let Some(err) = decode_err {
            assert!(!is_retryable(&ApiError::Decode(err), policy));
        }
    }

    #[test]
    fn adjust_delay_honours_retry_after_and_respects_budget_exhaustion() {
        let policy = RetryPolicy::default().with_max_retry_after(Duration::from_secs(10));
        let fallback = Duration::from_millis(250);

        let rl_within = ApiError::RateLimited {
            retry_after_secs: Some(4),
        };
        assert_eq!(
            adjust_delay(&rl_within, Some(fallback), policy),
            Some(Duration::from_secs(4))
        );
        // Budget exhausted (`None`) must never be overridden back to `Some`.
        assert_eq!(adjust_delay(&rl_within, None, policy), None);

        let rl_over = ApiError::RateLimited {
            retry_after_secs: Some(11),
        };
        assert_eq!(adjust_delay(&rl_over, Some(fallback), policy), None);

        let rl_none = ApiError::RateLimited {
            retry_after_secs: None,
        };
        assert_eq!(
            adjust_delay(&rl_none, Some(fallback), policy),
            Some(fallback)
        );

        let err_503 = ApiError::HttpStatus {
            status: 503,
            message: String::new(),
        };
        assert_eq!(
            adjust_delay(&err_503, Some(fallback), policy),
            Some(fallback)
        );
        assert_eq!(adjust_delay(&err_503, None, policy), None);
    }
}
