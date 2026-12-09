//! Async signaling & voice session task handles with bounded graceful shutdown.

use std::time::Duration;

use kerm_meet_media::{VoiceCommand, VoiceEvent, VoiceSessionConfig, run_voice_session};
use kerm_meet_rt::{MeetCommand, MeetEvent, MeetSessionConfig, run_session};
use tokio::{sync::mpsc, task::JoinHandle};

use crate::action::Action;

const GRACEFUL_DISCONNECT_TIMEOUT: Duration = Duration::from_millis(500);

pub(super) struct SessionHandle {
    session: JoinHandle<()>,
    forwarder: JoinHandle<()>,
    pub(super) cmd_tx: mpsc::Sender<MeetCommand>,
}

pub(super) struct VoiceHandle {
    session: JoinHandle<()>,
    forwarder: JoinHandle<()>,
    pub(super) cmd_tx: mpsc::Sender<VoiceCommand>,
}

pub(super) fn spawn_session_handle(
    session_cfg: MeetSessionConfig,
    generation: u64,
    ui_tx: mpsc::Sender<Action>,
) -> SessionHandle {
    let (ev_tx, mut ev_rx) = mpsc::channel::<MeetEvent>(64);
    let (cmd_tx, cmd_rx) = mpsc::channel::<MeetCommand>(32);
    let session = tokio::spawn(run_session(session_cfg, ev_tx, cmd_rx));

    let forwarder = tokio::spawn(async move {
        while let Some(event) = ev_rx.recv().await {
            if ui_tx
                .send(Action::Meet { generation, event })
                .await
                .is_err()
            {
                break;
            }
        }
    });

    SessionHandle {
        session,
        forwarder,
        cmd_tx,
    }
}

pub(super) fn spawn_voice_handle(
    voice_cfg: VoiceSessionConfig,
    generation: u64,
    ui_tx: mpsc::Sender<Action>,
) -> VoiceHandle {
    let (ev_tx, mut ev_rx) = mpsc::channel::<VoiceEvent>(64);
    let (cmd_tx, cmd_rx) = mpsc::channel::<VoiceCommand>(32);
    let session = tokio::spawn(run_voice_session(voice_cfg, ev_tx, cmd_rx));

    let forwarder = tokio::spawn(async move {
        while let Some(event) = ev_rx.recv().await {
            if ui_tx
                .send(Action::Voice { generation, event })
                .await
                .is_err()
            {
                break;
            }
        }
    });

    VoiceHandle {
        session,
        forwarder,
        cmd_tx,
    }
}

pub(super) async fn disconnect_gracefully(handle: SessionHandle) {
    let SessionHandle {
        mut session,
        forwarder,
        cmd_tx,
    } = handle;
    if let Err(err) = cmd_tx.try_send(MeetCommand::Disconnect) {
        tracing::debug!(error = %err, "failed to enqueue graceful Meet disconnect");
    }
    drop(cmd_tx);
    if tokio::time::timeout(GRACEFUL_DISCONNECT_TIMEOUT, &mut session)
        .await
        .is_err()
    {
        session.abort();
    }
    forwarder.abort();
}

pub(super) async fn stop_voice_gracefully(handle: VoiceHandle) {
    let VoiceHandle {
        mut session,
        forwarder,
        cmd_tx,
    } = handle;
    if let Err(err) = cmd_tx.try_send(VoiceCommand::Stop) {
        tracing::debug!(error = %err, "failed to enqueue graceful voice stop");
    }
    drop(cmd_tx);
    if tokio::time::timeout(GRACEFUL_DISCONNECT_TIMEOUT, &mut session)
        .await
        .is_err()
    {
        session.abort();
    }
    forwarder.abort();
}
