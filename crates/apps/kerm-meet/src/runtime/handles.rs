//! Async signaling & voice session task handles with bounded graceful shutdown.

use std::time::Duration;

use kerm_meet_media::{
    LocalCameraPreview, VoiceCommand, VoiceEvent, VoiceSessionConfig, run_voice_session,
};
use kerm_meet_rt::{MeetCommand, MeetSessionConfig, run_session};
use tokio::{sync::mpsc, task::JoinHandle};

use crate::action::Action;

const GRACEFUL_DISCONNECT_TIMEOUT: Duration = Duration::from_millis(500);
const EVENT_CHANNEL_CAPACITY: usize = 64;
const COMMAND_CHANNEL_CAPACITY: usize = 32;

pub(super) struct ManagedHandle<C> {
    pub(super) cmd_tx: mpsc::Sender<C>,
    task: Option<JoinHandle<()>>,
    forwarder: Option<JoinHandle<()>>,
}

impl<C> Drop for ManagedHandle<C> {
    fn drop(&mut self) {
        if let Some(task) = self.task.take() {
            task.abort();
        }
        if let Some(forwarder) = self.forwarder.take() {
            forwarder.abort();
        }
    }
}

impl<C: Send + 'static> ManagedHandle<C> {
    pub(super) fn spawn<E, Fut, F, Map>(ui_tx: mpsc::Sender<Action>, run: F, map_event: Map) -> Self
    where
        E: Send + 'static,
        Fut: Future<Output = ()> + Send + 'static,
        F: FnOnce(mpsc::Sender<E>, mpsc::Receiver<C>) -> Fut,
        Map: Fn(E) -> Action + Send + 'static,
    {
        let (ev_tx, mut ev_rx) = mpsc::channel::<E>(EVENT_CHANNEL_CAPACITY);
        let (cmd_tx, cmd_rx) = mpsc::channel::<C>(COMMAND_CHANNEL_CAPACITY);
        let task = tokio::spawn(run(ev_tx, cmd_rx));

        let forwarder = tokio::spawn(async move {
            while let Some(event) = ev_rx.recv().await {
                if ui_tx.send(map_event(event)).await.is_err() {
                    break;
                }
            }
        });

        Self {
            cmd_tx,
            task: Some(task),
            forwarder: Some(forwarder),
        }
    }

    pub(super) async fn shutdown_gracefully(mut self, stop_cmd: C, label: &'static str) {
        if let Err(err) = self.cmd_tx.try_send(stop_cmd) {
            tracing::debug!(error = %err, session = label, "failed to enqueue graceful shutdown");
        }
        let task = self.task.take();
        let forwarder = self.forwarder.take();
        drop(self);
        if let Some(mut task) = task
            && tokio::time::timeout(GRACEFUL_DISCONNECT_TIMEOUT, &mut task)
                .await
                .is_err()
        {
            task.abort();
        }
        if let Some(forwarder) = forwarder {
            forwarder.abort();
        }
    }
}

pub(super) type SessionHandle = ManagedHandle<MeetCommand>;
pub(super) type VoiceHandle = ManagedHandle<VoiceCommand>;

pub(super) fn spawn_session_handle(
    session_cfg: MeetSessionConfig,
    generation: u64,
    ui_tx: mpsc::Sender<Action>,
) -> SessionHandle {
    ManagedHandle::spawn(
        ui_tx,
        move |ev_tx, cmd_rx| run_session(session_cfg, ev_tx, cmd_rx),
        move |event| Action::Meet { generation, event },
    )
}

pub(super) fn spawn_voice_handle(
    voice_cfg: VoiceSessionConfig,
    generation: u64,
    ui_tx: mpsc::Sender<Action>,
) -> VoiceHandle {
    ManagedHandle::spawn(
        ui_tx,
        move |ev_tx, cmd_rx| run_voice_session(voice_cfg, ev_tx, cmd_rx),
        move |event| Action::Voice { generation, event },
    )
}

pub(super) async fn disconnect_gracefully(handle: SessionHandle) {
    handle
        .shutdown_gracefully(MeetCommand::Disconnect, "meet session")
        .await;
}

pub(super) async fn stop_voice_gracefully(handle: VoiceHandle) {
    handle
        .shutdown_gracefully(VoiceCommand::Stop, "voice engine")
        .await;
}

/// Handle for a solo local webcam preview running before `WebRTC` media starts.
pub(super) struct LocalPreviewHandle {
    preview: Option<LocalPreviewInner>,
    forwarder: Option<JoinHandle<()>>,
}

impl Drop for LocalPreviewHandle {
    fn drop(&mut self) {
        if let Some(forwarder) = self.forwarder.take() {
            forwarder.abort();
        }
    }
}

#[cfg(test)]
struct AbortOnDrop(JoinHandle<()>);

#[cfg(test)]
impl AbortOnDrop {
    fn abort(self) {
        self.0.abort();
    }
}

#[cfg(test)]
impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

enum LocalPreviewInner {
    Real(LocalCameraPreview),
    #[cfg(test)]
    Fake(AbortOnDrop),
}

fn spawn_voice_forwarder(
    mut ev_rx: mpsc::Receiver<VoiceEvent>,
    generation: u64,
    ui_tx: mpsc::Sender<Action>,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        while let Some(event) = ev_rx.recv().await {
            if ui_tx
                .send(Action::Voice { generation, event })
                .await
                .is_err()
            {
                break;
            }
        }
    })
}

impl LocalPreviewHandle {
    pub(super) fn spawn(
        preferred_device: Option<String>,
        generation: u64,
        ui_tx: mpsc::Sender<Action>,
    ) -> Self {
        let (ev_tx, ev_rx) = mpsc::channel::<VoiceEvent>(EVENT_CHANNEL_CAPACITY);
        let preview = LocalPreviewInner::Real(LocalCameraPreview::start(preferred_device, ev_tx));
        let forwarder = spawn_voice_forwarder(ev_rx, generation, ui_tx);
        Self {
            preview: Some(preview),
            forwarder: Some(forwarder),
        }
    }

    #[cfg(test)]
    pub(super) fn spawn_fake(
        preferred_device: Option<String>,
        generation: u64,
        ui_tx: mpsc::Sender<Action>,
    ) -> Self {
        let (ev_tx, ev_rx) = mpsc::channel::<VoiceEvent>(EVENT_CHANNEL_CAPACITY);
        let name = preferred_device.unwrap_or_else(|| "Fake Camera".to_owned());
        let task = tokio::spawn(async move {
            if ev_tx
                .send(VoiceEvent::CameraStatusChanged(
                    kerm_meet_media::CameraDeviceStatus::Active { name },
                ))
                .await
                .is_ok()
            {
                std::future::pending::<()>().await;
            }
        });
        let forwarder = spawn_voice_forwarder(ev_rx, generation, ui_tx);
        Self {
            preview: Some(LocalPreviewInner::Fake(AbortOnDrop(task))),
            forwarder: Some(forwarder),
        }
    }

    pub(super) async fn stop(mut self) {
        if let Some(forwarder) = self.forwarder.take() {
            forwarder.abort();
        }
        match self.preview.take() {
            Some(LocalPreviewInner::Real(preview)) => preview.stop().await,
            #[cfg(test)]
            Some(LocalPreviewInner::Fake(task)) => task.abort(),
            None => {}
        }
    }
}

#[cfg(test)]
pub(super) fn spawn_fake_session_handle(
    generation: u64,
    ui_tx: mpsc::Sender<Action>,
) -> SessionHandle {
    ManagedHandle::spawn(
        ui_tx,
        |_ev_tx, mut cmd_rx| async move {
            while let Some(cmd) = cmd_rx.recv().await {
                if matches!(cmd, MeetCommand::Disconnect) {
                    break;
                }
            }
        },
        move |event| Action::Meet { generation, event },
    )
}

#[cfg(test)]
pub(super) fn spawn_fake_voice_handle(generation: u64, ui_tx: mpsc::Sender<Action>) -> VoiceHandle {
    ManagedHandle::spawn(
        ui_tx,
        |_ev_tx, mut cmd_rx| async move {
            while let Some(cmd) = cmd_rx.recv().await {
                if matches!(cmd, VoiceCommand::Stop) {
                    break;
                }
            }
        },
        move |event| Action::Voice { generation, event },
    )
}

#[cfg(test)]
mod tests {
    use std::{sync::Arc, time::Duration};

    use tokio::sync::{Notify, mpsc};

    use super::*;

    struct NotifyOnDrop(Arc<Notify>);

    impl Drop for NotifyOnDrop {
        fn drop(&mut self) {
            self.0.notify_one();
        }
    }

    #[tokio::test]
    async fn dropping_managed_handle_aborts_pending_task_and_forwarder() {
        let (ui_tx, mut ui_rx) = mpsc::channel::<Action>(8);
        let dropped = Arc::new(Notify::new());
        let dropped_bg = Arc::clone(&dropped);

        let handle = ManagedHandle::<()>::spawn(
            ui_tx,
            |_ev_tx: mpsc::Sender<()>, _cmd_rx| async move {
                let _guard = NotifyOnDrop(dropped_bg);
                std::future::pending::<()>().await;
            },
            |()| Action::Tick,
        );

        // Let the spawned tasks start running before dropping the handle.
        tokio::task::yield_now().await;
        drop(handle);

        // Inner task must be aborted (its drop guard fires even though it ignores `cmd_rx` closure).
        assert!(
            tokio::time::timeout(Duration::from_secs(1), dropped.notified())
                .await
                .is_ok(),
            "dropping ManagedHandle must abort the inner task"
        );
        // Forwarder must also be aborted, closing `ui_rx`.
        assert!(
            tokio::time::timeout(Duration::from_secs(1), ui_rx.recv())
                .await
                .is_ok_and(|msg| msg.is_none()),
            "dropping ManagedHandle must abort the forwarder task"
        );
    }
}
