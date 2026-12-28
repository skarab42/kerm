//! Reducer handlers for `/theme` commands and custom theme/keymap reload and file-lifecycle outcomes.

use kerm_tui::ThemeFileOutcome;
use rust_i18n::t;

use super::{Action, Effect};
use crate::state::AppState;

pub(super) fn handle_theme_command(state: &mut AppState, arg: &str) -> Vec<Effect> {
    match kerm_tui::parse_theme_command_arg(arg) {
        kerm_tui::ThemeCommandArg::Picker => {
            state.open_theme_picker();
            Vec::new()
        }
        kerm_tui::ThemeCommandArg::Reload => vec![Effect::ReloadThemes],
        kerm_tui::ThemeCommandArg::New(raw_name) => handle_theme_new(state, raw_name),
        kerm_tui::ThemeCommandArg::Edit(explicit) => handle_theme_edit(state, explicit),
        kerm_tui::ThemeCommandArg::Auto(auto_arg) => handle_theme_auto(state, auto_arg),
        kerm_tui::ThemeCommandArg::Select(name) => {
            if let Some(entry) = state.theme_registry.find(name) {
                let canonical = entry.name.clone();
                apply_selected_theme(state, &canonical)
            } else {
                state.set_error_banner(
                    t!(
                        "error.unknown_theme",
                        themes = state.theme_registry.available_names()
                    )
                    .into_owned(),
                );
                Vec::new()
            }
        }
    }
}

fn handle_theme_auto(state: &mut AppState, arg: kerm_tui::AutoThemeArg<'_>) -> Vec<Effect> {
    match state.theme_registry.apply_auto_arg(
        &state.theme_name,
        arg,
        &mut state.theme_auto,
        (state.detected_color_scheme, state.theme.monochrome),
    ) {
        Ok(resolved) => {
            state.set_resolved_theme(resolved);
            let msg = if state.theme_auto {
                t!("theme.auto_on")
            } else {
                t!("theme.auto_off")
            };
            state.set_info_banner(msg.into_owned());
            vec![Effect::SaveTheme {
                name: state.theme_name.clone(),
                auto: state.theme_auto,
            }]
        }
        Err(raw) => {
            state.set_error_banner(t!("theme.auto_invalid", arg = raw).into_owned());
            Vec::new()
        }
    }
}

fn apply_selected_theme(state: &mut AppState, canonical: &str) -> Vec<Effect> {
    let resolved = state.theme_registry.select_for_scheme(
        canonical,
        &mut state.theme_auto,
        state.detected_color_scheme,
        state.theme.monochrome,
    );
    state.set_resolved_theme(resolved);
    state.set_info_banner(t!("theme.switched", theme = state.theme_name.as_str()).into_owned());
    vec![Effect::SaveTheme {
        name: state.theme_name.clone(),
        auto: state.theme_auto,
    }]
}

fn handle_theme_new(state: &mut AppState, raw_name: Option<&str>) -> Vec<Effect> {
    let Some(raw_name) = raw_name else {
        state.set_error_banner(t!("theme.new_usage").into_owned());
        return Vec::new();
    };
    let Some(name) = kerm_tui::normalize_custom_theme_name(raw_name) else {
        state.set_error_banner(t!("theme.edit_invalid", name = raw_name).into_owned());
        return Vec::new();
    };
    vec![Effect::CreateTheme {
        name,
        source: state.theme_registry.active_source_palette_for_scheme(
            &state.theme_name,
            state.theme_auto,
            state.detected_color_scheme,
        ),
    }]
}

fn handle_theme_edit(state: &mut AppState, explicit: Option<&str>) -> Vec<Effect> {
    match kerm_tui::resolve_theme_edit_target(&state.theme_registry, &state.theme_name, explicit) {
        Ok(name) => vec![Effect::EditTheme { name }],
        Err(kerm_tui::ThemeEditTargetError::BuiltInActive) => {
            let active = state.theme_name.as_str();
            state.set_error_banner(t!("theme.edit_builtin", name = active).into_owned());
            Vec::new()
        }
        Err(kerm_tui::ThemeEditTargetError::InvalidName(raw_name)) => {
            state.set_error_banner(t!("theme.edit_invalid", name = raw_name).into_owned());
            Vec::new()
        }
    }
}

fn handle_color_scheme_changed(state: &mut AppState, scheme: kerm_tui::ColorScheme) -> Vec<Effect> {
    state.detected_color_scheme = Some(scheme);
    if state.theme_auto && !matches!(state.overlay, crate::state::Overlay::ThemePicker(_)) {
        let current = state.theme_name.clone();
        state.apply_theme_name(&current);
    }
    Vec::new()
}

pub(super) fn reduce_config_action(state: &mut AppState, action: Action) -> Vec<Effect> {
    match action {
        Action::ColorSchemeChanged(scheme) => handle_color_scheme_changed(state, scheme),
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
            activated.map_or_else(Vec::new, |name| {
                vec![Effect::SaveTheme {
                    name,
                    auto: state.theme_auto,
                }]
            })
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
