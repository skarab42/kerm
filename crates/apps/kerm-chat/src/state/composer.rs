//! Composer buffer management, cursor styling, and pane focus cycling on [`AppState`].

use kerm_tui::{ComposerStyle, Theme};
use ratatui_textarea::TextArea;
use rust_i18n::t;

use super::{AppState, ChannelEntry, CompletionVisibility, FocusPane, Overlay};

impl AppState {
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
        self.composer =
            kerm_tui::new_composer_textarea(&self.theme, &placeholder, self.is_composer_focused());
        self.completion_visibility = CompletionVisibility::Visible;
        self.input_history.reset_navigation();
    }

    /// Replaces the composer content with `text` while preserving active history navigation.
    pub(crate) fn replace_composer_text(&mut self, text: &str) {
        let placeholder = self.composer_placeholder();
        let style = ComposerStyle {
            theme: &self.theme,
            placeholder: &placeholder,
            focused: self.is_composer_focused(),
        };
        kerm_tui::replace_composer_text(&mut self.composer, style, text, false);
    }

    /// Refreshes the composer placeholder and focus cursor style.
    pub(crate) fn sync_composer_placeholder(&mut self) {
        let placeholder = self.composer_placeholder();
        let focused = self.is_composer_focused();
        kerm_tui::configure_composer_textarea(
            &mut self.composer,
            &self.theme,
            &placeholder,
            focused,
        );
    }

    /// Updates the composer's cursor visibility to reflect whether the composer is focused.
    pub(crate) fn sync_composer_focus(&mut self) {
        let focused = self.is_composer_focused();
        kerm_tui::set_composer_cursor(&mut self.composer, &self.theme, focused);
        let thread_focused = self.is_thread_composer_focused();
        let theme = &self.theme;
        if let Some(thread) = self.thread.as_deref_mut() {
            kerm_tui::set_composer_cursor(&mut thread.composer, theme, thread_focused);
        }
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
                FocusPane::Composer | FocusPane::Messages | FocusPane::ThreadComposer => {
                    FocusPane::Sidebar
                }
            };
            return;
        }
        let has_thread = self.thread.is_some();
        self.focus = match self.focus {
            FocusPane::Composer => FocusPane::Sidebar,
            FocusPane::Sidebar => FocusPane::Messages,
            FocusPane::Messages if has_thread => FocusPane::ThreadMessages,
            FocusPane::ThreadMessages if has_thread => FocusPane::ThreadComposer,
            FocusPane::Messages | FocusPane::ThreadMessages | FocusPane::ThreadComposer => {
                FocusPane::Composer
            }
        };
    }

    /// Cycles focus backward across visible panes (skipping hidden chat panes in narrow thread view).
    pub(crate) const fn cycle_focus_reverse(&mut self) {
        if self.is_narrow_thread_only() {
            self.focus = match self.focus {
                FocusPane::Sidebar => FocusPane::ThreadComposer,
                FocusPane::ThreadComposer => FocusPane::ThreadMessages,
                FocusPane::Composer | FocusPane::Messages | FocusPane::ThreadMessages => {
                    FocusPane::Sidebar
                }
            };
            return;
        }
        let has_thread = self.thread.is_some();
        self.focus = match self.focus {
            FocusPane::Composer if has_thread => FocusPane::ThreadComposer,
            FocusPane::ThreadComposer if has_thread => FocusPane::ThreadMessages,
            FocusPane::Composer | FocusPane::ThreadComposer | FocusPane::ThreadMessages => {
                FocusPane::Messages
            }
            FocusPane::Messages => FocusPane::Sidebar,
            FocusPane::Sidebar => FocusPane::Composer,
        };
    }
}

pub(super) fn new_configured_composer(theme: &Theme) -> TextArea<'static> {
    let placeholder = composer_placeholder(None);
    kerm_tui::new_composer_textarea(theme, &placeholder, true)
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
