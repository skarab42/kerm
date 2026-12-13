use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

use ratatui::style::{Color, Modifier};

use super::{Theme, ThemePreset, ThemeRegistry, ensure_theme_file, normalize_custom_theme_name};

static COUNTER: AtomicU64 = AtomicU64::new(0);

fn temp_themes_dir(label: &str) -> PathBuf {
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!(
        "kerm-tui-theme-test-{label}-{}-{n}",
        std::process::id()
    ))
}

#[test]
fn nick_color_is_deterministic_across_calls() {
    let theme = Theme::from_preset(ThemePreset::Charm);
    assert_eq!(theme.nick_color("alice"), theme.nick_color("alice"));
}

#[test]
fn all_presets_construct_distinct_accents_and_adaptive_text() {
    let charm = Theme::from_preset(ThemePreset::Charm);
    let tokyo = Theme::from_preset(ThemePreset::Tokyo);
    let laurent = Theme::from_preset(ThemePreset::Laurent);
    let light = Theme::from_preset(ThemePreset::Light);
    assert_ne!(charm.accent, tokyo.accent);
    assert_ne!(tokyo.accent, laurent.accent);
    assert_ne!(laurent.accent, light.accent);
    assert_ne!(charm.accent, light.accent);
    for preset in ThemePreset::ALL {
        let theme = Theme::from_preset(*preset);
        assert_eq!(theme.text, Color::Reset);
        assert!(
            !theme.nick_palette.contains(&theme.accent),
            "preset {} nick_palette must not collide with primary accent",
            preset.as_str()
        );
    }
}

#[test]
fn monochrome_theme_uses_reset_colors_and_reversed_selection() {
    let mono = Theme::resolve(ThemePreset::Charm, true);
    assert!(mono.monochrome);
    assert_eq!(mono.accent, Color::Reset);
    assert_eq!(mono.selection_bg, Color::Reset);
    assert!(
        mono.selection_style()
            .add_modifier
            .contains(Modifier::REVERSED)
    );
    assert!(mono.pill_style().add_modifier.contains(Modifier::REVERSED));
}

#[test]
fn missing_dir_loads_only_builtins() {
    let dir = temp_themes_dir("missing");
    let reg = ThemeRegistry::load_from_dir(&dir);
    assert_eq!(reg.entries().len(), ThemePreset::ALL.len());
    assert_eq!(reg.custom_count(), 0);
    assert_eq!(reg.available_names(), "charm, tokyo, laurent, light");
    assert_eq!(
        reg.theme_names(),
        vec!["charm", "tokyo", "laurent", "light"]
    );
}

#[test]
fn loads_custom_themes_with_inheritance_color_formats_and_sorting() -> Result<(), std::io::Error> {
    let dir = temp_themes_dir("valid");
    fs::create_dir_all(&dir)?;

    fs::write(
        dir.join("Zebra.toml"),
        "base = \"tokyo\"\naccent = \"#ff8800\"\naccent_secondary = \"cyan\"\nborder_inactive = \"141\"\n",
    )?;
    fs::write(
        dir.join("alpha.toml"),
        "accent = \"#112233\"\nnick_palette = [\"#aa0000\", \"#00bb00\"]\n",
    )?;
    fs::write(dir.join("notes.txt"), "not a theme")?;

    let reg = ThemeRegistry::load_from_dir(&dir);
    assert_eq!(reg.custom_count(), 2);
    assert_eq!(
        reg.theme_names(),
        vec!["charm", "tokyo", "laurent", "light", "alpha", "zebra"]
    );

    let Some(zebra) = reg.find("ZEBRA") else {
        return Err(std::io::Error::other("zebra theme should be loaded"));
    };
    assert!(zebra.is_custom);
    assert_eq!(zebra.name, "zebra");
    assert_eq!(zebra.theme.accent, Color::Rgb(0xff, 0x88, 0x00));
    assert_eq!(zebra.theme.accent_secondary, Color::Cyan);
    assert_eq!(zebra.theme.border_inactive, Color::Indexed(141));
    // Inherited from tokyo:
    assert_eq!(
        zebra.theme.badge_fg,
        Theme::from_preset(ThemePreset::Tokyo).badge_fg
    );

    let Some(alpha) = reg.find("alpha") else {
        return Err(std::io::Error::other("alpha theme should be loaded"));
    };
    assert_eq!(alpha.theme.accent, Color::Rgb(0x11, 0x22, 0x33));
    assert_eq!(
        alpha.theme.nick_palette,
        [
            Color::Rgb(0xaa, 0x00, 0x00),
            Color::Rgb(0x00, 0xbb, 0x00),
            Color::Rgb(0xaa, 0x00, 0x00),
            Color::Rgb(0x00, 0xbb, 0x00),
            Color::Rgb(0xaa, 0x00, 0x00),
            Color::Rgb(0x00, 0xbb, 0x00),
        ]
    );
    // Inherited from default charm:
    assert_eq!(
        alpha.theme.divider,
        Theme::from_preset(ThemePreset::Charm).divider
    );

    fs::remove_dir_all(&dir)?;
    Ok(())
}

#[test]
fn skips_malformed_invalid_color_and_reserved_themes_and_falls_back_bad_nick_palette()
-> Result<(), std::io::Error> {
    let dir = temp_themes_dir("skips");
    fs::create_dir_all(&dir)?;

    // Reserved names must be skipped.
    for reserved in ["charm", "tokyo", "laurent", "light", "edit", "reload"] {
        fs::write(
            dir.join(format!("{reserved}.toml")),
            "accent = \"#123456\"\n",
        )?;
    }
    // Malformed TOML & invalid token color must be skipped.
    fs::write(dir.join("broken.toml"), "accent = [unclosed\n")?;
    fs::write(dir.join("badcolor.toml"), "accent = \"not-a-color\"\n")?;

    // Empty or invalid nick_palette and unknown base fall back cleanly to charm base.
    fs::write(
        dir.join("fallback.toml"),
        "base = \"nonexistent\"\naccent = \"#abcdef\"\nnick_palette = []\n",
    )?;
    fs::write(
        dir.join("badnick.toml"),
        "base = \"light\"\nnick_palette = [\"#111111\", \"bogus\"]\n",
    )?;

    let reg = ThemeRegistry::load_from_dir(&dir);
    assert_eq!(reg.custom_count(), 2);
    assert_eq!(
        reg.theme_names(),
        vec!["charm", "tokyo", "laurent", "light", "badnick", "fallback"]
    );

    let Some(fallback) = reg.find("fallback") else {
        return Err(std::io::Error::other("fallback should load"));
    };
    assert_eq!(fallback.theme.accent, Color::Rgb(0xab, 0xcd, 0xef));
    assert_eq!(
        fallback.theme.nick_palette,
        Theme::from_preset(ThemePreset::Charm).nick_palette
    );

    let Some(badnick) = reg.find("badnick") else {
        return Err(std::io::Error::other("badnick should load"));
    };
    assert_eq!(
        badnick.theme.nick_palette,
        Theme::from_preset(ThemePreset::Light).nick_palette
    );

    // Built-ins were not shadowed.
    assert_eq!(
        reg.find("charm").map(|e| e.theme.accent),
        Some(Theme::from_preset(ThemePreset::Charm).accent)
    );

    fs::remove_dir_all(&dir)?;
    Ok(())
}

#[test]
fn resolve_honors_no_color_and_falls_back_to_charm_when_unknown() -> Result<(), std::io::Error> {
    let dir = temp_themes_dir("resolve");
    fs::create_dir_all(&dir)?;
    fs::write(dir.join("nord.toml"), "accent = \"#88c0d0\"\n")?;

    let reg = ThemeRegistry::load_from_dir(&dir);
    let (name, theme) = reg.resolve("NORD", false);
    assert_eq!(name, "nord");
    assert_eq!(theme.accent, Color::Rgb(0x88, 0xc0, 0xd0));

    let (mono_name, mono_theme) = reg.resolve("nord", true);
    assert_eq!(mono_name, "nord");
    assert!(mono_theme.monochrome);
    assert_eq!(mono_theme.accent, Color::Reset);

    let (fallback_name, fallback_theme) = reg.resolve("missing", false);
    assert_eq!(fallback_name, "charm");
    assert_eq!(fallback_theme, Theme::from_preset(ThemePreset::Charm));

    fs::remove_dir_all(&dir)?;
    Ok(())
}

#[test]
fn ensure_theme_file_creates_valid_starter_and_rejects_invalid_names() -> Result<(), std::io::Error>
{
    let dir = temp_themes_dir("ensure");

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
        "charm",
        "edit",
        "reload",
    ] {
        assert_eq!(
            normalize_custom_theme_name(bad),
            None,
            "expected {bad:?} rejected"
        );
        assert!(ensure_theme_file(&dir, bad, ThemePreset::Tokyo).is_err());
    }

    let (path, created) = ensure_theme_file(&dir, "My-Nord", ThemePreset::Tokyo)?;
    assert!(created);
    assert_eq!(path, dir.join("my-nord.toml"));
    let (path2, created2) = ensure_theme_file(&dir, "my-nord", ThemePreset::Light)?;
    assert!(!created2);
    assert_eq!(path2, path);

    // Starter template must parse cleanly into ThemeRegistry inheriting from Tokyo.
    let reg = ThemeRegistry::load_from_dir(&dir);
    let Some(entry) = reg.find("my-nord") else {
        return Err(std::io::Error::other("starter theme should load cleanly"));
    };
    assert!(entry.is_custom);
    assert_eq!(entry.theme, Theme::from_preset(ThemePreset::Tokyo));

    fs::remove_dir_all(&dir)?;
    Ok(())
}
