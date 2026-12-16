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
    task: JoinHandle<()>,
    forwarder: JoinHandle<()>,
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
            task,
            forwarder,
        }
    }

    pub(super) async fn shutdown_gracefully(self, stop_cmd: C, label: &'static str) {
        let Self {
            cmd_tx,
            mut task,
            forwarder,
        } = self;
        if let Err(err) = cmd_tx.try_send(stop_cmd) {
            tracing::debug!(error = %err, session = label, "failed to enqueue graceful shutdown");
        }
        drop(cmd_tx);
        if tokio::time::timeout(GRACEFUL_DISCONNECT_TIMEOUT, &mut task)
            .await
            .is_err()
        {
            task.abort();
        }
        forwarder.abort();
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
    preview: LocalPreviewInner,
    forwarder: JoinHandle<()>,
}

enum LocalPreviewInner {
    Real(LocalCameraPreview),
    #[cfg(test)]
    Fake(JoinHandle<()>),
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
        Self { preview, forwarder }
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
            preview: LocalPreviewInner::Fake(task),
            forwarder,
        }
    }

    pub(super) async fn stop(self) {
        self.forwarder.abort();
        match self.preview {
            LocalPreviewInner::Real(preview) => preview.stop().await,
            #[cfg(test)]
            LocalPreviewInner::Fake(task) => task.abort(),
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
