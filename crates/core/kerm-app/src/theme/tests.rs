use std::{
    fs, io,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

use super::{
    NamedColor, PaletteRegistry, Rgb, ThemeColor, ThemeCommandArg, ThemePalette, ThemePreset,
    create_theme_file, nick_color_index, normalize_custom_theme_name, parse_color,
    parse_theme_command_arg, resolve_existing_theme_file,
};

static COUNTER: AtomicU64 = AtomicU64::new(0);

fn temp_themes_dir(label: &str) -> PathBuf {
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!(
        "kerm-app-theme-test-{label}-{}-{n}",
        std::process::id()
    ))
}

#[test]
fn nick_color_index_is_deterministic_and_handles_zero_len() {
    assert_eq!(nick_color_index("alice", 0), 0);
    assert_eq!(nick_color_index("alice", 6), nick_color_index("alice", 6));
    let palette = ThemePalette::from_preset(ThemePreset::Charm);
    assert_eq!(palette.nick_color("alice"), palette.nick_color("alice"));
}

#[test]
fn all_presets_have_distinct_accents_adaptive_text_and_light_flag() {
    let charm = ThemePalette::from_preset(ThemePreset::Charm);
    let tokyo = ThemePalette::from_preset(ThemePreset::Tokyo);
    let laurent = ThemePalette::from_preset(ThemePreset::Laurent);
    let light = ThemePalette::from_preset(ThemePreset::Light);
    assert!(!charm.is_light);
    assert!(!tokyo.is_light);
    assert!(!laurent.is_light);
    assert!(light.is_light);
    assert_ne!(charm.accent, tokyo.accent);
    assert_ne!(tokyo.accent, laurent.accent);
    assert_ne!(laurent.accent, light.accent);
    assert_ne!(charm.accent, light.accent);
    for &preset in ThemePreset::ALL {
        let palette = ThemePalette::from_preset(preset);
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

#[test]
fn create_theme_file_preserves_is_light_surface_tokens_and_all_variants() -> Result<(), io::Error> {
    let dir = temp_themes_dir("roundtrip");
    let custom = ThemePalette {
        is_light: true,
        surface_bg: ThemeColor::Rgb(Rgb::new(0xfa, 0xf8, 0xf5)),
        surface_fg: ThemeColor::Rgb(Rgb::new(0x1e, 0x1e, 0x2e)),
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
    let path = create_theme_file(&dir, "mixed", custom)?;
    let raw = fs::read_to_string(&path)?;
    assert!(raw.contains("is_light = true"));
    assert!(raw.contains("surface_bg = \"#faf8f5\""));
    assert!(raw.contains("surface_fg = \"#1e1e2e\""));

    let reg = PaletteRegistry::load_from_dir(&dir);
    let Some(entry) = reg.find("mixed") else {
        return Err(io::Error::other("mixed palette should load cleanly"));
    };
    assert!(entry.is_custom);
    assert_eq!(entry.palette, custom);
    assert_eq!(resolve_existing_theme_file(&dir, "MIXED")?, path);

    fs::remove_dir_all(&dir)?;
    Ok(())
}

#[test]
fn custom_light_theme_omitting_tokens_inherits_light_defaults() -> Result<(), io::Error> {
    let dir = temp_themes_dir("light-defaults");
    fs::create_dir_all(&dir)?;
    let path = dir.join("daylight.toml");
    fs::write(&path, "is_light = true\naccent = \"#2255aa\"\n")?;

    let reg = PaletteRegistry::load_from_dir(&dir);
    let Some(entry) = reg.find("daylight") else {
        return Err(io::Error::other("daylight palette should load cleanly"));
    };
    assert!(entry.is_custom);
    assert!(entry.palette.is_light);
    assert_eq!(entry.palette.surface_bg, ThemePalette::LIGHT.surface_bg);
    assert_eq!(entry.palette.surface_fg, ThemePalette::LIGHT.surface_fg);
    assert_ne!(entry.palette.surface_bg, ThemePalette::CHARM.surface_bg);
    assert_ne!(entry.palette.surface_fg, ThemePalette::CHARM.surface_fg);
    assert_eq!(
        entry.palette,
        ThemePalette {
            accent: ThemeColor::rgb(0x22, 0x55, 0xaa),
            ..ThemePalette::LIGHT
        }
    );

    fs::remove_dir_all(&dir)?;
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
        parse_theme_command_arg("tokyo"),
        ThemeCommandArg::Select("tokyo")
    );
    assert_eq!(normalize_custom_theme_name("charm"), None);
    assert_eq!(normalize_custom_theme_name("../evil"), None);
    assert_eq!(
        normalize_custom_theme_name("My-Nord"),
        Some("my-nord".to_owned())
    );
}
