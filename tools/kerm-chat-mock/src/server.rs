//! Lifecycle orchestration for the dual-listener local mock server.

use std::{future::Future, io};

use tokio::{
    net::{TcpListener, TcpStream},
    sync::watch,
    task::JoinHandle,
};
use url::Url;

use crate::{http, store::MockStore, ws};

/// Deterministic bearer token printed by the mock CLI for offline sessions.
pub const DEFAULT_MOCK_TOKEN: &str = "ik_mock_acme_deterministic_token";

/// Configuration for [`ChatMockServer::start`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ChatMockConfig {
    /// Loopback port for the HTTP REST API listener (`0` selects an ephemeral port).
    pub api_port: u16,
    /// Loopback port for the Pusher v7 WebSocket listener (`0` selects an ephemeral port).
    pub ws_port: u16,
}

/// Bound loopback endpoints exposed by a running [`ChatMockServer`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatMockEndpoints {
    /// Base HTTP API URL (`http://127.0.0.1:<port>`).
    pub api_url: Url,
    /// Pusher v7 WebSocket URL (`ws://127.0.0.1:<port>`).
    pub ws_url: Url,
    /// Mock bearer token accepted by the server.
    pub token: String,
}

/// Running dual-listener local mock server (HTTP REST API + Pusher v7 WebSocket).
#[derive(Debug)]
pub struct ChatMockServer {
    endpoints: ChatMockEndpoints,
    shutdown_tx: watch::Sender<bool>,
    http_task: JoinHandle<()>,
    ws_task: JoinHandle<()>,
}

impl ChatMockServer {
    /// Binds both loopback listeners and starts serving the deterministic mock workspace.
    ///
    /// # Errors
    ///
    /// Returns [`io::Error`] if either loopback listener cannot be bound.
    pub async fn start(config: ChatMockConfig) -> io::Result<Self> {
        let http_listener = TcpListener::bind(("127.0.0.1", config.api_port)).await?;
        let ws_listener = TcpListener::bind(("127.0.0.1", config.ws_port)).await?;
        let api_addr = http_listener.local_addr()?;
        let ws_addr = ws_listener.local_addr()?;

        let api_url = Url::parse(&format!("http://{api_addr}"))
            .map_err(|err| io::Error::new(io::ErrorKind::InvalidInput, err))?;
        let ws_url = Url::parse(&format!("ws://{ws_addr}"))
            .map_err(|err| io::Error::new(io::ErrorKind::InvalidInput, err))?;

        let store = MockStore::new_seeded();
        let (shutdown_tx, shutdown_rx) = watch::channel(false);

        let http_store = store.clone();
        let http_task = tokio::spawn(accept_loop(
            http_listener,
            shutdown_rx.clone(),
            "HTTP",
            move |stream, _| {
                let store = http_store.clone();
                async move { http::handle_connection(stream, &store).await }
            },
        ));
        let ws_task = tokio::spawn(accept_loop(
            ws_listener,
            shutdown_rx,
            "WS",
            move |stream, shutdown| {
                let store = store.clone();
                async move { ws::handle_ws_connection(stream, store, shutdown).await }
            },
        ));

        Ok(Self {
            endpoints: ChatMockEndpoints {
                api_url,
                ws_url,
                token: DEFAULT_MOCK_TOKEN.to_owned(),
            },
            shutdown_tx,
            http_task,
            ws_task,
        })
    }

    /// Returns the bound loopback URLs and mock token.
    #[must_use]
    pub const fn endpoints(&self) -> &ChatMockEndpoints {
        &self.endpoints
    }

    /// Signals both listeners to stop and waits for their background tasks to finish.
    pub async fn shutdown(self) {
        if self.shutdown_tx.send(true).is_err() {
            tracing::debug!("chat mock server shutdown receiver already dropped");
        }
        if let Err(err) = self.http_task.await {
            tracing::warn!(error = %err, "chat mock HTTP listener task exited with error");
        }
        if let Err(err) = self.ws_task.await {
            tracing::warn!(error = %err, "chat mock WS listener task exited with error");
        }
    }
}

async fn accept_loop<F, Fut>(
    listener: TcpListener,
    mut shutdown: watch::Receiver<bool>,
    label: &'static str,
    handler: F,
) where
    F: Fn(TcpStream, watch::Receiver<bool>) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = ()> + Send + 'static,
{
    while !*shutdown.borrow() {
        let accepted = tokio::select! {
            biased;
            _ = shutdown.wait_for(|flag| *flag) => return,
            res = listener.accept() => res,
        };
        match accepted {
            Ok((stream, _)) => {
                tokio::spawn(handler(stream, shutdown.clone()));
            }
            Err(err) => {
                tracing::warn!(error = %err, listener = label, "demo accept error");
                return;
            }
        }
    }
}
