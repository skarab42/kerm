//! Theme resolution and hot-reload state helpers for [`AppState`].

use kerm_tui::{ThemePreset, ThemeRegistry};

use super::AppState;

impl AppState {
    /// Returns the built-in base preset corresponding to the active theme (or `Charm` for custom).
    #[must_use]
    pub(crate) fn current_theme_base(&self) -> ThemePreset {
        ThemePreset::parse_name(&self.theme_name).unwrap_or_default()
    }

    /// Hot-swaps the active UI theme by name and invalidates cached message & thread lines.
    pub(crate) fn apply_theme_name(&mut self, name: &str) {
        let (canonical, resolved) = self.theme_registry.resolve(name, self.theme.monochrome);
        self.theme_name = canonical;
        self.theme = resolved;
        self.stream.bump_revision();
        if let Some(thread) = self.thread.as_deref_mut() {
            thread.stream.bump_revision();
        }
        self.sync_composer_placeholder();
        self.sync_thread_composer();
    }

    /// Replaces the custom theme registry and re-resolves the active theme.
    pub(crate) fn reload_themes(&mut self, registry: ThemeRegistry) {
        self.theme_registry = registry;
        let current = self.theme_name.clone();
        self.apply_theme_name(&current);
    }
}
