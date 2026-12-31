//! Global `collapse_previews` preference helpers and local per-post/per-image collapse state.

use std::collections::HashMap;

use kerm_chat_api::models::user::UserPreference;
use uuid::Uuid;

/// Mattermost/kChat user preference category for display settings.
pub const DISPLAY_SETTINGS_CATEGORY: &str = "display_settings";

/// Mattermost/kChat user preference key controlling whether link/image previews start collapsed.
pub const COLLAPSE_PREVIEWS_PREF: &str = "collapse_previews";

/// Parses a boolean user preference (`"true"`, case-insensitive; `false` when absent).
pub(crate) fn parse_bool_pref(prefs: &[UserPreference], category: &str, name: &str) -> bool {
    prefs
        .iter()
        .find(|p| p.category == category && p.name == name)
        .is_some_and(|p| p.value.trim().eq_ignore_ascii_case("true"))
}

/// Builds a boolean [`UserPreference`] payload (`"true"` / `"false"`).
pub(crate) fn build_bool_pref(
    user_id: Uuid,
    category: &str,
    name: &str,
    enabled: bool,
) -> UserPreference {
    UserPreference {
        user_id,
        category: category.to_owned(),
        name: name.to_owned(),
        value: if enabled { "true" } else { "false" }.to_owned(),
    }
}

/// Parses the `display_settings / collapse_previews` user preference (`false` when absent).
#[must_use]
pub fn parse_collapse_previews_pref(prefs: &[UserPreference]) -> bool {
    parse_bool_pref(prefs, DISPLAY_SETTINGS_CATEGORY, COLLAPSE_PREVIEWS_PREF)
}

/// Builds the [`UserPreference`] payload toggling `display_settings / collapse_previews`.
#[must_use]
pub fn build_collapse_previews_pref(user_id: Uuid, collapsed: bool) -> UserPreference {
    build_bool_pref(
        user_id,
        DISPLAY_SETTINGS_CATEGORY,
        COLLAPSE_PREVIEWS_PREF,
        collapsed,
    )
}

/// UI-agnostic per-post embed and per-image collapse/expand visibility state.
///
/// Tracks the global `default_collapsed` preference (`display_settings / collapse_previews`)
/// alongside session-local per-post embed overrides and per-`(post_id, image_url)` overrides.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MediaCollapseState {
    default_collapsed: bool,
    embed_overrides: HashMap<Uuid, bool>,
    image_overrides: HashMap<Uuid, HashMap<String, bool>>,
}

impl MediaCollapseState {
    /// Creates a new collapse state with the given global `default_collapsed` setting.
    #[must_use]
    pub fn new(default_collapsed: bool) -> Self {
        Self {
            default_collapsed,
            embed_overrides: HashMap::new(),
            image_overrides: HashMap::new(),
        }
    }

    /// Returns whether previews default to collapsed.
    #[must_use]
    pub const fn default_collapsed(&self) -> bool {
        self.default_collapsed
    }

    /// Returns `true` when embeds for `post_id` should be rendered expanded.
    #[must_use]
    pub fn is_embed_expanded(&self, post_id: Uuid) -> bool {
        self.embed_overrides
            .get(&post_id)
            .copied()
            .unwrap_or(!self.default_collapsed)
    }

    /// Toggles the expanded state for embeds on `post_id` and returns the new expanded state.
    pub fn toggle_embed(&mut self, post_id: Uuid) -> bool {
        let next = !self.is_embed_expanded(post_id);
        self.embed_overrides.insert(post_id, next);
        next
    }

    /// Returns `true` when inline image `url` on `post_id` should be rendered expanded.
    #[must_use]
    pub fn is_image_expanded(&self, post_id: Uuid, url: &str) -> bool {
        self.image_overrides
            .get(&post_id)
            .and_then(|urls| urls.get(url))
            .copied()
            .unwrap_or(!self.default_collapsed)
    }

    /// Toggles the expanded state for inline image `url` on `post_id` and returns the new
    /// expanded state.
    pub fn toggle_image(&mut self, post_id: Uuid, url: &str) -> bool {
        let next = !self.is_image_expanded(post_id, url);
        self.image_overrides
            .entry(post_id)
            .or_default()
            .insert(url.to_owned(), next);
        next
    }

    /// Clears all local per-post embed and per-image visibility overrides.
    pub fn reset_overrides(&mut self) {
        self.embed_overrides.clear();
        self.image_overrides.clear();
    }

    /// Updates the global `default_collapsed` flag without clearing local overrides.
    pub const fn set_default_collapsed(&mut self, collapsed: bool) {
        self.default_collapsed = collapsed;
    }

    /// Applies an explicit global `/collapse` or `/expand` command, updating
    /// `default_collapsed` and clearing all local overrides.
    pub fn apply_global_command(&mut self, collapsed: bool) {
        self.default_collapsed = collapsed;
        self.reset_overrides();
    }
}

#[cfg(test)]
mod tests {
    use kerm_chat_api::models::user::UserPreference;
    use uuid::Uuid;

    use super::{
        COLLAPSE_PREVIEWS_PREF, DISPLAY_SETTINGS_CATEGORY, MediaCollapseState,
        build_collapse_previews_pref, parse_collapse_previews_pref,
    };

    #[test]
    fn collapse_previews_pref_round_trips_and_defaults_to_false() {
        let uid = Uuid::from_u128(1);
        assert!(!parse_collapse_previews_pref(&[]));

        let on = build_collapse_previews_pref(uid, true);
        assert_eq!(on.category, DISPLAY_SETTINGS_CATEGORY);
        assert_eq!(on.name, COLLAPSE_PREVIEWS_PREF);
        assert_eq!(on.value, "true");
        assert!(parse_collapse_previews_pref(&[on]));

        let off = build_collapse_previews_pref(uid, false);
        assert_eq!(off.value, "false");
        assert!(!parse_collapse_previews_pref(&[off]));

        let uppercase = UserPreference {
            user_id: uid,
            category: DISPLAY_SETTINGS_CATEGORY.to_owned(),
            name: COLLAPSE_PREVIEWS_PREF.to_owned(),
            value: " TRUE ".to_owned(),
        };
        assert!(parse_collapse_previews_pref(&[uppercase]));
    }

    #[test]
    fn media_collapse_state_handles_defaults_overrides_and_global_commands() {
        let post_a = Uuid::from_u128(10);
        let post_b = Uuid::from_u128(20);
        let img = "https://cdn.example.com/a.png";

        let mut state = MediaCollapseState::new(false);
        assert!(!state.default_collapsed());
        assert!(state.is_embed_expanded(post_a));
        assert!(state.is_image_expanded(post_a, img));

        assert!(!state.toggle_embed(post_a));
        assert!(!state.is_embed_expanded(post_a));
        assert!(state.is_embed_expanded(post_b));

        assert!(!state.toggle_image(post_a, img));
        assert!(!state.is_image_expanded(post_a, img));
        assert!(state.is_image_expanded(post_b, img));

        // set_default_collapsed updates default without clearing explicit overrides.
        state.set_default_collapsed(true);
        assert!(state.default_collapsed());
        assert!(!state.is_embed_expanded(post_b));
        assert!(!state.is_image_expanded(post_b, img));
        assert!(state.toggle_embed(post_a));
        assert!(state.is_embed_expanded(post_a));

        // apply_global_command updates default AND clears overrides.
        state.apply_global_command(true);
        assert!(state.default_collapsed());
        assert!(!state.is_embed_expanded(post_a));
        assert!(!state.is_image_expanded(post_a, img));

        state.apply_global_command(false);
        assert!(!state.default_collapsed());
        assert!(state.is_embed_expanded(post_a));
        assert!(state.is_image_expanded(post_a, img));
    }
}
