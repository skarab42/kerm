//! Composer buffer management, cursor styling, and pane focus cycling on [`AppState`].

use kerm_tui::Theme;
use ratatui::style::Style;
use ratatui_textarea::TextArea;
use rust_i18n::t;

use super::{AppState, ChannelEntry, CompletionVisibility, FocusPane, Overlay};

impl AppState {
    /// Resets the composer buffer while preserving theme styling and channel placeholder.
    pub(crate) fn clear_composer(&mut self) {
        let target = self.active_channel().map(ChannelEntry::display_target);
        let mut fresh = TextArea::default();
        configure_composer(
            &mut fresh,
            &self.theme,
            target.as_deref(),
            self.focus == FocusPane::Composer && self.overlay == Overlay::None,
        );
        self.composer = fresh;
        self.completion_visibility = CompletionVisibility::Visible;
        self.input_history.reset_navigation();
    }

    /// Replaces the composer content with `text` while preserving active history navigation.
    pub(crate) fn replace_composer_text(&mut self, text: &str) {
        self.replace_composer_text_with_cursor(text, false);
    }

    /// Replaces the composer content with `text` and places the cursor at the top row (used when
    /// stepping backward into multi-line history entries so consecutive `Up` presses keep navigating).
    pub(crate) fn replace_composer_text_at_start(&mut self, text: &str) {
        self.replace_composer_text_with_cursor(text, true);
    }

    fn replace_composer_text_with_cursor(&mut self, text: &str, cursor_at_start: bool) {
        let target = self.active_channel().map(ChannelEntry::display_target);
        let mut fresh = TextArea::default();
        configure_composer(
            &mut fresh,
            &self.theme,
            target.as_deref(),
            self.focus == FocusPane::Composer && self.overlay == Overlay::None,
        );
        fresh.insert_str(text);
        if cursor_at_start {
            fresh.move_cursor(ratatui_textarea::CursorMove::Top);
            fresh.move_cursor(ratatui_textarea::CursorMove::End);
        }
        self.composer = fresh;
    }

    /// Refreshes the composer placeholder and focus cursor style.
    pub(crate) fn sync_composer_placeholder(&mut self) {
        let target = self.active_channel().map(ChannelEntry::display_target);
        let focused = self.focus == FocusPane::Composer && self.overlay == Overlay::None;
        configure_composer(&mut self.composer, &self.theme, target.as_deref(), focused);
    }

    /// Updates the composer's cursor visibility to reflect whether the composer is focused.
    pub(crate) fn sync_composer_focus(&mut self) {
        let focused = self.focus == FocusPane::Composer && self.overlay == Overlay::None;
        set_composer_cursor(&mut self.composer, &self.theme, focused);
        let thread_focused =
            self.focus == FocusPane::ThreadComposer && self.overlay == Overlay::None;
        let theme = &self.theme;
        if let Some(thread) = self.thread.as_deref_mut() {
            set_composer_cursor(&mut thread.composer, theme, thread_focused);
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
    let mut composer = TextArea::default();
    configure_composer(&mut composer, theme, None, true);
    composer
}

fn configure_composer(
    composer: &mut TextArea<'static>,
    theme: &Theme,
    channel_label: Option<&str>,
    focused: bool,
) {
    let placeholder = channel_label.map_or_else(
        || t!("composer.placeholder_empty").into_owned(),
        |channel| {
            let safe = crate::format::sanitize_terminal_text(channel);
            t!("composer.placeholder", channel = safe.as_str()).into_owned()
        },
    );
    composer.set_placeholder_text(placeholder);
    composer.set_placeholder_style(Style::default().fg(theme.text_muted));
    composer.set_cursor_line_style(Style::default());
    composer.set_style(Style::default().fg(theme.text));
    set_composer_cursor(composer, theme, focused);
}

pub(super) fn set_composer_cursor(composer: &mut TextArea<'static>, theme: &Theme, focused: bool) {
    let style = if focused {
        theme.pill_style()
    } else {
        Style::default()
    };
    composer.set_cursor_style(style);
}
