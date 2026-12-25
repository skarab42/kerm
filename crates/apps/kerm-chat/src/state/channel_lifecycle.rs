//! Interactive modal state for creating channels (`/channel create`) and editing channel
//! metadata (`/rename`, `/header`, `/purpose`).

use kerm_chat_api::models::channel::{Channel, ChannelType};
use kerm_chat_core::channel_lifecycle::ChannelEditField;
use uuid::Uuid;

use super::AppState;

/// Focusable fields in the Create Channel modal (`/channel create`).
#[repr(usize)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum CreateChannelField {
    /// Channel visibility radio toggle (`Public` ↔ `Private`).
    Kind = 0,
    /// Channel display name text input (focused by default for immediate typing).
    #[default]
    DisplayName = 1,
    /// Optional channel purpose text input.
    Purpose = 2,
    /// Optional channel header/topic text input.
    Header = 3,
}

impl CreateChannelField {
    const ALL: [Self; 4] = [Self::Kind, Self::DisplayName, Self::Purpose, Self::Header];

    /// Advances focus to the next field (wrapping around).
    #[must_use]
    pub(crate) const fn next(self) -> Self {
        Self::ALL[(self as usize + 1) % Self::ALL.len()]
    }

    /// Moves focus to the previous field (wrapping around).
    #[must_use]
    pub(crate) const fn prev(self) -> Self {
        Self::ALL[(self as usize + Self::ALL.len() - 1) % Self::ALL.len()]
    }
}

/// Interactive state for the Create Channel modal (`/channel create`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CreateChannelModalState {
    pub(crate) kind: ChannelType,
    pub(crate) display_name: String,
    pub(crate) purpose: String,
    pub(crate) header: String,
    pub(crate) focus: CreateChannelField,
    pub(crate) submitting: bool,
    pub(crate) error: Option<String>,
}

impl Default for CreateChannelModalState {
    fn default() -> Self {
        Self::open()
    }
}

impl CreateChannelModalState {
    /// Creates a fresh Create Channel modal defaulting to `Public` with `DisplayName` focused.
    #[must_use]
    pub(crate) const fn open() -> Self {
        Self {
            kind: ChannelType::Public,
            display_name: String::new(),
            purpose: String::new(),
            header: String::new(),
            focus: CreateChannelField::DisplayName,
            submitting: false,
            error: None,
        }
    }

    /// Toggles channel visibility between [`ChannelType::Public`] and [`ChannelType::Private`].
    pub(crate) const fn toggle_kind(&mut self) {
        self.kind = match kerm_chat_core::channel_lifecycle::toggled_channel_privacy(self.kind) {
            Some(next) => next,
            None => ChannelType::Private,
        };
    }

    /// Returns mutable references to the focused text buffer (if any) and inline error slot.
    pub(crate) const fn focused_text_and_error_mut(
        &mut self,
    ) -> (Option<&mut String>, &mut Option<String>) {
        let buf = match self.focus {
            CreateChannelField::Kind => None,
            CreateChannelField::DisplayName => Some(&mut self.display_name),
            CreateChannelField::Purpose => Some(&mut self.purpose),
            CreateChannelField::Header => Some(&mut self.header),
        };
        (buf, &mut self.error)
    }
}

/// Interactive state for the Edit Channel modal (`/rename`, `/header`, `/purpose`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ChannelEditModalState {
    pub(crate) channel_id: Uuid,
    pub(crate) channel_label: String,
    pub(crate) field: ChannelEditField,
    pub(crate) input: String,
    pub(crate) submitting: bool,
    pub(crate) error: Option<String>,
}

impl ChannelEditModalState {
    /// Opens the edit modal prefilled with the channel's current value for `field`.
    #[must_use]
    pub(crate) const fn open(
        channel_id: Uuid,
        channel_label: String,
        field: ChannelEditField,
        input: String,
    ) -> Self {
        Self {
            channel_id,
            channel_label,
            field,
            input,
            submitting: false,
            error: None,
        }
    }
}

/// Interactive confirmation state for archiving a channel (`/archive`, `/channel archive`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ChannelArchiveConfirmState {
    pub(crate) channel_id: Uuid,
    pub(crate) channel_label: String,
}

/// Interactive confirmation state for converting a channel between public and private
/// (`/privacy`, `/channel privacy`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ChannelPrivacyConfirmState {
    pub(crate) channel_id: Uuid,
    pub(crate) channel_label: String,
    pub(crate) target_privacy: ChannelType,
}

/// Interactive modal state for converting a group message into a private channel
/// (`/channel convert`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ConvertGmModalState {
    pub(crate) channel_id: Uuid,
    pub(crate) gm_label: String,
    pub(crate) display_name: String,
    pub(crate) submitting: bool,
    pub(crate) error: Option<String>,
}

impl ConvertGmModalState {
    /// Opens the Convert GM modal for `channel_id` with an empty display name input.
    #[must_use]
    pub(crate) const fn open(channel_id: Uuid, gm_label: String) -> Self {
        Self {
            channel_id,
            gm_label,
            display_name: String::new(),
            submitting: false,
            error: None,
        }
    }
}

impl AppState {
    /// Updates cached channel metadata (`display_name`, `header`, `purpose`, `name`, `kind`) in
    /// `self.channels` and rebuilds sidebar entries so the UI reflects edits immediately.
    pub(crate) fn apply_channel_metadata_update(&mut self, updated: &Channel) {
        if let Some(existing) = self.channels.iter_mut().find(|ch| ch.id == updated.id) {
            existing.kind = updated.kind;
            existing.display_name.clone_from(&updated.display_name);
            existing.name.clone_from(&updated.name);
            existing.header.clone_from(&updated.header);
            existing.purpose.clone_from(&updated.purpose);
        }
        self.rebuild_sidebar();
    }
}
