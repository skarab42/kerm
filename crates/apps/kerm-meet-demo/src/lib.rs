//! Standalone deterministic local RFC 7395 XMPP-over-WebSocket demo server
//! for running one or more `kerm-meet` clients offline over loopback (`127.0.0.1`).

mod protocol;
mod room;
mod server;
mod ws;

pub use server::{MeetDemoConfig, MeetDemoEndpoints, MeetDemoServer};
