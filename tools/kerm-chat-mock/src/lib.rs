//! Local in-memory kChat v4 REST and Pusher v7 WebSocket mock server
//! for offline development, E2E TUI testing, and studio captures.

mod http;
mod routes;
mod seed;
mod server;
mod store;
mod ws;

pub use server::{ChatMockConfig, ChatMockEndpoints, ChatMockServer, DEFAULT_MOCK_TOKEN};
