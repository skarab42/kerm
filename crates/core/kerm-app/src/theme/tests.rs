use std::{fs, io};

use super::{
    AutoThemeArg, ColorScheme, NamedColor, PaletteRegistry, Rgb, ThemeColor, ThemeCommandArg,
    ThemePalette, ThemePreset, apca_lc, create_theme_file, is_pure_black_or_white,
    nick_color_index, normalize_custom_theme_name, parse_color, parse_theme_command_arg,
    resolve_existing_theme_file, wcag_contrast_ratio,
};

#[test]
fn nick_color_index_is_deterministic_and_handles_zero_len() {
    assert_eq!(nick_color_index("alice", 0), 0);
    assert_eq!(nick_color_index("alice", 6), nick_color_index("alice", 6));
    let palette = ThemePalette::from_preset(ThemePreset::Kerm);
    assert_eq!(palette.nick_color("alice"), palette.nick_color("alice"));
}

#[test]
fn all_presets_have_pairing_invariants_adaptive_text_and_light_flag() {
    assert_eq!(ThemePreset::ALL.len(), 14);
    for &preset in ThemePreset::ALL {
        let palette = ThemePalette::from_preset(preset);
        assert_eq!(
            preset.is_light(),
            palette.is_light,
            "preset {} is_light() mismatch with palette.is_light",
            preset.as_str()
        );
        assert_eq!(preset.counterpart().counterpart(), preset);
        assert_ne!(preset.counterpart().is_light(), preset.is_light());
        assert!(preset.with_light(true).is_light());
        assert!(!preset.with_light(false).is_light());
        assert_eq!(palette.text, ThemeColor::Reset);
        assert!(
            !palette.nick_palette.contains(&palette.accent),
            "preset {} nick_palette must not collide with primary accent",
            preset.as_str()
        );
    }
}

#[test]
fn parse_color_accepts_hex_named_indexed_and_reset() -> Result<(), Box<dyn std::error::Error>> {
    assert_eq!(parse_color("reset")?, ThemeColor::Reset);
    assert_eq!(parse_color(" #f0a ")?, ThemeColor::rgb(0xff, 0x00, 0xaa));
    assert_eq!(parse_color("#112233")?, ThemeColor::rgb(0x11, 0x22, 0x33));
    assert_eq!(parse_color("#e609eeff")?, ThemeColor::rgb(0xe6, 0x09, 0xee));
    assert_eq!(parse_color("141")?, ThemeColor::Indexed(141));
    assert_eq!(parse_color("cyan")?, ThemeColor::Named(NamedColor::Cyan));
    assert_eq!(
        parse_color("dark-gray")?,
        ThemeColor::Named(NamedColor::DarkGray)
    );
    assert_eq!(
        parse_color("Dark_Grey")?,
        ThemeColor::Named(NamedColor::DarkGray)
    );
    assert!(parse_color("#ggg").is_err());
    assert!(parse_color("#gggggggg").is_err());
    assert!(parse_color("not-a-color").is_err());
    Ok(())
}

fn sample_mixed_palette() -> ThemePalette {
    ThemePalette {
        is_light: true,
        surface_bg: ThemeColor::Rgb(Rgb::new(0xfa, 0xf8, 0xf5)),
        surface_fg: ThemeColor::Rgb(Rgb::new(0x1e, 0x1e, 0x2e)),
        surface_base: Some(ThemeColor::Rgb(Rgb::new(0xfa, 0xf8, 0xf5))),
        surface_panel: Some(ThemeColor::Named(NamedColor::Gray)),
        surface_input: Some(ThemeColor::Indexed(254)),
        surface_elevated: None,
        accent: ThemeColor::Named(NamedColor::Cyan),
        accent_secondary: ThemeColor::Named(NamedColor::LightMagenta),
        badge_fg: ThemeColor::Named(NamedColor::Black),
        border_active: ThemeColor::Indexed(141),
        border_inactive: ThemeColor::Named(NamedColor::DarkGray),
        divider: ThemeColor::Named(NamedColor::Gray),
        text: ThemeColor::Reset,
        text_muted: ThemeColor::Named(NamedColor::White),
        selection_bg: ThemeColor::Named(NamedColor::Blue),
        selection_fg: ThemeColor::Named(NamedColor::LightYellow),
        badge_unread: ThemeColor::Named(NamedColor::Green),
        badge_mention: ThemeColor::Named(NamedColor::LightRed),
        status_online: ThemeColor::Named(NamedColor::LightGreen),
        status_away: ThemeColor::Named(NamedColor::Yellow),
        status_dnd: ThemeColor::Named(NamedColor::Red),
        status_offline: ThemeColor::Named(NamedColor::Magenta),
        error: ThemeColor::Named(NamedColor::LightBlue),
        nick_palette: [
            ThemeColor::Named(NamedColor::LightCyan),
            ThemeColor::rgb(0x12, 0x34, 0x56),
            ThemeColor::Indexed(42),
            ThemeColor::Reset,
            ThemeColor::Named(NamedColor::DarkGray),
            ThemeColor::Named(NamedColor::LightMagenta),
        ],
    }
}

#[test]
fn create_theme_file_preserves_is_light_surface_tokens_and_all_variants() -> Result<(), io::Error> {
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path();
    let custom = sample_mixed_palette();
    let path = create_theme_file(dir, "mixed", custom)?;
    let raw = fs::read_to_string(&path)?;
    assert!(raw.contains("is_light = true"));
    assert!(raw.contains("surface_bg = \"#faf8f5\""));
    assert!(raw.contains("surface_fg = \"#1e1e2e\""));
    assert!(raw.contains("surface_base = \"#faf8f5\""));
    assert!(raw.contains("surface_panel = \"gray\""));
    assert!(raw.contains("surface_input = \"254\""));
    assert!(raw.contains("surface_elevated = \"reset\""));

    let reg = PaletteRegistry::load_from_dir(dir);
    let Some(entry) = reg.find("mixed") else {
        return Err(io::Error::other("mixed palette should load cleanly"));
    };
    assert!(entry.is_custom);
    assert_eq!(entry.palette, custom);
    assert_eq!(resolve_existing_theme_file(dir, "MIXED")?, path);

    Ok(())
}

#[test]
fn custom_light_theme_omitting_tokens_inherits_light_defaults() -> Result<(), io::Error> {
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path();
    let path = dir.join("daylight.toml");
    fs::write(&path, "is_light = true\naccent = \"#2255aa\"\n")?;

    let reg = PaletteRegistry::load_from_dir(dir);
    let Some(entry) = reg.find("daylight") else {
        return Err(io::Error::other("daylight palette should load cleanly"));
    };
    assert!(entry.is_custom);
    assert!(entry.palette.is_light);
    assert_eq!(
        entry.palette.surface_bg,
        ThemePalette::KERM_LIGHT.surface_bg
    );
    assert_eq!(
        entry.palette.surface_fg,
        ThemePalette::KERM_LIGHT.surface_fg
    );
    assert_ne!(entry.palette.surface_bg, ThemePalette::KERM.surface_bg);
    assert_ne!(entry.palette.surface_fg, ThemePalette::KERM.surface_fg);
    assert_eq!(
        entry.palette,
        ThemePalette {
            accent: ThemeColor::rgb(0x22, 0x55, 0xaa),
            ..ThemePalette::KERM_LIGHT
        }
    );

    Ok(())
}

#[test]
fn parses_theme_command_arg_and_rejects_invalid_names() {
    assert_eq!(parse_theme_command_arg(""), ThemeCommandArg::Picker);
    assert_eq!(parse_theme_command_arg("reload"), ThemeCommandArg::Reload);
    assert_eq!(
        parse_theme_command_arg("new nord"),
        ThemeCommandArg::New(Some("nord"))
    );
    assert_eq!(
        parse_theme_command_arg("edit my-theme"),
        ThemeCommandArg::Edit(Some("my-theme"))
    );
    assert_eq!(
        parse_theme_command_arg("tokyo-night"),
        ThemeCommandArg::Select("tokyo-night")
    );
    assert_eq!(
        parse_theme_command_arg("auto"),
        ThemeCommandArg::Auto(AutoThemeArg::Toggle)
    );
    assert_eq!(
        parse_theme_command_arg("  AUTO  "),
        ThemeCommandArg::Auto(AutoThemeArg::Toggle)
    );
    assert_eq!(
        parse_theme_command_arg("auto on"),
        ThemeCommandArg::Auto(AutoThemeArg::On)
    );
    assert_eq!(
        parse_theme_command_arg("AUTO   OFF"),
        ThemeCommandArg::Auto(AutoThemeArg::Off)
    );
    assert_eq!(
        parse_theme_command_arg("auto bogus"),
        ThemeCommandArg::Auto(AutoThemeArg::Invalid("bogus"))
    );
    assert_eq!(
        parse_theme_command_arg("auto-dark"),
        ThemeCommandArg::Select("auto-dark")
    );
    assert_eq!(normalize_custom_theme_name("auto"), None);
    assert_eq!(normalize_custom_theme_name("AUTO"), None);
    assert_eq!(normalize_custom_theme_name("kerm"), None);
    assert_eq!(normalize_custom_theme_name("kerm-light"), None);
    assert_eq!(normalize_custom_theme_name("../evil"), None);
    assert_eq!(
        normalize_custom_theme_name("My-Nord"),
        Some("my-nord".to_owned())
    );
}

fn expect_rgb(color: ThemeColor, label: &str) -> Rgb {
    match color {
        ThemeColor::Rgb(rgb) => rgb,
        other => {
            assert!(
                matches!(other, ThemeColor::Rgb(_)),
                "built-in token `{label}` must be Rgb, got {other:?}"
            );
            Rgb::new(0, 0, 0)
        }
    }
}

fn all_palette_colors(palette: &ThemePalette) -> Vec<(&'static str, ThemeColor)> {
    let mut colors = vec![
        ("surface_bg", palette.surface_bg),
        ("surface_fg", palette.surface_fg),
        ("accent", palette.accent),
        ("accent_secondary", palette.accent_secondary),
        ("badge_fg", palette.badge_fg),
        ("border_active", palette.border_active),
        ("border_inactive", palette.border_inactive),
        ("divider", palette.divider),
        ("text_muted", palette.text_muted),
        ("selection_bg", palette.selection_bg),
        ("selection_fg", palette.selection_fg),
        ("badge_unread", palette.badge_unread),
        ("badge_mention", palette.badge_mention),
        ("status_online", palette.status_online),
        ("status_away", palette.status_away),
        ("status_dnd", palette.status_dnd),
        ("status_offline", palette.status_offline),
        ("error", palette.error),
    ];
    for (name, surface) in [
        ("surface_base", palette.surface_base),
        ("surface_panel", palette.surface_panel),
        ("surface_input", palette.surface_input),
        ("surface_elevated", palette.surface_elevated),
    ] {
        assert!(
            surface.is_some(),
            "built-in preset token `{name}` must be populated"
        );
        if let Some(color) = surface {
            colors.push((name, color));
        }
    }
    for color in palette.nick_palette {
        colors.push(("nick_palette", color));
    }
    colors
}

#[test]
fn builtin_presets_forbid_pure_black_or_white() {
    for &preset in ThemePreset::ALL {
        let palette = ThemePalette::from_preset(preset);
        for (name, color) in all_palette_colors(&palette) {
            let rgb = expect_rgb(color, name);
            assert!(
                !is_pure_black_or_white(rgb),
                "preset `{}` token `{name}` uses forbidden pure black/white: {rgb:?}",
                preset.as_str()
            );
        }
    }
}

fn assert_preset_contrast(preset: ThemePreset) {
    let p = ThemePalette::from_preset(preset);
    let name = preset.as_str();
    let surface_back = expect_rgb(p.surface_bg, "surface_bg");
    let surface_text = expect_rgb(p.surface_fg, "surface_fg");
    let muted = expect_rgb(p.text_muted, "text_muted");
    let divider = expect_rgb(p.divider, "divider");
    let selection_back = expect_rgb(p.selection_bg, "selection_bg");
    let selection_text = expect_rgb(p.selection_fg, "selection_fg");
    let focus = expect_rgb(p.border_active, "border_active");
    let accent = expect_rgb(p.accent, "accent");

    let body_lc = apca_lc(surface_text, surface_back).abs();
    let sel_lc = apca_lc(selection_text, selection_back).abs();
    let muted_lc = apca_lc(muted, surface_back).abs();
    let divider_lc = apca_lc(divider, surface_back).abs();
    let focus_lc = apca_lc(focus, surface_back).abs();
    let accent_lc = apca_lc(accent, surface_back).abs();
    let focus_wcag = wcag_contrast_ratio(focus, surface_back);
    let accent_wcag = wcag_contrast_ratio(accent, surface_back);

    assert!(
        body_lc >= 75.0,
        "{name}: surface_fg/surface_bg |Lc|={body_lc:.2} < 75"
    );
    assert!(
        sel_lc >= 75.0,
        "{name}: selection_fg/selection_bg |Lc|={sel_lc:.2} < 75"
    );
    assert!(
        muted_lc >= 60.0,
        "{name}: text_muted/surface_bg |Lc|={muted_lc:.2} < 60"
    );
    assert!(
        (18.0..=30.0).contains(&divider_lc),
        "{name}: divider/surface_bg |Lc|={divider_lc:.2} outside 18..=30"
    );
    assert!(
        focus_lc >= 45.0,
        "{name}: border_active/surface_bg |Lc|={focus_lc:.2} < 45"
    );
    assert!(
        focus_wcag >= 3.0,
        "{name}: border_active/surface_bg WCAG={focus_wcag:.2} < 3.0"
    );
    assert!(
        accent_lc >= 45.0,
        "{name}: accent/surface_bg |Lc|={accent_lc:.2} < 45"
    );
    assert!(
        accent_wcag >= 3.0,
        "{name}: accent/surface_bg WCAG={accent_wcag:.2} < 3.0"
    );
}

fn assert_tokens_wcag_over_surfaces(
    preset_name: &str,
    tokens: &[(&str, ThemeColor)],
    surfaces: &[(&str, Rgb)],
    min_ratio: f64,
) {
    for &(tok_name, tok_color) in tokens {
        let fg = expect_rgb(tok_color, tok_name);
        for &(surf_name, bg) in surfaces {
            let ratio = wcag_contrast_ratio(fg, bg);
            assert!(
                ratio >= min_ratio,
                "{preset_name}: {tok_name} over {surf_name} WCAG={ratio:.2} < {min_ratio:.1}"
            );
        }
    }
}

fn preset_tonal_surfaces(p: &ThemePalette) -> [(&'static str, Rgb); 4] {
    [
        ("surface_base", p.surface_base),
        ("surface_panel", p.surface_panel),
        ("surface_input", p.surface_input),
        ("surface_elevated", p.surface_elevated),
    ]
    .map(|(label, color)| (label, expect_rgb(color.unwrap_or(ThemeColor::Reset), label)))
}

fn assert_preset_wcag_aa_across_surfaces(preset: ThemePreset) {
    let p = ThemePalette::from_preset(preset);
    let name = preset.as_str();
    let surfaces = preset_tonal_surfaces(&p);

    let text_tokens = [
        ("surface_fg", p.surface_fg),
        ("text_muted", p.text_muted),
        ("accent", p.accent),
        ("accent_secondary", p.accent_secondary),
        ("badge_unread", p.badge_unread),
        ("badge_mention", p.badge_mention),
        ("error", p.error),
    ];
    assert_tokens_wcag_over_surfaces(name, &text_tokens, &surfaces, 4.5);
    let nick_tokens = p.nick_palette.map(|color| ("nick_palette", color));
    assert_tokens_wcag_over_surfaces(name, &nick_tokens, &surfaces, 4.5);

    let sel_bg = [("selection_bg", expect_rgb(p.selection_bg, "selection_bg"))];
    assert_tokens_wcag_over_surfaces(name, &[("selection_fg", p.selection_fg)], &sel_bg, 4.5);

    let badge_bgs = [
        ("accent", p.accent),
        ("accent_secondary", p.accent_secondary),
        ("badge_unread", p.badge_unread),
        ("badge_mention", p.badge_mention),
        ("error", p.error),
    ]
    .map(|(label, color)| (label, expect_rgb(color, label)));
    assert_tokens_wcag_over_surfaces(name, &[("badge_fg", p.badge_fg)], &badge_bgs, 4.5);

    let ui_tokens = [
        ("border_active", p.border_active),
        ("border_inactive", p.border_inactive),
        ("status_online", p.status_online),
        ("status_away", p.status_away),
        ("status_dnd", p.status_dnd),
        ("status_offline", p.status_offline),
    ];
    assert_tokens_wcag_over_surfaces(name, &ui_tokens, &surfaces, 3.0);
}

#[test]
fn builtin_presets_satisfy_three_tier_apca_and_wcag_aa_across_all_surfaces() {
    for &preset in ThemePreset::ALL {
        assert_preset_contrast(preset);
        assert_preset_wcag_aa_across_surfaces(preset);
    }
}

#[test]
fn custom_toml_theme_is_accepted_even_when_low_contrast() -> Result<(), io::Error> {
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("whisper.toml"),
        "surface_bg = \"#202020\"\nsurface_fg = \"#303030\"\n",
    )?;

    let reg = PaletteRegistry::load_from_dir(dir.path());
    let Some(entry) = reg.find("whisper") else {
        return Err(io::Error::other(
            "custom low-contrast theme should still load",
        ));
    };
    assert!(entry.is_custom);
    assert_eq!(entry.palette.surface_fg, ThemeColor::rgb(0x30, 0x30, 0x30));

    Ok(())
}

#[test]
fn builtin_presets_have_distinct_tonal_surface_steps() {
    for &preset in ThemePreset::ALL {
        let p = ThemePalette::from_preset(preset);
        let surfaces = [
            p.surface_base,
            p.surface_panel,
            p.surface_input,
            p.surface_elevated,
        ];
        for (idx, surface) in surfaces.iter().enumerate() {
            assert!(
                surface.is_some(),
                "preset {} surface #{idx} must be Some",
                preset.as_str()
            );
            if let Some(color) = surface {
                assert_ne!(
                    *color,
                    p.selection_bg,
                    "preset {} surface #{idx} must stay distinct from selection_bg",
                    preset.as_str()
                );
            }
            for other in &surfaces[idx + 1..] {
                assert_ne!(
                    *surface,
                    *other,
                    "preset {} surface steps must be distinct",
                    preset.as_str()
                );
            }
        }
    }
}

#[test]
fn surface_elevation_tokens_parse_hex_reset_inherit_and_reject_invalid() -> Result<(), io::Error> {
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path();

    fs::write(
        dir.join("transparent.toml"),
        "surface_base = \"reset\"\n\
         surface_panel = \"#202230\"\n\
         surface_input = \"reset\"\n",
    )?;
    fs::write(
        dir.join("badsurface.toml"),
        "surface_elevated = \"not-a-color\"\n",
    )?;

    let reg = PaletteRegistry::load_from_dir(dir);
    assert!(reg.find("badsurface").is_none());

    let Some(entry) = reg.find("transparent") else {
        return Err(io::Error::other("transparent palette should load cleanly"));
    };
    assert_eq!(entry.palette.surface_base, None);
    assert_eq!(
        entry.palette.surface_panel,
        Some(ThemeColor::rgb(0x20, 0x22, 0x30))
    );
    assert_eq!(entry.palette.surface_input, None);
    // Omitted surface_elevated inherits from base KERM preset.
    assert_eq!(
        entry.palette.surface_elevated,
        ThemePalette::KERM.surface_elevated
    );

    // Round-trip a palette with all None surface tokens through create_theme_file.
    let all_transparent = ThemePalette {
        surface_base: None,
        surface_panel: None,
        surface_input: None,
        surface_elevated: None,
        ..ThemePalette::KERM
    };
    let path = create_theme_file(dir, "clear", all_transparent)?;
    let raw = fs::read_to_string(&path)?;
    assert!(raw.contains("surface_base = \"reset\""));
    assert!(raw.contains("surface_panel = \"reset\""));
    assert!(raw.contains("surface_input = \"reset\""));
    assert!(raw.contains("surface_elevated = \"reset\""));

    let reloaded = PaletteRegistry::load_from_dir(dir);
    let Some(clear) = reloaded.find("clear") else {
        return Err(io::Error::other("clear palette should reload cleanly"));
    };
    assert_eq!(clear.palette, all_transparent);

    Ok(())
}

#[test]
fn contrast_helpers_match_known_reference_points() {
    let black = Rgb::new(0, 0, 0);
    let white = Rgb::new(255, 255, 255);
    assert!(is_pure_black_or_white(black));
    assert!(is_pure_black_or_white(white));
    assert!(!is_pure_black_or_white(Rgb::new(24, 24, 37)));

    assert!(apca_lc(black, white) > 105.0);
    assert!(apca_lc(white, black) < -105.0);
    assert!(apca_lc(black, black).abs() < f64::EPSILON);
    assert!((wcag_contrast_ratio(black, white) - 21.0).abs() < 0.01);
    assert!((wcag_contrast_ratio(white, white) - 1.0).abs() < 0.01);
}

#[test]
fn resolve_for_scheme_switches_all_builtin_families_and_respects_auto_and_none() {
    let reg = PaletteRegistry::builtin();
    for &preset in ThemePreset::ALL {
        let name = preset.as_str();
        // Locked (auto == false) or unknown host scheme (None) keeps exact preset.
        assert_eq!(
            reg.resolve_for_scheme(name, false, Some(ColorScheme::Light))
                .0,
            name
        );
        assert_eq!(
            reg.resolve_for_scheme(name, false, Some(ColorScheme::Dark))
                .0,
            name
        );
        assert_eq!(reg.resolve_for_scheme(name, true, None).0, name);

        // Auto enabled with known scheme resolves to matching family polarity.
        let (dark_name, dark_pal) = reg.resolve_for_scheme(name, true, Some(ColorScheme::Dark));
        assert_eq!(dark_name, preset.with_light(false).as_str());
        assert!(!dark_pal.is_light);

        let (light_name, light_pal) = reg.resolve_for_scheme(name, true, Some(ColorScheme::Light));
        assert_eq!(light_name, preset.with_light(true).as_str());
        assert!(light_pal.is_light);
    }

    assert!(ColorScheme::Light.is_light());
    assert!(!ColorScheme::Dark.is_light());
    assert_eq!(
        reg.active_source_palette_for_scheme("tokyo-night", true, Some(ColorScheme::Light)),
        ThemePalette::from_preset(ThemePreset::TokyoDay)
    );
}

#[test]
fn resolve_for_scheme_pairs_custom_themes_by_naming_convention() -> Result<(), io::Error> {
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path();
    for (file, body) in [
        ("nord.toml", "is_light = false\naccent = \"#88c0d0\"\n"),
        ("nord-light.toml", "is_light = true\naccent = \"#5e81ac\"\n"),
        (
            "solar-dark.toml",
            "is_light = false\naccent = \"#268bd2\"\n",
        ),
        (
            "solar-light.toml",
            "is_light = true\naccent = \"#b58900\"\n",
        ),
    ] {
        fs::write(dir.join(file), body)?;
    }

    let reg = PaletteRegistry::load_from_dir(dir);
    for (base, auto, scheme, expected) in [
        ("nord", true, Some(ColorScheme::Light), "nord-light"),
        ("nord-light", true, Some(ColorScheme::Dark), "nord"),
        ("nord", true, Some(ColorScheme::Dark), "nord"),
        ("nord", false, Some(ColorScheme::Light), "nord"),
        ("solar-dark", true, Some(ColorScheme::Light), "solar-light"),
        ("solar-light", true, Some(ColorScheme::Dark), "solar-dark"),
    ] {
        assert_eq!(reg.resolve_for_scheme(base, auto, scheme).0, expected);
    }
    Ok(())
}

#[test]
fn resolve_for_scheme_ignores_unpaired_and_wrong_polarity_custom_counterparts()
-> Result<(), io::Error> {
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path();
    fs::write(
        dir.join("solo.toml"),
        "is_light = false\naccent = \"#ff8800\"\n",
    )?;
    fs::write(
        dir.join("broken.toml"),
        "is_light = false\naccent = \"#aa0000\"\n",
    )?;
    fs::write(
        dir.join("broken-light.toml"),
        "is_light = false\naccent = \"#00aa00\"\n",
    )?;

    let reg = PaletteRegistry::load_from_dir(dir);
    assert_eq!(
        reg.resolve_for_scheme("solo", true, Some(ColorScheme::Light))
            .0,
        "solo"
    );
    assert_eq!(
        reg.resolve_for_scheme("broken", true, Some(ColorScheme::Light))
            .0,
        "broken"
    );
    Ok(())
}

#[test]
fn should_keep_auto_on_select_preserves_matching_polarity_and_disables_opposite() {
    let reg = PaletteRegistry::builtin();

    assert!(!reg.should_keep_auto_on_select("kerm", false, Some(ColorScheme::Dark)));
    assert!(!reg.should_keep_auto_on_select("kerm", false, None));
    assert!(reg.should_keep_auto_on_select("kerm", true, None));
    assert!(reg.should_keep_auto_on_select("kerm-light", true, None));
    assert!(reg.should_keep_auto_on_select("tokyo-night", true, Some(ColorScheme::Dark)));
    assert!(reg.should_keep_auto_on_select("tokyo-day", true, Some(ColorScheme::Light)));
    assert!(!reg.should_keep_auto_on_select("tokyo-day", true, Some(ColorScheme::Dark)));
    assert!(!reg.should_keep_auto_on_select("tokyo-night", true, Some(ColorScheme::Light)));
}
