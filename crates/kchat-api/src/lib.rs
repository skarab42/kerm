//! Pure HTTP client and domain types for the Infomaniak kChat API.

pub mod auth;
pub mod client;
pub mod error;
pub mod hosts;
pub mod models;
pub mod quirks;
pub mod validation;

pub use auth::BearerToken;
pub use client::{ChannelPostsQuery, KchatClient, ThreadPostsQuery};
pub use error::ApiError;
pub use hosts::HostResolver;
pub use url::Url;
pub use validation::Subdomain;
