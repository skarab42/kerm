//! Schedule time-picker modal state (create new scheduled message or reschedule existing).

use kerm_chat_api::models::post::PostPriority;
use kerm_chat_core::{
    attachments::PendingAttachment,
    scheduled::{
        SchedulePreset, ScheduleTimeParseError, ScheduledPostEntry, build_schedule_presets_now,
        parse_schedule_time_now,
    },
};
use uuid::Uuid;

/// Active focus inside the schedule time-picker modal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum ScheduleModalFocus {
    /// Navigating the quick preset rows.
    #[default]
    Presets,
    /// Typing a custom date/time expression (`+30m`, `18:00`, `tomorrow 09:00`, `YYYY-MM-DD HH:MM`).
    CustomInput,
}

/// Composer that initiated a new scheduled message, used to clear the buffer + draft on success.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ScheduleSource {
    /// Main channel composer (`Alt+S`).
    ChannelComposer,
    /// Open thread reply composer (`Alt+S`).
    ThreadComposer,
    /// Main channel `/schedule` slash command (clears pending attachments only after confirmation).
    SlashCommand,
}

/// Operation mode of [`ScheduleModalState`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ScheduleModalMode {
    /// Creating a new scheduled message from a composer.
    Create {
        channel_id: Uuid,
        root_id: Option<Uuid>,
        message: String,
        attachments: Vec<PendingAttachment>,
        priority: Option<PostPriority>,
        source: ScheduleSource,
    },
    /// Rescheduling an existing scheduled post from the Drafts & Scheduled view.
    Reschedule(Box<ScheduledPostEntry>),
}

/// Interactive state for the `Alt+S` / reschedule time-picker modal overlay.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ScheduleModalState {
    pub(crate) mode: ScheduleModalMode,
    pub(crate) presets: Vec<SchedulePreset>,
    pub(crate) selected_preset: usize,
    pub(crate) focus: ScheduleModalFocus,
    pub(crate) custom_input: String,
    pub(crate) error: Option<String>,
}

impl ScheduleModalState {
    /// Opens the modal in Create mode with presets anchored to current local time.
    #[must_use]
    pub(crate) fn open_create(mode: ScheduleModalMode) -> Self {
        Self::with_presets(mode, build_schedule_presets_now())
    }

    /// Opens the modal in Reschedule mode for an existing scheduled post.
    #[must_use]
    pub(crate) fn open_reschedule(entry: ScheduledPostEntry) -> Self {
        Self::with_presets(
            ScheduleModalMode::Reschedule(Box::new(entry)),
            build_schedule_presets_now(),
        )
    }

    /// Deterministic constructor with explicit presets (useful for UI tests).
    #[must_use]
    pub(crate) const fn with_presets(
        mode: ScheduleModalMode,
        presets: Vec<SchedulePreset>,
    ) -> Self {
        Self {
            mode,
            presets,
            selected_preset: 0,
            focus: ScheduleModalFocus::Presets,
            custom_input: String::new(),
            error: None,
        }
    }

    /// Returns `true` when rescheduling an existing post rather than creating a new one.
    #[must_use]
    pub(crate) const fn is_reschedule(&self) -> bool {
        matches!(self.mode, ScheduleModalMode::Reschedule(_))
    }

    /// Moves preset selection by `delta` with wrapping.
    pub(crate) fn move_preset(&mut self, delta: isize) {
        let Some(next) = kerm_tui::wrap_index(self.selected_preset, delta, self.presets.len())
        else {
            return;
        };
        self.selected_preset = next;
        self.error = None;
    }

    /// Toggles focus between presets list and custom date/time input.
    pub(crate) fn toggle_focus(&mut self) {
        self.focus = match self.focus {
            ScheduleModalFocus::Presets => ScheduleModalFocus::CustomInput,
            ScheduleModalFocus::CustomInput => ScheduleModalFocus::Presets,
        };
        self.error = None;
    }

    /// Resolves the target timestamp in Unix milliseconds based on current focus and input.
    pub(crate) fn resolve_timestamp_ms(&self) -> Result<u64, ScheduleTimeParseError> {
        match self.focus {
            ScheduleModalFocus::Presets => self
                .presets
                .get(self.selected_preset)
                .map(|preset| preset.scheduled_at_ms)
                .ok_or(ScheduleTimeParseError::InvalidFormat),
            ScheduleModalFocus::CustomInput => parse_schedule_time_now(&self.custom_input),
        }
    }
}
