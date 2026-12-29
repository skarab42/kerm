//! Theme resolution and hot-reload state helpers for [`AppState`].

use kerm_tui::{Theme, ThemeRegistry};

use super::{AppState, Banner, BannerKind, Overlay};

impl AppState {
    /// Hot-swaps the active UI theme by name, applying automatic light/dark resolution when
    /// enabled, and invalidates cached message & thread lines.
    pub(crate) fn apply_theme_name(&mut self, name: &str) {
        let resolved = self.theme_registry.resolve_for_scheme(
            name,
            self.theme_auto,
            self.detected_color_scheme,
            self.theme.monochrome,
        );
        self.set_resolved_theme(resolved);
    }

    /// Previews an exact theme entry by name without automatic light/dark polarity flipping.
    pub(crate) fn apply_theme_preview(&mut self, name: &str) {
        let resolved = self.theme_registry.resolve(name, self.theme.monochrome);
        self.set_resolved_theme(resolved);
    }

    /// Commits a pre-resolved `(canonical_name, Theme)` pair and invalidates cached stream lines.
    pub(crate) fn set_resolved_theme(&mut self, (canonical, resolved): (String, Theme)) {
        self.theme_name = canonical;
        self.theme = resolved;
        self.stream.bump_revision();
        if let Some(thread) = self.thread.as_deref_mut() {
            thread.stream.bump_revision();
        }
        self.sync_composer_placeholder();
        self.sync_thread_composer();
        let theme = self.theme;
        if let Overlay::RemindPicker(modal) = &mut self.overlay {
            modal.configure_input(&theme);
        } else if let Overlay::ForwardPost(modal) = &mut self.overlay {
            modal.configure_input(&theme);
        }
    }

    /// Replaces the custom theme registry and re-resolves the active theme.
    pub(crate) fn reload_themes(&mut self, registry: ThemeRegistry) {
        self.theme_registry = registry;
        let current = self.theme_name.clone();
        self.apply_theme_name(&current);
    }

    /// Sets an error toast banner above the composer.
    pub(crate) fn set_error(&mut self, text: String) {
        self.banner = Some(Banner {
            kind: BannerKind::Error,
            text,
        });
    }

    /// Sets an informational toast banner above the composer.
    pub(crate) fn set_info(&mut self, text: String) {
        self.banner = Some(Banner {
            kind: BannerKind::Info,
            text,
        });
    }

    /// Clears any active toast banner.
    pub(crate) fn clear_banner(&mut self) {
        self.banner = None;
    }

    /// Formats the localized notice shown when a post action is unsupported on ephemeral posts,
    /// interpolating the active `[chat.messages] delete` binding when bound.
    #[must_use]
    pub(crate) fn ephemeral_action_unsupported_notice(&self) -> String {
        self.keymap
            .messages
            .primary_key(crate::keymap::ChatMessagesAction::Delete)
            .map_or_else(
                || rust_i18n::t!("messages.ephemeral_action_unsupported_no_key").into_owned(),
                |key| {
                    rust_i18n::t!("messages.ephemeral_action_unsupported", key = key.as_str())
                        .into_owned()
                },
            )
    }
}
