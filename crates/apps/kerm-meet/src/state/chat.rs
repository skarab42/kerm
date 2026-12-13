//! Room chat message retention and scroll-offset helpers on [`AppState`].

use kerm_meet_rt::{Participant, RoomMessage};

use super::{AppState, transcript::MAX_CHAT_MESSAGES};

impl AppState {
    /// Appends a room chat message, evicting the oldest entry past [`MAX_CHAT_MESSAGES`].
    pub(crate) fn push_message(&mut self, msg: RoomMessage) {
        self.push_message_capped(msg, MAX_CHAT_MESSAGES);
    }

    /// Appends a room chat message using an explicit retention cap (used by eviction tests).
    #[cfg(test)]
    pub(crate) fn push_message_with_cap(&mut self, msg: RoomMessage, max_messages: usize) {
        self.push_message_capped(msg, max_messages);
    }

    fn push_message_capped(&mut self, msg: RoomMessage, max_messages: usize) {
        let cap = max_messages.max(1);
        while self.messages.len() >= cap {
            if self.messages.pop_front().is_some() {
                self.first_message_seq = self.first_message_seq.wrapping_add(1);
            }
        }
        self.messages.push_back(msg);
        self.messages_revision = self.messages_revision.wrapping_add(1);
    }

    /// Clears all retained room messages and invalidates the cached transcript layout.
    pub(crate) fn clear_messages(&mut self) {
        self.messages.clear();
        self.first_message_seq = 0;
        self.messages_revision = self.messages_revision.wrapping_add(1);
        self.transcript_cache.borrow_mut().clear();
    }

    fn anchored_scroll_base(&self) -> u16 {
        self.transcript_cache
            .borrow_mut()
            .take_anchored_scroll_offset()
            .unwrap_or(self.chat_scroll_offset)
    }

    /// Scrolls the chat stream upward by `lines`, clamped to the recorded `chat_max_scroll`.
    pub(crate) fn scroll_chat_up(&mut self, lines: u16) {
        let max_scroll = self.layout.get().chat_max_scroll;
        self.chat_scroll_offset = self.anchored_scroll_base().saturating_add(lines);
        self.clamp_chat_scroll(max_scroll);
    }

    /// Scrolls the chat stream downward by `lines`, clamping to `chat_max_scroll` first.
    pub(crate) fn scroll_chat_down(&mut self, lines: u16) {
        let max_scroll = self.layout.get().chat_max_scroll;
        self.chat_scroll_offset = self
            .anchored_scroll_base()
            .min(max_scroll)
            .saturating_sub(lines);
        self.clamp_chat_scroll(max_scroll);
    }

    /// Scrolls the chat stream to the oldest retained message at the top of the transcript.
    pub(crate) fn scroll_chat_to_top(&mut self) {
        let max_scroll = self.layout.get().chat_max_scroll;
        self.chat_scroll_offset = max_scroll;
        self.transcript_cache.borrow_mut().clear_anchor();
    }

    /// Resets the chat scroll position to the newest messages and clears `unread_below`.
    pub(crate) fn scroll_chat_to_bottom(&mut self) {
        self.chat_scroll_offset = 0;
        self.unread_below = 0;
        self.transcript_cache.borrow_mut().clear_anchor();
    }

    /// Clamps `chat_scroll_offset` to `max_scroll` and clears `unread_below` when at the bottom.
    pub(crate) fn clamp_chat_scroll(&mut self, max_scroll: u16) {
        self.chat_scroll_offset = self.chat_scroll_offset.min(max_scroll);
        if self.chat_scroll_offset == 0 {
            self.unread_below = 0;
        }
    }

    /// Inserts or updates a participant, keeping self first and others sorted by nick.
    pub(crate) fn upsert_participant(&mut self, participant: Participant) {
        if let Some(existing) = self
            .participants
            .iter_mut()
            .find(|p| p.endpoint_id == participant.endpoint_id)
        {
            *existing = participant;
        } else {
            self.participants.push(participant);
        }
        self.participants.sort_by(|a, b| {
            b.is_self
                .cmp(&a.is_self)
                .then_with(|| a.nick.to_lowercase().cmp(&b.nick.to_lowercase()))
        });
    }

    /// Removes a departed participant by endpoint ID and clamps sidebar scroll.
    pub(crate) fn remove_participant(&mut self, endpoint_id: &str) {
        self.participants.retain(|p| p.endpoint_id != endpoint_id);
        let visible = usize::from(self.layout.get().participants_list.height);
        let max_scroll = if visible > 0 {
            self.participants.len().saturating_sub(visible)
        } else {
            self.participants.len().saturating_sub(1)
        };
        self.participants_scroll = self.participants_scroll.min(max_scroll);
    }

    /// Scrolls the participant sidebar upward by `lines`, clamped to the recorded max scroll.
    pub(crate) fn scroll_participants_up(&mut self, lines: usize) {
        let max_scroll = self.layout.get().participants_max_scroll;
        self.participants_scroll = self
            .participants_scroll
            .min(max_scroll)
            .saturating_sub(lines);
    }

    /// Scrolls the participant sidebar downward by `lines`, clamped to the recorded max scroll.
    pub(crate) fn scroll_participants_down(&mut self, lines: usize) {
        let max_scroll = self.layout.get().participants_max_scroll;
        self.participants_scroll = self
            .participants_scroll
            .min(max_scroll)
            .saturating_add(lines)
            .min(max_scroll);
    }
}
