//! Standalone deterministic local demo server (kChat v4 REST + Pusher v7 WebSocket)
//! for running `kerm-chat` offline against a rich, reproducible workspace.

mod http;
mod routes;
mod seed;
mod server;
mod store;
mod ws;

pub use server::{DEFAULT_DEMO_TOKEN, DemoEndpoints, DemoServer, DemoServerConfig};
