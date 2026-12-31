use std::{fs, io};

use ratatui::{
    Terminal,
    backend::TestBackend,
    layout::Rect,
    style::{Color, Modifier, Style},
    widgets::Paragraph,
};

use super::{
    ColorScheme, NamedColor, Theme, ThemeColor, ThemeCommandArg, ThemePalette, ThemePreset,
    ThemeRegistry, clear_surface_rect, create_theme_file, dim_backdrop, fill_surface,
    normalize_custom_theme_name, parse_theme_command_arg, resolve_existing_theme_file,
    to_ratatui_color,
};

#[test]
fn nick_color_is_deterministic_across_calls() {
    let theme = Theme::from_preset(ThemePreset::Kerm);
    assert_eq!(theme.nick_color("alice"), theme.nick_color("alice"));
}

#[test]
fn all_presets_construct_distinct_accents_and_adaptive_text() {
    let kerm = Theme::from_preset(ThemePreset::Kerm);
    let tokyo = Theme::from_preset(ThemePreset::TokyoNight);
    let laurent = Theme::from_preset(ThemePreset::Laurent);
    let light = Theme::from_preset(ThemePreset::KermLight);
    assert_ne!(kerm.accent, tokyo.accent);
    assert_ne!(tokyo.accent, laurent.accent);
    assert_ne!(laurent.accent, light.accent);
    assert_ne!(kerm.accent, light.accent);
    for preset in ThemePreset::ALL {
        let palette = ThemePalette::from_preset(*preset);
        let theme = Theme::from_preset(*preset);
        assert!(theme.surface_base.is_some());
        assert!(theme.surface_panel.is_some());
        assert!(theme.surface_input.is_some());
        assert!(theme.surface_elevated.is_some());
        assert_eq!(theme.text, to_ratatui_color(palette.surface_fg));
        assert!(
            !theme.nick_palette.contains(&theme.accent),
            "preset {} nick_palette must not collide with primary accent",
            preset.as_str()
        );
    }
}

#[test]
fn monochrome_theme_uses_reset_colors_and_reversed_selection() {
    let mono = Theme::resolve(ThemePreset::Kerm, true);
    assert!(mono.monochrome);
    assert_eq!(mono.surface_base, None);
    assert_eq!(mono.surface_panel, None);
    assert_eq!(mono.surface_input, None);
    assert_eq!(mono.surface_elevated, None);
    assert_eq!(mono.text, Color::Reset);
    assert_eq!(mono.accent, Color::Reset);
    assert_eq!(mono.selection_bg, Color::Reset);
    assert_eq!(mono.surface_style(Some(Color::Red)), Style::new());
    assert!(!mono.has_elevated_surface());
    assert!(!mono.has_input_surface());
    assert!(!mono.has_panel_surface());
    assert!(
        mono.selection_style()
            .add_modifier
            .contains(Modifier::REVERSED)
    );
    assert!(mono.pill_style().add_modifier.contains(Modifier::REVERSED));
}

#[test]
fn missing_dir_loads_only_builtins() -> Result<(), io::Error> {
    let tmp = tempfile::tempdir()?;
    let reg = ThemeRegistry::load_from_dir(&tmp.path().join("missing"));
    assert_eq!(reg.entries().len(), ThemePreset::ALL.len());
    assert_eq!(reg.custom_count(), 0);
    assert_eq!(reg.available_names(), ThemePreset::available_names());
    assert_eq!(
        reg.theme_names(),
        ThemePreset::ALL
            .iter()
            .map(|p| p.as_str())
            .collect::<Vec<_>>()
    );
    Ok(())
}

#[test]
fn loads_custom_themes_with_color_formats_defaults_and_sorting() -> Result<(), io::Error> {
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path();

    fs::write(
        dir.join("Zebra.toml"),
        "accent = \"#ff8800\"\naccent_secondary = \"cyan\"\nborder_inactive = \"141\"\ntext = \"reset\"\n",
    )?;
    fs::write(
        dir.join("alpha.toml"),
        "accent = \"#112233\"\nnick_palette = [\"#aa0000\", \"#00bb00\"]\n",
    )?;
    fs::write(dir.join("notes.txt"), "not a theme")?;

    let reg = ThemeRegistry::load_from_dir(dir);
    assert_eq!(reg.custom_count(), 2);
    let mut expected_names: Vec<&str> = ThemePreset::ALL.iter().map(|p| p.as_str()).collect();
    expected_names.extend(["alpha", "zebra"]);
    assert_eq!(reg.theme_names(), expected_names);

    let Some(zebra) = reg.find("ZEBRA") else {
        return Err(io::Error::other("zebra theme should be loaded"));
    };
    assert!(zebra.is_custom);
    assert_eq!(zebra.name, "zebra");
    assert_eq!(zebra.theme.accent, Color::Rgb(0xff, 0x88, 0x00));
    assert_eq!(zebra.theme.accent_secondary, Color::Cyan);
    assert_eq!(zebra.theme.border_inactive, Color::Indexed(141));
    assert_eq!(
        zebra.theme.text,
        to_ratatui_color(ThemePalette::KERM.surface_fg)
    );
    assert_eq!(
        zebra.theme.badge_fg,
        Theme::from_preset(ThemePreset::Kerm).badge_fg
    );
    assert_eq!(reg.active_source_theme("zebra"), zebra.theme);
    assert_eq!(
        reg.active_source_theme("unknown"),
        Theme::from_preset(ThemePreset::Kerm)
    );

    let Some(alpha) = reg.find("alpha") else {
        return Err(io::Error::other("alpha theme should be loaded"));
    };
    assert_eq!(alpha.theme.accent, Color::Rgb(0x11, 0x22, 0x33));
    let (r, g) = (Color::Rgb(0xaa, 0x00, 0x00), Color::Rgb(0x00, 0xbb, 0x00));
    assert_eq!(alpha.theme.nick_palette, [r, g, r, g, r, g]);
    assert_eq!(
        alpha.theme.divider,
        Theme::from_preset(ThemePreset::Kerm).divider
    );

    Ok(())
}

#[test]
fn skips_malformed_invalid_color_and_reserved_themes_and_falls_back_bad_nick_palette()
-> Result<(), io::Error> {
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path();

    // Reserved names must be skipped.
    for reserved in ["kerm", "kerm-light", "laurent", "new", "edit", "reload"] {
        fs::write(
            dir.join(format!("{reserved}.toml")),
            "accent = \"#123456\"\n",
        )?;
    }
    // Malformed TOML & invalid token color must be skipped.
    fs::write(dir.join("broken.toml"), "accent = [unclosed\n")?;
    fs::write(dir.join("badcolor.toml"), "accent = \"not-a-color\"\n")?;

    // Empty or invalid nick_palette falls back cleanly to internal default.
    fs::write(
        dir.join("fallback.toml"),
        "accent = \"#abcdef\"\nnick_palette = []\n",
    )?;
    fs::write(
        dir.join("badnick.toml"),
        "nick_palette = [\"#111111\", \"bogus\"]\n",
    )?;

    let reg = ThemeRegistry::load_from_dir(dir);
    assert_eq!(reg.custom_count(), 2);
    let mut expected_names: Vec<&str> = ThemePreset::ALL.iter().map(|p| p.as_str()).collect();
    expected_names.extend(["badnick", "fallback"]);
    assert_eq!(reg.theme_names(), expected_names);

    let Some(fallback) = reg.find("fallback") else {
        return Err(io::Error::other("fallback should load"));
    };
    assert_eq!(fallback.theme.accent, Color::Rgb(0xab, 0xcd, 0xef));
    assert_eq!(
        fallback.theme.nick_palette,
        Theme::from_preset(ThemePreset::Kerm).nick_palette
    );

    let Some(badnick) = reg.find("badnick") else {
        return Err(io::Error::other("badnick should load"));
    };
    assert_eq!(
        badnick.theme.nick_palette,
        Theme::from_preset(ThemePreset::Kerm).nick_palette
    );

    // Built-ins were not shadowed.
    assert_eq!(
        reg.find("kerm").map(|e| e.theme.accent),
        Some(Theme::from_preset(ThemePreset::Kerm).accent)
    );

    Ok(())
}

#[test]
fn resolve_honors_no_color_and_falls_back_to_kerm_when_unknown() -> Result<(), io::Error> {
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path();
    fs::write(dir.join("nord.toml"), "accent = \"#88c0d0\"\n")?;

    let reg = ThemeRegistry::load_from_dir(dir);
    let (name, theme) = reg.resolve("NORD", false);
    assert_eq!(name, "nord");
    assert_eq!(theme.accent, Color::Rgb(0x88, 0xc0, 0xd0));

    let (mono_name, mono_theme) = reg.resolve("nord", true);
    assert_eq!(mono_name, "nord");
    assert!(mono_theme.monochrome);
    assert_eq!(mono_theme.accent, Color::Reset);

    let (fallback_name, fallback_theme) = reg.resolve("missing", false);
    assert_eq!(fallback_name, "kerm");
    assert_eq!(fallback_theme, Theme::from_preset(ThemePreset::Kerm));

    let (light_name, light_theme) =
        reg.resolve_for_scheme("tokyo-night", true, Some(ColorScheme::Light), false);
    assert_eq!(light_name, "tokyo-day");
    assert_eq!(light_theme, Theme::from_preset(ThemePreset::TokyoDay));

    let (mono_light_name, mono_light_theme) =
        reg.resolve_for_scheme("tokyo-night", true, Some(ColorScheme::Light), true);
    assert_eq!(mono_light_name, "tokyo-day");
    assert!(mono_light_theme.monochrome);
    assert_eq!(mono_light_theme.accent, Color::Reset);

    let mut auto_cli = Some("  AUTO ".to_owned());
    reg.validate_cli_theme(&mut auto_cli);
    assert_eq!(auto_cli.as_deref(), Some("auto"));

    let mut unknown_cli = Some("no-such-theme".to_owned());
    reg.validate_cli_theme(&mut unknown_cli);
    assert_eq!(unknown_cli, None);

    Ok(())
}

#[test]
fn parses_three_digit_hex_shorthand_and_rejects_malformed() -> Result<(), io::Error> {
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path();

    fs::write(dir.join("short.toml"), "accent = \"#f0a\"\n")?;
    fs::write(dir.join("malformed3.toml"), "accent = \"#ggg\"\n")?;

    let reg = ThemeRegistry::load_from_dir(dir);
    assert_eq!(reg.custom_count(), 1);
    assert!(reg.find("malformed3").is_none());

    let Some(short) = reg.find("short") else {
        return Err(io::Error::other("short theme should load cleanly"));
    };
    assert_eq!(short.theme.accent, Color::Rgb(0xff, 0x00, 0xaa));

    Ok(())
}

#[test]
fn parses_eight_digit_hex_ignoring_alpha_and_rejects_malformed() -> Result<(), io::Error> {
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path();

    fs::write(
        dir.join("neon.toml"),
        "accent = \"#e609eeff\"\n\
         accent_secondary = \"#EA00FFFF\"\n\
         nick_palette = [\"#11223380\", \"#44556600\"]\n",
    )?;
    fs::write(dir.join("malformed8.toml"), "accent = \"#gggggggg\"\n")?;

    let reg = ThemeRegistry::load_from_dir(dir);
    assert_eq!(reg.custom_count(), 1);
    assert!(reg.find("malformed8").is_none());

    let Some(neon) = reg.find("neon") else {
        return Err(io::Error::other("neon theme should load cleanly"));
    };
    assert_eq!(neon.theme.accent, Color::Rgb(0xe6, 0x09, 0xee));
    assert_eq!(neon.theme.accent_secondary, Color::Rgb(0xea, 0x00, 0xff));
    assert_eq!(neon.theme.nick_palette[0], Color::Rgb(0x11, 0x22, 0x33));
    assert_eq!(neon.theme.nick_palette[1], Color::Rgb(0x44, 0x55, 0x66));

    Ok(())
}

#[test]
fn parses_theme_command_subcommands() {
    assert_eq!(parse_theme_command_arg(""), ThemeCommandArg::Picker);
    assert_eq!(parse_theme_command_arg("   "), ThemeCommandArg::Picker);
    assert_eq!(parse_theme_command_arg("reload"), ThemeCommandArg::Reload);
    assert_eq!(parse_theme_command_arg("RELOAD"), ThemeCommandArg::Reload);
    assert_eq!(parse_theme_command_arg("new"), ThemeCommandArg::New(None));
    assert_eq!(
        parse_theme_command_arg("new   nord"),
        ThemeCommandArg::New(Some("nord"))
    );
    assert_eq!(parse_theme_command_arg("edit"), ThemeCommandArg::Edit(None));
    assert_eq!(
        parse_theme_command_arg("EDIT my-theme"),
        ThemeCommandArg::Edit(Some("my-theme"))
    );
    assert_eq!(
        parse_theme_command_arg("tokyo-night"),
        ThemeCommandArg::Select("tokyo-night")
    );
}

#[test]
fn rejects_invalid_and_reserved_theme_names() -> Result<(), io::Error> {
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path();
    for bad in [
        "",
        "   ",
        "../evil",
        "a/b",
        "a\\b",
        "c:evil",
        "d:theme",
        "foo:bar",
        "bad*name",
        "bad?name",
        "bad|name",
        ".hidden",
        "has space",
        "kerm",
        "kerm-light",
        "new",
        "edit",
        "reload",
    ] {
        assert_eq!(
            normalize_custom_theme_name(bad),
            None,
            "expected {bad:?} rejected"
        );
        assert_eq!(
            create_theme_file(dir, bad, ThemePalette::from_preset(ThemePreset::TokyoNight))
                .err()
                .map(|e| e.kind()),
            Some(io::ErrorKind::InvalidInput)
        );
        assert_eq!(
            resolve_existing_theme_file(dir, bad)
                .err()
                .map(|e| e.kind()),
            Some(io::ErrorKind::InvalidInput)
        );
    }
    Ok(())
}

#[test]
fn create_and_resolve_theme_files_clone_uncommented_and_round_trip() -> Result<(), io::Error> {
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path();

    // Missing file returns NotFound and never creates it.
    assert_eq!(
        resolve_existing_theme_file(dir, "my-nord")
            .err()
            .map(|e| e.kind()),
        Some(io::ErrorKind::NotFound)
    );
    assert!(!dir.join("my-nord.toml").exists());

    // Creating from a built-in preset writes all tokens uncommented with no `base` key.
    let tokyo_palette = ThemePalette::from_preset(ThemePreset::TokyoNight);
    let tokyo = Theme::from_palette(tokyo_palette);
    let path = create_theme_file(dir, "My-Nord", tokyo_palette)?;
    assert_eq!(path, dir.join("my-nord.toml"));
    let body = fs::read_to_string(&path)?;
    assert!(!body.contains("\nbase ="));
    assert!(body.contains("\nsurface_base = \"#"));
    assert!(body.contains("\naccent = \"#"));
    assert!(body.contains("\nnick_palette = ["));
    assert!(body.contains("#RRGGBBAA"));
    assert!(body.contains("/theme reload"));

    // Creating again must fail with AlreadyExists (never overwrite or silently succeed).
    assert_eq!(
        create_theme_file(
            dir,
            "my-nord",
            ThemePalette::from_preset(ThemePreset::KermLight)
        )
        .err()
        .map(|e| e.kind()),
        Some(io::ErrorKind::AlreadyExists)
    );

    // Resolving an existing theme returns its path.
    assert_eq!(resolve_existing_theme_file(dir, "MY-NORD")?, path);

    let reg = ThemeRegistry::load_from_dir(dir);
    let Some(nord_entry) = reg.find("my-nord") else {
        return Err(io::Error::other("my-nord theme should load cleanly"));
    };
    assert!(nord_entry.is_custom);
    assert_eq!(nord_entry.theme, tokyo);

    Ok(())
}

#[test]
fn create_theme_file_clones_custom_theme_with_all_color_variants() -> Result<(), io::Error> {
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path();
    let mixed = ThemePalette {
        is_light: true,
        surface_bg: ThemeColor::rgb(0xfa, 0xf8, 0xf5),
        surface_fg: ThemeColor::rgb(0x11, 0x11, 0x11),
        surface_base: Some(ThemeColor::rgb(0xfa, 0xf8, 0xf5)),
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
    };
    create_theme_file(dir, "mixed", mixed)?;

    let reg = ThemeRegistry::load_from_dir(dir);
    let Some(mixed_entry) = reg.find("mixed") else {
        return Err(io::Error::other("mixed theme should load cleanly"));
    };
    assert!(mixed_entry.is_custom);
    assert_eq!(mixed_entry.palette, mixed);
    assert_eq!(mixed_entry.theme, Theme::from_palette(mixed));

    Ok(())
}

#[test]
fn from_palette_maps_surfaces_normalizes_reset_and_resolves_text() {
    // Some(ThemeColor::Reset) normalizes to None, and surface_base == None preserves Color::Reset text.
    let transparent = ThemePalette {
        surface_base: Some(ThemeColor::Reset),
        surface_panel: None,
        surface_input: Some(ThemeColor::rgb(0x20, 0x22, 0x30)),
        surface_elevated: Some(ThemeColor::Reset),
        text: ThemeColor::Reset,
        ..ThemePalette::KERM
    };
    let theme = Theme::from_palette(transparent);
    assert_eq!(theme.surface_base, None);
    assert_eq!(theme.surface_panel, None);
    assert_eq!(theme.surface_input, Some(Color::Rgb(0x20, 0x22, 0x30)));
    assert_eq!(theme.surface_elevated, None);
    assert_eq!(theme.text, Color::Reset);
    assert!(!theme.has_panel_surface());
    assert!(theme.has_input_surface());
    assert!(!theme.has_elevated_surface());
    assert_eq!(theme.surface_style(theme.surface_panel), Style::new());
    assert_eq!(
        theme.surface_style(theme.surface_input),
        Style::new().bg(Color::Rgb(0x20, 0x22, 0x30))
    );

    // Explicit non-Reset text is preserved even when surface_base is Some.
    let explicit_text = ThemePalette {
        surface_base: Some(ThemeColor::rgb(0x18, 0x18, 0x25)),
        text: ThemeColor::rgb(0xee, 0xdd, 0xcc),
        ..ThemePalette::KERM
    };
    let explicit_theme = Theme::from_palette(explicit_text);
    assert_eq!(explicit_theme.text, Color::Rgb(0xee, 0xdd, 0xcc));
}

#[test]
fn fill_surface_and_clear_surface_rect_paint_and_clear_cells()
-> Result<(), std::convert::Infallible> {
    let backend = TestBackend::new(10, 4);
    let mut terminal = Terminal::new(backend)?;
    let bg = Color::Rgb(0x24, 0x24, 0x36);

    terminal.draw(|frame| {
        frame.render_widget(Paragraph::new("hello world"), Rect::new(0, 0, 10, 1));
        // None leaves existing cells untouched.
        fill_surface(frame, Rect::new(0, 0, 10, 1), None);
        // Out-of-bounds and zero-sized rects are safe no-ops.
        fill_surface(frame, Rect::new(20, 20, 4, 2), Some(bg));
        fill_surface(frame, Rect::new(0, 0, 0, 2), Some(bg));
        // Paint row 0..2, cols 1..5 preserving symbols.
        fill_surface(frame, Rect::new(1, 0, 4, 2), Some(bg));
        // Clear + paint row 0, cols 6..9 (wipes "wor" and applies bg).
        clear_surface_rect(frame, Rect::new(6, 0, 3, 1), Some(bg));
    })?;

    let buf = terminal.backend().buffer();
    assert_eq!(buf[(0, 0)].symbol(), "h");
    assert_eq!(buf[(0, 0)].bg, Color::Reset);
    assert_eq!(buf[(1, 0)].symbol(), "e");
    assert_eq!(buf[(1, 0)].bg, bg);
    assert_eq!(buf[(4, 1)].bg, bg);
    assert_eq!(buf[(5, 0)].bg, Color::Reset);
    // Cleared cells have blank symbol and painted bg.
    assert_eq!(buf[(6, 0)].symbol(), " ");
    assert_eq!(buf[(6, 0)].bg, bg);
    assert_eq!(buf[(8, 0)].symbol(), " ");
    assert_eq!(buf[(8, 0)].bg, bg);

    Ok(())
}

#[test]
fn clear_surface_rect_sanitizes_wide_glyph_on_left_edge() -> Result<(), std::convert::Infallible> {
    let backend = TestBackend::new(10, 2);
    let mut terminal = Terminal::new(backend)?;
    let glyph_fg = Color::Yellow;
    let bg = Color::Rgb(0x2a, 0x2a, 0x3e);

    terminal.draw(|frame| {
        frame.render_widget(
            Paragraph::new("ab👀cd").style(Style::new().fg(glyph_fg)),
            Rect::new(0, 0, 10, 1),
        );
        // "👀" occupies columns 2 and 3; clearing starting at x=3 overlaps its right half.
        clear_surface_rect(frame, Rect::new(3, 0, 4, 1), Some(bg));
    })?;

    let buf = terminal.backend().buffer();
    assert_eq!(buf[(2, 0)].symbol(), " ");
    assert_eq!(buf[(2, 0)].fg, glyph_fg);
    assert_eq!(buf[(2, 0)].bg, Color::Reset);
    for x in 3..7 {
        assert_eq!(buf[(x, 0)].symbol(), " ");
        assert_eq!(buf[(x, 0)].bg, bg);
    }

    Ok(())
}

#[test]
fn dim_backdrop_blends_rgb_cells_and_ansi_fallback_for_dark_theme()
-> Result<(), std::convert::Infallible> {
    let dark = Theme::from_preset(ThemePreset::Kerm);
    let mut dark_term = Terminal::new(TestBackend::new(6, 2))?;
    dark_term.draw(|frame| {
        let buf = frame.buffer_mut();
        buf.set_string(
            0,
            0,
            "A",
            Style::new()
                .fg(Color::Rgb(200, 100, 50))
                .bg(Color::Rgb(40, 40, 60)),
        );
        // Cell with Reset bg on a tonal theme blends from surface_base.
        buf.set_string(1, 0, "B", Style::new().fg(Color::Rgb(100, 100, 100)));
        // Cell with named ANSI fg keeps its color and applies DIM while stripping BOLD.
        buf.set_string(
            2,
            0,
            "C",
            Style::new()
                .fg(Color::Yellow)
                .bg(Color::Blue)
                .add_modifier(Modifier::BOLD),
        );
        dim_backdrop(frame, frame.area(), &dark);
    })?;

    let dark_buf = dark_term.backend().buffer();
    assert_eq!(dark_buf[(0, 0)].fg, Color::Rgb(110, 55, 28));
    assert_eq!(dark_buf[(0, 0)].bg, Color::Rgb(22, 22, 33));
    assert_eq!(dark_buf[(1, 0)].fg, Color::Rgb(55, 55, 55));
    let Some(Color::Rgb(br, bg, bb)) = dark.surface_base else {
        unreachable!("Kerm defines RGB surface_base");
    };
    let expected_dark_base = Color::Rgb(
        u8::try_from((u16::from(br) * 55 + 50) / 100).unwrap_or(u8::MAX),
        u8::try_from((u16::from(bg) * 55 + 50) / 100).unwrap_or(u8::MAX),
        u8::try_from((u16::from(bb) * 55 + 50) / 100).unwrap_or(u8::MAX),
    );
    assert_eq!(dark_buf[(1, 0)].bg, expected_dark_base);
    assert_eq!(dark_buf[(2, 0)].fg, Color::Yellow);
    assert_eq!(dark_buf[(2, 0)].bg, Color::Blue);
    assert_eq!(dark_buf[(2, 0)].modifier, Modifier::DIM);
    Ok(())
}

#[test]
fn dim_backdrop_blends_rgb_cells_for_light_theme() -> Result<(), std::convert::Infallible> {
    let light = Theme::from_preset(ThemePreset::KermLight);
    assert!(light.is_light);
    let mut light_term = Terminal::new(TestBackend::new(4, 2))?;
    light_term.draw(|frame| {
        let buf = frame.buffer_mut();
        buf.set_string(
            0,
            0,
            "L",
            Style::new()
                .fg(Color::Rgb(100, 50, 25))
                .bg(Color::Rgb(250, 248, 245)),
        );
        buf.set_string(1, 0, "R", Style::new().fg(Color::Rgb(100, 100, 100)));
        dim_backdrop(frame, frame.area(), &light);
    })?;

    let light_buf = light_term.backend().buffer();
    assert_eq!(light_buf[(0, 0)].fg, Color::Rgb(72, 36, 18));
    assert_eq!(light_buf[(0, 0)].bg, Color::Rgb(180, 179, 176));
    let Some(Color::Rgb(lr, lg, lb)) = light.surface_base else {
        unreachable!("KermLight defines RGB surface_base");
    };
    let expected_light_base = Color::Rgb(
        u8::try_from((u16::from(lr) * 72 + 50) / 100).unwrap_or(u8::MAX),
        u8::try_from((u16::from(lg) * 72 + 50) / 100).unwrap_or(u8::MAX),
        u8::try_from((u16::from(lb) * 72 + 50) / 100).unwrap_or(u8::MAX),
    );
    assert_eq!(light_buf[(1, 0)].bg, expected_light_base);
    Ok(())
}

#[test]
fn dim_backdrop_handles_transparent_monochrome_and_empty_or_oob_rects()
-> Result<(), std::convert::Infallible> {
    let mut transparent = Theme::from_preset(ThemePreset::Kerm);
    transparent.surface_base = None;
    let mut t_term = Terminal::new(TestBackend::new(6, 2))?;
    t_term.draw(|frame| {
        let buf = frame.buffer_mut();
        buf.set_string(
            0,
            0,
            "T",
            Style::new().fg(Color::Reset).add_modifier(Modifier::BOLD),
        );
        buf.set_string(1, 0, "U", Style::new().fg(Color::Rgb(200, 100, 50)));
        // Zero-sized and out-of-bounds rects are safe no-ops.
        dim_backdrop(frame, Rect::new(0, 0, 0, 2), &transparent);
        dim_backdrop(frame, Rect::new(0, 0, 4, 0), &transparent);
        dim_backdrop(frame, Rect::new(20, 20, 4, 2), &transparent);
        dim_backdrop(frame, frame.area(), &transparent);
    })?;

    let t_buf = t_term.backend().buffer();
    assert_eq!(t_buf[(0, 0)].fg, Color::Reset);
    assert_eq!(t_buf[(0, 0)].bg, Color::Reset);
    assert_eq!(t_buf[(0, 0)].modifier, Modifier::DIM);
    assert_eq!(t_buf[(1, 0)].fg, Color::Rgb(110, 55, 28));
    assert_eq!(t_buf[(1, 0)].bg, Color::Reset);

    let mono = Theme::monochrome();
    let mut m_term = Terminal::new(TestBackend::new(4, 2))?;
    m_term.draw(|frame| {
        frame.buffer_mut().set_string(
            0,
            0,
            "M",
            Style::new()
                .fg(Color::Reset)
                .bg(Color::Reset)
                .add_modifier(Modifier::BOLD | Modifier::REVERSED),
        );
        dim_backdrop(frame, frame.area(), &mono);
    })?;
    let m_buf = m_term.backend().buffer();
    assert_eq!(m_buf[(0, 0)].fg, Color::Reset);
    assert_eq!(m_buf[(0, 0)].bg, Color::Reset);
    assert!(m_buf[(0, 0)].modifier.contains(Modifier::DIM));
    assert!(m_buf[(0, 0)].modifier.contains(Modifier::REVERSED));
    assert!(!m_buf[(0, 0)].modifier.contains(Modifier::BOLD));

    Ok(())
}
