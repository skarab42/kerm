//! Local in-memory RFC 7395 XMPP-over-WebSocket mock server
//! for offline development, E2E TUI testing, and studio captures over loopback (`127.0.0.1`).

mod protocol;
mod room;
mod server;
mod ws;

pub use server::{MeetMockConfig, MeetMockEndpoints, MeetMockServer};
