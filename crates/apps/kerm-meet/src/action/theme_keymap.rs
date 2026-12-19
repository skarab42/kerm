//! Reducer handlers for custom theme and keymap reload and file-lifecycle outcomes.

use kerm_tui::ThemeFileOutcome;
use rust_i18n::t;

use super::{Action, Effect};
use crate::state::AppState;

pub(super) fn reduce_config_action(state: &mut AppState, action: Action) -> Vec<Effect> {
    match action {
        Action::KeymapsReloaded(registry) => {
            let count = registry.custom_count();
            state.reload_keymaps(registry);
            state.set_info_banner(t!("keymap.reloaded", count = count).into_owned());
            Vec::new()
        }
        Action::KeymapFileResult(outcome) => apply_keymap_file_result(state, outcome),
        Action::ThemesReloaded(registry) => {
            let count = registry.custom_count();
            state.reload_themes(registry);
            state.set_info_banner(t!("theme.reloaded", count = count).into_owned());
            Vec::new()
        }
        Action::ThemeFileResult(mut outcome) => {
            let activated = if let ThemeFileOutcome::Created { name, registry, .. } = &mut outcome {
                state.theme_registry =
                    kerm_tui::ThemeRegistry::from_palette_registry(std::mem::take(registry));
                state.apply_theme_name(name);
                Some(state.theme_name.clone())
            } else {
                None
            };
            let (kind, suffix, val) = kerm_tui::theme_file_outcome_banner_parts(outcome);
            let key = format!("theme.{suffix}");
            let msg = t!(
                &key,
                path = val.as_str(),
                name = val.as_str(),
                detail = val.as_str()
            )
            .into_owned();
            if kind == kerm_tui::BannerKind::Info {
                state.set_info_banner(msg);
            } else {
                state.set_error_banner(msg);
            }
            activated.map_or_else(Vec::new, |name| vec![Effect::SaveTheme(name)])
        }
        _ => Vec::new(),
    }
}

fn apply_keymap_file_result(
    state: &mut AppState,
    outcome: kerm_tui::KeymapFileOutcome,
) -> Vec<Effect> {
    let mut created_name = None;
    let banner = kerm_tui::apply_keymap_file_outcome(outcome, |name, registry| {
        state.keymap_registry = registry;
        state.apply_keymap_name(&name);
        created_name = Some(state.keymap_name.clone());
    });
    let key = format!("keymap.{}", banner.suffix);
    let detail_str = if banner.detail.is_empty() {
        banner.value.as_str()
    } else {
        banner.detail.as_str()
    };
    let text = t!(
        &key,
        path = banner.value.as_str(),
        name = banner.value.as_str(),
        items = banner.detail.as_str(),
        sections = banner.detail.as_str(),
        detail = detail_str,
        count = banner.count
    )
    .into_owned();
    match banner.kind {
        kerm_tui::BannerKind::Info => state.set_info_banner(text),
        kerm_tui::BannerKind::Error => state.set_error_banner(text),
    }
    created_name.into_iter().map(Effect::SaveKeymap).collect()
}
