//! Shared authentication, secret storage, configuration, and HTTP primitives for the `kerm` suite.

pub mod auth;
pub mod config;
pub mod error;
pub mod fs_security;
pub mod http;
pub mod secrets;

pub use auth::BearerToken;
pub use config::{AuthBackend, AuthConfig, KermPaths, UiConfig, shorten_path_display};
pub use error::CoreError;
pub use http::{
    ApiEnvelope, ApiEnvelopeError, build_http_client, http_client_builder, parse_retry_after,
};
pub use secrets::{
    ENV_TOKEN_GLOBAL, ENV_TOKEN_LEGACY, SecretStore, TokenScope, service_token_env_var,
};
