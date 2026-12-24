//! Loopback-only demo media simulator (animated VU meters, active speaker, and PNG Halfblocks video).
//!
//! Strictly gated behind `--ws-url` loopback mode so production calls never touch this module.

mod audio;
mod motion;
mod png;
#[cfg(test)]
mod tests;

use std::{collections::BTreeMap, path::PathBuf, time::Duration};

use kerm_meet_media::{
    AudioDeviceStatus, CameraDeviceStatus, DecodedVideoFrame, VoiceEvent, VoiceState,
};
use kerm_tui::RgbaFrame;
use tokio::{
    sync::{mpsc, watch},
    task::JoinHandle,
    time::{MissedTickBehavior, interval},
};
use tracing::warn;

use self::{
    audio::{build_audio_levels, select_active_speaker},
    motion::crop_animated_frame,
    png::{load_portraits_async, lookup_portrait},
};
use crate::{action::Action, state::AppState};

const DEMO_TICK_INTERVAL: Duration = Duration::from_millis(100);

/// Lightweight participant snapshot synced from `AppState` into the demo media task.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct MockParticipant {
    pub(super) endpoint_id: String,
    pub(super) nick: String,
    pub(super) is_self: bool,
    pub(super) audio_muted: bool,
    pub(super) video_muted: bool,
}

impl MockParticipant {
    pub(super) fn from_state(state: &AppState) -> Vec<Self> {
        state
            .participants
            .iter()
            .map(|p| {
                let media = if p.is_self {
                    state.local_media
                } else {
                    p.media
                };
                Self {
                    endpoint_id: p.endpoint_id.clone(),
                    nick: p.nick.clone(),
                    is_self: p.is_self,
                    audio_muted: media.audio_muted,
                    video_muted: media.video_muted,
                }
            })
            .collect()
    }
}

/// Cancellable handle for the loopback demo media task.
pub(super) struct MockMediaHandle {
    participants_tx: Option<watch::Sender<Vec<MockParticipant>>>,
    task: Option<JoinHandle<()>>,
}

impl MockMediaHandle {
    pub(super) fn spawn(
        voice_generation: u64,
        mock_video_dir: Option<PathBuf>,
        ui_tx: mpsc::Sender<Action>,
    ) -> Self {
        let (participants_tx, participants_rx) = watch::channel(Vec::new());
        let task = tokio::spawn(run_mock_media(
            voice_generation,
            mock_video_dir,
            participants_rx,
            ui_tx,
        ));
        Self {
            participants_tx: Some(participants_tx),
            task: Some(task),
        }
    }

    pub(super) fn sync_participants(&self, next: Vec<MockParticipant>) {
        if let Some(tx) = &self.participants_tx {
            tx.send_if_modified(|current| {
                if *current == next {
                    return false;
                }
                *current = next;
                true
            });
        }
    }

    pub(super) async fn stop(mut self) {
        self.participants_tx.take();
        if let Some(task) = self.task.take() {
            task.abort();
            if let Err(err) = task.await
                && !err.is_cancelled()
            {
                warn!(error = %err, "loopback demo media task exited abnormally");
            }
        }
    }
}

impl Drop for MockMediaHandle {
    fn drop(&mut self) {
        if let Some(task) = self.task.take() {
            task.abort();
        }
    }
}

struct MockMediaRunner {
    voice_generation: u64,
    portraits: BTreeMap<String, RgbaFrame>,
    ui_tx: mpsc::Sender<Action>,
    last_dominant: Option<String>,
    local_cam_active: bool,
}

impl MockMediaRunner {
    async fn send_voice(&self, event: VoiceEvent) -> bool {
        self.ui_tx
            .send(Action::Voice {
                generation: self.voice_generation,
                event,
            })
            .await
            .is_ok()
    }

    async fn emit_initial_ready(&self) -> bool {
        let connected = self
            .send_voice(VoiceEvent::StateChanged(VoiceState::Connected {
                relayed: false,
            }))
            .await;
        connected
            && self
                .send_voice(VoiceEvent::DeviceStatusChanged(AudioDeviceStatus::Ready {
                    input_name: "Demo Mic".to_owned(),
                    output_name: "Demo Speakers".to_owned(),
                }))
                .await
    }

    async fn step(&mut self, participants: &[MockParticipant], tick_idx: u64) -> bool {
        if participants.is_empty() {
            self.last_dominant = None;
            self.local_cam_active = false;
            return true;
        }
        let active_id =
            select_active_speaker(participants, tick_idx).map(|p| p.endpoint_id.as_str());
        if active_id != self.last_dominant.as_deref() {
            self.last_dominant = active_id.map(str::to_owned);
            if let Some(id) = active_id
                && !self
                    .send_voice(VoiceEvent::DominantSpeakerChanged(id.to_owned()))
                    .await
            {
                return false;
            }
        }
        let levels = build_audio_levels(participants, active_id, tick_idx);
        if !self.send_voice(VoiceEvent::LevelsUpdated(levels)).await {
            return false;
        }
        self.emit_remote_video(participants, tick_idx).await
            && self.emit_local_camera(participants, tick_idx).await
    }

    async fn emit_remote_video(&self, participants: &[MockParticipant], tick_idx: u64) -> bool {
        if self.portraits.is_empty() {
            return true;
        }
        for p in participants.iter().filter(|p| !p.is_self && !p.video_muted) {
            if let Some(portrait) = lookup_portrait(&self.portraits, &p.nick) {
                let cropped = crop_animated_frame(portrait, tick_idx);
                let video = to_decoded_frame(&p.endpoint_id, cropped);
                if !self.send_voice(VoiceEvent::VideoFrame(video)).await {
                    return false;
                }
            }
        }
        true
    }

    async fn emit_local_camera(&mut self, participants: &[MockParticipant], tick_idx: u64) -> bool {
        let Some(me) = participants.iter().find(|p| p.is_self && !p.video_muted) else {
            self.local_cam_active = false;
            return true;
        };
        if !self.local_cam_active {
            self.local_cam_active = true;
            let ready = self
                .send_voice(VoiceEvent::CameraStatusChanged(
                    CameraDeviceStatus::Active {
                        name: "Demo Cam".to_owned(),
                    },
                ))
                .await;
            if !ready {
                return false;
            }
        }
        if let Some(portrait) = lookup_portrait(&self.portraits, &me.nick) {
            let cropped = crop_animated_frame(portrait, tick_idx);
            let local = to_decoded_frame(&me.endpoint_id, cropped);
            return self.send_voice(VoiceEvent::LocalVideoFrame(local)).await;
        }
        true
    }
    async fn run_loop(&mut self, mut participants_rx: watch::Receiver<Vec<MockParticipant>>) {
        let mut ticker = interval(DEMO_TICK_INTERVAL);
        ticker.set_missed_tick_behavior(MissedTickBehavior::Skip);
        let mut tick_idx: u64 = 0;
        let mut running = true;
        while running {
            running = tokio::select! {
                changed = participants_rx.changed() => {
                    self.on_participants_changed(changed.is_ok(), &mut participants_rx, tick_idx).await
                }
                _ = ticker.tick() => {
                    let snapshot = participants_rx.borrow().clone();
                    let ok = self.step(&snapshot, tick_idx).await;
                    tick_idx = tick_idx.wrapping_add(1);
                    ok
                }
            };
        }
    }

    async fn on_participants_changed(
        &mut self,
        channel_open: bool,
        participants_rx: &mut watch::Receiver<Vec<MockParticipant>>,
        tick_idx: u64,
    ) -> bool {
        if !channel_open {
            return false;
        }
        let snapshot = participants_rx.borrow_and_update().clone();
        self.step(&snapshot, tick_idx).await
    }
}

fn to_decoded_frame(endpoint_id: &str, frame: RgbaFrame) -> DecodedVideoFrame {
    DecodedVideoFrame {
        endpoint_id: endpoint_id.to_owned(),
        width: frame.width,
        height: frame.height,
        rgba: frame.rgba,
    }
}

async fn run_mock_media(
    voice_generation: u64,
    mock_video_dir: Option<PathBuf>,
    participants_rx: watch::Receiver<Vec<MockParticipant>>,
    ui_tx: mpsc::Sender<Action>,
) {
    let portraits = load_portraits_async(mock_video_dir).await;
    let mut runner = MockMediaRunner {
        voice_generation,
        portraits,
        ui_tx,
        last_dominant: None,
        local_cam_active: false,
    };
    if runner.emit_initial_ready().await {
        runner.run_loop(participants_rx).await;
    }
}
