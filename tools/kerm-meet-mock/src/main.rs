//! `kerm-meet-mock` CLI binary entry point.

use clap::Parser;
use color_eyre::Result;
use kerm_meet_mock::{MeetMockConfig, MeetMockServer};
use tracing_subscriber::EnvFilter;

/// Local in-memory RFC 7395 XMPP-over-WebSocket mock server for `kerm-meet`.
#[derive(Debug, Parser)]
#[command(name = "kerm-meet-mock", version, about)]
struct Cli {
    /// Loopback TCP port for the RFC 7395 XMPP WebSocket server (`0` chooses an ephemeral port).
    #[arg(long, default_value_t = 0)]
    ws_port: u16,

    /// Disable pre-seeded virtual room participants and welcome messages.
    #[arg(long, default_value_t = false)]
    no_seed_peers: bool,
}

#[tokio::main]
async fn main() -> Result<()> {
    color_eyre::install()?;
    let env_filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::fmt()
        .with_env_filter(env_filter)
        .with_writer(std::io::stderr)
        .init();

    let args = Cli::parse();
    let server = MeetMockServer::start(MeetMockConfig {
        ws_port: args.ws_port,
        seed_peers: !args.no_seed_peers,
    })
    .await?;

    println!("KERM_MEET_WS_URL={}", server.endpoints().ws_url);
    tokio::signal::ctrl_c().await?;
    server.shutdown().await;
    Ok(())
}
