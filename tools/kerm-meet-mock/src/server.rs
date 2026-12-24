//! Lifecycle management for the loopback RFC 7395 XMPP-over-WebSocket mock server.

use std::io;

use tokio::{net::TcpListener, sync::watch, task::JoinHandle};
use url::Url;

use crate::{room::RoomBroker, ws};

/// Configuration for [`MeetMockServer::start`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MeetMockConfig {
    /// Loopback TCP port for the XMPP WebSocket listener (`0` picks an ephemeral port).
    pub ws_port: u16,
    /// When `true` (default), newly created rooms include deterministic virtual peers and chat.
    pub seed_peers: bool,
}

impl MeetMockConfig {
    /// Default configuration binding an ephemeral loopback port with deterministic virtual peers.
    pub const DEFAULT: Self = Self {
        ws_port: 0,
        seed_peers: true,
    };
}

impl Default for MeetMockConfig {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Bound loopback endpoints exposed by a running [`MeetMockServer`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MeetMockEndpoints {
    /// Loopback RFC 7395 XMPP-over-WebSocket URL (`ws://127.0.0.1:<port>/xmpp-websocket`).
    pub ws_url: Url,
}

/// Running standalone loopback XMPP-over-WebSocket mock server for `kerm-meet`.
#[derive(Debug)]
pub struct MeetMockServer {
    endpoints: MeetMockEndpoints,
    shutdown_tx: watch::Sender<bool>,
    accept_task: JoinHandle<()>,
}

impl MeetMockServer {
    /// Binds strictly to `127.0.0.1` and begins accepting RFC 7395 XMPP WebSocket clients.
    ///
    /// # Errors
    ///
    /// Returns [`io::Error`] if the loopback listener cannot be bound.
    pub async fn start(config: MeetMockConfig) -> io::Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", config.ws_port)).await?;
        let local_addr = listener.local_addr()?;
        let ws_url = Url::parse(&format!("ws://{local_addr}/xmpp-websocket"))
            .map_err(|err| io::Error::new(io::ErrorKind::InvalidInput, err))?;

        let broker = RoomBroker::new(config.seed_peers);
        let (shutdown_tx, shutdown_rx) = watch::channel(false);
        let accept_task = tokio::spawn(run_accept_loop(listener, broker, shutdown_rx));

        Ok(Self {
            endpoints: MeetMockEndpoints { ws_url },
            shutdown_tx,
            accept_task,
        })
    }

    /// Returns the bound loopback WebSocket endpoint URL.
    #[must_use]
    pub const fn endpoints(&self) -> &MeetMockEndpoints {
        &self.endpoints
    }

    /// Signals the listener and active client connections to close cleanly.
    pub async fn shutdown(self) {
        tracing::debug!(ws_url = %self.endpoints.ws_url, "stopping kerm-meet-mock server");
        match self.shutdown_tx.send(true) {
            Ok(()) => {}
            Err(err) => tracing::debug!(error = %err, "meet mock shutdown receiver dropped"),
        }
        match self.accept_task.await {
            Ok(()) => {}
            Err(err) => tracing::warn!(error = %err, "meet mock accept task failed"),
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
