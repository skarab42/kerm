//! Native terminal progress bar (`OSC 9;4`) encoding, stdout emission, guaranteed teardown
//! reset, and RAII reference-counted indeterminate progress tracking.

use std::{
    fmt,
    io::{self, Write, stdout},
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
};

use crate::notify::wrap_tmux_passthrough;

static TERMINAL_PROGRESS_ACTIVE: AtomicBool = AtomicBool::new(false);
static TERMINAL_PROGRESS_IN_TMUX: AtomicBool = AtomicBool::new(false);

/// Native terminal progress indicator state for the `OSC 9;4` protocol (Windows Terminal,
/// Ghostty, `WezTerm`, `ConEmu`, and compatible terminals).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerminalProgress {
    /// Hide / clear any active terminal progress bar (`OSC 9;4;0`).
    Hidden,
    /// Determinate progress percentage clamped to `0..=100` (`OSC 9;4;1;<pct>`).
    Normal(u8),
    /// Error progress indicator with optional percentage clamped to `0..=100` (`OSC 9;4;2[;<pct>]`).
    Error(Option<u8>),
    /// Indeterminate / busy pulsing progress bar (`OSC 9;4;3`).
    Indeterminate,
    /// Paused progress indicator with optional percentage clamped to `0..=100` (`OSC 9;4;4[;<pct>]`).
    Paused(Option<u8>),
}

/// Encodes a [`TerminalProgress`] state into an `OSC 9;4` escape sequence (`\x1b]9;4;...\x07`),
/// wrapped in a `tmux` DCS passthrough envelope when `in_tmux` is `true`.
#[must_use]
pub fn encode_osc9_progress(progress: TerminalProgress, in_tmux: bool) -> String {
    let raw = match progress {
        TerminalProgress::Hidden => "\x1b]9;4;0\x07".to_owned(),
        TerminalProgress::Normal(pct) => format!("\x1b]9;4;1;{}\x07", pct.min(100)),
        TerminalProgress::Error(Some(pct)) => format!("\x1b]9;4;2;{}\x07", pct.min(100)),
        TerminalProgress::Error(None) => "\x1b]9;4;2\x07".to_owned(),
        TerminalProgress::Indeterminate => "\x1b]9;4;3\x07".to_owned(),
        TerminalProgress::Paused(Some(pct)) => format!("\x1b]9;4;4;{}\x07", pct.min(100)),
        TerminalProgress::Paused(None) => "\x1b]9;4;4\x07".to_owned(),
    };
    wrap_tmux_passthrough(&raw, in_tmux)
}

/// Emits an `OSC 9;4` terminal progress update to `stdout` and updates global teardown state.
///
/// I/O errors are logged via `tracing::debug!` and never panic.
pub fn set_terminal_progress(progress: TerminalProgress, in_tmux: bool) {
    let _ = set_terminal_progress_with(
        progress,
        in_tmux,
        &TERMINAL_PROGRESS_ACTIVE,
        &TERMINAL_PROGRESS_IN_TMUX,
        write_stdout_progress,
    );
}

/// Clears the terminal progress bar (`OSC 9;4;0`) only if a non-hidden progress state was
/// previously emitted since startup or the last reset.
///
/// Called automatically during terminal teardown (`Drop`, UI-thread panic hook, and `suspend`).
pub fn reset_terminal_progress_if_active() {
    let _ = reset_terminal_progress_if_active_with(
        &TERMINAL_PROGRESS_ACTIVE,
        &TERMINAL_PROGRESS_IN_TMUX,
        write_stdout_progress,
    );
}

pub(super) fn set_terminal_progress_with(
    progress: TerminalProgress,
    in_tmux: bool,
    active: &AtomicBool,
    in_tmux_flag: &AtomicBool,
    emit: impl FnOnce(&str) -> io::Result<()>,
) -> bool {
    let seq = encode_osc9_progress(progress, in_tmux);
    if let Err(err) = emit(&seq) {
        tracing::debug!(error = %err, "failed to write OSC 9;4 terminal progress sequence");
        return false;
    }
    if progress == TerminalProgress::Hidden {
        active.store(false, Ordering::Release);
    } else {
        in_tmux_flag.store(in_tmux, Ordering::Release);
        active.store(true, Ordering::Release);
    }
    true
}

pub(super) fn reset_terminal_progress_if_active_with(
    active: &AtomicBool,
    in_tmux_flag: &AtomicBool,
    emit: impl FnOnce(&str) -> io::Result<()>,
) -> bool {
    if !active.swap(false, Ordering::AcqRel) {
        return false;
    }
    let in_tmux = in_tmux_flag.load(Ordering::Acquire);
    let seq = encode_osc9_progress(TerminalProgress::Hidden, in_tmux);
    if let Err(err) = emit(&seq) {
        tracing::debug!(error = %err, "failed to reset OSC 9;4 terminal progress");
    }
    true
}

fn write_stdout_progress(sequence: &str) -> io::Result<()> {
    let mut out = stdout().lock();
    out.write_all(sequence.as_bytes())?;
    out.flush()
}

#[cfg(test)]
type ProgressEmitter = dyn Fn(TerminalProgress) + Send + Sync;

enum Emitter {
    Stdout {
        in_tmux: bool,
    },
    Disabled,
    #[cfg(test)]
    Custom(Arc<ProgressEmitter>),
}

impl fmt::Debug for Emitter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Stdout { in_tmux } => f.debug_struct("Stdout").field("in_tmux", in_tmux).finish(),
            Self::Disabled => f.write_str("Disabled"),
            #[cfg(test)]
            Self::Custom(_) => f.write_str("Custom(..)"),
        }
    }
}

impl Emitter {
    fn emit(&self, progress: TerminalProgress) {
        match self {
            Self::Stdout { in_tmux } => set_terminal_progress(progress, *in_tmux),
            Self::Disabled => {}
            #[cfg(test)]
            Self::Custom(callback) => callback(progress),
        }
    }
}

#[derive(Debug)]
struct ProgressTrackerState {
    active: usize,
    emitter: Emitter,
}

/// Thread-safe, reference-counted tracker for concurrent indeterminate terminal progress
/// operations (`OSC 9;4`).
///
/// Transitions from `0 -> 1` active operations emit [`TerminalProgress::Indeterminate`];
/// transitions from `1 -> 0` emit [`TerminalProgress::Hidden`].
#[derive(Debug, Clone)]
pub struct ProgressTracker {
    state: Arc<Mutex<ProgressTrackerState>>,
}

impl ProgressTracker {
    /// Creates a new tracker that emits `OSC 9;4` progress updates to `stdout`.
    #[must_use]
    pub fn new(in_tmux: bool) -> Self {
        Self::from_emitter(Emitter::Stdout { in_tmux })
    }

    /// Creates a disabled tracker that counts active guards without emitting escape sequences.
    ///
    /// Useful in headless or fake-I/O test harnesses where writing to `stdout` is undesirable.
    #[must_use]
    pub fn disabled() -> Self {
        Self::from_emitter(Emitter::Disabled)
    }

    #[cfg(test)]
    pub(super) fn with_emitter(emit: impl Fn(TerminalProgress) + Send + Sync + 'static) -> Self {
        Self::from_emitter(Emitter::Custom(Arc::new(emit)))
    }

    fn from_emitter(emitter: Emitter) -> Self {
        Self {
            state: Arc::new(Mutex::new(ProgressTrackerState { active: 0, emitter })),
        }
    }

    /// Starts an indeterminate progress operation and returns an RAII [`ProgressGuard`].
    ///
    /// Emits [`TerminalProgress::Indeterminate`] when the active count transitions `0 -> 1`.
    /// Dropping the returned guard decrements the count and emits [`TerminalProgress::Hidden`]
    /// on the `1 -> 0` transition.
    #[must_use = "dropping the guard immediately clears the progress indicator"]
    pub fn begin_indeterminate(&self) -> ProgressGuard {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let prev = state.active;
        state.active = prev.saturating_add(1);
        if prev == 0 {
            state.emitter.emit(TerminalProgress::Indeterminate);
        }
        drop(state);
        ProgressGuard {
            state: Arc::clone(&self.state),
        }
    }

    /// Returns the number of currently active [`ProgressGuard`] handles.
    #[must_use]
    pub fn active_count(&self) -> usize {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .active
    }
}

/// RAII guard returned by [`ProgressTracker::begin_indeterminate`].
///
/// Decrements the tracker's active operation count on drop and clears the terminal progress bar
/// when the last guard is released.
#[derive(Debug)]
pub struct ProgressGuard {
    state: Arc<Mutex<ProgressTrackerState>>,
}

impl Drop for ProgressGuard {
    fn drop(&mut self) {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let prev = state.active;
        state.active = prev.saturating_sub(1);
        if prev == 1 {
            state.emitter.emit(TerminalProgress::Hidden);
        }
    }
}
