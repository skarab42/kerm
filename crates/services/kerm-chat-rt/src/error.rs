//! Typed error definitions for [`crate`].

use kerm_chat_api::ApiError;
use thiserror::Error;

/// Error returned by the kChat Pusher v7 real-time client.
#[derive(Debug, Error)]
pub enum RealtimeError {
    /// Channel authorization against `/broadcasting/auth` failed.
    #[error("channel authorization failed: {0}")]
    Authorization(#[from] ApiError),

    /// WebSocket URL construction failed.
    #[error("invalid WebSocket URL: {0}")]
    InvalidUrl(#[from] url::ParseError),

    /// Underlying WebSocket transport error.
    #[error("WebSocket transport error: {0}")]
    WebSocket(#[from] Box<tokio_tungstenite::tungstenite::Error>),

    /// Pusher v7 wire protocol violation or unexpected handshake frame.
    #[error("Pusher protocol error: {0}")]
    Protocol(String),

    /// JSON serialization or deserialization failed.
    #[error("Pusher JSON codec error: {0}")]
    Json(#[from] serde_json::Error),
}

impl From<tokio_tungstenite::tungstenite::Error> for RealtimeError {
    fn from(error: tokio_tungstenite::tungstenite::Error) -> Self {
        Self::WebSocket(Box::new(error))
    }
}

#[cfg(test)]
mod tests {
    use kerm_chat_api::ApiError;

    use super::RealtimeError;

    #[test]
    fn wraps_api_error() {
        let error = RealtimeError::from(ApiError::invalid_input("socket_id", "must not be empty"));

        assert!(error.to_string().contains("socket_id"));
    }
}
