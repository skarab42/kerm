//! Shared authentication, secret storage, configuration, HTTP, and TLS primitives for the `kerm` suite.

pub mod auth;
pub mod config;
pub mod error;
pub mod fs_security;
pub mod http;
pub mod loopback;
pub mod meet_handoff;
pub mod secrets;
pub mod tls;
pub mod update;

pub use auth::BearerToken;
pub use config::{
    AuthBackend, AuthConfig, ENV_CACHE_DIR, ENV_CONFIG_DIR, ENV_DATA_DIR, ENV_NO_UPDATE_CHECK,
    KermPaths, SECTION_AUTH, SECTION_UI, UiConfig, UpdateCheckFrequency, env_disable_update_check,
    is_persistable_slash_command, merge_toml_section, parse_toml_section, replace_toml_subsection,
    write_toml_section,
};
pub use error::CoreError;
pub use fs_security::log_filename;
pub use http::{
    ApiEnvelopeError, BoundedBodyError, build_http_client, http_client_builder, parse_retry_after,
    read_response_body_bounded,
};
pub use loopback::{LoopbackUrlError, parse_loopback_url};
pub use meet_handoff::{
    ENV_MEET_JWT, MAX_MEET_DISPLAY_NAME_LEN, MEET_ARG_FROM_CHAT, MEET_ARG_NICK, MEET_ARG_SUBJECT,
    MEET_FLAG_FROM_CHAT, MEET_FLAG_NICK, MEET_FLAG_SUBJECT, MeetDisplayNameError,
    normalize_meet_display_name, parse_meeting_code, validate_meet_display_name,
};
pub use secrets::{
    CREDENTIAL_ENV_VARS, ClearTokenReport, ENV_TOKEN_GLOBAL, ENV_TOKEN_LEGACY, SecretStore,
    TokenScope, service_token_env_var, strip_credential_env_vars,
};
pub use tls::{default_crypto_provider, ensure_rustls_provider};
pub use update::{
    CliUpdateResult, InstallOrigin, PendingChangelog, ReleaseInfo, ReleasePayload,
    UpdateCheckOutcome, UpdateCheckResult, UpdateError, UpdateEvent, UpdateState,
};
