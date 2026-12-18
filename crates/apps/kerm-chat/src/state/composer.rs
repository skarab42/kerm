//! Composer buffer management, cursor styling, and pane focus cycling on [`AppState`].

use kerm_tui::{ComposerStyle, Theme};
#[cfg(test)]
use kerm_tui::{KeymapFile, KeymapPreset};
use ratatui_textarea::TextArea;
use rust_i18n::t;

use super::{
    AppState, ChannelEntry, CompletionVisibility, FocusPane, LoadStatus, MainView,
    MediaPreviewContent, Overlay, ThreadState,
};

impl AppState {
    /// Returns `true` when the workspace or active channel messages are currently loading.
    #[must_use]
    pub(crate) const fn is_loading(&self) -> bool {
        matches!(
            self.load_status,
            LoadStatus::LoadingWorkspace | LoadStatus::LoadingMessages
        )
    }

    /// Returns `true` when the runtime loop should wake periodically for typing expiry or spinners.
    #[must_use]
    pub(crate) fn needs_tick(&self) -> bool {
        let preview_loading = matches!(
            &self.overlay,
            Overlay::MediaPreview(p) if matches!(p.content, MediaPreviewContent::Loading)
        );
        let update_busy = matches!(&self.overlay, Overlay::Update(u) if u.is_busy());
        let channel_notify_saving =
            matches!(&self.overlay, Overlay::ChannelNotify(modal) if modal.saving);
        !self.typing.is_empty()
            || self.is_loading()
            || self.is_thread_loading()
            || self.is_threads_view_loading()
            || self.is_search_loading()
            || self.is_dm_picker_loading()
            || preview_loading
            || update_busy
            || channel_notify_saving
    }

    /// Returns `(request_id, frame_idx, delay)` for the active animated media preview frame, if any.
    #[must_use]
    pub(crate) fn animated_preview_frame(&self) -> Option<(u64, usize, std::time::Duration)> {
        match &self.overlay {
            Overlay::MediaPreview(p) => p.animated_frame_delay(),
            _ => None,
        }
    }

    /// Returns the localized placeholder text for the main channel composer.
    #[must_use]
    pub(crate) fn composer_placeholder(&self) -> String {
        composer_placeholder(
            self.active_channel()
                .map(ChannelEntry::display_target)
                .as_deref(),
        )
    }

    /// Returns `true` when the main composer currently owns keyboard focus.
    #[must_use]
    pub(crate) const fn is_composer_focused(&self) -> bool {
        matches!(self.focus, FocusPane::Composer) && matches!(self.overlay, Overlay::None)
    }

    /// Returns `true` when the thread reply composer currently owns keyboard focus.
    #[must_use]
    pub(crate) const fn is_thread_composer_focused(&self) -> bool {
        matches!(self.focus, FocusPane::ThreadComposer) && matches!(self.overlay, Overlay::None)
    }

    /// Resets the composer buffer while preserving theme styling and channel placeholder.
    pub(crate) fn clear_composer(&mut self) {
        let placeholder = self.composer_placeholder();
        let style = ComposerStyle::new(&self.theme, &placeholder, self.is_composer_focused());
        self.composer = kerm_tui::new_composer_textarea(style);
        self.completion_visibility = CompletionVisibility::Visible;
        self.inline_cycle.clear();
        self.input_history.reset_navigation();
    }

    /// Seeds session history with persisted non-message slash commands loaded from disk.
    pub(crate) fn seed_command_history(&mut self, entries: Vec<String>) {
        let filtered = entries
            .into_iter()
            .filter(|entry| crate::command::is_persistable_command(entry))
            .collect();
        self.input_history = kerm_tui::InputHistory::from_entries(filtered);
    }

    /// Drops message-bearing entries from composer history, keeping only shared non-message
    /// slash commands so prior-account message text cannot leak across account switches.
    pub(crate) fn isolate_input_history(&mut self) {
        self.input_history
            .retain(crate::command::is_persistable_command);
    }

    /// Isolates composer history when the authenticated account identity changes.
    pub(crate) fn isolate_input_history_for_account(
        &mut self,
        next_me: &kerm_chat_api::models::user::CurrentUser,
    ) {
        if self
            .me
            .as_ref()
            .is_some_and(|prev| prev.id != next_me.id || prev.user_id != next_me.user_id)
        {
            self.isolate_input_history();
        }
    }

    /// Replaces the composer content with `text` while preserving active history navigation.
    pub(crate) fn replace_composer_text(&mut self, text: &str) {
        let placeholder = self.composer_placeholder();
        let style = ComposerStyle::new(&self.theme, &placeholder, self.is_composer_focused());
        self.inline_cycle.clear();
        kerm_tui::replace_composer_text(&mut self.composer, style, text, false);
    }

    /// Refreshes the composer placeholder and focus cursor style.
    pub(crate) fn sync_composer_placeholder(&mut self) {
        let placeholder = self.composer_placeholder();
        let style = ComposerStyle::new(&self.theme, &placeholder, self.is_composer_focused());
        kerm_tui::configure_composer_textarea(&mut self.composer, style);
    }

    /// Updates the composer's cursor visibility to reflect whether the composer is focused,
    /// and clears any in-progress multi-key chord across pane or overlay transitions.
    pub(crate) fn sync_composer_focus(&mut self) {
        self.keymap.reset_pending();
        let focused = self.is_composer_focused();
        kerm_tui::set_composer_cursor(&mut self.composer, &self.theme, focused);
        let thread_focused = self.is_thread_composer_focused();
        let theme = &self.theme;
        if let Some(thread) = self.thread.as_deref_mut() {
            kerm_tui::set_composer_cursor(&mut thread.composer, theme, thread_focused);
        }
    }

    /// Switches the active keymap by built-in preset name (convenience helper for tests).
    #[cfg(test)]
    pub(crate) fn apply_keymap(&mut self, preset: KeymapPreset) {
        self.apply_keymap_name(preset.as_str());
    }

    /// Resolves and activates a built-in or custom keymap by name from `keymap_registry`.
    pub(crate) fn apply_keymap_name(&mut self, name: &str) {
        let (canonical, base, file) = self.keymap_registry.resolve_named(name);
        self.keymap_name = canonical;
        self.keymap = crate::keymap::ChatKeymap::load(base, file);
    }

    /// Replaces the loaded [`kerm_tui::KeymapRegistry`] and re-applies the active keymap.
    pub(crate) fn reload_keymaps(&mut self, registry: kerm_tui::KeymapRegistry) {
        self.keymap_registry = registry;
        let current = self.keymap_name.clone();
        self.apply_keymap_name(&current);
    }

    /// Applies an ad-hoc [`KeymapFile`] override on top of the active preset (test helper).
    #[cfg(test)]
    pub(crate) fn reload_keymap(&mut self, file: &KeymapFile) {
        self.keymap = crate::keymap::ChatKeymap::load(self.keymap.preset, file);
    }

    fn with_thread_composer(&mut self, f: impl FnOnce(&mut ThreadState, ComposerStyle<'_>)) {
        let focused = self.is_thread_composer_focused();
        let placeholder = t!("thread.reply_placeholder").into_owned();
        if let Some(thread) = self.thread.as_deref_mut() {
            let style = ComposerStyle::new(&self.theme, &placeholder, focused);
            f(thread, style);
        }
    }

    /// Resets the thread composer buffer while preserving theme styling and focus cursor.
    pub(crate) fn clear_thread_composer(&mut self) {
        self.with_thread_composer(|thread, style| {
            thread.composer = kerm_tui::new_composer_textarea(style);
            thread.completion_visibility = CompletionVisibility::Visible;
            thread.inline_cycle.clear();
        });
    }

    /// Replaces the thread composer text with `text` (used when entering in-thread edit mode).
    pub(crate) fn replace_thread_composer_text(&mut self, text: &str) {
        self.with_thread_composer(|thread, style| {
            thread.inline_cycle.clear();
            kerm_tui::replace_composer_text(&mut thread.composer, style, text, false);
        });
    }

    /// Refreshes the thread composer placeholder/colors and cursor visibility.
    pub(crate) fn sync_thread_composer(&mut self) {
        self.with_thread_composer(|thread, style| {
            kerm_tui::configure_composer_textarea(&mut thread.composer, style);
            thread.stream.bump_revision();
        });
    }

    /// Returns `true` when an open thread replaces the main chat column on narrow terminals.
    #[must_use]
    pub(crate) const fn is_narrow_thread_only(&self) -> bool {
        self.thread.is_some() && self.layout.get().narrow_thread_only
    }

    /// Cycles focus forward across visible panes (skipping hidden chat panes in narrow thread view).
    pub(crate) const fn cycle_focus(&mut self) {
        if self.is_narrow_thread_only() {
            self.focus = match self.focus {
                FocusPane::Sidebar => FocusPane::ThreadMessages,
                FocusPane::ThreadMessages => FocusPane::ThreadComposer,
                FocusPane::Composer
                | FocusPane::Messages
                | FocusPane::ThreadsList
                | FocusPane::ThreadComposer => FocusPane::Sidebar,
            };
            return;
        }
        let has_thread = self.thread.is_some();
        if matches!(self.main_view, MainView::Threads) {
            self.focus = match self.focus {
                FocusPane::Sidebar => FocusPane::ThreadsList,
                FocusPane::ThreadsList if has_thread => FocusPane::ThreadMessages,
                FocusPane::ThreadMessages if has_thread => FocusPane::ThreadComposer,
                FocusPane::ThreadsList
                | FocusPane::ThreadMessages
                | FocusPane::ThreadComposer
                | FocusPane::Composer
                | FocusPane::Messages => FocusPane::Sidebar,
            };
            return;
        }
        self.focus = match self.focus {
            FocusPane::Composer => FocusPane::Sidebar,
            FocusPane::Sidebar => FocusPane::Messages,
            FocusPane::Messages if has_thread => FocusPane::ThreadMessages,
            FocusPane::ThreadMessages if has_thread => FocusPane::ThreadComposer,
            FocusPane::Messages
            | FocusPane::ThreadsList
            | FocusPane::ThreadMessages
            | FocusPane::ThreadComposer => FocusPane::Composer,
        };
    }

    /// Cycles focus backward across visible panes (skipping hidden chat panes in narrow thread view).
    pub(crate) const fn cycle_focus_reverse(&mut self) {
        if self.is_narrow_thread_only() {
            self.focus = match self.focus {
                FocusPane::Sidebar => FocusPane::ThreadComposer,
                FocusPane::ThreadComposer => FocusPane::ThreadMessages,
                FocusPane::Composer
                | FocusPane::Messages
                | FocusPane::ThreadsList
                | FocusPane::ThreadMessages => FocusPane::Sidebar,
            };
            return;
        }
        let has_thread = self.thread.is_some();
        if matches!(self.main_view, MainView::Threads) {
            self.focus = match self.focus {
                FocusPane::Sidebar if has_thread => FocusPane::ThreadComposer,
                FocusPane::ThreadComposer if has_thread => FocusPane::ThreadMessages,
                FocusPane::Sidebar | FocusPane::ThreadComposer | FocusPane::ThreadMessages => {
                    FocusPane::ThreadsList
                }
                FocusPane::ThreadsList | FocusPane::Composer | FocusPane::Messages => {
                    FocusPane::Sidebar
                }
            };
            return;
        }
        self.focus = match self.focus {
            FocusPane::Composer if has_thread => FocusPane::ThreadComposer,
            FocusPane::ThreadComposer if has_thread => FocusPane::ThreadMessages,
            FocusPane::Composer
            | FocusPane::ThreadsList
            | FocusPane::ThreadComposer
            | FocusPane::ThreadMessages => FocusPane::Messages,
            FocusPane::Messages => FocusPane::Sidebar,
            FocusPane::Sidebar => FocusPane::Composer,
        };
    }
}

pub(super) fn new_configured_composer(theme: &Theme) -> TextArea<'static> {
    let placeholder = composer_placeholder(None);
    kerm_tui::new_composer_textarea(ComposerStyle::new(theme, &placeholder, true))
}

fn composer_placeholder(channel_label: Option<&str>) -> String {
    channel_label.map_or_else(
        || t!("composer.placeholder_empty").into_owned(),
        |channel| {
            let safe = crate::format::sanitize_terminal_text(channel);
            t!("composer.placeholder", channel = safe.as_str()).into_owned()
        },
    )
}
