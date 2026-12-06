//! Typed error definitions for [`crate`].

use kchat_api::ApiError;
use thiserror::Error;

/// Error returned by the kChat Pusher v7 real-time client.
#[derive(Debug, Error)]
pub enum RealtimeError {
    /// Channel authorization against `/broadcasting/auth` failed.
    #[error("channel authorization failed: {0}")]
    Authorization(#[from] ApiError),
}

#[cfg(test)]
mod tests {
    use kchat_api::ApiError;

    use super::RealtimeError;

    #[test]
    fn wraps_api_error() {
        let error = RealtimeError::from(ApiError::InvalidInput {
            field: "socket_id",
            reason: "must not be empty".to_owned(),
        });

        assert!(error.to_string().contains("socket_id"));
    }
}
