//! Pure custom keymap `.toml` scaffold data types and rendering.

use std::{fmt::Debug, hash::Hash};

use super::{CommonKeymap, Keymap, KeymapFile, KeymapPreset};

/// A single documented action entry emitted inside a `[<app>.<section>]` scaffold block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeymapScaffoldEntry {
    /// Canonical `snake_case` TOML action key (e.g. `"jump_top"`).
    pub action: &'static str,
    /// Default canonical TOML key specs for the base preset (empty means unbound).
    pub keys: Vec<String>,
    /// Concise English description rendered as an inline trailing comment.
    pub description: &'static str,
}

/// A `[<app>.<section>]` block emitted in a custom keymap scaffold.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeymapScaffoldSection {
    /// Top-level table name (e.g. `"common"`, `"chat"`, `"meet"`).
    pub app: &'static str,
    /// Section table name (e.g. `"global"`, `"nav"`, `"sidebar"`).
    pub section: &'static str,
    /// Optional explanatory comment placed immediately under the `[app.section]` header.
    pub note: Option<&'static str>,
    /// Action entries in canonical display order.
    pub entries: Vec<KeymapScaffoldEntry>,
}

/// Metadata trait implemented by keymap action enums for custom keymap scaffold generation.
pub trait ScaffoldAction: Copy + Eq + Ord + Hash + Debug + 'static {
    /// All variants of this action enum in canonical scaffold order.
    const ALL: &'static [Self];

    /// Canonical `snake_case` TOML key name for this action.
    fn as_str(self) -> &'static str;

    /// Concise English description rendered in scaffold comments.
    fn description(self) -> &'static str;
}

/// Builds a [`KeymapScaffoldSection`] by extracting canonical TOML bindings for every action in `A::ALL`.
#[must_use]
pub fn build_scaffold_section<A: ScaffoldAction>(
    app: &'static str,
    section: &'static str,
    note: Option<&'static str>,
    table: &Keymap<A>,
) -> KeymapScaffoldSection {
    let entries = A::ALL
        .iter()
        .map(|&action| KeymapScaffoldEntry {
            action: action.as_str(),
            keys: table.toml_keys(action),
            description: action.description(),
        })
        .collect();
    KeymapScaffoldSection {
        app,
        section,
        note,
        entries,
    }
}

/// Defines a `scaffold_sections(preset: KeymapPreset) -> Vec<KeymapScaffoldSection>` function
/// declaratively from an app's keymap tables.
#[macro_export]
macro_rules! define_scaffold_sections {
    ($vis:vis fn $fn_name:ident, $app:literal, $ctor:expr, [ $( ($section:literal, $note:expr, $field:ident) ),+ $(,)? ]) => {
        /// Builds the custom keymap scaffold sections populated with `preset` defaults.
        #[must_use]
        $vis fn $fn_name(preset: $crate::keymap::KeymapPreset) -> Vec<$crate::keymap::KeymapScaffoldSection> {
            let map = $ctor(preset);
            vec![
                $(
                    $crate::keymap::build_scaffold_section($app, $section, $note, &map.$field),
                )+
            ]
        }
    };
}

define_scaffold_sections!(
    pub fn common_scaffold_sections,
    "common",
    CommonKeymap::from_preset,
    [
        ("global", None, global),
        ("nav", None, nav),
        ("composer", None, composer),
        ("modal", None, modal),
    ]
);

/// Renders a complete, valid TOML custom keymap scaffold for `name` based on `base`.
///
/// All actions are emitted commented out with their `base` preset defaults unless
/// `source_overrides` contains an active override for `(app, section, action)`, in which case
/// that action is emitted uncommented with the cloned override keys.
#[must_use]
pub fn render_keymap_scaffold(
    name: &str,
    base: KeymapPreset,
    source_overrides: Option<&KeymapFile>,
    app_sections: &[KeymapScaffoldSection],
) -> String {
    let mut out = String::with_capacity(4096);
    out.push_str("# kerm custom keymap: ");
    out.push_str(name);
    out.push_str(
        "\n# Uncomment and edit any binding below, save, and run `/keymap reload` inside kerm.\n\
         # Syntax: single string (\"Ctrl+K\"), list ([\"Up\", \"k\"]), chords (\"g g\"), or [] to unbind.\n\
         # Cascade: base preset -> [common.*] -> [<app>.*] (later layers override earlier ones).\n\n\
         base = \"",
    );
    out.push_str(base.as_str());
    out.push_str("\"\n");

    let common = common_scaffold_sections(base);
    for section in common.iter().chain(app_sections.iter()) {
        out.push('\n');
        render_section_into(&mut out, section, source_overrides);
    }
    out
}

pub(super) fn render_section_into(
    out: &mut String,
    section: &KeymapScaffoldSection,
    source_overrides: Option<&KeymapFile>,
) {
    out.push('[');
    out.push_str(section.app);
    out.push('.');
    out.push_str(section.section);
    out.push_str("]\n");
    if let Some(note) = section.note {
        out.push_str("# ");
        out.push_str(note);
        out.push('\n');
    }
    let overrides = source_overrides.map(|f| f.section_overrides(section.app, section.section));
    for entry in &section.entries {
        if let Some(overridden) = overrides.as_ref().and_then(|map| map.get(entry.action)) {
            out.push_str(&format_scaffold_entry_line(
                entry.action,
                overridden,
                entry.description,
                true,
            ));
        } else {
            out.push_str(&format_scaffold_entry_line(
                entry.action,
                &entry.keys,
                entry.description,
                false,
            ));
        }
    }
}

pub(super) fn format_scaffold_entry_line(
    action: &str,
    keys: &[String],
    description: &str,
    active: bool,
) -> String {
    let value = format_toml_key_specs(keys);
    let prefix = if active { "" } else { "# " };
    if description.is_empty() {
        format!("{prefix}{action} = {value}\n")
    } else {
        format!("{prefix}{action} = {value}  # {description}\n")
    }
}

fn format_toml_key_specs(keys: &[String]) -> String {
    match keys {
        [] => "[]".to_owned(),
        [single] => toml::Value::from(single.as_str()).to_string(),
        many => {
            let quoted: Vec<String> = many
                .iter()
                .map(|k| toml::Value::from(k.as_str()).to_string())
                .collect();
            format!("[{}]", quoted.join(", "))
        }
    }
}
