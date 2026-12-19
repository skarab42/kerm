//! `kerm-meet-demo` CLI binary entry point.

use clap::Parser;
use color_eyre::Result;
use kerm_meet_demo::{MeetDemoConfig, MeetDemoServer};
use tracing_subscriber::EnvFilter;

/// Standalone deterministic local XMPP-over-WebSocket demo server for `kerm-meet`.
#[derive(Debug, Parser)]
#[command(name = "kerm-meet-demo", version, about)]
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
    let server = MeetDemoServer::start(MeetDemoConfig {
        ws_port: args.ws_port,
        seed_peers: !args.no_seed_peers,
    })
    .await?;

    println!("KERM_MEET_WS_URL={}", server.endpoints().ws_url);
    tokio::signal::ctrl_c().await?;
    server.shutdown().await;
    Ok(())
}
