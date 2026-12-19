//! Off-thread `cpal` audio device initialization, hot-swap, and teardown for [`crate::session`].

use std::future::pending;

use tokio::task::JoinHandle;
use tracing::warn;

use crate::{audio::AudioPipeline, types::AudioDeviceStatus};

struct PendingAudioOpen {
    generation: u64,
    task: JoinHandle<AudioPipeline>,
}

/// Owns the active [`AudioPipeline`] and offloads blocking `cpal` open/drop calls off Tokio workers.
pub(super) struct AudioIoState {
    pipeline: Option<AudioPipeline>,
    open_generation: u64,
    pending_open: Option<PendingAudioOpen>,
}

impl AudioIoState {
    /// Opens the initial audio pipeline on a blocking thread so session startup never stalls Tokio.
    pub(super) async fn open_initial(input: Option<String>, output: Option<String>) -> Self {
        let pipeline =
            open_blocking_with(move || AudioPipeline::open(input.as_deref(), output.as_deref()))
                .await;
        Self {
            pipeline: Some(pipeline),
            open_generation: 0,
            pending_open: None,
        }
    }

    /// Replaces the active audio pipeline off-thread without blocking the 20 ms media loop.
    pub(super) fn select_devices(&mut self, input: Option<String>, output: Option<String>) {
        self.spawn_open_with(move || AudioPipeline::open(input.as_deref(), output.as_deref()));
    }

    /// Returns the current audio device status when a pipeline is installed.
    pub(super) fn status(&self) -> Option<&AudioDeviceStatus> {
        self.pipeline.as_ref().map(AudioPipeline::status)
    }

    /// Polls for runtime `cpal` stream failures on the active pipeline.
    pub(super) fn poll_status_change(&mut self) -> Option<AudioDeviceStatus> {
        self.pipeline
            .as_mut()
            .and_then(AudioPipeline::poll_status_change)
    }

    /// Pops one 20 ms mono 48 kHz capture frame when an active pipeline is installed.
    pub(super) fn pop_capture_frame(&self) -> Option<Vec<f32>> {
        self.pipeline
            .as_ref()
            .and_then(AudioPipeline::pop_capture_frame)
    }

    /// Pushes decoded 48 kHz mono samples into the active playback ring buffer.
    pub(super) fn push_playback_samples(&self, samples: &[f32]) {
        if let Some(pipeline) = self.pipeline.as_ref() {
            pipeline.push_playback_samples(samples);
        }
    }

    /// Resolves when a pending off-thread device switch completes; remains pending otherwise.
    pub(super) async fn next_open_completed(&mut self) -> AudioDeviceStatus {
        let Some(pending_open) = self.pending_open.as_mut() else {
            return pending().await;
        };
        let res = (&mut pending_open.task).await;
        let generation = self.pending_open.take().map_or(0, |p| p.generation);
        match res {
            Ok(pipeline) if generation == self.open_generation => {
                let status = pipeline.status().clone();
                self.pipeline = Some(pipeline);
                status
            }
            Ok(stale) => {
                drop_audio_async(stale);
                pending().await
            }
            Err(err) => {
                warn!(error = %err, "audio device open task failed");
                let fallback =
                    AudioPipeline::unavailable("audio device open task failed".to_owned());
                let status = fallback.status().clone();
                self.pipeline = Some(fallback);
                status
            }
        }
    }

    fn spawn_open_with<F>(&mut self, open_fn: F)
    where
        F: FnOnce() -> AudioPipeline + Send + 'static,
    {
        self.open_generation = self.open_generation.wrapping_add(1);
        let old_pipeline = self.pipeline.take();
        if let Some(prev) = self.pending_open.take() {
            drop(tokio::spawn(async move {
                match prev.task.await {
                    Ok(stale) => drop_audio_async(stale),
                    Err(err) => warn!(error = %err, "superseded audio device open task failed"),
                }
            }));
        }
        let task = tokio::task::spawn_blocking(move || {
            drop(old_pipeline);
            open_fn()
        });
        self.pending_open = Some(PendingAudioOpen {
            generation: self.open_generation,
            task,
        });
    }
}

impl Drop for AudioIoState {
    fn drop(&mut self) {
        if let Some(pipeline) = self.pipeline.take() {
            drop_audio_async(pipeline);
        }
    }
}

async fn open_blocking_with<F>(open_fn: F) -> AudioPipeline
where
    F: FnOnce() -> AudioPipeline + Send + 'static,
{
    match tokio::task::spawn_blocking(open_fn).await {
        Ok(pipeline) => pipeline,
        Err(err) => {
            warn!(error = %err, "audio device open task failed");
            AudioPipeline::unavailable("audio device open task failed".to_owned())
        }
    }
}

fn drop_audio_async(pipeline: AudioPipeline) {
    if let Ok(handle) = tokio::runtime::Handle::try_current() {
        drop(handle.spawn_blocking(move || drop(pipeline)));
    }
}

#[cfg(test)]
mod tests {
    use std::{
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        },
        time::Duration,
    };

    use tokio::time::{interval, timeout};

    use super::{AudioIoState, open_blocking_with};
    use crate::{audio::AudioPipeline, types::AudioDeviceStatus};

    async fn count_20ms_ticks_during<F, T>(
        fut: F,
    ) -> Result<(T, usize), tokio::time::error::Elapsed>
    where
        F: Future<Output = T>,
    {
        let ticks = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&ticks);
        let ticker = tokio::spawn(async move {
            let mut tick = interval(Duration::from_millis(20));
            tick.tick().await;
            loop {
                tick.tick().await;
                counter.fetch_add(1, Ordering::Relaxed);
            }
        });
        let output = timeout(Duration::from_secs(2), fut).await;
        ticker.abort();
        output.map(|value| (value, ticks.load(Ordering::Relaxed)))
    }

    #[tokio::test(flavor = "current_thread")]
    async fn blocking_audio_open_and_replace_do_not_starve_20ms_tick()
    -> Result<(), Box<dyn std::error::Error>> {
        let (initial_pipeline, initial_ticks) = count_20ms_ticks_during(open_blocking_with(|| {
            std::thread::sleep(Duration::from_millis(150));
            AudioPipeline::ready_for_test("Init In", "Init Out").0
        }))
        .await?;
        assert!(
            initial_ticks >= 4,
            "20 ms interval starved during initial audio open (ticks={initial_ticks})"
        );

        let mut state = AudioIoState {
            pipeline: Some(initial_pipeline),
            open_generation: 0,
            pending_open: None,
        };
        state.spawn_open_with(|| {
            std::thread::sleep(Duration::from_millis(150));
            AudioPipeline::ready_for_test("New In", "New Out").0
        });
        let (status, replace_ticks) = count_20ms_ticks_during(state.next_open_completed()).await?;
        assert!(
            replace_ticks >= 4,
            "20 ms interval starved during audio device switch (ticks={replace_ticks})"
        );
        assert_eq!(
            status,
            AudioDeviceStatus::Ready {
                input_name: "New In".to_owned(),
                output_name: "New Out".to_owned(),
            }
        );
        Ok(())
    }
}
