//! Realtime Pusher session task handle with graceful WebSocket close shutdown.

use std::time::Duration;

use kerm_chat_rt::RealtimeCommand;
use tokio::{
    sync::{mpsc, oneshot},
    task::JoinHandle,
};

const REALTIME_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(2);

/// Owns the Pusher session task, its event-forwarding task, and its command sender.
///
/// Shutting down or dropping the handle signals the forwarder to stop (dropping `rt_rx` so
/// `kerm_chat_rt::run_session` sends a WebSocket close frame `ws.close(None)` before exiting)
/// and waits up to [`REALTIME_SHUTDOWN_TIMEOUT`] before falling back to task abort.
pub(in crate::runtime) struct RealtimeHandle {
    session: Option<JoinHandle<()>>,
    forwarder: JoinHandle<()>,
    stop_tx: Option<oneshot::Sender<()>>,
    cmd_tx: mpsc::Sender<RealtimeCommand>,
}

impl RealtimeHandle {
    pub(in crate::runtime) const fn new(
        session: JoinHandle<()>,
        forwarder: JoinHandle<()>,
        stop_tx: oneshot::Sender<()>,
        cmd_tx: mpsc::Sender<RealtimeCommand>,
    ) -> Self {
        Self {
            session: Some(session),
            forwarder,
            stop_tx: Some(stop_tx),
            cmd_tx,
        }
    }

    #[cfg(test)]
    pub(in crate::runtime) fn stub(cmd_tx: mpsc::Sender<RealtimeCommand>) -> Self {
        let (stop_tx, stop_rx) = oneshot::channel::<()>();
        let forwarder = tokio::spawn(async move {
            drop(stop_rx.await);
        });
        let session = tokio::spawn(async {});
        Self::new(session, forwarder, stop_tx, cmd_tx)
    }

    pub(in crate::runtime) fn send(&self, cmd: RealtimeCommand) {
        if let Err(err) = self.cmd_tx.try_send(cmd) {
            tracing::warn!(error = %err, "failed to enqueue realtime command");
        }
    }

    /// Interrupts reconnect backoff or immediately probes an active Pusher connection.
    pub(in crate::runtime) fn wake(&self) {
        self.send(RealtimeCommand::Wake);
    }

    /// Gracefully shuts down the realtime session and awaits its WebSocket close handshake up to
    /// [`REALTIME_SHUTDOWN_TIMEOUT`].
    pub(in crate::runtime) async fn shutdown(mut self) {
        drop(self.stop_tx.take());
        if let Some(mut session) = self.session.take()
            && tokio::time::timeout(REALTIME_SHUTDOWN_TIMEOUT, &mut session)
                .await
                .is_err()
        {
            session.abort();
        }
    }
}

impl Drop for RealtimeHandle {
    fn drop(&mut self) {
        drop(self.stop_tx.take());
        let Some(mut session) = self.session.take() else {
            return;
        };
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            handle.spawn(async move {
                if tokio::time::timeout(REALTIME_SHUTDOWN_TIMEOUT, &mut session)
                    .await
                    .is_err()
                {
                    session.abort();
                }
            });
        } else {
            self.forwarder.abort();
            session.abort();
        }
    }
}
