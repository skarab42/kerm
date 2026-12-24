//! Lifecycle management for the loopback RFC 7395 XMPP-over-WebSocket demo server.

use std::io;

use tokio::{net::TcpListener, sync::watch, task::JoinHandle};
use url::Url;

use crate::{room::RoomBroker, ws};

/// Configuration for [`MeetDemoServer::start`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MeetDemoConfig {
    /// Loopback TCP port for the XMPP WebSocket listener (`0` picks an ephemeral port).
    pub ws_port: u16,
    /// When `true` (default), newly created rooms include deterministic virtual peers and chat.
    pub seed_peers: bool,
}

impl MeetDemoConfig {
    /// Default configuration binding an ephemeral loopback port with deterministic virtual peers.
    pub const DEFAULT: Self = Self {
        ws_port: 0,
        seed_peers: true,
    };
}

impl Default for MeetDemoConfig {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Bound loopback endpoints exposed by a running [`MeetDemoServer`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MeetDemoEndpoints {
    /// Loopback RFC 7395 XMPP-over-WebSocket URL (`ws://127.0.0.1:<port>/xmpp-websocket`).
    pub ws_url: Url,
}

/// Running standalone loopback XMPP-over-WebSocket server for `kerm-meet`.
#[derive(Debug)]
pub struct MeetDemoServer {
    endpoints: MeetDemoEndpoints,
    shutdown_tx: watch::Sender<bool>,
    accept_task: JoinHandle<()>,
}

impl MeetDemoServer {
    /// Binds strictly to `127.0.0.1` and begins accepting RFC 7395 XMPP WebSocket clients.
    ///
    /// # Errors
    ///
    /// Returns [`io::Error`] if the loopback listener cannot be bound.
    pub async fn start(config: MeetDemoConfig) -> io::Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", config.ws_port)).await?;
        let local_addr = listener.local_addr()?;
        let ws_url = Url::parse(&format!("ws://{local_addr}/xmpp-websocket"))
            .map_err(|err| io::Error::new(io::ErrorKind::InvalidInput, err))?;

        let broker = RoomBroker::new(config.seed_peers);
        let (shutdown_tx, shutdown_rx) = watch::channel(false);
        let accept_task = tokio::spawn(run_accept_loop(listener, broker, shutdown_rx));

        Ok(Self {
            endpoints: MeetDemoEndpoints { ws_url },
            shutdown_tx,
            accept_task,
        })
    }

    /// Returns the bound loopback WebSocket endpoint URL.
    #[must_use]
    pub const fn endpoints(&self) -> &MeetDemoEndpoints {
        &self.endpoints
    }

    /// Signals the listener and active client connections to close cleanly.
    pub async fn shutdown(self) {
        tracing::debug!(ws_url = %self.endpoints.ws_url, "stopping kerm-meet-demo server");
        match self.shutdown_tx.send(true) {
            Ok(()) => {}
            Err(err) => tracing::debug!(error = %err, "meet demo shutdown receiver dropped"),
        }
        match self.accept_task.await {
            Ok(()) => {}
            Err(err) => tracing::warn!(error = %err, "meet demo accept task failed"),
        }
    }
}

async fn run_accept_loop(
    listener: TcpListener,
    broker: RoomBroker,
    mut shutdown: watch::Receiver<bool>,
) {
    loop {
        let accepted = tokio::select! {
            biased;
            res = shutdown.changed() => {
                if res.is_err() || *shutdown.borrow() {
                    return;
                }
                continue;
            }
            res = listener.accept() => res,
        };
        match accepted {
            Ok((stream, _)) => {
                let conn_broker = broker.clone();
                let conn_shutdown = shutdown.clone();
                tokio::spawn(async move {
                    ws::handle_connection(stream, conn_broker, conn_shutdown).await;
                });
            }
            Err(err) => {
                tracing::warn!(error = %err, "meet demo TCP accept failed");
                return;
            }
        }
    }
}
