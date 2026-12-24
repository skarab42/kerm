//! `kerm-chat-mock` CLI binary entry point.

use clap::Parser;
use color_eyre::Result;
use kerm_chat_mock::{ChatMockConfig, ChatMockServer};
use tracing_subscriber::EnvFilter;

/// Local in-memory kChat v4 REST and Pusher v7 mock server for `kerm-chat`.
#[derive(Debug, Parser)]
#[command(name = "kerm-chat-mock", version, about)]
struct Cli {
    /// Loopback TCP port for the HTTP REST API (`0` chooses an ephemeral port).
    #[arg(long, default_value_t = 0)]
    api_port: u16,

    /// Loopback TCP port for the Pusher v7 WebSocket server (`0` chooses an ephemeral port).
    #[arg(long, default_value_t = 0)]
    ws_port: u16,
}

#[tokio::main]
async fn main() -> Result<()> {
    color_eyre::install()?;
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .init();

    let cli = Cli::parse();
    let config = ChatMockConfig {
        api_port: cli.api_port,
        ws_port: cli.ws_port,
    };
    let server = ChatMockServer::start(config).await?;
    let endpoints = server.endpoints();
    println!("KERM_CHAT_API_URL={}", endpoints.api_url);
    println!("KERM_CHAT_WS_URL={}", endpoints.ws_url);
    println!("KERM_API_TOKEN={}", endpoints.token);

    tokio::signal::ctrl_c().await?;
    server.shutdown().await;
    Ok(())
}
