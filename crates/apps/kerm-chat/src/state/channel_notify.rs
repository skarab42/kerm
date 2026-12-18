//! Interactive state for the per-channel notification preferences modal.

use kerm_chat_api::ChannelNotifyProps;
use kerm_tui::wrap_index;
use uuid::Uuid;

/// Interactive state for `Overlay::ChannelNotify` (`/notify channel [target]` or sidebar `n`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ChannelNotifyState {
    /// Target channel UUID.
    pub(crate) channel_id: Uuid,
    /// Display label for the modal title (unsanitized; sanitized on render).
    pub(crate) channel_label: String,
    /// Working copy of the 7 per-channel notification preferences.
    pub(crate) props: ChannelNotifyProps,
    /// Currently highlighted preference row (`0..Self::ROW_COUNT`).
    pub(crate) selected: usize,
    /// `true` while a `PUT .../notify_props` request is in flight.
    pub(crate) saving: bool,
    /// Inline API error message displayed inside the modal on save failure.
    pub(crate) error: Option<String>,
    /// Parent custom category display name when this channel is also muted via a category.
    pub(crate) muted_by_category: Option<String>,
}

impl ChannelNotifyState {
    /// Total number of interactive preference rows in the modal.
    pub(crate) const ROW_COUNT: usize = 7;

    /// Moves the highlighted row by `delta` with wrap-around.
    pub(crate) fn move_by(&mut self, delta: isize) {
        if let Some(next) = wrap_index(self.selected, delta, Self::ROW_COUNT) {
            self.selected = next;
        }
    }

    /// Cycles the currently selected preference value by `delta` and clears any stale error.
    pub(crate) fn cycle_selected(&mut self, delta: isize) {
        self.error = None;
        match self.selected {
            0 => self.props.mark_unread = self.props.mark_unread.cycle(delta),
            1 => self.props.desktop = self.props.desktop.cycle(delta),
            2 => self.props.desktop_threads = self.props.desktop_threads.cycle(delta),
            3 => self.props.push = self.props.push.cycle(delta),
            4 => self.props.push_threads = self.props.push_threads.cycle(delta),
            5 => {
                self.props.ignore_channel_mentions =
                    self.props.ignore_channel_mentions.cycle(delta);
            }
            6 => {
                self.props.channel_auto_follow_threads =
                    self.props.channel_auto_follow_threads.cycle(delta);
            }
            _ => {}
        }
    }
}
